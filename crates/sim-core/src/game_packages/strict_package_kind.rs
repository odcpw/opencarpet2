//! Strict client-side package adapter selection without opening a session.
use std::{fs, io::BufReader, path::PathBuf};

use super::{PackageSetKind, package_kind::AUTHORED_MANIFEST_LIMIT};
use crate::campaign::spec::{
    CAMPAIGN_PACKAGE_SCHEMA, FIRST_MAP_CLOSED_CAMPAIGN_PACKAGE_SCHEMA,
    LEVEL1_ASSET_CAMPAIGN_PACKAGE_SCHEMA, LEVEL1_COLLISION_CAMPAIGN_PACKAGE_SCHEMA,
    LEVEL2_CAMPAIGN_PACKAGE_SCHEMA, ORDINARY_CAMPAIGN_PACKAGE_SCHEMA,
    RETAIL_CAMPAIGN_PACKAGE_SCHEMA,
};

/// Select the adapter only for recognized, homogeneous package sets. The
/// selected resolver still validates the full package and its dependencies.
/// Unlike the compatibility-oriented `package_set_kind`, this entry point
/// reports unknown and unreadable headers before a client opens a window.
pub fn package_set_kind_strict(roots: &[PathBuf]) -> Result<PackageSetKind, String> {
    if roots.is_empty() || roots.len() > 64 {
        return Err("package set must contain 1..=64 locations".to_owned());
    }
    let mut kind = None;
    for root in roots {
        let path = root.join("manifest.json");
        // `metadata` follows symlinks, as the existing MC2 owner loader does.
        let metadata =
            fs::metadata(&path).map_err(|error| format!("inspect {}: {error}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("invalid package manifest {}", path.display()));
        }
        let file =
            fs::File::open(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
        #[derive(serde::Deserialize)]
        struct Header {
            schema: String,
        }
        let header: Header = serde_json::from_reader(BufReader::new(file))
            .map_err(|error| format!("parse {}: {error}", path.display()))?;
        let current = match header.schema.as_str() {
            sim_definition::authored_world::AUTHORED_WORLD_SCHEMA => {
                // Match the authored resolver's existing admission boundary.
                let metadata = fs::symlink_metadata(&path)
                    .map_err(|error| format!("inspect {}: {error}", path.display()))?;
                if !metadata.is_file() || metadata.len() > AUTHORED_MANIFEST_LIMIT {
                    return Err(format!(
                        "invalid authored package manifest {}",
                        path.display()
                    ));
                }
                PackageSetKind::Authored
            }
            CAMPAIGN_PACKAGE_SCHEMA
            | LEVEL2_CAMPAIGN_PACKAGE_SCHEMA
            | LEVEL1_ASSET_CAMPAIGN_PACKAGE_SCHEMA
            | RETAIL_CAMPAIGN_PACKAGE_SCHEMA
            | ORDINARY_CAMPAIGN_PACKAGE_SCHEMA
            | LEVEL1_COLLISION_CAMPAIGN_PACKAGE_SCHEMA
            | FIRST_MAP_CLOSED_CAMPAIGN_PACKAGE_SCHEMA => PackageSetKind::Mc2,
            _ => {
                return Err(format!(
                    "unsupported package schema {} in {}",
                    header.schema,
                    path.display()
                ));
            }
        };
        if kind.is_some_and(|previous| previous != current) {
            return Err(format!(
                "authored and MC2 packages cannot be mixed: {}",
                path.display()
            ));
        }
        kind = Some(current);
    }
    Ok(kind.expect("nonempty roots"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "mc-package-kind-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
        fn package(&self, name: &str, schema: &str) -> PathBuf {
            let root = self.0.join(name);
            fs::create_dir(&root).unwrap();
            fs::write(
                root.join("manifest.json"),
                serde_json::json!({"schema": schema}).to_string(),
            )
            .unwrap();
            root
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn strict_selection_accepts_all_owner_schemas_and_authored_sets() {
        let temp = TempRoot::new();
        let schemas = [
            CAMPAIGN_PACKAGE_SCHEMA,
            LEVEL2_CAMPAIGN_PACKAGE_SCHEMA,
            LEVEL1_ASSET_CAMPAIGN_PACKAGE_SCHEMA,
            RETAIL_CAMPAIGN_PACKAGE_SCHEMA,
            ORDINARY_CAMPAIGN_PACKAGE_SCHEMA,
            LEVEL1_COLLISION_CAMPAIGN_PACKAGE_SCHEMA,
            FIRST_MAP_CLOSED_CAMPAIGN_PACKAGE_SCHEMA,
        ];
        let owners = schemas
            .iter()
            .enumerate()
            .map(|(i, schema)| temp.package(&format!("owner-{i}"), schema))
            .collect::<Vec<_>>();
        assert_eq!(
            package_set_kind_strict(&owners).unwrap(),
            PackageSetKind::Mc2
        );
        let authored = temp.package(
            "authored",
            sim_definition::authored_world::AUTHORED_WORLD_SCHEMA,
        );
        assert_eq!(
            package_set_kind_strict(std::slice::from_ref(&authored)).unwrap(),
            PackageSetKind::Authored
        );
        for selection in [package_set_kind_strict, super::super::package_set_kind] {
            assert_eq!(selection(&owners), Ok(PackageSetKind::Mc2));
            assert_eq!(selection(std::slice::from_ref(&authored)), Ok(PackageSetKind::Authored));
            assert!(selection(&[authored.clone(), owners[0].clone()]).is_err());
        }
        let error = package_set_kind_strict(&[owners[0].clone(), authored.clone()]).unwrap_err();
        assert!(
            error.contains("cannot be mixed") && error.contains(&authored.display().to_string())
        );
    }

    #[test]
    fn strict_selection_reports_the_offending_manifest_path() {
        let temp = TempRoot::new();
        let unknown = temp.package("unknown", "unrecognized/v1");
        let error = package_set_kind_strict(std::slice::from_ref(&unknown)).unwrap_err();
        assert!(
            error.contains("unrecognized/v1") && error.contains(&unknown.display().to_string())
        );
        let missing = temp.0.join("missing");
        let error = package_set_kind_strict(std::slice::from_ref(&missing)).unwrap_err();
        assert!(error.contains(&missing.display().to_string()));
        let malformed = temp.package("malformed", CAMPAIGN_PACKAGE_SCHEMA);
        fs::write(malformed.join("manifest.json"), b"{").unwrap();
        let error = package_set_kind_strict(&[malformed.clone()]).unwrap_err();
        assert!(error.contains("parse") && error.contains(&malformed.display().to_string()));
        assert!(package_set_kind_strict(&[]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn strict_selection_preserves_owner_symlinks_and_authored_policy() {
        use std::os::unix::fs::symlink;
        let temp = TempRoot::new();
        let owner = temp.package("owner-link", CAMPAIGN_PACKAGE_SCHEMA);
        fs::rename(owner.join("manifest.json"), owner.join("owner.json")).unwrap();
        symlink("owner.json", owner.join("manifest.json")).unwrap();
        assert_eq!(
            package_set_kind_strict(&[owner]).unwrap(),
            PackageSetKind::Mc2
        );

        let authored = temp.package(
            "authored-link",
            sim_definition::authored_world::AUTHORED_WORLD_SCHEMA,
        );
        fs::rename(
            authored.join("manifest.json"),
            authored.join("authored.json"),
        )
        .unwrap();
        symlink("authored.json", authored.join("manifest.json")).unwrap();
        let error = package_set_kind_strict(std::slice::from_ref(&authored)).unwrap_err();
        assert!(error.contains(&authored.display().to_string()));
    }
}
