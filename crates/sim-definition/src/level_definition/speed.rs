//! Original Speed tier values from the retail SPELLS table.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeedSpellProfile {
    pub tier: i8,
    /// First pulse multiplies flight speed by this value plus one.
    pub selector: i16,
    pub mana_cost: i32,
    pub max_mana_requirement: i32,
    pub activation_ticks: u16,
}

pub const SPEED_SPELL_PROFILES: [SpeedSpellProfile; 3] = [
    SpeedSpellProfile {
        tier: 0,
        selector: 2,
        mana_cost: 1_000,
        max_mana_requirement: 0,
        activation_ticks: 301,
    },
    SpeedSpellProfile {
        tier: 1,
        selector: 3,
        mana_cost: 2_500,
        max_mana_requirement: 0,
        activation_ticks: 451,
    },
    SpeedSpellProfile {
        tier: 2,
        selector: 4,
        mana_cost: 5_000,
        max_mana_requirement: 20_000,
        activation_ticks: 501,
    },
];

pub const SOURCE_SPEED_MULTIPLIERS: [i32; 3] = [
    SPEED_SPELL_PROFILES[0].selector as i32,
    SPEED_SPELL_PROFILES[1].selector as i32,
    SPEED_SPELL_PROFILES[2].selector as i32,
];
