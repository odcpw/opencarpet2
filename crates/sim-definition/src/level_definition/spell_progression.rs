//! Original single-player spell experience thresholds from SPELLS.DAT.

// `sub_6DB50` walks the owned SPELLS.DAT rows in family order.  These are the
// two progression thresholds used by the Level 2 scroll callback; the first
// row is the reset level and the following rows are the tier-1/tier-2
// `xpos1_E` values from SPELLS.DAT.
pub const SPELL_TIER_THRESHOLDS: [[i32; 3]; 26] = [
    [0, 400, 12_000],
    [0, 600, 4_800],
    [0, 40, 80],
    [0, 400, 1_200],
    [0, 350, 1_050],
    [0, 400, 1_200],
    [0, 400, 1_200],
    [0, 1_000, 2_000],
    [0, 400, 1_200],
    [0, 2_000, 10_000],
    [0, 400, 2_000],
    [0, 330, 990],
    [0, 360, 1_080],
    [
        super::STEAL_MANA_TIERS[0].single_player_experience,
        super::STEAL_MANA_TIERS[1].single_player_experience,
        super::STEAL_MANA_TIERS[2].single_player_experience,
    ],
    [
        super::DUEL_TIERS[0].single_player_experience,
        super::DUEL_TIERS[1].single_player_experience,
        super::DUEL_TIERS[2].single_player_experience,
    ],
    [0, 800, 1_600],
    [0, 1_200, 2_400],
    [0, 1_800, 3_600],
    [0, 2_000, 8_000],
    [
        super::MC2_SOURCE_SUMMON_ARMY_PROPERTIES
            .tier_properties(super::SummonArmyTier::First)
            .single_player_experience,
        super::MC2_SOURCE_SUMMON_ARMY_PROPERTIES
            .tier_properties(super::SummonArmyTier::Second)
            .single_player_experience,
        super::MC2_SOURCE_SUMMON_ARMY_PROPERTIES
            .tier_properties(super::SummonArmyTier::Third)
            .single_player_experience,
    ],
    [
        super::GRAVITY_WELL_TIERS[0].experience_threshold,
        super::GRAVITY_WELL_TIERS[1].experience_threshold,
        super::GRAVITY_WELL_TIERS[2].experience_threshold,
    ],
    [
        super::WHIRLWIND_TIERS[0].experience_threshold,
        super::WHIRLWIND_TIERS[1].experience_threshold,
        super::WHIRLWIND_TIERS[2].experience_threshold,
    ],
    [
        super::late_spells::FOOLS_MANA_PROPERTIES.tiers[0].xpos1,
        super::late_spells::FOOLS_MANA_PROPERTIES.tiers[1].xpos1,
        super::late_spells::FOOLS_MANA_PROPERTIES.tiers[2].xpos1,
    ],
    [
        super::late_spells::MAGIC_MINE_PROPERTIES.tiers[0].xpos1,
        super::late_spells::MAGIC_MINE_PROPERTIES.tiers[1].xpos1,
        super::late_spells::MAGIC_MINE_PROPERTIES.tiers[2].xpos1,
    ],
    [
        super::late_spells::ALLIANCE_PROPERTIES.tiers[0].xpos1,
        super::late_spells::ALLIANCE_PROPERTIES.tiers[1].xpos1,
        super::late_spells::ALLIANCE_PROPERTIES.tiers[2].xpos1,
    ],
    [0, 400, 1_600],
];
