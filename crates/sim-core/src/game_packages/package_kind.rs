//! Select a package adapter before the selected loader validates the entire graph.
//! This only selects an adapter; full package/manifest verification remains
//! the chosen resolver's responsibility and no fallback happens after failure.
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageSetKind {
    Mc2,
    Authored,
}

pub(super) const AUTHORED_MANIFEST_LIMIT: u64 = 2 * 1024 * 1024;

pub fn has_authored_manifest(root: &Path) -> bool {
    let path = root.join("manifest.json");
    // Existing MC2 packages also own manifest.json (e.g. v2/v6). Only
    // the explicit authored schema changes the adapter; all other cases
    // retain the existing MC2 validator and its exact error behavior.
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() > AUTHORED_MANIFEST_LIMIT {
        return false;
    }
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    #[derive(serde::Deserialize)]
    struct Header {
        schema: String,
    }
    serde_json::from_reader::<_, Header>(file.take(AUTHORED_MANIFEST_LIMIT + 1))
        .is_ok_and(|header| header.schema == sim_definition::authored_world::AUTHORED_WORLD_SCHEMA)
}

pub fn package_set_kind(roots: &[PathBuf]) -> Result<PackageSetKind, String> {
    if roots.is_empty() || roots.len() > 64 {
        return Err("package set must contain 1..=64 locations".to_owned());
    }
    let mut kind = None;
    for root in roots {
        let current = if has_authored_manifest(root) {
            PackageSetKind::Authored
        } else {
            PackageSetKind::Mc2
        };
        if kind.is_some_and(|previous| previous != current) {
            return Err("authored and MC2 packages cannot be mixed in one runtime".to_owned());
        }
        kind = Some(current);
    }
    Ok(kind.expect("nonempty roots"))
}
