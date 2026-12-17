use serde::{Deserialize, Serialize};

/// Properties of the Castle's ground defender. Source parameter and asset
/// identities remain in the MC2 adapter; the behavior owner consumes these.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CastleDefenderClassProperties {
    pub max_life: u32,
    pub mana: i32,
    pub max_mana: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub attack_damage: u16,
    pub arrow_damage: u16,
    pub scan_period: u8,
    pub target_range: u32,
    pub target_half_angle: i16,
    pub turn_limit: i16,
    pub descent: i16,
    pub terrain_mask: u32,
    pub maximum_slope: i32,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
}

pub const CASTLE_DEFENDER_CLASS_PROPERTIES: CastleDefenderClassProperties =
    CastleDefenderClassProperties {
        max_life: 1000,
        mana: 0,
        max_mana: 0,
        minimum_speed: 30,
        maximum_speed: 0,
        attack_damage: 500,
        arrow_damage: 100,
        scan_period: 15,
        target_range: 3840,
        target_half_angle: 512,
        turn_limit: 22,
        descent: -256,
        terrain_mask: 0x20000,
        maximum_slope: 20,
        collision_half_width: 128,
        collision_half_height: 128,
    };
