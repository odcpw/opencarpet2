//! Owner resource paths used by tests of the installed campaign.

use super::spec::{CampaignDefinition, CampaignSelection};
use crate::game_definition::game_manifest::{GameManifest, PackageInput, ResolvedManifest};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub(crate) fn installed_manifest() -> &'static ResolvedManifest {
    static MANIFEST: OnceLock<ResolvedManifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/mc2/game-manifest.json");
        GameManifest::read(&path).unwrap_or_else(|error| panic!("installed campaign: {error}"))
    })
}

/// The old tests accept an explicit `{package, owner}` resource index. When no
/// override is supplied, use the same installed campaign as the desktop player.
pub(crate) fn campaign_resource_pairs(override_var: Option<&str>) -> Vec<BTreeMap<String, String>> {
    campaign_resource_pairs_from_path(override_var.and_then(std::env::var_os).map(PathBuf::from))
}

/// Use an explicit legacy index when a caller has additional fixture-root
/// precedence; otherwise resolve the player's current installed manifest.
pub(crate) fn campaign_resource_pairs_from_path(
    path: Option<PathBuf>,
) -> Vec<BTreeMap<String, String>> {
    if let Some(path) = path {
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("read campaign resources {}: {error}", path.display()));
        return serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!("parse campaign resources {}: {error}", path.display())
        });
    }
    installed_manifest()
        .packages
        .iter()
        .map(|package| {
            BTreeMap::from([
                ("package".to_owned(), package.package_dir.clone()),
                (
                    "owner".to_owned(),
                    package
                        .owner_cache_path
                        .clone()
                        .expect("installed campaign package has an owner cache"),
                ),
            ])
        })
        .collect()
}

pub(crate) fn installed_ordinary_resources(level: u16) -> &'static PackageInput {
    let selection = CampaignSelection::ordinary(level).expect("ordinary campaign level");
    installed_resources(selection)
}

fn installed_resources(selection: CampaignSelection) -> &'static PackageInput {
    installed_manifest()
        .packages
        .iter()
        .find(|package| {
            CampaignDefinition::declared_selection(&package.package_dir)
                .is_ok_and(|declared| declared == selection)
        })
        .unwrap_or_else(|| panic!("installed campaign has no package for {selection:?}"))
}

pub(crate) fn installed_owner_cache(internal_level: u16) -> PathBuf {
    let selection = if internal_level < 25 {
        CampaignSelection::ordinary(internal_level + 1)
    } else {
        CampaignSelection::secret_destination(internal_level)
    }
    .expect("installed campaign level");
    PathBuf::from(
        installed_resources(selection)
            .owner_cache_path
            .as_deref()
            .expect("installed campaign package has an owner cache"),
    )
}

pub(crate) fn installed_ordinary_package(level: u16) -> PathBuf {
    PathBuf::from(&installed_ordinary_resources(level).package_dir)
}

pub(crate) fn ordinary_package(level: u16) -> PathBuf {
    match std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES") {
        Some(root) => PathBuf::from(root).join(format!("level{level}")),
        None => installed_ordinary_package(level),
    }
}

pub(crate) fn level18_hunter_package() -> PathBuf {
    std::env::var_os("MC_CREATURE23_LEVEL18_PACKAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| ordinary_package(18))
}

pub(crate) fn installed_level_two_package() -> PathBuf {
    std::env::var_os("MC_CAMPAIGN_PACKAGE")
        .map_or_else(|| installed_ordinary_package(2), PathBuf::from)
}

pub(crate) fn level14_package_and_owner_cache() -> (PathBuf, PathBuf) {
    let package = std::env::var_os("MC_LEVEL14_PACKAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| installed_ordinary_package(14));
    let owner_cache = std::env::var_os("MC_LEVEL14_OWNER_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let resources = installed_ordinary_resources(14);
            PathBuf::from(
                resources
                    .owner_cache_path
                    .as_deref()
                    .expect("installed Level 14 owner cache"),
            )
        });
    (package, owner_cache)
}
