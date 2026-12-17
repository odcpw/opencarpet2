//! Source-ordered MC2 world sprites, shared by Night, Day and Cave.
//!
//! Terrain calls this owner after each cell. Reflected sprites therefore
//! exist before primary water consumes them; shadows consume the current
//! destination immediately before their own primary sprite.

use std::collections::{BTreeMap, BTreeSet};

use super::{campaign_sprites::CampaignSprite, source_indexed_visual::SourceIndexedVisual};

#[path = "sorcerer_labels.rs"]
mod sorcerer_labels;

#[cfg(test)]
mod animated_tests;

use crate::{
    campaign::sprite_render::{source_sprite_pixel_metadata, source_sprite_pixel_mode},
    classic_hd_raster::ClassicHdRasterError,
    goat_sprite_raster::{
        Mode20SpriteCamera, Mode20SpriteDefinition, Mode20SpriteEntity, Mode20SpritePlacement,
        SourceSpritePass, project_fixed_sprite_with_depth_adjustment, project_sprite_shadow,
        rasterize_indexed_source_sprite, reproject_sprite_altitude,
        source_sprite_view_with_depth_adjustment, Mode20SpriteProjectionLimits,
    },
    mc2_terrain::interpolate_ground,
    native_world::{CampaignEntityPresentation, MapType, ParticleParameter},
    source_sprite_tmap::SourceSpriteTmapBank,
    terrain_frame::Level1TerrainFrameCamera,
    terrain_reflection::{
        OutdoorProjection, REFLECTION_EYE_Z_LIMIT, TerrainPass, terrain_material_blocks_shadow,
    },
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SourceWorldSpriteStats {
    pub primary_calls: u32,
    pub reflection_calls: u32,
    pub shadow_calls: u32,
    pub primary_writes: u64,
    pub reflection_writes: u64,
    pub shadow_writes: u64,
}

struct Sprite {
    source: CampaignEntityPresentation,
    placement: Option<Mode20SpritePlacement>,
    primary: Option<Mode20SpritePlacement>,
    primary_pixel_mode: u8,
    reflection_pixel_mode: u8,
    shadow: Option<Mode20SpritePlacement>,
    reflection_demand: bool,
    primary_demand: bool,
    shadow_demand: bool,
}

pub(crate) struct SourceWorldSprites<'a> {
    camera: Mode20SpriteCamera,
    bank: &'a SourceSpriteTmapBank,
    hd_sprite_pack: Option<&'a crate::hd_sprite_pack::HdSpritePack>,
    animation_clocks: Option<&'a crate::source_animation::SourceAnimationClocks>,
    goat_visual: Option<&'a super::goat_visual::GoatVisual>,
    goat_entities: BTreeSet<u16>,
    entity_visuals: BTreeMap<u16, &'a CampaignSprite>,
    fireball_visual: Option<(&'a SourceIndexedVisual, BTreeSet<u16>)>,
    spell_pickup_visuals: BTreeMap<u16, &'a SourceIndexedVisual>,
    buckets: BTreeMap<u16, Vec<Sprite>>,
    reflections: bool,
    #[cfg(test)]
    omitted_reflection_actor: Option<u16>,
    previous_pixel_mode: u8,
    viewport: Option<crate::classic_hd::ClassicHdViewport>,
    map_type: MapType,
    label_font: Option<&'a crate::game_runtime::preferences::installed_locale::SourceFont>,
    label_empty_bar: u8,
    stats: SourceWorldSpriteStats,
    primary_visibility_completions: Vec<u16>,
    animation_demands: Vec<(u16, u16)>,
    animation_sources: Vec<CampaignEntityPresentation>,
}

impl<'a> SourceWorldSprites<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        camera: Level1TerrainFrameCamera,
        projection: OutdoorProjection,
        map_type: MapType,
        rows: Vec<CampaignEntityPresentation>,
        particles: &[ParticleParameter],
        bank: &'a SourceSpriteTmapBank,
        cell_orders: &[u16],
        ground_heights: &[u8],
        previous_pixel_mode: u8,
        shadows: bool,
    ) -> Result<Self, ClassicHdRasterError> {
        if cell_orders.len() != 65536 || ground_heights.len() != 65536 {
            return Err(ClassicHdRasterError(
                "source world map planes are incomplete".into(),
            ));
        }
        let sprite_camera = Mode20SpriteCamera {
            render_x: camera.render_x,
            render_y: camera.render_y,
            eye_z: camera.eye_z,
            yaw: camera.yaw,
            projection,
        };
        let mut buckets: BTreeMap<u16, Vec<Sprite>> = BTreeMap::new();
        for source in rows {
            let rank = cell_orders
                [usize::from(source.position.y >> 8) * 256 + usize::from(source.position.x >> 8)];
            if rank == 0 || source.draw_order == u32::MAX {
                continue;
            }
            let frame = bank.frame(source.selected_tmap).ok_or_else(|| {
                ClassicHdRasterError(format!(
                    "source sprite {} TMAP {} is absent",
                    source.entity_index, source.selected_tmap
                ))
            })?;
            let particle = particles
                .get(usize::from(source.render_parameter_index))
                .ok_or_else(|| ClassicHdRasterError("source sprite particle is absent".into()))?;
            // The authority already selected the live animation/orientation
            // frame. Project that immutable frame through the shared source
            // geometry, retaining each mode's distinct primary/shadow pivot.
            let project = |depth_adjustment| {
                project_fixed_sprite_with_depth_adjustment(
                    Mode20SpriteDefinition {
                        base_selector: source.selected_tmap,
                        logical_height: i32::from(source.logical_height),
                    },
                    matches!(source.render_mode, 11 | 36).then_some(0),
                    matches!(source.render_mode, 21 | 36),
                    sprite_camera,
                    Mode20SpriteEntity {
                        x: source.position.x,
                        y: source.position.y,
                        z: source.position.z,
                        yaw: source.yaw,
                    },
                    frame.width,
                    frame.height,
                    depth_adjustment,
                )
                .ok()
                .map(|mut placement| {
                    placement.mirrored = source.mirrored;
                    placement.orientation_sector = source.orientation_sector;
                    placement
                })
            };
            let placement = project(0);
            let primary = if source.primary_depth_adjustment == 0 {
                placement
            } else {
                project(source.primary_depth_adjustment)
            };
            // MainInitTmaps runs after source XY/depth admission, before
            // extent calculation/DrawSprite can reject a zero-sized pass.
            let admits = |adjustment| source_sprite_view_with_depth_adjustment(
                camera.render_x, camera.render_y, camera.yaw,
                source.position.x, source.position.y,
                Mode20SpriteProjectionLimits::exact().render_cutoff_squared, adjustment,
            ).is_ok();
            let reflection_demand = admits(0);
            let primary_demand = admits(source.primary_depth_adjustment);
            if !reflection_demand && !primary_demand {
                continue;
            }
            let pixel_mode = |placement: Option<Mode20SpritePlacement>| {
                placement.map_or(Ok(0), |placement| {
                    source_sprite_pixel_metadata(particle.byte_10, placement.distance_squared)
                        .map(|metadata| metadata.pixel_mode)
                        .map_err(|error| ClassicHdRasterError(error.into()))
                })
            };
            let primary_pixel_mode = pixel_mode(primary)?;
            let reflection_pixel_mode = pixel_mode(placement)?;
            let shadow_demand = shadows
                && particle.byte_10 == 0
                && (source.control_flags >> 16) & 0x0808 == 0
                && reflection_demand;
            let shadow = if shadow_demand {
                placement.and_then(|placement| {
                    project_sprite_shadow(
                        placement,
                        sprite_camera,
                        interpolate_ground(ground_heights, source.position.x, source.position.y),
                        map_type != MapType::Day,
                    )
                    .ok()
                })
            } else {
                None
            };
            buckets.entry(rank).or_default().push(Sprite {
                source,
                placement,
                primary,
                primary_pixel_mode,
                reflection_pixel_mode,
                shadow,
                reflection_demand,
                primary_demand,
                shadow_demand,
            });
        }
        for bucket in buckets.values_mut() {
            bucket.sort_unstable_by_key(|sprite| sprite.source.draw_order);
        }
        Ok(Self {
            camera: sprite_camera,
            bank,
            hd_sprite_pack: None,
            animation_clocks: None,
            goat_visual: None,
            goat_entities: BTreeSet::new(),
            entity_visuals: BTreeMap::new(),
            fireball_visual: None,
            spell_pickup_visuals: BTreeMap::new(),
            buckets,
            reflections: map_type != MapType::Cave
                && camera.reflections
                && camera.eye_z < REFLECTION_EYE_Z_LIMIT,
            #[cfg(test)]
            omitted_reflection_actor: None,
            previous_pixel_mode,
            viewport: None,
            map_type,
            label_font: None,
            label_empty_bar: 0,
            stats: SourceWorldSpriteStats::default(),
            primary_visibility_completions: Vec::new(),
            animation_demands: Vec::new(),
            animation_sources: Vec::new(),
        })
    }

    pub(crate) fn reflections_enabled(&self) -> bool {
        self.reflections
    }

    #[cfg(test)]
    pub(crate) fn omit_reflection_actor(&mut self, slot: Option<u16>) {
        self.omitted_reflection_actor = slot;
    }

    /// Bind the shared source lifetime for pure frame reads in every pass.
    pub(crate) fn set_goat_visual(&mut self, visual: &'a super::goat_visual::GoatVisual, entities: BTreeSet<u16>) {
        self.goat_visual = Some(visual);
        self.goat_entities = entities;
    }

    pub(crate) fn set_entity_sprites(
        &mut self,
        visuals: BTreeMap<u16, &'a CampaignSprite>,
    ) {
        self.entity_visuals = visuals;
    }

    pub(crate) fn set_spell_pickup_visuals(
        &mut self,
        pickups: BTreeMap<u16, &'a SourceIndexedVisual>,
    ) {
        self.spell_pickup_visuals = pickups;
    }

    pub(crate) fn set_fireball_visual(
        &mut self,
        visual: &'a SourceIndexedVisual,
        projectiles: BTreeSet<u16>,
    ) {
        self.fireball_visual = Some((visual, projectiles));
    }

    pub(crate) fn set_animation_clocks(
        &mut self,
        clocks: &'a crate::source_animation::SourceAnimationClocks,
    ) {
        self.animation_clocks = Some(clocks);
    }
    pub(crate) fn set_hd_sprite_pack(&mut self, pack: &'a crate::hd_sprite_pack::HdSpritePack) {
        self.hd_sprite_pack = Some(pack);
    }
    pub(crate) fn set_viewport(&mut self, viewport: crate::classic_hd::ClassicHdViewport) {
        self.viewport = Some(viewport);
    }
    pub(crate) fn set_sorcerer_labels(
        &mut self,
        font: &'a crate::game_runtime::preferences::installed_locale::SourceFont,
        empty_bar: u8,
    ) {
        self.label_font = Some(font);
        self.label_empty_bar = empty_bar;
    }
    pub(crate) fn stats(&self) -> SourceWorldSpriteStats {
        self.stats
    }
    pub(crate) fn last_pixel_mode(&self) -> u8 {
        self.previous_pixel_mode
    }

    /// Source DrawSprite's primary rotated branch sets subSpellIndex bit 6
    /// after the call for entities whose control byte 3 has bit 6. The result
    /// identifies source slots in this frame; the session owner binds their
    /// allocator generations before applying the feedback to live state.
    pub(crate) fn primary_visibility_completions(&self) -> &[u16] {
        &self.primary_visibility_completions
    }

    pub(crate) fn animation_demands(&self) -> &[(u16, u16)] {
        &self.animation_demands
    }

    pub(crate) fn animation_sources(&self) -> &[CampaignEntityPresentation] {
        &self.animation_sources
    }

    pub(crate) fn draw_cell(
        &mut self,
        pass: TerrainPass,
        rank: u16,
        texture: u8,
        width: usize,
        height: usize,
        indices: &mut [u8],
        tables: &[u8],
    ) -> Result<(), ClassicHdRasterError> {
        let Some(bucket) = self.buckets.get(&rank) else {
            return Ok(());
        };
        let clip = self.viewport.unwrap_or_else(|| crate::classic_hd::ClassicHdViewport::full(
            width as u32, height as u32,
        ));
        for sprite in bucket {
            let source = sprite.source;
            let frame = self
                .bank
                .frame(source.selected_tmap)
                .expect("source frame retained from validated planning");
            let sprite_width = usize::from(frame.width);
            let sprite_height = usize::from(frame.height);
            let replacement = self.spell_pickup_visuals.get(&source.entity_index)
                .and_then(|visual| visual.resized_frame(0, sprite_width, sprite_height))
                .or_else(|| self.fireball_visual.as_ref()
                .filter(|(_, projectiles)| projectiles.contains(&source.entity_index))
                .and_then(|(visual, _)| visual.resized_frame(0, sprite_width, sprite_height)))
                .or_else(|| {
                    let class = self.entity_visuals.get(&source.entity_index);
                    let goat = self.goat_visual.filter(|_| self.goat_entities.contains(&source.entity_index));
                    if class.is_none() && goat.is_none() {
                        return None;
                    }
                    let state = self.animation_clocks
                        .and_then(|clocks| clocks.presentation_frame_ordinal(source.selected_tmap))
                        .unwrap_or(0);
                    if let Some(class) = class {
                        class.pixels(&source, state, sprite_width, sprite_height)
                    } else {
                        goat?.source_frame(source.selected_tmap, state, sprite_width, sprite_height)
                    }
                });
            let pixels = replacement.as_deref().or_else(|| self.animation_clocks
                .and_then(|clocks| clocks.pixels(source.selected_tmap)))
                .unwrap_or(&frame.pixels);
            if pixels.len() != frame.pixels.len() {
                return Err(ClassicHdRasterError(format!(
                    "source TMAP {} live pixels do not match its retained extent",
                    source.selected_tmap
                )));
            }
            // Projection used the original dimensions during planning. Only
            // the sample source changes, and only for exact matching pixels.
            let (sample_width, sample_height, pixels) = self.hd_sprite_pack
                .and_then(|pack| pack.pixels(source.selected_tmap, frame.width, frame.height, pixels))
                .map_or((frame.width, frame.height, pixels), |enhanced| {
                    (frame.width * 2, frame.height * 2, enhanced)
                });
            let mut draw = |placement, pixel_mode, kind| {
                rasterize_indexed_source_sprite(
                    indices,
                    width,
                    height,
                    clip,
                    placement,
                    sample_width,
                    sample_height,
                    pixels,
                    tables,
                    self.camera.projection.roll,
                    pixel_mode,
                    source.owner_color,
                    kind,
                )
                .map_err(ClassicHdRasterError)
            };
            if pass == TerrainPass::Reflected {
                if !self.reflections {
                    continue;
                }
                if sprite.reflection_demand && self.bank.catalog().is_some() {
                    self.animation_demands.push((source.entity_index, source.selected_tmap));
                    self.animation_sources.push(source);
                }
                let Some(placement) = sprite.placement else {
                    continue;
                };
                let reflected = reproject_sprite_altitude(
                    placement,
                    self.camera,
                    -i32::from(source.position.z),
                );
                self.previous_pixel_mode = sprite.reflection_pixel_mode;
                #[cfg(test)]
                if self.omitted_reflection_actor == Some(source.entity_index) {
                    continue;
                }
                let result = draw(
                    reflected,
                    sprite.reflection_pixel_mode,
                    SourceSpritePass::Reflection,
                )?;
                self.stats.reflection_calls += 1;
                self.stats.reflection_writes += u64::from(result.framebuffer_writes);
                continue;
            }
            if !terrain_material_blocks_shadow(texture) {
                if sprite.shadow_demand && self.bank.catalog().is_some() {
                    self.animation_demands.push((source.entity_index, source.selected_tmap));
                    self.animation_sources.push(source);
                }
                if let Some(shadow) = sprite.shadow {
                    self.previous_pixel_mode = 8;
                    let result = draw(shadow, 8, SourceSpritePass::Shadow)?;
                    self.stats.shadow_calls += 1;
                    self.stats.shadow_writes += u64::from(result.framebuffer_writes);
                }
            }
            if sprite.primary_demand && self.bank.catalog().is_some() {
                self.animation_demands.push((source.entity_index, source.selected_tmap));
                self.animation_sources.push(source);
            }
            let Some(primary) = sprite.primary else {
                continue;
            };
            let mode = source_sprite_pixel_mode(
                sprite.primary_pixel_mode,
                source.control_flags,
                self.previous_pixel_mode,
            );
            self.previous_pixel_mode = mode;
            let result = draw(primary, mode, SourceSpritePass::Primary)?;
            self.stats.primary_calls += 1;
            self.stats.primary_writes += u64::from(result.framebuffer_writes);
            if !primary.quarter_sum_anchor {
                if let (Some(font), Some(label)) = (self.label_font, source.player_label) {
                    sorcerer_labels::draw(indices, width, height, clip, primary,
                        self.camera.projection.roll, self.map_type, self.label_empty_bar, font, label)
                        .map_err(ClassicHdRasterError)?;
                }
            }
            if !primary.quarter_sum_anchor && source.control_flags & 0x4000_0000 != 0 {
                // In the source this write follows the primary rotated draw
                // branch, including its internal clip exits. It is not
                // conditioned on a nontransparent framebuffer write.
                self.primary_visibility_completions.push(source.entity_index);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        classic_hd::{ClassicHdFrameWriter, ClassicHdRenderProfile},
        classic_hd_raster::{CLASSIC_HD_TERRAIN_ATLAS_BYTES, rasterize_classic_hd_mode26_triangle},
        mode5_raster::Mode5Vertex,
        source_sprite_tmap::SourceSpriteTmapFrame,
    };

    #[test]
    fn animation_demand_precedes_zero_shadow_extent_but_not_depth_admission() {
        let camera = Level1TerrainFrameCamera {
            render_x: 1000, render_y: 1000, eye_z: 0, yaw: 0, pitch: 0,
            roll: 0, fov: 128, source_turn: 0, reflections: false,
        };
        // Configured projection control: source shadow depth512 is admitted,
        // its quarter-height truncates to0, and biased primary depth32 rejects.
        let row = CampaignEntityPresentation {
            entity_index: 1, source_id: 1, render_parameter_index: 0,
            base_tmap: 1, selected_tmap: 1, logical_height: 1, render_mode: 0,
            orientation_sector: 0, mirrored: false,
            position: crate::Position { x: 1000, y: 488, z: 64 },
            yaw: 0, pixel_mode: 0, owner_color: 0, brightness: 8192,
            draw_order: 0, control_flags: 0, primary_depth_adjustment: -480, player_label: None,
        };
        let rejected = CampaignEntityPresentation {
            entity_index: 2, source_id: 2, selected_tmap: 2, base_tmap: 2,
            position: crate::Position { x: 1000, y: 1000, z: 64 },
            primary_depth_adjustment: 0, ..row
        };
        let particle = ParticleParameter {
            base_tmap: 1, word_2: 0, word_4: 0, speed: 0, rotation_speed: 1,
            byte_10: 0, byte_11: 0, render_mode: 0, byte_13: 0,
        };
        let catalog = crate::source_animation::SourceTmapCatalog::new((0..504_u16)
            .map(|selector| crate::source_animation::SourceTmapMetadata {
                selector, group: selector, allocation_bytes: 16, encoded_frame_count: None,
            }).collect()).unwrap();
        let bank = SourceSpriteTmapBank::new([1, 2].map(|selector| SourceSpriteTmapFrame {
            selector, width: 2, height: 2, pixels: vec![2; 4].into_boxed_slice(),
        }).to_vec()).unwrap().with_catalog(catalog);
        let mut cells = vec![0; 65536];
        cells[259] = 1; cells[771] = 1;
        let ground = vec![0; 65536];
        let mut world = SourceWorldSprites::new(
            camera, crate::terrain_frame::level1_projection(camera), MapType::Day,
            vec![row, rejected], &[particle], &bank, &cells, &ground, 0, true,
        ).unwrap();
        world.draw_cell(TerrainPass::Primary, 1, 0, 320, 200,
            &mut vec![0; 320 * 200], &vec![0; 83456]).unwrap();
        assert_eq!(world.animation_demands(), &[(1, 1)]);
        assert_eq!(world.stats(), SourceWorldSpriteStats::default(), "no pixel pass was called");
        assert!(world.primary_visibility_completions().is_empty());
    }

    #[test]
    fn reflected_sprite_is_consumed_by_water_before_shadow_and_primary_calls() {
        let camera = Level1TerrainFrameCamera {
            render_x: 1000,
            render_y: 1000,
            eye_z: 0,
            yaw: 0,
            pitch: 0,
            roll: 0,
            fov: 128,
            source_turn: 0,
            reflections: true,
        };
        let row = CampaignEntityPresentation {
            entity_index: 1,
            source_id: 1,
            render_parameter_index: 0,
            base_tmap: 1,
            selected_tmap: 1,
            logical_height: 128,
            render_mode: 0,
            orientation_sector: 0,
            mirrored: false,
            position: crate::Position {
                x: 1000,
                y: 488,
                z: 64,
            },
            yaw: 0,
            pixel_mode: 0,
            owner_color: 123,
            brightness: 8192,
            draw_order: 0,
            control_flags: 0x4000_0000,
            primary_depth_adjustment: 0,
            player_label: None,
        };
        let particle = ParticleParameter {
            base_tmap: 1,
            word_2: 0,
            word_4: 0,
            speed: 0,
            rotation_speed: 128,
            byte_10: 0,
            byte_11: 0,
            render_mode: 0,
            byte_13: 0,
        };
        let bank = SourceSpriteTmapBank::new(vec![SourceSpriteTmapFrame {
            selector: 1,
            width: 2,
            height: 2,
            pixels: vec![2, 2, 3, 3].into_boxed_slice(),
        }])
        .unwrap();
        let mut cells = vec![0; 65536];
        cells[259] = 1;
        let ground = vec![0; 65536];
        // A pack changes the samples, not the projector or its footprint.
        let mut packed = b"MC2HDW1\0\x01\0\0\0".to_vec();
        packed.extend_from_slice(&[1, 0, 2, 0, 2, 0, 2, 2, 3, 3]);
        packed.extend_from_slice(&[2, 3, 2, 3, 2, 3, 2, 3, 3, 2, 3, 2, 3, 2, 3, 2]);
        let mut pack = crate::hd_sprite_pack::HdSpritePack::default();
        pack.add_file(&packed).unwrap();
        let create = || SourceWorldSprites::new(
            camera, crate::terrain_frame::level1_projection(camera), MapType::Night,
            vec![row], &[particle], &bank, &cells, &ground, 0, false,
        ).unwrap();
        let mut original_world = create();
        let mut enhanced_world = create();
        enhanced_world.set_hd_sprite_pack(&pack);
        assert_eq!(original_world.buckets[&1][0].primary, enhanced_world.buckets[&1][0].primary);
        let mut original_pixels = vec![77; 320 * 200];
        let mut enhanced_pixels = original_pixels.clone();
        let tables = vec![0; 83456];
        original_world.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut original_pixels, &tables).unwrap();
        enhanced_world.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut enhanced_pixels, &tables).unwrap();
        assert_ne!(original_pixels, enhanced_pixels, "enhanced samples reach the raster");
        assert_eq!(original_world.stats(), enhanced_world.stats());
        assert!(original_pixels.iter().zip(&enhanced_pixels).all(|(a, b)| (*a == 77) == (*b == 77)),
            "the projected footprint is unchanged");
        let mut world = SourceWorldSprites::new(
            camera,
            crate::terrain_frame::level1_projection(camera),
            MapType::Night,
            vec![row],
            &[particle],
            &bank,
            &cells,
            &ground,
            0,
            true,
        )
        .unwrap();
        let mut indices = vec![77; 320 * 200];
        let mut tables = vec![0; 83456];
        for previous in 0..256 {
            tables[0x4000 + (previous << 8) + 5] = (previous as u8).wrapping_add(100);
            tables[0x1800 + previous] = previous as u8 / 2;
        }
        tables[5] = 5;
        world
            .draw_cell(
                TerrainPass::Reflected,
                1,
                0,
                320,
                200,
                &mut indices,
                &tables,
            )
            .unwrap();
        assert!(world.primary_visibility_completions().is_empty(),
            "a reflected draw cannot publish primary visibility");
        let reflection = indices[140 * 320 + 160];
        assert!(
            matches!(reflection, 2 | 3),
            "reflected source samples must already exist before water"
        );
        let profile = ClassicHdRenderProfile::compatibility_320x200();
        let mut provenance = vec![0; indices.len()];
        let mut writer =
            ClassicHdFrameWriter::from_planes(&profile, &mut indices, &mut provenance, 1, 0, 0, 0)
                .unwrap();
        let point = |x, y| Mode5Vertex {
            x,
            y,
            u: 0,
            v: 0,
            pnt5: 0,
        };
        let atlas = vec![5; CLASSIC_HD_TERRAIN_ATLAS_BYTES];
        for triangle in [
            [point(0, 0), point(320, 0), point(320, 200)],
            [point(0, 0), point(320, 200), point(0, 200)],
        ] {
            rasterize_classic_hd_mode26_triangle(&mut writer, triangle, &atlas, 0, &tables, 1)
                .unwrap();
        }
        writer.finish();
        assert_eq!(
            indices[140 * 320 + 160],
            reflection + 100,
            "mode26 must use the reflected sprite's index as its destination operand"
        );
        world
            .draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut indices, &tables)
            .unwrap();
        assert_eq!(indices[140 * 320 + 160], reflection + 100);
        assert_eq!(world.stats().reflection_calls, 1);
        assert_eq!(world.stats().shadow_calls, 1);
        assert_eq!(world.stats().primary_calls, 1);
        assert!(world.stats().shadow_writes > 0);
        assert_eq!(world.primary_visibility_completions(), &[1]);

        // The retained live image, rather than the immutable bank's base
        // image, must feed each pass. Latching alone never advances it.
        let payload = [1, 0, 2, 0, 2, 0, 7, 7, 7, 7, 1, 0, 0, 0, 0, 0];
        let mut clocks = crate::source_animation::SourceAnimationClocks::default();
        let catalog = crate::source_animation::SourceTmapCatalog::new((0..504_u16)
            .map(|selector| crate::source_animation::SourceTmapMetadata {
                selector, group: selector, allocation_bytes: 16,
                encoded_frame_count: (selector == 1).then_some(1),
            }).collect()).unwrap();
        let presentation = crate::native_world::PresentationSelectors {
            particles: Box::new([]), level_sprite_selectors: Box::new([]),
            entity_parameters: Box::new([]),
        };
        let mut residency = crate::source_animation::SourceAnimationResidency::initialize(
            catalog, &presentation, &[],
        ).unwrap();
        residency.demand(1).unwrap();
        clocks.latch_draw_demand(1, &payload, &residency).unwrap();
        let before = clocks.clone();
        let mut live = SourceWorldSprites::new(
            camera, crate::terrain_frame::level1_projection(camera), MapType::Night,
            vec![row], &[particle], &bank, &cells, &ground, 0, true,
        ).unwrap();
        live.set_animation_clocks(&clocks);
        let mut live_indices = vec![77; 320 * 200];
        live.draw_cell(TerrainPass::Reflected, 1, 0, 320, 200, &mut live_indices, &tables).unwrap();
        assert_eq!(live_indices[140 * 320 + 160], 7);
        live.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut live_indices, &tables).unwrap();
        assert!(live_indices.contains(&7));
        assert!(live.stats().shadow_writes > 0);
        assert_eq!(clocks, before, "render reads must not mutate source clocks");
    }

    #[test]
    fn primary_completion_follows_source_admission_even_when_internally_clipped() {
        let camera = Level1TerrainFrameCamera {
            render_x: 1000, render_y: 1000, eye_z: 0, yaw: 0, pitch: 0,
            roll: 0, fov: 128, source_turn: 0, reflections: true,
        };
        let row = CampaignEntityPresentation {
            entity_index: 31, source_id: 31, render_parameter_index: 0,
            base_tmap: 1, selected_tmap: 1, logical_height: 128, render_mode: 17,
            orientation_sector: 0, mirrored: false,
            position: crate::Position { x: 3000, y: 488, z: 64 },
            yaw: 0, pixel_mode: 0, owner_color: 123, brightness: 8192,
            draw_order: 0, control_flags: 0x4000_0000, primary_depth_adjustment: 0, player_label: None,
        };
        let particle = ParticleParameter {
            base_tmap: 1, word_2: 0, word_4: 0, speed: 0, rotation_speed: 128,
            byte_10: 0, byte_11: 0, render_mode: 17, byte_13: 0,
        };
        let bank = SourceSpriteTmapBank::new(vec![SourceSpriteTmapFrame {
            selector: 1, width: 2, height: 2, pixels: vec![2; 4].into_boxed_slice(),
        }]).unwrap();
        let ground = vec![0; 65536];
        let mut cells = vec![0; 65536];
        cells[usize::from(row.position.x >> 8) + 256 * usize::from(row.position.y >> 8)] = 1;
        let mut indices = vec![0; 320 * 200];
        let tables = vec![0; 83456];
        let particles = [particle];
        let create = |row, cells: &[u16]| SourceWorldSprites::new(
            camera, crate::terrain_frame::level1_projection(camera), MapType::Night,
            vec![row], &particles, &bank, cells, &ground, 0, true,
        ).unwrap();

        let mut world = create(row, &cells);
        world.draw_cell(TerrainPass::Reflected, 1, 0, 320, 200, &mut indices, &tables).unwrap();
        assert!(world.primary_visibility_completions().is_empty());
        world.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut indices, &tables).unwrap();
        assert_eq!(world.stats().primary_calls, 1);
        assert_eq!(world.stats().primary_writes, 0, "sprite lies outside the viewport");
        assert_eq!(world.primary_visibility_completions(), &[31],
            "source primary draw completion is not gated on framebuffer writes");

        let mut unvisited = create(row, &vec![0; 65536]);
        unvisited.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut indices, &tables).unwrap();
        assert!(unvisited.primary_visibility_completions().is_empty());

        let mut unflagged = row;
        unflagged.control_flags = 0;
        let mut no_feedback = create(unflagged, &cells);
        no_feedback.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut indices, &tables).unwrap();
        assert_eq!(no_feedback.stats().primary_calls, 1);
        assert!(no_feedback.primary_visibility_completions().is_empty());

        let mut behind = row;
        behind.position.y = 1128;
        let mut behind_cells = vec![0; 65536];
        behind_cells[usize::from(behind.position.x >> 8)
            + 256 * usize::from(behind.position.y >> 8)] = 1;
        let mut rejected = create(behind, &behind_cells);
        rejected.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut indices, &tables).unwrap();
        assert!(rejected.primary_visibility_completions().is_empty(),
            "a near-plane rejected sprite never calls DrawSprite");

        let mut special = row;
        special.render_mode = 21;
        let mut special_world = create(special, &cells);
        special_world.draw_cell(TerrainPass::Primary, 1, 0, 320, 200, &mut indices, &tables).unwrap();
        assert_eq!(special_world.stats().primary_calls, 1);
        assert!(special_world.primary_visibility_completions().is_empty(),
            "the source special-pivot branch has no primary visibility write");
    }
}
