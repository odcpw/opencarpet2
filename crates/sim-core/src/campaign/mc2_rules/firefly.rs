//! MC2 firefly source behavior and parameters.

use crate::Position;

pub const FIREFLY_MODEL: u8 = crate::native_world::creatures::firefly::FIREFLY_MODEL;
pub const FIREFLY_ROAM_ACTION: u8 = crate::native_world::creatures::firefly::FIREFLY_ROAM_ACTION;
pub const FIREFLY_ATTACK_ACTION: u8 = crate::native_world::creatures::firefly::FIREFLY_ATTACK_ACTION;
pub const FIREFLY_LINKED_ACTION: u8 = crate::native_world::creatures::firefly::FIREFLY_LINKED_ACTION;
pub const FIREFLY_PRE_KILL_ACTION: u8 = crate::native_world::creatures::firefly::FIREFLY_PRE_KILL_ACTION;
pub const FIREFLY_KILL_ACTION: u8 = crate::native_world::creatures::firefly::FIREFLY_KILL_ACTION;
pub const FIREFLY_STAGE_ACTION: u8 = crate::native_world::creatures::firefly::FIREFLY_STAGE_ACTION;
pub const FIREFLY_CONTACT_RANGE: u32 =
    crate::native_world::creatures::firefly::FIREFLY_CHARGE_CONTACT_RANGE;
pub const FIREFLY_STAGE_TARGET: Position = Position {
    x: 242 << 8,
    y: 184 << 8,
    z: 0,
};

pub const FIREFLY_RENDER_INDEX: u16 = crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.particle;
pub const FIREFLY_BASE_TMAP: u16 = 279;
pub const FIREFLY_RENDER_MODE: u8 = 17;
pub const FIREFLY_LOGICAL_HEIGHT: u16 = 200;
pub use crate::combat::creature_fireball::{
    FIREFLY_FIREBALL_LIFETIME_TICKS, FIREFLY_FIREBALL_PITCH_TURN_LIMIT, FIREFLY_FIREBALL_SPEED,
    FireflyFireballProjectile,
};
