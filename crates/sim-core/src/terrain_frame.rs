//! Exact isolated Level 1 outdoor terrain frame.
//!
//! This pipeline initializes the original 320×200 indexed sky, forms and
//! projects the 40×21 outdoor lattice, submits the complete reflected pass
//! before the complete primary pass, and executes mode 5 or mode 26 into the
//! indexed framebuffer. It deliberately does not claim a complete original
//! world frame: MC2 interleaves sprites and particles with terrain, while this
//! module returns their terrain-only coverage separately.

use crate::{legacy_sqrt, terrain_reflection::OutdoorProjection};

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub use campaign_bindings::*;

#[cfg(feature = "mc2")]
use crate::{
    SIN_16_16,
    archer_tmap::{ArcherTmapBank, ArcherTmapClocks},
    campaign::mc2_rules::archer::{
        ARCHER_ARROW_BASE_TMAP, ARCHER_ARROW_LOGICAL_HEIGHT, ARCHER_ARROW_RENDER_INDEX,
        ARCHER_ATTACK_BASE_TMAP_A, ARCHER_ATTACK_BASE_TMAP_B, ARCHER_ATTACK_LOGICAL_HEIGHT_B,
        ARCHER_ATTACK_RENDER_INDEX_A, ARCHER_ATTACK_RENDER_INDEX_B, ARCHER_BASE_TMAP,
        ARCHER_LOGICAL_HEIGHT, ARCHER_RENDER_INDEX, ARCHER_RENDER_MODE,
    },
    campaign::mc2_rules::effects::{
        GROUND_FIRE_BASE_TMAP, GROUND_FIRE_MODEL, WATER_SPLASH_BASE_TMAP,
        WATER_SPLASH_LOGICAL_HEIGHT, WATER_SPLASH_RENDER_INDEX, ground_fire_presentation,
    },
    campaign::mc2_rules::exit::{
        EXIT_TARGET_BASE_TMAP, EXIT_TARGET_LOGICAL_HEIGHT, EXIT_TARGET_RENDER_INDEX,
        EXIT_TARGET_RENDER_MODE,
    },
    campaign::mc2_rules::firefly::{
        FIREFLY_BASE_TMAP, FIREFLY_LOGICAL_HEIGHT, FIREFLY_RENDER_INDEX, FIREFLY_RENDER_MODE,
    },
    campaign::mc2_rules::multipart::{
        MULTIPART_HEAD_BASE_TMAP, MULTIPART_HEAD_LOGICAL_HEIGHT, MULTIPART_HEAD_RENDER_INDEX,
        MULTIPART_HEAD_RENDER_MODE, MULTIPART_SEGMENT_BASE_TMAP, MULTIPART_SEGMENT_RENDER_MODE,
    },
    campaign::mc2_rules::pickups::{
        EXPERIENCE_SCROLL_BASE_TMAP, EXPERIENCE_SCROLL_LOGICAL_HEIGHT,
        EXPERIENCE_SCROLL_RENDER_INDEX, EXPERIENCE_SCROLL_RENDER_MODE, SPELL_JAR_BASE_TMAP,
        SPELL_JAR_LOGICAL_HEIGHT, SPELL_JAR_RENDER_INDEX, SPELL_JAR_RENDER_MODE,
    },
    campaign::mc2_rules::scenery::{
        CHECKPOINT_SMOKE_BASE_TMAP, CHECKPOINT_SMOKE_FIRST_RENDER_INDEX,
        CHECKPOINT_SMOKE_MODEL, STONE_BASE_TMAP, STONE_LOGICAL_HEIGHT, STONE_RENDER_INDEX,
        STONE_RENDER_MODE, TREE_BASE_TMAP_A, TREE_BASE_TMAP_B, TREE_DEAD_BASE_TMAP_A,
        TREE_DEAD_BASE_TMAP_B, TREE_DEAD_RENDER_INDEX_A, TREE_DEAD_RENDER_INDEX_B,
        TREE_LOGICAL_HEIGHT, TREE_RENDER_INDEX_A, TREE_RENDER_INDEX_B, TREE_RENDER_MODE,
    },
    combat_tmap::{CombatTmapBank, FireballTmapClock, PossessionTmapClock},
    economy_tmap::{CastleTmapClock, EconomyTmapBank},
    firefly_tmap::{FireflyTmapBank, FireflyTmapClocks},
    frozen_actor_tmap::{
        DOLMEN_LOGICAL_HEIGHT, DOLMEN_RENDER_MODE, DOLMEN_RENDER_PARAMETER_INDEX,
        DOLMEN_SELECTOR, FrozenActorTmapBank, VillagerTmapClocks, villager_selector_mask,
    },
    goat::{GOAT_CLASS, GOAT_MODEL, GOAT_RENDER_PARAMETER_INDEX, GoatState},
    goat_draw_admission::outdoor_billboard_tile,
    goat_sprite_raster::{
        Mode20SpriteCamera, Mode20SpriteDefinition, Mode20SpriteEntity,
        Mode20SpriteRasterStats, mode17_selector_for_base, mode19_selector_for_base,
        mode20_selector, mode20_selector_for_base, project_fixed_sprite_with_definition,
        project_mode17_sprite_with_definition, project_mode19_sprite_with_definition,
        project_mode20_sprite, project_mode20_sprite_with_definition, project_sprite_shadow,
        rasterize_mode20_sprite, rasterize_possession_sprite,
        rasterize_reflected_possession_sprite, rasterize_reflected_sprite,
        rasterize_shadow_sprite, reproject_sprite_altitude,
    },
    goat_tmap::GoatTmapClocks,
    mc2_terrain::interpolate_ground,
    mode5_raster::{
        Mode5Vertex, rasterize_mode5_triangle_from_tile_atlas, source_flat_terrain_shade,
    },
    mode26_raster::{
        NIGHT_TABLES_BYTES, rasterize_mode26_triangle_from_tile_atlas_into_framebuffer,
    },
    native_world::ParticleParameter,
    native_world::creatures::settlements::{DynamicResidentKind, DynamicResidentState},
    renderable_map_chain::RenderableMapChains,
    source_sprite_tmap::{
        SourceSpriteDisposition, SourceSpriteSubmission, SourceSpriteWorldResources,
    },
    spells::castle::source::{
        CASTLE_PROJECTILE_BASE_TMAP, CASTLE_PROJECTILE_LOGICAL_HEIGHT,
        CASTLE_PROJECTILE_RENDER_INDEX, CASTLE_ROOT_BASE_TMAP, CASTLE_ROOT_LOGICAL_HEIGHT,
        CASTLE_ROOT_RENDER_INDEX,
    },
    spells::fireball::{
        FIREBALL_BASE_TMAP, FIREBALL_IMPACT_BASE_TMAP, FIREBALL_IMPACT_LOGICAL_HEIGHT,
        FIREBALL_IMPACT_RENDER_INDEX, FIREBALL_LOGICAL_HEIGHT, FIREBALL_RENDER_INDEX,
        FireballImpact,
    },
    spells::possession::{
        POSSESSION_IMPACT_BASE_TMAP, POSSESSION_IMPACT_LOGICAL_HEIGHT, POSSESSION_IMPACT_MODEL,
        POSSESSION_IMPACT_RENDER_INDEX, POSSESSION_PROJECTILE_BASE_TMAP,
        POSSESSION_PROJECTILE_LOGICAL_HEIGHT, POSSESSION_PROJECTILE_RENDER_INDEX,
        POSSESSION_STRONG_IMPACT_MODEL, impact_is_presentational,
    },
    static_world_tmap::StaticWorldTmapBank,
    terrain_grid::{OutdoorGridInput, OutdoorGridVertex, outdoor_grid},
    terrain_reflection::{
        MODE5_TERRAIN_SELECTOR, MODE7_FLAT_TERRAIN_SELECTOR,
        MODE26_REFLECTIVE_TERRAIN_SELECTOR, OutdoorReflectionVertex,
        TERRAIN_FEATURE_REFLECTIVE_MATERIAL, TerrainPass, TerrainTriangleSubmission,
        project_outdoor_reflection_vertex, reflection_texture_cell, submit_outdoor_grid,
        terrain_material_blocks_shadow, terrain_row_anchor_order,
    },
    world::mana::{
        MANA_CARRIER_BASE_TMAP, MANA_CARRIER_LOGICAL_HEIGHT, MANA_CARRIER_RENDER_INDEX,
        MANA_SPHERE_NEUTRAL_BASE_TMAP, MANA_SPHERE_NEUTRAL_RENDER_BASE,
        MANA_SPHERE_PLAYER_ONE_BASE_TMAP, MANA_SPHERE_PLAYER_ONE_RENDER_BASE, ManaCarrier,
        ManaSphere,
    },
};

pub use sim_indexed_postprocess::{LEVEL1_VIEW_HEIGHT, LEVEL1_VIEW_PIXELS, LEVEL1_VIEW_WIDTH};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1TerrainFrameCamera {
    pub render_x: u16,
    pub render_y: u16,
    pub eye_z: i32,
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub fov: i16,
    pub source_turn: i32,
    pub reflections: bool,
}

#[must_use]
pub fn level1_projection(camera: Level1TerrainFrameCamera) -> OutdoorProjection {
    let diagonal_squared =
        (LEVEL1_VIEW_WIDTH * LEVEL1_VIEW_WIDTH + LEVEL1_VIEW_HEIGHT * LEVEL1_VIEW_HEIGHT) as u32;
    let diagonal = legacy_sqrt(diagonal_squared) as i32;
    OutdoorProjection {
        scale: 7_i32
            .wrapping_mul(diagonal)
            .wrapping_mul(i32::from(camera.fov))
            >> 11,
        pitch_offset: i32::from(camera.pitch).wrapping_mul(LEVEL1_VIEW_WIDTH as i32) >> 8,
        roll: camera.roll,
        center_x: LEVEL1_VIEW_WIDTH as i32 / 2,
        center_y: LEVEL1_VIEW_HEIGHT as i32 / 2,
        viewport_width: LEVEL1_VIEW_WIDTH as i32,
        viewport_height: LEVEL1_VIEW_HEIGHT as i32,
    }
}

/// Source screen-size setting 16..40 mapped into the fixed indexed target.
pub(crate) fn source_viewport(size: u8) -> Option<crate::classic_hd::ClassicHdViewport> {
    if !(16..=40).contains(&size) { return None; }
    let size = u32::from(size);
    Some(crate::classic_hd::ClassicHdViewport {
        x: LEVEL1_VIEW_WIDTH as u32 * (40 - size) / 80,
        y: LEVEL1_VIEW_HEIGHT as u32 * (40 - size) / 80,
        width: LEVEL1_VIEW_WIDTH as u32 * size / 40,
        height: LEVEL1_VIEW_HEIGHT as u32 * size / 40,
    })
}

/// DrawWorld projects at the selected rectangle's actual diagonal and pitch.
pub(crate) fn source_viewport_projection(
    camera: Level1TerrainFrameCamera,
    viewport: crate::classic_hd::ClassicHdViewport,
) -> OutdoorProjection {
    let width = viewport.width as i32;
    let height = viewport.height as i32;
    let diagonal = legacy_sqrt((width * width + height * height) as u32) as i32;
    OutdoorProjection {
        scale: 7_i32.wrapping_mul(diagonal).wrapping_mul(i32::from(camera.fov)) >> 11,
        pitch_offset: i32::from(camera.pitch).wrapping_mul(width) >> 8,
        roll: camera.roll,
        center_x: viewport.x as i32 + width / 2,
        center_y: viewport.y as i32 + height / 2,
        // Sprite projection writes to the full backing; actual source clip
        // bounds are carried separately by SourceWorldSprites.
        viewport_width: LEVEL1_VIEW_WIDTH as i32,
        viewport_height: LEVEL1_VIEW_HEIGHT as i32,
    }
}

#[cfg(all(test, feature = "mc2"))]
#[path = "terrain_frame_tests.rs"]
mod tests;
