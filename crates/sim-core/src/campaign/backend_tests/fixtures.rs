

    fn descriptor_fixture_path() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2")
            },
            PathBuf::from,
        )
    }

    fn write_controlled_campaign_save(variable: &str, bytes: &[u8]) {
        use std::io::Write;
        if let Some(path) = std::env::var_os(variable) {
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true)
                .open(path).expect("new controlled campaign save output");
            file.write_all(bytes).expect("write controlled campaign save");
            file.sync_all().expect("sync controlled campaign save");
        }
    }

    fn level_one_descriptor_fixture_path() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/settlement-20261105-integration/owner-closed-v6/level1")
            },
            PathBuf::from,
        )
    }

    fn level_one_owner_cache_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/level1-unity-asset-cache-plan29-final")
    }

    fn temporary_workspace_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("test clock follows the Unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "carpet-flight-{label}-{}-{nonce}",
            std::process::id()
        ))
    }
