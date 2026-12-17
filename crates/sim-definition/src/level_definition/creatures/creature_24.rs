use serde::{Deserialize, Serialize};

/// Cave creature movement, target acquisition and melee rules.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature24ClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub attack_damage: u16,
    pub melee_range: u32,
    pub scan_period: u8,
    /// The target scan has its own cadence, independent of the descriptor.
    pub targeting_scan_period: u8,
    pub target_range: u32,
    pub target_half_angle: i16,
    /// Descriptor subtype, the source58350 turn clamp.
    pub turn_limit: i16,
    /// Descriptor word4, ignored by source58350.
    pub turn_response: i16,
    /// Descriptor subtype, the source58350 turn clamp.
    pub pursuit_turn_limit: i16,
    /// Descriptor word4, ignored by source58350.
    pub pursuit_turn_response: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
    pub collision_vertical_offset: i16,
    pub behavior_flags: u8,
}

/// `sub_4CCF0`, descriptor 102, `sub_28690` and melee helper `sub_1CF20`.
pub const CREATURE24_CLASS_PROPERTIES: Creature24ClassProperties = Creature24ClassProperties {
    max_life: 16000,
    initial_mana: 8000,
    minimum_speed: 80,
    maximum_speed: 24,
    attack_damage: 1500,
    melee_range: 1536,
    scan_period: 8,
    targeting_scan_period: 16,
    target_range: 3072,
    target_half_angle: 853,
    turn_limit: 170,
    turn_response: 5,
    pursuit_turn_limit: 22,
    pursuit_turn_response: 5,
    ground_clearance: 0,
    descent: -256,
    maximum_slope: 20,
    terrain_mask: 0xfff0_80fe,
    collision_half_width: 256,
    collision_half_height: 640,
    // Both retail Cave poses (particle 335 and 336) carry rotation speed 450.
    collision_vertical_offset: 225,
    behavior_flags: 7,
};
