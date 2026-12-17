use serde::{Deserialize, Serialize};

/// Mana-draining creature construction, contact and held-spell theft.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature26ClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub initial_speed: i16,
    pub attack_damage: u16,
    pub scan_period: u8,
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
    pub mana_drain_bonus: i32,
    pub theft_cadence_mask: u8,
    pub theft_range: u32,
    pub theft_rng_modulus: u16,
    pub right_hand_roll: u16,
    pub left_hand_roll: u16,
}

/// Pinned sub_4CF00, descriptor99 and sub_28FF0.
pub const CREATURE26_CLASS_PROPERTIES: Creature26ClassProperties = Creature26ClassProperties {
    max_life: 4400,
    initial_mana: 2200,
    minimum_speed: 25,
    maximum_speed: 25,
    initial_speed: 25,
    attack_damage: 300,
    scan_period: 40,
    target_range: 3584,
    target_half_angle: 1991,
    turn_limit: 91,
    turn_response: 5,
    ground_clearance: 0,
    descent: -256,
    maximum_slope: 20,
    terrain_mask: 0xfff0_80fe,
    collision_half_width: 256,
    collision_half_height: 384,
    behavior_flags: 1,
    mana_drain_bonus: 14,
    theft_cadence_mask: 3,
    theft_range: 2048,
    theft_rng_modulus: 63,
    right_hand_roll: 4,
    left_hand_roll: 5,
};
