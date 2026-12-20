use serde::{Deserialize, Serialize};

/// Stance-changing ground creature construction and combat rules.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature17ClassProperties {
    /// Constructor mana is derived from this value by source SetEvent144.
    /// A later authored health override does not change that mana.
    pub max_life: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    /// Initializes the current actor subspell consumed by melee contact.
    pub constructor_subspell: u16,
    pub projectile_damage: u16,
    pub source_scan_period: u8,
    pub target_range: u32,
    pub target_half_angle: i16,
    /// Descriptor subtype, the source58350 turn clamp.
    pub turn_limit: i16,
    /// Descriptor word4, ignored by source58350.
    pub turn_response: i16,
    /// Descriptor subtype, the source58350 turn clamp.
    pub stance_turn_limit: i16,
    /// Descriptor word4, ignored by source58350.
    pub stance_turn_response: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub stance_descent: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
    pub behavior_flags: u8,
    pub melee_range: u32,
    pub projectile_min_range: u32,
    pub strike_duration: i32,
    pub strike_vertical_step: i16,
    pub strike_speed_decay: i16,
}

/// Pinned sub_4C460 and descriptors85/87.
pub const CREATURE17_CLASS_PROPERTIES: Creature17ClassProperties = Creature17ClassProperties {
    max_life: 10_000,
    minimum_speed: 68,
    maximum_speed: 20,
    constructor_subspell: 350,
    projectile_damage: 780,
    source_scan_period: 20,
    target_range: 3840,
    target_half_angle: 512,
    turn_limit: 45,
    turn_response: 5,
    stance_turn_limit: 1024,
    stance_turn_response: 5,
    ground_clearance: 0,
    descent: -128,
    stance_descent: 0,
    maximum_slope: 20,
    terrain_mask: 0xfff0_80fe,
    collision_half_width: 128,
    collision_half_height: 128,
    behavior_flags: 1,
    melee_range: 768,
    projectile_min_range: 1792,
    strike_duration: 18,
    strike_vertical_step: 192,
    strike_speed_decay: 8,
};
