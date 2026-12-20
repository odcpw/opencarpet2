//! Reward profiles consume gameplay events, independently of observation encoding.

/// Per-agent reward weights. All profiles receive the same terminal outcome.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RewardProfile {
    #[default]
    AggressiveDuelist,
    CastleRusher,
    CoopWingman,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct RewardEvents {
    pub mana: u16,
    pub castle_stages: u8,
    pub damage: u16,
    pub kills: u8,
    pub healing: u16,
    pub protection: u16,
    pub damage_taken: u16,
    pub deaths: u8,
    pub ticks_alive: u16,
}

impl RewardProfile {
    pub(crate) fn score(self, e: RewardEvents, terminal: f32) -> f32 {
        let [mana, castle, damage, kills, healing, protection] = match self {
            Self::AggressiveDuelist => [0.006, 0.18, 0.018, 1.25, 0.004, 0.005],
            Self::CastleRusher => [0.018, 0.70, 0.008, 0.60, 0.005, 0.007],
            Self::CoopWingman => [0.010, 0.32, 0.012, 0.80, 0.025, 0.018],
        };
        terminal
            + f32::from(e.mana) * mana
            + f32::from(e.castle_stages) * castle
            + f32::from(e.damage) * damage
            + f32::from(e.kills) * kills
            + f32::from(e.healing) * healing
            + f32::from(e.protection) * protection
            - f32::from(e.damage_taken) * 0.010
            - f32::from(e.deaths) * 0.65
            + f32::from(e.ticks_alive) * 0.001
    }
}
