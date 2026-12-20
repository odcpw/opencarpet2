//! Optional desktop art uses its own frame history. Only the stock compositor
//! acknowledges visibility to the simulation, including when VGA mode changes.
use super::campaign_abi::{CampaignSessionKind, with_campaign_presentation_session_mut};
use super::{AbiError, MC_STATUS_VALIDATION_FAILED};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sim_core::day_indexed_frame::{DayIndexedFrameAssets, DayIndexedFrameState};
use sim_core::hd_sprite_pack::{HdSpritePack, VisualPack};
use std::{collections::BTreeMap, fs, path::Path, sync::Arc};

#[derive(Deserialize)]
struct BankReceipt {
    source_sha256: String,
    output_sha256: String,
}

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    terrain: BTreeMap<String, BankReceipt>,
    sky: BTreeMap<String, BankReceipt>,
}

struct IndexedBank {
    source_sha256: Option<String>,
    name: String,
    pixels: Vec<u8>,
}

struct ArtCollection {
    sprites: Arc<HdSpritePack>,
    terrain: Vec<IndexedBank>,
    sky: Vec<IndexedBank>,
}

struct BoundScene {
    source: Arc<DayIndexedFrameAssets>,
    art: DayIndexedFrameAssets,
    history: DayIndexedFrameState,
}

pub struct HdArtPresentation {
    collection: Option<Arc<ArtCollection>>,
    scene: Option<BoundScene>,
}

impl std::fmt::Debug for HdArtPresentation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HdArtPresentation")
            .field("scene_bound", &self.scene.is_some())
            .finish_non_exhaustive()
    }
}

impl HdArtPresentation {
    /// Use the original art at native resolution without an external collection.
    pub fn original() -> Self {
        Self {
            collection: None,
            scene: None,
        }
    }

    pub fn open(root: &Path) -> Result<Self, String> {
        if root.join("pack.json").is_file() {
            return Self::open_visual_pack(root);
        }
        let manifest: Manifest = serde_json::from_slice(
            &fs::read(root.join("manifest.json"))
                .map_err(|e| format!("reading HD art at {}: {e}", root.display()))?,
        )
        .map_err(|e| format!("HD art manifest: {e}"))?;
        if manifest.schema != "mc2-owner-scale2x/v1" {
            return Err(format!("unsupported HD art schema {}", manifest.schema));
        }
        let load_banks = |dir: &str,
                          receipts: &BTreeMap<String, BankReceipt>,
                          names: &[&str],
                          size: usize|
         -> Result<Vec<IndexedBank>, String> {
            names
                .iter()
                .map(|&name| {
                    let receipt = receipts
                        .get(name)
                        .ok_or_else(|| format!("HD art lacks {name}"))?;
                    let path = root.join(format!("{dir}/{name}.scale2x.u8"));
                    let pixels = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    if pixels.len() != size
                        || format!("{:x}", Sha256::digest(&pixels)) != receipt.output_sha256
                    {
                        return Err(format!("invalid HD art {dir}/{name}"));
                    }
                    Ok(IndexedBank {
                        source_sha256: Some(receipt.source_sha256.clone()),
                        name: name.to_owned(),
                        pixels,
                    })
                })
                .collect()
        };
        let terrain = load_banks(
            "terrain",
            &manifest.terrain,
            &["BLOCK32", "BL32N0-0", "BL32F0-0", "BL32C0-0"],
            152 * 64 * 64,
        )?;
        let sky = load_banks("sky", &manifest.sky, &["SKYD0-0", "SKYN0-0"], 512 * 512)?;
        let sprites = Arc::new(HdSpritePack::load_dir(root)?);
        Ok(Self {
            collection: Some(Arc::new(ArtCollection {
                sprites,
                terrain,
                sky,
            })),
            scene: None,
        })
    }

    fn open_visual_pack(root: &Path) -> Result<Self, String> {
        let manifest = VisualPack::read(&root.join("pack.json"))?;
        let load_banks =
            |banks: &BTreeMap<String, sim_core::hd_sprite_pack::VisualBankDescriptor>,
             count: usize,
             base_size: usize|
             -> Result<Vec<IndexedBank>, String> {
                banks
                    .iter()
                    .filter_map(|(name, bank)| bank.indexed.as_ref().map(|layer| (name, layer)))
                    .map(|(name, layer)| {
                        let size = match layer.tile_size {
                            64 => base_size,
                            128 => base_size * 2,
                            _ => return Err(format!("unsupported indexed tile size for {name}")),
                        };
                        let bytes = layer.read_verified(root)?;
                        if bytes.len() != count * size * size {
                            return Err(format!("invalid indexed bank extent: {name}"));
                        }
                        let pixels = if layer.tile_size == 128 {
                            let mut output = Vec::with_capacity(count * base_size * base_size);
                            for image in bytes.chunks_exact(size * size) {
                                for y in 0..base_size {
                                    for x in 0..base_size {
                                        output.push(image[(y * 2) * size + x * 2]);
                                    }
                                }
                            }
                            output
                        } else {
                            bytes
                        };
                        Ok(IndexedBank {
                            source_sha256: None,
                            name: name.clone(),
                            pixels,
                        })
                    })
                    .collect()
            };
        let terrain = load_banks(&manifest.banks.terrain, 152, 64)?;
        let sky = load_banks(&manifest.banks.sky, 1, 512)?;
        let sprites = Arc::new(HdSpritePack::load_dir(root)?);
        Ok(Self {
            collection: Some(Arc::new(ArtCollection {
                sprites,
                terrain,
                sky,
            })),
            scene: None,
        })
    }

    /// Named-slot restore can reuse the checked collection across runtime handles.
    pub fn fresh_history(&self) -> Self {
        Self {
            collection: self.collection.clone(),
            scene: None,
        }
    }

    pub fn render(
        &mut self,
        handle: u64,
        generation: u64,
        tick: u64,
        map: bool,
        pixels: &mut [u8],
        palette: &mut [u8],
    ) -> Result<(), String> {
        let width = match pixels.len() {
            n if n == 640 * 480 => 640,
            n if n == 1440 * 1080 => 1440,
            _ => return Err("invalid HD art frame extent".into()),
        };
        if palette.len() != 768 {
            return Err("invalid HD art palette extent".into());
        }
        with_campaign_presentation_session_mut(handle, |session, _, _| {
            let invalid = |s: String| AbiError::new(MC_STATUS_VALIDATION_FAILED, s);
            let CampaignSessionKind::Campaign {
                inspection,
                reset,
                day_frame_assets: Some(source),
                day_frame_state,
            } = &session.kind
            else {
                return Err(invalid("HD art requires a bound campaign scene".into()));
            };
            if session.generation != generation || reset.campaign_tick() != tick {
                return Err(invalid("HD art frame generation or tick changed".into()));
            }
            if self.scene.as_ref().is_none_or(|scene| {
                !Arc::ptr_eq(source, &scene.source) || scene.history.generation() != generation
            }) {
                let mut art = source.as_ref().clone();
                let mut history = DayIndexedFrameState::new(generation);
                if let Some(collection) = &self.collection {
                    let hash = format!(
                        "{:x}",
                        Sha256::digest(source.environment_resources().blocks())
                    );
                    let profile = source.environment_resources().profile.as_ref();
                    if let Some(bank) = collection.terrain.iter().find(|bank| {
                        bank.source_sha256.as_deref().map_or_else(
                            || profile.is_some_and(|profile| profile.blocks == bank.name),
                            |expected| expected == hash,
                        )
                    }) {
                        art.bind_hd_terrain(&hash, bank.pixels.clone())
                            .map_err(|e| invalid(e.to_string()))?;
                    }
                    if !source.sky().is_empty() {
                        let hash = format!("{:x}", Sha256::digest(source.sky()));
                        if let Some(bank) = collection.sky.iter().find(|bank| {
                            bank.source_sha256.as_deref().map_or_else(
                                || {
                                    profile.and_then(|profile| profile.sky.as_deref())
                                        == Some(bank.name.as_str())
                                },
                                |expected| expected == hash,
                            )
                        }) {
                            art.bind_hd_sky(&hash, bank.pixels.clone())
                                .map_err(|e| invalid(e.to_string()))?;
                        }
                    }
                    let sprites = match (profile, source.environment_resources().source_tmaps()) {
                        (Some(profile), Some(source_bank)) => Arc::new(
                            collection
                                .sprites
                                .for_source_bank(&profile.tmaps, source_bank)
                                .map_err(invalid)?,
                        ),
                        _ => Arc::clone(&collection.sprites),
                    };
                    history.set_hd_sprite_pack(Some(sprites));
                }
                self.scene = Some(BoundScene {
                    source: Arc::clone(source),
                    art,
                    history,
                });
            }
            let scene = self.scene.as_mut().expect("bound above");
            scene.history.sync_display_from(day_frame_state);
            let frame = scene
                .history
                .render_high_current_at_ref(inspection, reset, &scene.art, generation, map, width)
                .map_err(|e| invalid(e.to_string()))?;
            pixels.copy_from_slice(&frame.indices);
            palette.copy_from_slice(&frame.palette_rgb8);
            Ok(())
        })
        .map_err(|e| e.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "hd-art-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }
        fn layer(&self, name: &str, bytes: &[u8], tile_size: u16) -> Value {
            fs::write(self.0.join(name), bytes).unwrap();
            json!({"indexed": {"path": name, "sha256": format!("{:x}", Sha256::digest(bytes)), "tile_size": tile_size}})
        }
        fn write_pack(&self, banks: Value) {
            fs::write(self.0.join("pack.json"), serde_json::to_vec(&json!({"schema":"carpet-visual-pack/v2", "id":"test", "name":"Test", "banks":banks})).unwrap()).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn visual_pack_4x_banks_load_and_verify() {
        let fixture = Fixture::new();
        let mut terrain = vec![0; 152 * 128 * 128];
        for (tile, image) in terrain.chunks_exact_mut(128 * 128).enumerate() {
            for y in 0..128 {
                for x in 0..128 {
                    image[y * 128 + x] = (tile as u8)
                        .wrapping_add((x / 2) as u8)
                        .wrapping_add((y / 2) as u8);
                }
            }
        }
        let mut sky = vec![0; 1024 * 1024];
        for y in 0..1024 {
            for x in 0..1024 {
                sky[y * 1024 + x] = ((x / 2 + y / 2) % 256) as u8;
            }
        }
        let mut sprites = b"MC2HDW2\0\x01\0\0\0".to_vec();
        sprites.extend_from_slice(&[7, 0, 0, 0, 1, 0, 1, 0]);
        sprites.extend_from_slice(&[0, 0, 4, 4, 0, 0, 4, 4, 5, 5, 6, 6, 5, 5, 6, 6]);
        let mut terrain_banks = serde_json::Map::new();
        for name in ["BLOCK32", "BL32N0-0", "BL32F0-0", "BL32C0-0"] {
            terrain_banks.insert(
                name.into(),
                fixture.layer(&format!("{name}.u8"), &terrain, 128),
            );
        }
        let mut sky_banks = serde_json::Map::new();
        for name in ["SKYD0-0", "SKYN0-0"] {
            sky_banks.insert(name.into(), fixture.layer(&format!("{name}.u8"), &sky, 128));
        }
        let mut tmap_banks = serde_json::Map::new();
        for name in ["TMAPS0-0", "TMAPS1-0", "TMAPS2-0"] {
            tmap_banks.insert(
                name.into(),
                fixture.layer(&format!("{name}.bin"), &sprites, 128),
            );
        }
        fixture.write_pack(json!({"terrain":terrain_banks, "sky":sky_banks, "tmap":tmap_banks}));
        let art = HdArtPresentation::open(&fixture.0).unwrap();
        let collection = art.collection.unwrap();
        assert_eq!(collection.terrain.len(), 4);
        assert_eq!(collection.sky.len(), 2);
        for bank in &collection.terrain {
            assert_eq!(bank.pixels.len(), 152 * 64 * 64);
            for tile in [0, 1, 151] {
                for (x, y) in [(0, 0), (3, 17), (63, 63)] {
                    assert_eq!(
                        bank.pixels[tile * 4096 + y * 64 + x],
                        terrain[tile * 16384 + y * 2 * 128 + x * 2]
                    );
                }
            }
        }
        assert_eq!(collection.sky[0].pixels.len(), 512 * 512);
        assert_eq!(collection.sky[0].pixels[17 * 512 + 31], sky[34 * 1024 + 62]);
        for bank in ["TMAPS0-0", "TMAPS1-0", "TMAPS2-0"] {
            assert_eq!(
                collection.sprites.pixels_by_ordinal(bank, 7, 0, 1, 1),
                Some(&[0, 4, 5, 6][..])
            );
        }
        for filename in ["BLOCK32.u8", "SKYD0-0.u8", "TMAPS0-0.bin"] {
            let path = fixture.0.join(filename);
            let mut original = fs::read(&path).unwrap();
            original[0] ^= 1;
            fs::write(&path, &original).unwrap();
            assert!(
                HdArtPresentation::open(&fixture.0)
                    .unwrap_err()
                    .contains("hash mismatch")
            );
            original[0] ^= 1;
            fs::write(path, original).unwrap();
        }
    }

    #[test]
    fn legacy_pack_still_loads_and_verifies() {
        let fixture = Fixture::new();
        for dir in ["terrain", "sky", "world"] {
            fs::create_dir_all(fixture.0.join(dir)).unwrap();
        }
        let mut terrain = serde_json::Map::new();
        let mut sky = serde_json::Map::new();
        let mut world = serde_json::Map::new();
        for (dir, names, size, map) in [
            (
                "terrain",
                &["BLOCK32", "BL32N0-0", "BL32F0-0", "BL32C0-0"][..],
                152 * 64 * 64,
                &mut terrain,
            ),
            ("sky", &["SKYD0-0", "SKYN0-0"][..], 512 * 512, &mut sky),
        ] {
            let bytes = vec![12; size];
            for name in names {
                fs::write(fixture.0.join(format!("{dir}/{name}.scale2x.u8")), &bytes).unwrap();
                map.insert((*name).into(), json!({"source_sha256":"source", "output_sha256":format!("{:x}", Sha256::digest(&bytes))}));
            }
        }
        let bytes = b"MC2HDW1\0\0\0\0\0";
        for name in ["TMAPS0-0", "TMAPS1-0", "TMAPS2-0"] {
            let path = format!("world/{name}.scale2x.bin");
            fs::write(fixture.0.join(&path), bytes).unwrap();
            world.insert(
                name.into(),
                json!({"path":path, "output_sha256":format!("{:x}", Sha256::digest(bytes))}),
            );
        }
        fs::write(fixture.0.join("manifest.json"), serde_json::to_vec(&json!({"schema":"mc2-owner-scale2x/v1", "terrain":terrain, "sky":sky, "world":world})).unwrap()).unwrap();
        let collection = HdArtPresentation::open(&fixture.0)
            .unwrap()
            .collection
            .unwrap();
        assert_eq!(collection.terrain.len(), 4);
        assert_eq!(collection.sky.len(), 2);
        assert_eq!(
            collection.terrain[0].source_sha256.as_deref(),
            Some("source")
        );
        fs::write(fixture.0.join("world/TMAPS0-0.scale2x.bin"), b"bad").unwrap();
        assert!(HdArtPresentation::open(&fixture.0).is_err());
    }

    #[test]
    fn visual_pack_2x_partial_and_invalid_extent() {
        let fixture = Fixture::new();
        let pixels = vec![42; 152 * 64 * 64];
        let sky = vec![27; 512 * 512];
        let mut sprites = b"MC2HDW2\0\x01\0\0\0".to_vec();
        sprites.extend_from_slice(&[1, 0, 0, 0, 1, 0, 1, 0, 0, 2, 3, 4]);
        fixture.write_pack(json!({
            "terrain":{"BLOCK32":fixture.layer("terrain", &pixels, 64)},
            "sky":{"SKYD0-0":fixture.layer("sky", &sky, 64)},
            "tmap":{"TMAPS0-0":fixture.layer("sprite", &sprites, 64)}
        }));
        let art = HdArtPresentation::open(&fixture.0).unwrap();
        let collection = art.collection.unwrap();
        assert_eq!(collection.terrain[0].pixels, pixels);
        assert_eq!(collection.sky[0].pixels, sky);
        assert_eq!(
            collection.sprites.pixels_by_ordinal("TMAPS0-0", 1, 0, 1, 1),
            Some(&[0, 2, 3, 4][..])
        );
        fixture.write_pack(json!({"terrain":{"BLOCK32":fixture.layer("terrain", &[1], 64)}}));
        assert!(
            HdArtPresentation::open(&fixture.0)
                .unwrap_err()
                .contains("extent")
        );
    }
}
