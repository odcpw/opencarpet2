use serde::{Deserialize, Serialize};

/// Linked creature construction, growth, terrain following and body geometry.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature22ClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub default_length: i8,
    pub maximum_length: i8,
    pub growth_period: u16,
    pub mana_growth: i32,
    pub mana_growth_limit: i32,
    pub ground_clearance: i16,
    pub descent: i16,
    pub climb_step: i16,
    pub steep_climb_step: i16,
    pub climb_hold: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    /// Descriptor subtype, the source58350 turn clamp.
    pub turn_limit: i16,
    /// Descriptor word4, ignored by source58350.
    pub turn_response: i16,
    pub scan_period: u8,
    pub minimum_rotation: i16,
    pub maximum_rotation: i16,
    pub shrink_delay: i32,
    pub scale_per_mille: i32,
}

/// `sub_4CA00`, descriptor 90 and the `sub_26FF0`/`sub_27xxx` family.
pub const CREATURE22_CLASS_PROPERTIES: Creature22ClassProperties = Creature22ClassProperties {
    max_life: 2000,
    initial_mana: 1000,
    minimum_speed: 128,
    maximum_speed: 16,
    default_length: 15,
    maximum_length: 15,
    growth_period: 1024,
    mana_growth: 1000,
    mana_growth_limit: 50000,
    ground_clearance: 384,
    descent: 2,
    climb_step: 64,
    steep_climb_step: 256,
    climb_hold: 64,
    maximum_slope: 50,
    terrain_mask: 0xffff_ffff,
    turn_limit: 256,
    turn_response: 5,
    scan_period: 20,
    minimum_rotation: 11,
    maximum_rotation: 227,
    shrink_delay: 128,
    scale_per_mille: 550,
};
