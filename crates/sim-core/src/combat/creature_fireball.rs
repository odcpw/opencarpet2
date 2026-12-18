//! Projectile state shared by authored and campaign creatures.
use crate::Position;

pub const FIREFLY_FIREBALL_SPEED: i16 = 384;
pub const FIREFLY_FIREBALL_LIFETIME_TICKS: i16 = 0x2000 / FIREFLY_FIREBALL_SPEED;
pub const FIREFLY_FIREBALL_PITCH_TURN_LIMIT: i16 = 22;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FireflyFireballProjectile {
    pub id: u32,
    /// Authoritative entity slot. `id` remains presentation-only.
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub target_entity_index: u16,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    pub life_ticks: i16,
    pub payload: i32,
    pub active: bool,
}
