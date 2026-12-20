use serde::{Deserialize, Serialize};

/// Flying mana predator construction, Lightning attack and victim lift.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Creature23ClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub initial_speed: i16,
    pub turn_limit: i16,
    pub ground_clearance: i16,
    pub descent: i16,
    pub maximum_slope: i32,
    pub terrain_mask: u32,
    pub behavior_flags: u8,
    pub constructor_subspell: u16,
    pub lightning_damage: i32,
    pub scan_period: u8,
    pub target_range: u32,
    pub target_half_angle: i16,
    pub maximum_lift: i16,
    pub lift_step: i16,
    pub approach_range: u16,
    /// Initial nearest-sphere distance sentinel; the source has no range cap.
    pub mana_sphere_range: u32,
    pub vulnerable_target_range: u32,
    pub lift_spacing: i16,
    pub lift_tolerance: i16,
    pub collision_spacing: i16,
}

/// Pinned source sub_4CBF0, descriptor91 and sub_27B20/sub_27C10.
pub const CREATURE23_CLASS_PROPERTIES: Creature23ClassProperties = Creature23ClassProperties {
    max_life: 10000,
    initial_mana: 100,
    minimum_speed: 24,
    maximum_speed: 14,
    initial_speed: 24,
    turn_limit: 256,
    ground_clearance: 0,
    descent: 0,
    maximum_slope: 20,
    terrain_mask: u32::MAX,
    behavior_flags: 5,
    constructor_subspell: 500,
    lightning_damage: 4000,
    scan_period: 3,
    target_range: 3072,
    target_half_angle: 682,
    maximum_lift: 8192,
    lift_step: 32,
    approach_range: 768,
    mana_sphere_range: u32::MAX,
    vulnerable_target_range: 3584,
    lift_spacing: 640,
    lift_tolerance: 64,
    collision_spacing: 512,
};
