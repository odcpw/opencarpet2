//! Retail holder rows for the support and Cave In spells.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpellHolderTier {
    pub power: u16,
    pub activation_ticks: u16,
    pub mana_cost: i32,
    pub castle_mana_required: i32,
}

const fn tier(power: u16, ticks: u16, cost: i32, castle: i32) -> SpellHolderTier {
    SpellHolderTier {
        power,
        activation_ticks: ticks,
        mana_cost: cost,
        castle_mana_required: castle,
    }
}

pub const HEAL_TIERS: [SpellHolderTier; 3] = [
    tier(1, 11, 500, 0),
    tier(1, 21, 10_000, 40_000),
    tier(10, 41, 50_000, 160_000),
];

pub const REBOUND_TIERS: [SpellHolderTier; 3] = [
    tier(0, 125, 5_000, 40_000),
    tier(0, 251, 15_000, 80_000),
    tier(0, 125, 25_000, 160_000),
];

pub const TELEPORT_TIERS: [SpellHolderTier; 3] = [
    tier(0, 11, 5_000, 5_000),
    tier(0, 11, 20_000, 40_000),
    tier(0, 11, 40_000, 60_000),
];

pub const CAVE_IN_TIERS: [SpellHolderTier; 3] = [
    tier(100, 31, 11_000, 100_000),
    tier(480, 41, 13_000, 150_000),
    tier(1_200, 51, 26_000, 250_000),
];
