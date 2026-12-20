//! MC2 effects source behavior and parameters.

use crate::Position;
use crate::dynamic_lighting::DYNAMIC_LIGHT_CAPACITY;

pub const WATER_SPLASH_MODEL: u8 = 5;
pub const WATER_SPLASH_RENDER_INDEX: u16 = 244;
pub const WATER_SPLASH_BASE_TMAP: u16 = 186;

/// Runtime mode is copied from TMAP 186's `02 0b` header by `sub_71410`.
pub const WATER_SPLASH_RENDER_MODE: u8 = 11;
pub const WATER_SPLASH_LOGICAL_HEIGHT: u16 = 300;
pub const WATER_SPLASH_SOUND: u16 = 27;
pub(crate) const AUTHORED_FIRE_RENDER_INDEX: u16 = 41;
pub(crate) const AUTHORED_FIRE_ANIMATION_LIMIT: i8 = 1;
pub(crate) const AUTHORED_FIRE_PARTICLE_YAW: i16 = 125;
pub(crate) const AUTHORED_FIRE_PARTICLE_PITCH: i16 = 132;
pub const DEATH_BURST_CLASS: u8 = 10;
pub const DEATH_BURST_MODEL: u8 = 1;
pub const DEATH_BURST_ACTION: u8 = 1;
pub const GROUND_FIRE_MODEL: u8 = crate::world::effects::source_model(
    crate::level_definition::EffectKind::GroundFire,
);
pub const GROUND_FIRE_ACTION: u8 = 6;
pub const GROUND_FIRE_DAMAGE: i32 = sim_definition::adapter::mc2_effect_definition(
    crate::level_definition::EffectKind::GroundFire,
).damage() as i32;
pub const GROUND_FIRE_CONSTRUCTOR_LIFE: i16 = sim_definition::adapter::mc2_effect_definition(
    crate::level_definition::EffectKind::GroundFire,
).lifetime_base() as i16;
pub const GROUND_FIRE_MIN_TREE_LIFE: i16 = 130;
pub const GROUND_FIRE_TREE_LIFE_RANGE: u16 = 60;

pub(crate) fn burning_tree_life(rng: u16) -> i16 {
    GROUND_FIRE_MIN_TREE_LIFE + (rng % GROUND_FIRE_TREE_LIFE_RANGE) as i16
}

pub const GROUND_FIRE_FIRST_RENDER_INDEX: u16 = 228;
pub const GROUND_FIRE_LAST_RENDER_INDEX: u16 = 235;
pub const GROUND_FIRE_BASE_TMAP: u16 = 77;
pub const GROUND_FIRE_RENDER_MODE: u8 = 1;
pub const GROUND_FIRE_LOGICAL_HEIGHTS: [u16; 8] = [50, 150, 300, 450, 600, 700, 800, 950];
pub const GROUND_FIRE_PRESENTATION_SPEEDS: [u16; 8] = [47, 143, 286, 429, 572, 668, 763, 906];
pub const GROUND_FIRE_PRESENTATION_BYTE_11: [i8; 8] = [-1, 1, 1, 1, 1, 1, 1, 1];
pub const GROUND_FIRE_COLLISION_HALF_WIDTH: i16 = 272;
pub const GROUND_FIRE_COLLISION_VERTICAL_OFFSET: i16 = 0;
pub const GROUND_FIRE_COLLISION_HALF_HEIGHT: i16 = 1_536;
pub const GROUND_FIRE_DYNAMIC_LIGHT_RADIUS: u8 = 80;
pub const GROUND_FIRE_DYNAMIC_LIGHT_KIND: u8 = 11;
pub const SOURCE_DYNAMIC_LIGHT_FLAG: u32 = 0x0008_0000;
pub const SOURCE_DYNAMIC_LIGHT_CAPACITY: usize = DYNAMIC_LIGHT_CAPACITY;

#[must_use]
pub const fn ground_fire_presentation(phase: u32) -> (u16, u16) {
    let phase = if phase > 7 { 7 } else { phase } as usize;
    (
        GROUND_FIRE_FIRST_RENDER_INDEX + phase as u16,
        GROUND_FIRE_LOGICAL_HEIGHTS[phase],
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeathBurst {
    pub source_entity_index: u16,
    pub parent_entity_index: u16,
    pub position: Position,
    pub max_life: i32,
    pub life_ticks: i16,
    pub subspell_index: u16,
    pub control_flags: u32,
    pub active: bool,
}
