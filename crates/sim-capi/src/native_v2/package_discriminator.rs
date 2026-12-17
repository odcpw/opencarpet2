//! Draft package discriminator for the existing package-set bootstrap input.
//! This only selects an adapter; full package/manifest verification remains
//! the chosen resolver's responsibility and no fallback happens after failure.
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PackageSetKind {
    Mc2,
    Authored,
}

pub(super) fn package_set_kind(roots: &[PathBuf]) -> Result<PackageSetKind, String> {
    if roots.is_empty() || roots.len() > 64 {
        return Err("package set must contain 1..=64 locations".to_owned());
    }
    let mut kind = None;
    for root in roots {
        let path = root.join("manifest.json");
        // Existing MC2 packages also own manifest.json (e.g. v2/v6). Only
        // the explicit authored schema changes the adapter; all other cases
        // retain the existing MC2 validator and its exact error behavior.
        let authored = fs::metadata(&path)
            .ok()
            .filter(|meta| meta.len() <= 2 * 1024 * 1024)
            .and_then(|_| fs::read(&path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|manifest| {
                manifest
                    .get("schema")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            .is_some_and(|schema| schema == "authored-world-package/v1");
        let current = if authored {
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
