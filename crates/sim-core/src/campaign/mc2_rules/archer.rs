//! MC2 archer source behavior and parameters.

use crate::Position;

pub const ARCHER_MODEL: u8 = crate::native_world::creatures::archer::ARCHER_MODEL;
pub const ARCHER_ACTION: u8 = crate::native_world::creatures::archer::ARCHER_ACTION;
pub const ARCHER_LIFE: i32 = crate::level_definition::ARCHER_CLASS_PROPERTIES.max_life;
pub const ARCHER_MIN_SPEED: i16 = crate::level_definition::ARCHER_CLASS_PROPERTIES.minimum_speed;
pub const ARCHER_DECISION_CADENCE: u8 = crate::level_definition::ARCHER_CLASS_PROPERTIES.scan_period;
pub const ARCHER_ACQUISITION_CADENCE: u8 = 120;
pub const ARCHER_RANGE: u32 = crate::level_definition::ARCHER_CLASS_PROPERTIES.target_range;
pub const ARCHER_VIEW_HALF_ANGLE: i16 = crate::level_definition::ARCHER_CLASS_PROPERTIES.target_half_angle;
pub const ARCHER_TURN_LIMIT: i16 = crate::level_definition::ARCHER_CLASS_PROPERTIES.turn_limit;
pub const ARCHER_TERRAIN_MASK: u32 = crate::level_definition::ARCHER_CLASS_PROPERTIES.terrain_mask;
pub const ARCHER_MAX_TILE_SLOPE: i32 = crate::level_definition::ARCHER_CLASS_PROPERTIES.maximum_slope;
pub const ARCHER_RENDER_INDEX: u16 = 0;
pub const ARCHER_BASE_TMAP: u16 = 8;
pub const ARCHER_RENDER_MODE: u8 = 20;
pub const ARCHER_LOGICAL_HEIGHT: u16 = 250;
pub const ARCHER_ATTACK_RENDER_INDEX_A: u16 = 1;
pub const ARCHER_ATTACK_BASE_TMAP_A: u16 = 11;

pub const ARCHER_ATTACK_BASE_TMAP_B: u16 = 121;

pub const ARCHER_ARROW_SPEED: i16 = 384;
pub const ARCHER_ARROW_LIFETIME_TICKS: i16 = 5_120 / ARCHER_ARROW_SPEED;
pub const ARCHER_ARROW_PAYLOAD: i32 = crate::level_definition::ARCHER_CLASS_PROPERTIES.arrow_damage as i32;
pub const ARCHER_ARROW_RENDER_INDEX: u16 = 195;
pub const ARCHER_ARROW_BASE_TMAP: u16 = 105;
pub const ARCHER_ARROW_RENDER_MODE: u8 = 19;
pub const ARCHER_ARROW_LOGICAL_HEIGHT: u16 = 60;
pub const ARCHER_ARROW_PROJECTILE_CLASS: u8 = 9;
pub const ARCHER_ARROW_PROJECTILE_MODEL: u8 = 13;
pub(crate) const ARCHER_COLLISION_HALF_WIDTH: i16 = crate::level_definition::ARCHER_CLASS_PROPERTIES.collision_half_width;
pub(crate) const ARCHER_COLLISION_VERTICAL_OFFSET: i16 =
    crate::native_world::creatures::archer::ARCHER_COLLISION_VERTICAL_OFFSET;
pub(crate) const ARCHER_COLLISION_HALF_HEIGHT: i16 = crate::level_definition::ARCHER_CLASS_PROPERTIES.collision_half_height;
pub(crate) const ARCHER_ARROW_COLLISION_HALF_WIDTH: i16 = 0;
pub(crate) const ARCHER_ARROW_COLLISION_VERTICAL_OFFSET: i16 = 30;
pub(crate) const ARCHER_ARROW_COLLISION_HALF_HEIGHT: i16 = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArcherArrowProjectile {
    pub id: u32,
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub target_entity_index: u16,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    pub life_ticks: i16,
    pub payload: i32,
    pub sound_initialized: bool,
    pub active: bool,
}

pub use crate::native_world::creatures::archer::{ARCHER_ATTACK_RENDER_INDEX_B, ARCHER_ATTACK_LOGICAL_HEIGHT_B};
