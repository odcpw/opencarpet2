//! Resolve campaign and roster-specific multiplayer packages using the
//! installed game manifest. Recordings retain only semantic identities.

use crate::{Case, Result};
use sim_core::campaign::{
    backend::{Mc2CampaignInputs, Mc2RuntimePackageResolver},
    spec::{CampaignDefinition, CampaignSelection, MultiplayerLevel},
};
use sim_core::game_definition::{SemanticLevelId, game_manifest::GameManifest};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub struct Catalog {
    pub levels: Vec<SemanticLevelId>,
    source: Source,
    pub uluth_cache: Option<PathBuf>,
    pub media_cache: Option<PathBuf>,
    pub wingman: Option<crate::pilot::mission::Checkpoint>,
}

enum Source {
    Campaign(Box<Mc2RuntimePackageResolver>),
    Arenas {
        root: PathBuf,
        cache: Option<PathBuf>,
    },
}

impl Catalog {
    pub fn load(path: &Path, arenas: bool) -> Result<Self> {
        let manifest = GameManifest::read(path)?;
        if arenas {
            // Match the browser's installed sibling of the campaign directory.
            let package = manifest
                .packages
                .first()
                .ok_or("missing campaign packages")?;
            let install = Path::new(&package.package_dir)
                .ancestors()
                .nth(3)
                .ok_or("missing installation root")?;
            let root = install.join("multiplayer");
            let cache = package.gameplay_cache_path.as_ref().map(PathBuf::from);
            let mut levels = BTreeMap::new();
            for entry in
                fs::read_dir(&root).map_err(|e| format!("read multiplayer directory: {e}"))?
            {
                let entry = entry.map_err(|e| e.to_string())?;
                if !entry.file_name().to_string_lossy().starts_with("level.") {
                    continue;
                }
                let level = MultiplayerLevel::open(&entry.path()).map_err(|e| e.to_string())?;
                if entry.file_name() != level.level_id
                    || levels
                        .insert(
                            level.selection.internal_level,
                            SemanticLevelId::parse(level.level_id).map_err(|e| e.to_string())?,
                        )
                        .is_some()
                {
                    return Err(format!("invalid or duplicate arena {}", level.level_id));
                }
            }
            if levels.is_empty() {
                return Err("no installed multiplayer maps".into());
            }
            return Ok(Self {
                levels: levels.into_values().collect(),
                wingman: None,
                uluth_cache: None,
                media_cache: None,
                source: Source::Arenas { root, cache },
            });
        }
        // Manifest order need not match campaign order. Match the same
        // package identity that the simulation validates when opening it.
        let uluth_cache = manifest.packages.iter().find_map(|package| {
            let selection = CampaignDefinition::declared_selection(&package.package_dir).ok()?;
            if Some(selection) != CampaignSelection::ordinary(25) {
                return None;
            }
            package
                .presentation_cache_path
                .as_ref()
                .or(package.owner_cache_path.as_ref())
                .map(PathBuf::from)
        });
        let resolver =
            Mc2RuntimePackageResolver::load(manifest.packages.into_iter().map(|package| {
                Mc2CampaignInputs {
                    package_root: package.package_dir.into(),
                    owner_cache: package.owner_cache_path.map(Into::into),
                    dynamic_lighting_enabled: true,
                    authored_workspace: package.authored_workspace_path.map(Into::into),
                    castle_gameplay_cache: package.gameplay_cache_path.map(Into::into),
                }
            }))
            .map_err(|e| e.to_string())?;
        let flow = resolver.flow();
        if flow.game_id().as_str() != manifest.game_id {
            return Err("manifest and installed campaign disagree".into());
        }
        // The secret entry type is private to the definition crate.
        #[allow(clippy::redundant_closure_for_method_calls)]
        let levels = flow
            .entries()
            .iter()
            .map(sim_core::game_definition::RuntimeFlowEntry::level_id)
            .chain(
                flow.secret_entries()
                    .iter()
                    .map(|entry| entry.secret_level_id()),
            )
            .cloned()
            .collect();
        Ok(Self {
            levels,
            wingman: None,
            uluth_cache,
            media_cache: manifest.frontend.media_cache_dir,
            source: Source::Campaign(Box::new(resolver)),
        })
    }

    pub fn resolver(&self, case: &Case) -> Result<Cow<'_, Mc2RuntimePackageResolver>> {
        if case.level == 0 || self.levels.get(case.level - 1) != Some(&case.id) {
            return Err("recorded level does not match this installation".into());
        }
        match &self.source {
            Source::Campaign(resolver) => Ok(Cow::Borrowed(resolver)),
            Source::Arenas { root, cache } => {
                let dir = root
                    .join(case.id.as_str())
                    .join("rosters")
                    .join(case.mode.players().to_string());
                let resolver = Mc2RuntimePackageResolver::load([Mc2CampaignInputs {
                    package_root: dir.join("package"),
                    owner_cache: Some(dir.join("environment")),
                    dynamic_lighting_enabled: true,
                    authored_workspace: None,
                    castle_gameplay_cache: cache.clone(),
                }])
                .map_err(|e| e.to_string())?;
                if resolver.flow().entry_level_id() != &case.id {
                    return Err("multiplayer roster belongs to a different map".into());
                }
                Ok(Cow::Owned(resolver))
            }
        }
    }
}
