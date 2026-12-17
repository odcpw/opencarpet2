use serde::{Deserialize, Serialize};

/// Wyvern construction, terrain following, acquisition and projectile burst.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WyvernClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub attack_damage: u16,
    pub scan_period: u8,
    pub target_range: u32,
    pub target_half_angle: i16,
    pub turn_limit: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
    pub collision_vertical_offset: i16,
    pub behavior_flags: u8,
    pub burst_length: i32,
    pub projectile_payload: u16,
    pub projectile_damage: i32,
}

/// Source sub_4C310, descriptor84 and sub_24510.
pub const WYVERN_CLASS_PROPERTIES: WyvernClassProperties = WyvernClassProperties {
    max_life: 60_000,
    initial_mana: 30_000,
    minimum_speed: 60,
    maximum_speed: 20,
    attack_damage: 500,
    scan_period: 40,
    target_range: 4608,
    target_half_angle: 512,
    turn_limit: 68,
    ground_clearance: 256,
    descent: -8,
    maximum_slope: 70,
    terrain_mask: u32::MAX,
    collision_half_width: 128,
    collision_half_height: 128,
    collision_vertical_offset: 937,
    behavior_flags: 0x11,
    burst_length: 15,
    projectile_payload: 1600,
    projectile_damage: 50_000,
};
