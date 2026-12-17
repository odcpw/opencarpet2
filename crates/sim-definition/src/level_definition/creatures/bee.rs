use serde::{Deserialize, Serialize};

/// Bee constructor, flying motion, target selection and contact attack rules.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BeeClassProperties {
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
    pub collision_half_width: i16,
    pub collision_half_height: i16,
    pub collision_vertical_offset: i16,
    pub behavior_flags: u8,
}

/// `sub_4B590` and descriptor 73 in the pinned MC2 source.
pub const BEE_CLASS_PROPERTIES: BeeClassProperties = BeeClassProperties {
    max_life: 3000,
    initial_mana: 1500,
    minimum_speed: 64,
    maximum_speed: 30,
    initial_speed: 32,
    attack_damage: 200,
    scan_period: 30,
    target_range: 5120,
    target_half_angle: 682,
    turn_limit: 113,
    turn_response: 17,
    ground_clearance: 51,
    descent: -32,
    maximum_slope: 20,
    collision_half_width: 128,
    collision_half_height: 128,
    // Particle 3 keeps rotSpeed_8 / 2 after SetEntityShiftRot replaces the other axes.
    collision_vertical_offset: 75,
    behavior_flags: 1,
};
