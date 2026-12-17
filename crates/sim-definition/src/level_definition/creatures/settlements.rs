use serde::{Deserialize, Serialize};

/// Shared settlement ground rules, consumed by the population constructor
/// and its movement, household and damage callbacks.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SettlementClassProperties {
    pub max_life: i32,
    pub mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub scan_period: u8,
    pub target_range: u16,
    pub separation_radius: i16,
    pub turn_limit: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub terrain_mask: u32,
    pub maximum_slope: i32,
    pub behavior_flags: u8,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
}

pub const VILLAGER_CLASS_PROPERTIES: SettlementClassProperties = SettlementClassProperties {
    max_life: 1000,
    mana: 0,
    minimum_speed: 54,
    maximum_speed: 18,
    scan_period: 40,
    target_range: 3584,
    separation_radius: 512,
    turn_limit: 22,
    ground_clearance: 0,
    descent: -256,
    terrain_mask: 0xffff_fefe,
    maximum_slope: 15,
    behavior_flags: 9,
    collision_half_width: 128,
    collision_half_height: 128,
};

pub const TRADER_CLASS_PROPERTIES: SettlementClassProperties = VILLAGER_CLASS_PROPERTIES;
pub const BUILDER_CLASS_PROPERTIES: SettlementClassProperties = SettlementClassProperties {
    maximum_speed: 24,
    ..VILLAGER_CLASS_PROPERTIES
};
