//! Deterministic launcher catalog shared by native and browser clients.

use crate::game_manifest::{GameManifest, ResolvedManifest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct GameEntry {
    pub slug: String,
    pub path: PathBuf,
    pub manifest: Option<ResolvedManifest>,
    pub ready: bool,
    pub missing_reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PackEntry {
    pub name: String,
    pub path: PathBuf,
    pub schema: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct LauncherChoice {
    pub game: String,
    pub pack: String,
    #[serde(default)]
    pub entry: String,
}

#[derive(Debug, Serialize)]
pub struct GameCatalog {
    pub games: Vec<GameEntry>,
    pub packs: Vec<PackEntry>,
    pub last: LauncherChoice,
}

pub fn launcher_directory() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("flying-carpet")
}

fn directories(root: &Path) -> Vec<PathBuf> {
    let Ok(rows) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = rows
        .filter_map(Result::ok)
        .map(|row| row.path())
        .filter(|path| path.is_dir())
        .collect();
    paths.sort();
    paths
}

fn readiness(manifest: &ResolvedManifest) -> Result<(), String> {
    for package in &manifest.packages {
        if !Path::new(&package.package_dir)
            .join("manifest.json")
            .is_file()
        {
            return Err(format!("Missing package {}", package.package_dir));
        }
        for path in [
            &package.owner_cache_path,
            &package.presentation_cache_path,
            &package.gameplay_cache_path,
            &package.authored_workspace_path,
        ]
        .into_iter()
        .flatten()
        {
            if !Path::new(path).exists() {
                return Err(format!("Missing asset cache {path}"));
            }
        }
    }
    Ok(())
}

pub fn discover(repo: &Path, local: &Path, launcher: &Path) -> GameCatalog {
    let mut games = Vec::new();
    let mut packs = Vec::new();
    let mut slugs = BTreeSet::new();
    for root in [
        repo.join("games"),
        launcher.join("games"),
        local.join("mods"),
    ] {
        for directory in directories(&root) {
            let path = directory.join("game-manifest.json");
            if !path.is_file() {
                continue;
            }
            let Some(slug) = directory.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !slugs.insert(slug.to_owned()) {
                continue;
            }
            let (manifest, missing_reason) = match GameManifest::read(&path) {
                Ok(manifest) => {
                    let missing = readiness(&manifest).err().map(|reason| match slug {
                        "mc2" => format!("{reason}. Run tools/import/prepare-original-game.py."),
                        "salt-meadow" => {
                            format!("{reason}. Run games/salt-meadow/build_sample.py.")
                        }
                        _ => reason,
                    });
                    (Some(manifest), missing)
                }
                Err(error) => (None, Some(error)),
            };
            games.push(GameEntry {
                slug: slug.to_owned(),
                path,
                manifest,
                ready: missing_reason.is_none(),
                missing_reason,
            });
        }
    }
    let mut pack_names = BTreeSet::new();
    for root in [
        repo.join("private/experiments"),
        local.join("packs"),
        launcher.join("packs"),
    ] {
        for parent in directories(&root) {
            for path in std::iter::once(parent.clone()).chain(directories(&parent)) {
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let v2_path = path.join("pack.json");
                if let Ok(pack) = crate::visual_pack::VisualPack::read(&v2_path) {
                    if pack_names.insert(name.to_owned()) {
                        packs.push(PackEntry {
                            name: name.to_owned(),
                            path: path.clone(),
                            schema: pack.schema,
                        });
                    }
                }
                let Ok(data) = fs::read(path.join("manifest.json")) else {
                    continue;
                };
                let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data) else {
                    continue;
                };
                let schema = json
                    .get("schema")
                    .and_then(|value| value.as_str())
                    .or_else(|| {
                        (json.get("version").and_then(|value| value.as_u64()) == Some(1)
                            && json.get("terrain").is_some()
                            && json.get("sprites").is_some())
                        .then_some("nightspire-art/v1")
                    });
                let Some(schema) = schema else { continue };
                if pack_names.insert(name.to_owned()) {
                    packs.push(PackEntry {
                        name: name.to_owned(),
                        path,
                        schema: schema.to_owned(),
                    });
                }
            }
        }
    }
    let last = fs::read(launcher.join("launcher.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    GameCatalog { games, packs, last }
}

impl GameCatalog {
    pub fn resolve_game(&self, value: &Path) -> PathBuf {
        self.games
            .iter()
            .find(|row| value == Path::new(&row.slug))
            .map_or_else(|| value.to_owned(), |row| row.path.clone())
    }
}

pub fn save_choice(launcher: &Path, choice: &LauncherChoice) -> Result<(), String> {
    let save = || -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir_all(launcher)?;
        let staged = launcher.join(format!(".launcher-{}.json", std::process::id()));
        fs::write(&staged, serde_json::to_vec_pretty(choice)?)?;
        fs::rename(staged, launcher.join("launcher.json"))?;
        Ok(())
    };
    save().map_err(|error| format!("Save launcher choice: {error}"))
}

#[cfg(test)]
mod visual_pack_discovery_tests {
    use super::*;
    #[test]
    fn game_discovery_finds_visual_pack_json() {
        let root = std::env::temp_dir().join(format!("pack-discovery-{}", std::process::id()));
        let pack = root.join("packs/example.carpetpack");
        fs::create_dir_all(&pack).unwrap();
        fs::write(
            pack.join("pack.json"),
            r#"{"schema":"carpet-visual-pack/v2","id":"example","name":"Example"}"#,
        )
        .unwrap();
        let catalog = discover(&root, &root, &root.join("launcher"));
        assert!(
            catalog
                .packs
                .iter()
                .any(|row| row.path == pack && row.schema == "carpet-visual-pack/v2")
        );
        fs::remove_dir_all(root).unwrap();
    }
}
