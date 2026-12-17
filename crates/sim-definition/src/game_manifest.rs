//! Shared game-manifest parsing and asset-path resolution for native clients.
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const MANIFEST_SCHEMA: &str = "flying-carpet-game-manifest/v1";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameManifest {
    pub schema: String,
    pub game_id: String,
    pub window_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_pack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_path: Option<PathBuf>,
    /// Shared gameplay cache used by each installed package, relative to the manifest.
    #[serde(default)]
    pub gameplay_cache_path: Option<PathBuf>,
    /// Optional retained authored game publication workspace, relative to the manifest.
    #[serde(default)]
    pub authored_game_workspace_path: Option<PathBuf>,
    pub packages: Vec<PackageDeclaration>,
    #[serde(default)]
    pub frontend: FrontendDeclaration,
    /// Optional ordinary-input smoke stream relative to this manifest.
    #[serde(default)]
    pub smoke_replay: Option<PathBuf>,
    pub save_namespace: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageDeclaration {
    pub package_dir: PathBuf,
    #[serde(default)]
    pub owner_cache_path: Option<PathBuf>,
    #[serde(default)]
    pub presentation_cache_path: Option<PathBuf>,
    #[serde(default)]
    pub authored_workspace_path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrontendDeclaration {
    #[serde(default)]
    pub menu_cache_dir: Option<PathBuf>,
    #[serde(default)]
    pub media_cache_dir: Option<PathBuf>,
    #[serde(default)]
    pub speech_cache_dir: Option<PathBuf>,
    #[serde(default)]
    pub hud_cache_dir: Option<PathBuf>,
    #[serde(default)]
    pub title_music_path: Option<PathBuf>,
    #[serde(default)]
    pub hud_profile: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PackageInput {
    pub package_dir: String,
    pub owner_cache_path: Option<String>,
    pub presentation_cache_path: Option<String>,
    pub authored_workspace_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gameplay_cache_path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResolvedManifest {
    pub game_id: String,
    pub window_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_pack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_path: Option<PathBuf>,
    pub packages: Vec<PackageInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authored_game_workspace_path: Option<PathBuf>,
    pub frontend: FrontendDeclaration,
    pub smoke_replay: Option<PathBuf>,
    pub save_namespace: String,
}

impl GameManifest {
    pub fn read(path: &Path) -> Result<ResolvedManifest, String> {
        let selected;
        let path = if path.is_dir() {
            selected = path.join("game-manifest.json");
            selected.as_path()
        } else {
            path
        };
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(1024 * 1024 + 1).read_to_end(&mut bytes))
            .map_err(|error| format!("read game manifest {}: {error}", path.display()))?;
        if bytes.len() > 1024 * 1024 {
            return Err("game manifest exceeds 1 MiB".into());
        }
        let raw: Self = serde_json::from_slice(&bytes)
            .map_err(|e| format!("parse game manifest {}: {e}", path.display()))?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        raw.resolve(parent)
    }

    fn resolve(self, root: &Path) -> Result<ResolvedManifest, String> {
        if self.schema != MANIFEST_SCHEMA {
            return Err(format!("unsupported game manifest schema {}", self.schema));
        }
        if self.game_id.trim().is_empty() || self.window_title.trim().is_empty() {
            return Err("game id and window title are required".into());
        }
        if self.packages.is_empty() {
            return Err("game manifest has no packages".into());
        }
        if self.save_namespace.is_empty()
            || self.save_namespace.len() > 128
            || !self
                .save_namespace
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            || matches!(self.save_namespace.as_str(), "." | "..")
        {
            return Err("save namespace must be a single safe directory name".into());
        }
        fn resolve(root: &Path, path: PathBuf) -> PathBuf {
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        }
        fn text(path: PathBuf) -> Result<String, String> {
            path.into_os_string()
                .into_string()
                .map_err(|_| "manifest path is not UTF-8".into())
        }
        fn optional(root: &Path, path: Option<PathBuf>) -> Result<Option<String>, String> {
            path.map(|p| text(resolve(root, p))).transpose()
        }
        let gameplay_cache_path = optional(root, self.gameplay_cache_path)?;
        let authored_game_workspace_path = self.authored_game_workspace_path.map(|path| {
            if path.to_str().ok_or("manifest path is not UTF-8")?.trim().is_empty() {
                return Err("authored game workspace path must be nonblank".to_owned());
            }
            Ok(resolve(root, path))
        }).transpose()?;
        let packages = self
            .packages
            .into_iter()
            .map(|row| {
                Ok(PackageInput {
                    package_dir: text(resolve(root, row.package_dir))?,
                    owner_cache_path: optional(root, row.owner_cache_path)?,
                    presentation_cache_path: optional(root, row.presentation_cache_path)?,
                    authored_workspace_path: optional(root, row.authored_workspace_path)?,
                    gameplay_cache_path: gameplay_cache_path.clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut frontend = self.frontend;
        for path in [
            &mut frontend.menu_cache_dir,
            &mut frontend.media_cache_dir,
            &mut frontend.speech_cache_dir,
            &mut frontend.hud_cache_dir,
            &mut frontend.title_music_path,
        ] {
            if let Some(p) = path.take() {
                *path = Some(resolve(root, p));
            }
        }
        let smoke_replay = self.smoke_replay.map(|path| resolve(root, path));
        Ok(ResolvedManifest {
            game_id: self.game_id,
            window_title: self.window_title,
            description: self.description,
            author: self.author,
            version: self.version,
            kind_badge: self.kind_badge,
            default_pack: self.default_pack,
            banner_path: self.banner_path.map(|path| resolve(root, path)),
            packages,
            authored_game_workspace_path,
            frontend,
            smoke_replay,
            save_namespace: self.save_namespace,
        })
    }
}

/// A single component is required even if called with a constructed manifest.
pub fn profile_directory(data_home: &Path, namespace: &str) -> Result<PathBuf, String> {
    if namespace.is_empty()
        || Path::new(namespace).components().count() != 1
        || !matches!(
            Path::new(namespace).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err("invalid game save namespace".into());
    }
    Ok(data_home.join(namespace))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_manifest_resolves_only_its_declared_assets() {
        let manifest: GameManifest = serde_json::from_str(r#"{
            "schema":"flying-carpet-game-manifest/v1", "game_id":"game.sample", "window_title":"Sample",
            "packages":[{"package_dir":"world/one"}], "frontend":{}, "save_namespace":"sample-game"}"#).unwrap();
        let resolved = manifest.resolve(Path::new("/example")).unwrap();
        assert_eq!(resolved.packages[0].package_dir, "/example/world/one");
        assert!(resolved.packages[0].owner_cache_path.is_none());
        assert!(resolved.packages[0].gameplay_cache_path.is_none());
        assert!(resolved.frontend.menu_cache_dir.is_none());
        assert!(resolved.authored_game_workspace_path.is_none());
        assert_eq!(
            profile_directory(Path::new("/data"), &resolved.save_namespace).unwrap(),
            Path::new("/data/sample-game")
        );
    }
    #[test]
    fn authored_game_workspace_is_resolved_relative_to_manifest() {
        let manifest: GameManifest = serde_json::from_str(r#"{
            "schema":"flying-carpet-game-manifest/v1", "game_id":"g", "window_title":"G",
            "authored_game_workspace_path":"edits/game", "packages":[{"package_dir":"one"}],
            "save_namespace":"g"}"#).unwrap();
        let resolved = manifest.resolve(Path::new("/example")).unwrap();
        assert_eq!(resolved.authored_game_workspace_path.as_deref(), Some(Path::new("/example/edits/game")));
        assert_eq!(serde_json::to_value(resolved).unwrap()["authored_game_workspace_path"], "/example/edits/game");
    }
    #[test]
    fn shared_gameplay_cache_resolves_for_each_package() {
        let manifest: GameManifest = serde_json::from_str(r#"{
            "schema":"flying-carpet-game-manifest/v1", "game_id":"g", "window_title":"G",
            "gameplay_cache_path":"../cache/gameplay", "packages":[{"package_dir":"one"},{"package_dir":"two"}],
            "save_namespace":"g"}"#).unwrap();
        let resolved = manifest.resolve(Path::new("/example/game")).unwrap();
        for package in resolved.packages {
            assert_eq!(package.gameplay_cache_path.as_deref(), Some("/example/game/../cache/gameplay"));
        }
    }
    #[test]
    fn manifest_rejects_cross_game_save_paths_and_unknown_fields() {
        let json = r#"{"schema":"flying-carpet-game-manifest/v1","game_id":"g","window_title":"G","packages":[{"package_dir":"p"}],"save_namespace":"../other"}"#;
        let manifest: GameManifest = serde_json::from_str(json).unwrap();
        assert!(manifest.resolve(Path::new("/example")).is_err());
        assert!(
            serde_json::from_str::<GameManifest>(&json.replace("\"g\"", "\"g\",\"unknown\":true"))
                .is_err()
        );
    }
}
