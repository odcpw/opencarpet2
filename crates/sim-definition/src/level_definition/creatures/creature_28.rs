use serde::{Deserialize, Serialize};

/// Amphibious creature construction, acquisition and its two body forms.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature28ClassProperties {
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub initial_speed: i16,
    pub maximum_life: i32,
    pub initial_mana: i32,
    pub attack_damage: u16,
    pub target_radius: u32,
    pub target_half_angle: i16,
    pub scan_period: u8,
    pub melee_radius: u32,
    pub turn_limit: i16,
    pub recovery_turn_limit: i16,
    pub turn_response: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    pub behavior_flags: u8,
    pub idle_half_width: i16,
    pub idle_half_height: i16,
    pub attack_half_width: i16,
    pub attack_half_height: i16,
}

/// Pinned sub_4D1D0, descriptors93/94 and sub_2B860.
pub const CREATURE28_CLASS_PROPERTIES: Creature28ClassProperties = Creature28ClassProperties {
    minimum_speed: 120,
    maximum_speed: 64,
    initial_speed: 92,
    maximum_life: 8000,
    initial_mana: 4000,
    attack_damage: 2000,
    target_radius: 4096,
    target_half_angle: 682,
    scan_period: 16,
    melee_radius: 768,
    turn_limit: 113,
    recovery_turn_limit: 256,
    turn_response: 5,
    ground_clearance: 0,
    descent: -256,
    maximum_slope: 20,
    terrain_mask: 1,
    behavior_flags: 5,
    idle_half_width: 85,
    idle_half_height: 42,
    attack_half_width: 384,
    attack_half_height: 768,
};
