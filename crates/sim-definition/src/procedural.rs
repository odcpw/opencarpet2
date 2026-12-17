//! Versioned, deterministic inputs for procedural worlds.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ProceduralBiome {
    Archipelago,
    Caldera,
    Cavern,
    Highland,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ProceduralWorldSpec {
    pub seed: u64,
    pub biome: ProceduralBiome,
    pub grid_size: u16,
    pub island_count: u8,
    pub sea_level: u8,
    pub poi_count: u8,
    pub voxel_forts: bool,
}

impl ProceduralWorldSpec {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.grid_size, 64 | 256) {
            return Err("grid_size must be 64 or 256");
        }
        if self.island_count == 0 || self.island_count > 64 {
            return Err("island_count must be 1..=64");
        }
        if self.poi_count == 0 {
            return Err("poi_count must be nonzero");
        }
        if self.sea_level > 223 {
            return Err("sea_level must be at most 223");
        }
        Ok(())
    }
    /// The version prefix prevents future generator versions silently sharing an identity.
    pub fn spec_hash(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"carpet-procedural-spec-v1\0");
        h.update(self.seed.to_le_bytes());
        h.update([match self.biome {
            ProceduralBiome::Archipelago => 0,
            ProceduralBiome::Caldera => 1,
            ProceduralBiome::Cavern => 2,
            ProceduralBiome::Highland => 3,
        }]);
        h.update(self.grid_size.to_le_bytes());
        h.update([
            self.island_count,
            self.sea_level,
            self.poi_count,
            u8::from(self.voxel_forts),
        ]);
        format!("sha256:{:x}", h.finalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_and_hash() {
        let mut s = ProceduralWorldSpec {
            seed: 1,
            biome: ProceduralBiome::Cavern,
            grid_size: 64,
            island_count: 2,
            sea_level: 20,
            poi_count: 3,
            voxel_forts: false,
        };
        assert!(s.validate().is_ok());
        assert_eq!(s.spec_hash(), s.clone().spec_hash());
        let hash = s.spec_hash();
        s.seed += 1;
        assert_ne!(hash, s.spec_hash());
        s.grid_size = 65;
        assert!(s.validate().is_err());
    }
}
