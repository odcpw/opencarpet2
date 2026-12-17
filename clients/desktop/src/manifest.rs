pub use sim_core::game_definition::game_manifest::*;
use crate::runtime_kind::RuntimeKind;

/// Resolve every package before choosing a client; the selected engine
/// adapter remains responsible for complete package validation.
pub fn package_set_kind(manifest: &ResolvedManifest) -> Result<RuntimeKind, String> {
    let roots = manifest.packages.iter().map(|package| std::path::PathBuf::from(&package.package_dir)).collect::<Vec<_>>();
    Ok(match sim_core::authored_world::package_set_kind_strict(&roots)? {
        sim_core::authored_world::PackageSetKind::Mc2 => {
            if manifest.authored_game_workspace_path.is_some() {
                return Err("authored game workspace requires authored packages".into());
            }
            RuntimeKind::Mc2
        },
        sim_core::authored_world::PackageSetKind::Authored => RuntimeKind::Authored,
    })
}

pub fn default_mc2(repo_root: &std::path::Path) -> Result<ResolvedManifest, String> {
    let manifest = GameManifest::read(&repo_root.join("games/mc2/game-manifest.json"))?;
    if package_set_kind(&manifest)? != RuntimeKind::Mc2 {
        return Err("the default MC2 manifest must select MC2 owner packages".into());
    }
    Ok(manifest)
}

pub fn check_game_identity(expected: &str, identity: &serde_json::Value) -> Result<(), String> {
    let actual = identity.pointer("/pending_definition/runtime_flow/game_id")
        .or_else(|| identity.pointer("/active_runtime_flow/game_id"))
        .and_then(serde_json::Value::as_str)
        .ok_or("the runtime did not report a game for the selected package set")?;
    if actual != expected {
        return Err(format!("manifest selects game {expected}, but the package set resolved to {actual}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!("sdl-manifest-route-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
        fn package(&self, name: &str, schema: &str) -> PathBuf {
            let root = self.0.join(name);
            fs::create_dir(&root).unwrap();
            fs::write(root.join("manifest.json"), serde_json::json!({"schema": schema}).to_string()).unwrap();
            root
        }
        fn manifest(&self, path: &std::path::Path, packages: &[PathBuf]) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, serde_json::json!({
                "schema": "flying-carpet-game-manifest/v1", "game_id": "game.example",
                "window_title": "Example", "packages": packages.iter().map(|path| serde_json::json!({"package_dir":path})).collect::<Vec<_>>(),
                "frontend": {}, "save_namespace": "example"
            }).to_string()).unwrap();
        }
    }
    impl Drop for TempRoot { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn explicit_and_default_manifest_entries_select_the_complete_package_set() {
        let temp = TempRoot::new();
        let owner = temp.package("owner", sim_core::campaign::spec::FIRST_MAP_CLOSED_CAMPAIGN_PACKAGE_SCHEMA);
        let standalone = temp.package("standalone", "authored-world-package/v1");
        let path = temp.0.join("selected.json");
        temp.manifest(&path, std::slice::from_ref(&standalone));
        assert_eq!(package_set_kind(&GameManifest::read(&path).unwrap()).unwrap(), RuntimeKind::Authored);
        let game_dir = temp.0.join("game");
        temp.manifest(&game_dir.join("game-manifest.json"), std::slice::from_ref(&standalone));
        assert_eq!(package_set_kind(&GameManifest::read(&game_dir).unwrap()).unwrap(), RuntimeKind::Authored);
        assert!(GameManifest::read(&temp.0).unwrap_err().contains("game-manifest.json"));
        temp.manifest(&path, std::slice::from_ref(&owner));
        assert_eq!(package_set_kind(&GameManifest::read(&path).unwrap()).unwrap(), RuntimeKind::Mc2);
        temp.manifest(&path, &[owner.clone(), standalone.clone()]);
        let error = package_set_kind(&GameManifest::read(&path).unwrap()).unwrap_err();
        assert!(error.contains("cannot be mixed") && error.contains(&standalone.display().to_string()));

        let default_path = temp.0.join("games/mc2/game-manifest.json");
        temp.manifest(&default_path, std::slice::from_ref(&owner));
        assert_eq!(package_set_kind(&default_mc2(&temp.0).unwrap()).unwrap(), RuntimeKind::Mc2);
        temp.manifest(&default_path, &[standalone]);
        assert!(default_mc2(&temp.0).unwrap_err().contains("default MC2 manifest"));
    }

    #[test]
    fn desktop_adapters_reject_a_manifest_for_another_game() {
        let repo = crate::find_repo_root().unwrap();
        let profile = crate::TemporaryProfile::new(&repo, "sdl-wrong-game").unwrap();
        let mut mc2 = default_mc2(&repo).unwrap();
        mc2.packages.truncate(3);
        mc2.game_id = "game.other".into();
        let error = crate::sim::Runtime::bootstrap_manifest(false, profile.0.clone(), &mc2)
            .err().expect("the original game must check its manifest identity");
        assert!(error.contains("game.other") && error.contains("game.magic_carpet_2"), "{error}");

        mc2.game_id = "game.magic_carpet_2".into();
        let missing = profile.0.join("unavailable-workspace");
        mc2.packages[0].authored_workspace_path = Some(missing.display().to_string());
        let error = crate::sim::Runtime::bootstrap_manifest(false, profile.0.clone(), &mc2)
            .err().expect("a declared workspace must be opened");
        assert!(error.contains("workspace"), "{error}");

        let mut sample = GameManifest::read(
            &repo.join("private/remc2-sim-rs/examples/salt-meadow/game-manifest.json"),
        ).unwrap();
        sample.game_id = "game.other".into();
        let error = crate::authored_runtime::AuthoredRuntime::open(&sample)
            .err().expect("the standalone game must check its manifest identity");
        assert!(error.contains("game.other") && error.contains("game.sample_authored_demo"), "{error}");
    }
}
