use serde::{Deserialize, Serialize};

/// Ground creature construction, movement and five-shot fan.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature18ClassProperties {
    pub max_life: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub constructor_subspell: u16,
    pub projectile_damage: u16,
    pub source_scan_period: u8,
    pub target_range: u32,
    pub target_half_angle: i16,
    /// Descriptor subtype, the source58350 turn clamp.
    pub turn_limit: i16,
    /// Descriptor word4, ignored by source58350.
    pub turn_response: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
    pub behavior_flags: u8,
    pub fan_yaw_offsets: [i16; 5],
    pub fan_lift: i16,
}

/// Pinned sub_4C590, descriptor86 and sub_1D460.
pub const CREATURE18_CLASS_PROPERTIES: Creature18ClassProperties = Creature18ClassProperties {
    max_life: 36_000,
    minimum_speed: 10,
    maximum_speed: 6,
    constructor_subspell: 500,
    projectile_damage: 800,
    source_scan_period: 4,
    target_range: 6400,
    target_half_angle: 512,
    turn_limit: 22,
    turn_response: 5,
    ground_clearance: 0,
    descent: -128,
    maximum_slope: 20,
    terrain_mask: 0xfff0_80fe,
    collision_half_width: 512,
    collision_half_height: 512,
    behavior_flags: 7,
    fan_yaw_offsets: [-226, -113, 0, 113, 226],
    fan_lift: 200,
};
