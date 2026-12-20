//! Portable presentation-only visual pack descriptors.
//!
//! Paths are relative to the directory containing `pack.json`. Indexed TMAP
//! banks may use the `MC2HDW2\0` record format consumed by sim-core.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path},
};

pub const VISUAL_PACK_SCHEMA: &str = "carpet-visual-pack/v2";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VisualPack {
    pub schema: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub game_id: Option<String>,
    #[serde(default)]
    pub banks: VisualBanks,
    #[serde(default)]
    pub assets: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VisualBanks {
    #[serde(default)]
    pub terrain: BTreeMap<String, BankDescriptor>,
    #[serde(default)]
    pub sky: BTreeMap<String, BankDescriptor>,
    #[serde(default)]
    pub tmap: BTreeMap<String, BankDescriptor>,
    #[serde(default)]
    pub hud: BTreeMap<String, BankDescriptor>,
    #[serde(default)]
    pub menu: BTreeMap<String, BankDescriptor>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BankDescriptor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexed: Option<IndexedLayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub albedo: Option<VisualFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_height: Option<VisualFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbr_emissive: Option<VisualFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive: Option<VisualFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voxels: Option<VisualFile>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VisualFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IndexedLayer {
    pub path: String,
    pub sha256: String,
    pub tile_size: u16,
}

fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}
fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl VisualFile {
    pub fn read_verified(&self, root: &Path) -> Result<Vec<u8>, String> {
        if !safe_path(&self.path) || !valid_hash(&self.sha256) {
            return Err("invalid visual file path or hash".into());
        }
        let path = root.join(&self.path);
        // Reject symlinks escaping the pack as well as lexical traversal.
        let base = root.canonicalize().map_err(|e| e.to_string())?;
        let resolved = path.canonicalize().map_err(|e| e.to_string())?;
        if !resolved.starts_with(base) {
            return Err("visual file escapes pack".into());
        }
        let bytes = fs::read(resolved).map_err(|e| e.to_string())?;
        if format!("{:x}", Sha256::digest(&bytes)) != self.sha256 {
            return Err(format!("visual file hash mismatch: {}", self.path));
        }
        Ok(bytes)
    }
}
impl IndexedLayer {
    pub fn read_verified(&self, root: &Path) -> Result<Vec<u8>, String> {
        if ![64, 128, 256].contains(&self.tile_size) {
            return Err("invalid indexed tile size".into());
        }
        VisualFile {
            path: self.path.clone(),
            sha256: self.sha256.clone(),
        }
        .read_verified(root)
    }
}
impl VisualPack {
    pub fn read(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        let pack: Self = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        pack.validate()?;
        Ok(pack)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != VISUAL_PACK_SCHEMA
            || self.id.trim().is_empty()
            || self.name.trim().is_empty()
        {
            return Err("invalid visual pack identity or schema".into());
        }
        for (map, names) in [
            (
                &self.banks.terrain,
                Some(&["BLOCK32", "BL32N0-0", "BL32F0-0", "BL32C0-0"][..]),
            ),
            (&self.banks.sky, Some(&["SKYD0-0", "SKYN0-0"][..])),
            (
                &self.banks.tmap,
                Some(&["TMAPS0-0", "TMAPS1-0", "TMAPS2-0"][..]),
            ),
            (&self.banks.hud, None),
            (&self.banks.menu, None),
        ] {
            for (name, bank) in map {
                if name.is_empty() || names.is_some_and(|names| !names.contains(&name.as_str())) {
                    return Err(format!("invalid visual bank: {name}"));
                }
                if let Some(indexed) = &bank.indexed {
                    if ![64, 128, 256].contains(&indexed.tile_size)
                        || !safe_path(&indexed.path)
                        || !valid_hash(&indexed.sha256)
                    {
                        return Err(format!("invalid indexed layer: {name}"));
                    }
                }
                for file in [
                    &bank.albedo,
                    &bank.normal_height,
                    &bank.pbr_emissive,
                    &bank.emissive,
                    &bank.voxels,
                ]
                .into_iter()
                .flatten()
                {
                    if !safe_path(&file.path) || !valid_hash(&file.sha256) {
                        return Err(format!("invalid visual layer: {name}"));
                    }
                }
            }
        }
        if self
            .assets
            .iter()
            .any(|(slot, path)| slot.is_empty() || !safe_path(path))
        {
            return Err("invalid semantic asset binding".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visual_pack_round_trip_partial_and_invalid() {
        let json = r#"{"schema":"carpet-visual-pack/v2","id":"test","name":"Test","banks":{"terrain":{"BLOCK32":{"indexed":{"path":"terrain/day.u8","sha256":"0000000000000000000000000000000000000000000000000000000000000000","tile_size":64}}}},"assets":{"terrain.grass":"art/grass.png"}}"#;
        let pack: VisualPack = serde_json::from_str(json).unwrap();
        pack.validate().unwrap();
        assert!(pack.banks.terrain.get("BL32N0-0").is_none());
        assert_eq!(
            pack,
            serde_json::from_str(&serde_json::to_string(&pack).unwrap()).unwrap()
        );
        let mut invalid = pack.clone();
        invalid.schema = "wrong".into();
        assert!(invalid.validate().is_err());
        let mut invalid = pack;
        invalid
            .banks
            .terrain
            .get_mut("BLOCK32")
            .unwrap()
            .indexed
            .as_mut()
            .unwrap()
            .tile_size = 32;
        assert!(invalid.validate().is_err());
    }
    #[test]
    fn visual_pack_verifies_hash_and_rejects_escape() {
        let root = std::env::temp_dir().join(format!("visual-pack-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("pixels"), b"abc").unwrap();
        let mut file = VisualFile {
            path: "pixels".into(),
            sha256: format!("{:x}", Sha256::digest(b"abc")),
        };
        assert_eq!(file.read_verified(&root).unwrap(), b"abc");
        file.sha256 = "0".repeat(64);
        assert!(file.read_verified(&root).is_err());
        file.path = "../pixels".into();
        assert!(file.read_verified(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
