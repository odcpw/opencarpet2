//! MC2 exit source behavior and parameters.

pub use crate::world::portals::{EXIT_ACCELERATION_SOUND, EXIT_SWITCH_SOUND};
pub(crate) use crate::world::portals::{
    EXIT_PALETTE_BLACK_REQUEST, EXIT_PALETTE_ENTRY_FLASH_REQUEST, EXIT_PALETTE_NONE, EXIT_PLAYER_ACTION,
};

pub const EXIT_TARGET_RENDER_INDEX: u16 = 338;
pub const EXIT_TARGET_BASE_TMAP: u16 = 461;

/// Runtime mode is copied from TMAP 461's `02 00` header by `sub_71410`.
pub const EXIT_TARGET_RENDER_MODE: u8 = 0;
pub const EXIT_TARGET_LOGICAL_HEIGHT: u16 = 700;
pub const EXIT_TARGET_COLLISION_HALF_WIDTH: i16 = 266;
pub const EXIT_TARGET_COLLISION_VERTICAL_OFFSET: i16 = 350;
pub const EXIT_TARGET_COLLISION_HALF_HEIGHT: i16 = 350;
pub(crate) const EXIT_TARGET_CLASS: u8 = 14;
pub(crate) const EXIT_TARGET_MODEL_PRIMARY: u8 = 3;
pub(crate) const EXIT_TARGET_MODEL_ALTERNATE: u8 = 4;
pub(crate) const EXIT_PALETTE_FADE_BACK: u8 = 1;
pub(crate) const EXIT_PALETTE_FADE_TO_BLACK: u8 = 10;
pub(crate) const EXIT_PALETTE_EFFECT_NONE: u8 = 0;
pub(crate) const EXIT_PALETTE_EFFECT_ENTRY_FLASH: u8 = 1;
pub(crate) const EXIT_PALETTE_EFFECT_BLACK: u8 = 2;
pub(crate) const EXIT_MOVEMENT_NOT_ATTEMPTED: u8 = crate::world::portals::ExitMovementResolution::NotAttempted as u8;
pub(crate) const EXIT_MOVEMENT_ACCEPTED: u8 = crate::world::portals::ExitMovementResolution::Accepted as u8;
pub(crate) const EXIT_MOVEMENT_REDIRECTED: u8 = crate::world::portals::ExitMovementResolution::Redirected as u8;
pub(crate) const EXIT_MOVEMENT_REJECTED: u8 = crate::world::portals::ExitMovementResolution::Rejected as u8;
