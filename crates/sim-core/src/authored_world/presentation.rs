//! Render package-selected artwork in the same indexed terrain and billboard painter as MC2.
use super::AuthoredMission;
use crate::{
    classic_hd::{ClassicHdFrameWriter, ClassicHdRenderProfile, ClassicHdViewport},
    classic_hd_raster::{ClassicHdRasterError, rasterize_classic_hd_terrain_composed},
    classic_hd_terrain::{ClassicHdSkyBank, ClassicHdTerrainResources, build_classic_hd_terrain},
    goat_sprite_raster::{
        Mode20SpriteCamera, Mode20SpriteDefinition, Mode20SpriteEntity, Mode20SpritePlacement,
        SourceSpritePass, project_fixed_sprite_with_definition, rasterize_indexed_source_sprite,
    },
    presentation::cave_terrain::{CaveTerrainResources, build_cave_terrain},
    terrain_frame::{Level1TerrainFrameCamera, level1_projection},
    terrain_reflection::TerrainPass,
};
use sim_definition::{
    AssetSlot, SemanticId, SpellSpriteRole,
    authored_world::{AuthoredPresentation, AuthoredSkyMode, AuthoredWorldPackage},
    level_definition::SpellKind,
};
use std::collections::BTreeMap;

#[derive(Debug)]
struct IndexedSprite {
    frames: Vec<Vec<u8>>,
    width: u16,
    height: u16,
    duration_ms: u32,
}

#[derive(Debug)]
pub(super) struct Presentation {
    atlas: Vec<u8>,
    tables: Vec<u8>,
    sky: Vec<u8>,
    shade: Vec<u8>,
    angles: Vec<u8>,
    sprites: BTreeMap<SemanticId, IndexedSprite>,
}

impl Presentation {
    pub(super) fn refresh_terrain_planes(
        &mut self,
        terrain: &sim_definition::authored_world::AuthoredTerrain,
    ) {
        if let Some(shade) = &terrain.shade {
            self.shade.copy_from_slice(shade);
        } else {
            self.shade.fill(32);
        }
        if let Some(angles) = &terrain.angles {
            self.angles.copy_from_slice(angles);
        } else {
            self.angles.fill(0);
        }
    }

    pub(super) fn new(
        package: &AuthoredWorldPackage,
        terrain: &sim_definition::authored_world::AuthoredTerrain,
        bound_presentation: &AuthoredPresentation,
    ) -> Self {
        let materials = &package.materials;
        let mut sprites = BTreeMap::new();
        for (slot, bound) in &bound_presentation.sprites {
            let asset = &bound.asset;
            let palette: Vec<u8> = asset
                .palette_rgba8
                .chunks_exact(4)
                .map(|color| {
                    if color[3] == 0 {
                        return 0;
                    }
                    materials
                        .palette_rgb8
                        .chunks_exact(3)
                        .enumerate()
                        .skip(1)
                        .min_by_key(|(_, rgb)| {
                            (0..3)
                                .map(|c| (i32::from(rgb[c]) - i32::from(color[c])).pow(2))
                                .sum::<i32>()
                        })
                        .map_or(0, |(i, _)| i as u8)
                })
                .collect();
            let size = usize::from(asset.width) * usize::from(asset.height);
            let frames = asset
                .indices
                .chunks_exact(size)
                .map(|frame| frame.iter().map(|&i| palette[usize::from(i)]).collect())
                .collect();
            sprites.insert(
                slot.clone(),
                IndexedSprite {
                    frames,
                    width: asset.width,
                    height: asset.height,
                    duration_ms: asset.frame_duration_ms,
                },
            );
        }
        // Flat-color textures and an identity shade lookup let a package opt into the indexed
        // renderer using only its palette and material IDs. Art overrides have the same layout.
        let mut atlas = materials.terrain_atlas.as_deref().map_or_else(
            || {
                (0..256 * 608)
                    .map(|index| ((index / 256 / 32) * 8 + index % 256 / 32 + 1) as u8)
                    .collect()
            },
            ToOwned::to_owned,
        );
        let tables = materials.shade_tables.as_deref().map_or_else(
            || (0..83_456).map(|index| index as u8).collect(),
            ToOwned::to_owned,
        );
        let plane = |value: Option<&[u8]>, sample: u8| {
            value.map_or_else(|| vec![sample; 65536], ToOwned::to_owned)
        };
        let mut sky = plane(materials.sky.as_deref(), 0);
        for (id, image) in &sprites {
            match AssetSlot::compiled(id) {
                Some(AssetSlot::SkyBackdrop) => sky.copy_from_slice(&image.frames[0]),
                Some(AssetSlot::TerrainTexture(material)) => {
                    let base = crate::classic_hd_raster::terrain_texture_base(material)
                        .expect("admitted terrain material lies inside the indexed atlas");
                    for (row, pixels) in image.frames[0].chunks_exact(32).enumerate() {
                        let start = base + 256 * row;
                        atlas[start..start + 32].copy_from_slice(pixels);
                    }
                }
                _ => {}
            }
        }
        Self {
            atlas,
            tables,
            sky,
            shade: plane(terrain.shade.as_deref(), 32),
            angles: plane(terrain.angles.as_deref(), 0),
            sprites,
        }
    }
}

impl AuthoredMission {
    /// Current acquired spell and its optional package-selected menu art.
    /// The icon is presentation only and does not affect spell selection.
    pub fn spell_icon_presentation(
        &self,
    ) -> Option<(sim_session::SpellObservation, &sim_definition::IndexedPresentationAsset)> {
        let spell = self
            .loadout
            .observations(self.mana, self.player_life >= 0)
            .into_iter()
            .find(|spell| spell.selected)?;
        let kind = SpellKind::from_semantic_id(&spell.id)?;
        let slot = SemanticId::parse(SpellSpriteRole::icon(kind)?.as_str()).ok()?;
        let image = &self.bound_presentation.sprites.get(&slot)?.asset;
        Some((spell, image))
    }

    pub fn hud_presentation(
        &self,
    ) -> (
        Option<&sim_definition::authored_world::HudDefinition>,
        Option<&sim_definition::IndexedPresentationAsset>,
    ) {
        let hud = self.bound_presentation.hud.as_ref();
        let font = hud
            .and_then(|hud| hud.font_sprite.as_ref())
            .and_then(|slot| self.bound_presentation.sprites.get(slot))
            .map(|bound| &bound.asset);
        (hud, font)
    }
    pub fn palette_rgb8(&self) -> &[u8] {
        &self.package.materials.palette_rgb8
    }
    pub fn audio_bytes(&self, id: &str) -> Option<&[u8]> {
        self.bound_presentation
            .sounds
            .values()
            .find(|clip| clip.artifact_id.as_str() == id)
            .map(|clip| clip.wav.as_ref())
    }

    /// Dimensions of the optional presentation-scaled indexed frame.
    pub fn indexed_frame_dimensions(&self) -> Result<[u32; 2], String> {
        let [width, height] = self.package.visual_profile.as_ref()
            .and_then(|p| p.resolution_hint).unwrap_or([320, 200]);
        if width == 0 || height == 0 || width > 1920 || height > 1080 {
            return Err("authored resolution hint must be within 1..=1920 by 1..=1080".into());
        }
        Ok([width, height])
    }

    /// Legacy frame API retains its fixed 320x200 extent for existing clients.
    pub fn indexed_frame(&self) -> Result<Vec<u8>, String> {
        self.render_indexed_frame(false)
    }

    /// Profile-sized output for consumers that query `indexed_frame_dimensions`.
    pub fn indexed_frame_with_profile(&self) -> Result<Vec<u8>, String> {
        self.render_indexed_frame(true)
    }

    fn render_indexed_frame(&self, scale_output: bool) -> Result<Vec<u8>, String> {
        let profile = ClassicHdRenderProfile::compatibility_320x200();
        let camera = Level1TerrainFrameCamera {
            render_x: self.flight.position.x,
            render_y: self.flight.position.y,
            eye_z: i32::from(self.flight.position.z),
            yaw: self.flight.yaw,
            pitch: self.flight.effective_pitch,
            roll: self.flight.roll_accumulator,
            fov: 128,
            source_turn: self.flight.tick as i32,
            reflections: self.package.visual_profile.as_ref().is_some_and(|p| p.reflections),
        };
        let art = &self.presentation;
        let world = &self.world.terrain;
        let mut provenance = vec![0; profile.extent()];
        let mut orders = vec![0; profile.extent()];
        let pixels = if let Some(ceil) = world.ceiling.as_ref() {
            let plan = build_cave_terrain(
                &profile,
                camera,
                CaveTerrainResources {
                    terrain_types: &world.material,
                    ground_heights: &world.ground,
                    ceiling_heights: ceil,
                    shading: &art.shade,
                    angles: &art.angles,
                    clear_index: 0,
                },
            )
            .map_err(|e| e.to_string())?;
            let mut pixels = plan.initial_indices(&profile);
            let mut writer = ClassicHdFrameWriter::from_planes(
                &profile,
                &mut pixels,
                &mut provenance,
                1,
                self.flight.tick,
                0,
                0,
            )
            .map_err(|e| e.to_string())?;
            let buckets = self.sprite_buckets(camera, plan.cell_orders());
            plan.rasterize_composed(
                &mut writer,
                &art.atlas,
                &art.tables,
                1,
                &mut orders,
                &mut |rank, _, writer| self.draw_bucket(&buckets, rank, writer),
            )
            .map_err(|e| e.to_string())?;
            pixels
        } else {
            let sky_bank = match self.package.visual_profile.as_ref().map_or(AuthoredSkyMode::Classic, |p| p.sky_mode) {
                AuthoredSkyMode::Classic => ClassicHdSkyBank::Base256,
                AuthoredSkyMode::Enhanced => ClassicHdSkyBank::Enhanced512,
                AuthoredSkyMode::HighResolution => ClassicHdSkyBank::HighResolution1024,
            };
            let side = sky_bank.side();
            let expanded_sky = (side != 256).then(|| {
                (0..side * side).map(|i| art.sky[(i / side * 256 / side) * 256 + (i % side * 256 / side)]).collect::<Vec<_>>()
            });
            let plan = build_classic_hd_terrain(
                &profile,
                camera,
                ClassicHdTerrainResources {
                    terrain_types: &world.material,
                    ground_heights: &world.ground,
                    shading: &art.shade,
                    angles: &art.angles,
                    sky: expanded_sky.as_deref().unwrap_or(&art.sky),
                },
                sky_bank,
            )
            .map_err(|e| e.to_string())?;
            let mut pixels = plan.sky.clone();
            let mut writer = ClassicHdFrameWriter::from_planes(
                &profile,
                &mut pixels,
                &mut provenance,
                1,
                self.flight.tick,
                plan.input_hash,
                0,
            )
            .map_err(|e| e.to_string())?;
            let (owners, cells) = plan.source_painter_orders(camera.yaw);
            let buckets = self.sprite_buckets(camera, &cells);
            rasterize_classic_hd_terrain_composed(
                &mut writer,
                &plan,
                &art.atlas,
                &art.tables,
                1,
                &owners,
                &mut orders,
                camera.reflections,
                &mut |pass, owner, writer| {
                    if pass == TerrainPass::Primary {
                        self.draw_bucket(&buckets, owners[owner], writer)
                    } else {
                        Ok(())
                    }
                },
            )
            .map_err(|e| e.to_string())?;
            pixels
        };
        // The indexed painter remains at its native resolution; presentation scaling
        // preserves its sprite and terrain alignment without changing simulation state.
        if !scale_output { return Ok(pixels); }
        let [width, height] = self.indexed_frame_dimensions()?;
        if [width, height] == [320, 200] { return Ok(pixels); }
        let mut scaled = vec![0; width as usize * height as usize];
        for y in 0..height as usize {
            for x in 0..width as usize {
                scaled[y * width as usize + x] = pixels[(y * 200 / height as usize) * 320 + x * 320 / width as usize];
            }
        }
        Ok(scaled)
    }

    fn sprite_buckets(
        &self,
        camera: Level1TerrainFrameCamera,
        cells: &[u16],
    ) -> BTreeMap<u16, Vec<(Mode20SpritePlacement, &IndexedSprite, Option<u8>)>> {
        let mut buckets: BTreeMap<u16, Vec<_>> = BTreeMap::new();
        let view = Mode20SpriteCamera {
            render_x: camera.render_x,
            render_y: camera.render_y,
            eye_z: camera.eye_z,
            yaw: camera.yaw,
            projection: level1_projection(camera),
        };
        for (actor, id, height, source_frame) in self.actor_rows() {
            if actor.lifecycle == sim_session::ActorLifecycle::Hidden {
                continue;
            }
            let position = actor.pose;
            let cell = usize::from(position.y >> 8) * 256 + usize::from(position.x >> 8);
            let rank = cells[cell];
            if rank == 0 {
                continue;
            }
            let Some(sprite) = self
                .presentation
                .sprites
                .get(&SemanticId::parse(id).expect("static semantic id"))
            else {
                continue;
            };
            let Ok(p) = project_fixed_sprite_with_definition(
                Mode20SpriteDefinition {
                    base_selector: 0,
                    logical_height: i32::from(height),
                },
                None,
                false,
                view,
                Mode20SpriteEntity {
                    x: position.x,
                    y: position.y,
                    z: position.z,
                    yaw: position.yaw,
                },
                sprite.width,
                sprite.height,
            ) else {
                continue;
            };
            buckets.entry(rank).or_default().push((p, sprite, source_frame));
        }
        for bucket in buckets.values_mut() {
            bucket.sort_by_key(|(placement, _, _)| std::cmp::Reverse(placement.forward_depth));
        }
        buckets
    }

    fn draw_bucket(
        &self,
        buckets: &BTreeMap<u16, Vec<(Mode20SpritePlacement, &IndexedSprite, Option<u8>)>>,
        rank: u16,
        writer: &mut ClassicHdFrameWriter<'_>,
    ) -> Result<(), ClassicHdRasterError> {
        if let Some(bucket) = buckets.get(&rank) {
            for &(placement, sprite, source_frame) in bucket {
                let frame = source_frame.map_or_else(
                    || ((u128::from(self.flight.tick) * 1000
                        / (30 * u128::from(sprite.duration_ms.max(1))))
                        % sprite.frames.len() as u128) as usize,
                    |frame| usize::from(frame).min(sprite.frames.len() - 1),
                );
                rasterize_indexed_source_sprite(
                    writer.indices_mut(),
                    320,
                    200,
                    ClassicHdViewport::full(320, 200),
                    placement,
                    sprite.width,
                    sprite.height,
                    &sprite.frames[frame],
                    &self.presentation.tables,
                    self.flight.roll_accumulator,
                    0,
                    0,
                    SourceSpritePass::Primary,
                )
                .map_err(ClassicHdRasterError)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim_definition::authored_world::AuthoredVisualProfile;
    use std::sync::Arc;

    #[test]
    fn authored_world_presentation_profile_scales_and_preserves_classic_default() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/authored-visual-profile-test")
            .join(std::process::id().to_string());
        std::fs::create_dir_all(&root).unwrap();
        assert!(std::process::Command::new("python3")
            .arg(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/salt-meadow/build_sample.py"))
            .arg(&root).status().unwrap().success());
        let mut package = AuthoredWorldPackage::load(&root.join("salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(), &sim_definition::default_catalog().unwrap()).unwrap();
        let classic = AuthoredMission::open(&package.definition, Arc::new(package.clone())).unwrap();
        let pixels = classic.indexed_frame().unwrap();
        assert_eq!(classic.indexed_frame_dimensions().unwrap(), [320, 200]);
        assert_eq!(pixels.len(), 320 * 200);
        package.visual_profile = Some(AuthoredVisualProfile { resolution_hint: Some([640, 400]), ..Default::default() });
        let enhanced = AuthoredMission::open(&package.definition, Arc::new(package.clone())).unwrap();
        let scaled = enhanced.indexed_frame_with_profile().unwrap();
        assert_eq!(enhanced.indexed_frame_dimensions().unwrap(), [640, 400]);
        assert_eq!(scaled.len(), 640 * 400);
        for y in 0..200 { for x in 0..320 { assert_eq!(pixels[y * 320 + x], scaled[y * 2 * 640 + x * 2]); } }
        for mode in [AuthoredSkyMode::Enhanced, AuthoredSkyMode::HighResolution] {
            let profile = package.visual_profile.as_mut().unwrap();
            profile.sky_mode = mode;
            profile.reflections = true;
            let mission = AuthoredMission::open(&package.definition, Arc::new(package.clone())).unwrap();
            assert_eq!(mission.indexed_frame_with_profile().unwrap().len(), 640 * 400);
        }
        package.visual_profile.as_mut().unwrap().resolution_hint = Some([0, 200]);
        let invalid = AuthoredMission::open(&package.definition, Arc::new(package.clone())).unwrap();
        assert!(invalid.indexed_frame_with_profile().is_err());
        assert_eq!(invalid.indexed_frame().unwrap().len(), 320 * 200);
        std::fs::remove_dir_all(root).unwrap();
    }
}
