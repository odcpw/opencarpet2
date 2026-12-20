//! MC2 pickups source behavior and parameters.

pub const EXPERIENCE_SCROLL_RENDER_INDEX: u16 = 280;
pub const EXPERIENCE_SCROLL_BASE_TMAP: u16 = 259;
pub const EXPERIENCE_SCROLL_RENDER_MODE: u8 = 1;
pub const EXPERIENCE_SCROLL_LOGICAL_HEIGHT: u16 = 75;
pub const EXPERIENCE_SCROLL_COLLISION_HALF_WIDTH: i16 = 768;
pub const EXPERIENCE_SCROLL_COLLISION_VERTICAL_OFFSET: i16 = 37;
pub const EXPERIENCE_SCROLL_COLLISION_HALF_HEIGHT: i16 = 1_280;
pub const EXPERIENCE_SCROLL_SOUND: u16 = 63;
pub const EXPERIENCE_SCROLL_AWARD: i32 = 4;
pub const ABILITY_IMPROVED_SOUND: u16 = 61;
pub const OBJECTIVE_ANNOUNCEMENT_SOUND: u16 = 61;
pub const ABILITY_IMPROVED_TEMPLATE_SELECTOR: u16 = 159;
pub const ABILITY_IMPROVED_NAME_SELECTOR_BASE: u16 = 160;
pub const ABILITY_IMPROVED_NOTIFICATION_STATE: u8 = 5;
pub const ABILITY_IMPROVED_NOTIFICATION_TIMER: i16 = 200;
pub const SPELL_JAR_RENDER_INDEX: u16 = 77;
pub const SPELL_JAR_BASE_TMAP: u16 = 59;
pub const SPELL_JAR_RENDER_MODE: u8 = 1;
pub const SPELL_JAR_LOGICAL_HEIGHT: u16 = 150;
pub(crate) const SPELL_PICKUP_CLASS: u8 = 15;
pub(crate) const SPELL_FAMILY_COUNT: usize = 4;
pub(crate) const SPELL_WORLD_PICKUP_ACTIONS: [u8; SPELL_FAMILY_COUNT] = [1, 4, 7, 10];
pub(crate) const SPELL_RESPAWNING_PICKUP_ACTIONS: [u8; SPELL_FAMILY_COUNT] = [2, 5, 8, 11];
pub(crate) const SPELL_HOLDER_ACTIONS: [u8; SPELL_FAMILY_COUNT] = [0, 3, 6, 9];
pub(crate) const SPELL_JAR_REWARD_CLASS: u8 = sim_definition::adapter::REWARD_JAR_SOURCE_BINDING.class;

/// Level 1's reachable class-10/action-98 parent model at the pinned source commit.
pub const SPELL_JAR_REWARD_MODEL: u8 = sim_definition::adapter::REWARD_JAR_SOURCE_BINDING.model;
pub(crate) const SPELL_JAR_REWARD_ACTION: u8 = sim_definition::adapter::REWARD_JAR_SOURCE_BINDING.action;
pub(crate) const SPELL_JAR_REWARD_SPHERE_COUNT: usize = 3;
pub(crate) const SPELL_JAR_REWARD_MIN_SPEED: i16 = 64;
pub(crate) const SPELL_JAR_REWARD_MAX_SPEED: i16 = 768;
pub(crate) const SPELL_JAR_REWARD_VERTICAL_BASE: u16 = 128;
pub(crate) const SPELL_JAR_REWARD_GROUND_CLEARANCE: i16 = 96;
pub(crate) const SPELL_JAR_REWARD_SPHERE_LIFE: i32 = 140;
pub(crate) const SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT: usize = 26;

/// Pinned owned `SPELLS.DAT`, 80-byte records, third subspell `xpos1_E`
/// at record + 66. `sub_32CF0` visits these original spell indices in order.
pub(crate) const SPELL_JAR_REWARD_THIRD_SUBSPELL_XPOS: [i32; SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT] = {
    let mut values = [0; SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT];
    let mut family = 0;
    while family < SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT {
        values[family] = crate::level_definition::SPELL_TIER_THRESHOLDS[family][2];
        family += 1;
    }
    values
};

pub(crate) const SPELL_JAR_REWARD_EXPERIENCE: [i32; SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT] =
    spell_jar_reward_experience_sequence(SPELL_JAR_REWARD_THIRD_SUBSPELL_XPOS);

/// Compressed Level 1 family -> original `SPELLS.DAT` family.
pub(crate) const SPELL_JAR_REWARD_SOURCE_FAMILY_BY_LEVEL1_FAMILY: [u8; SPELL_FAMILY_COUNT] =
    [0, 1, 16, 3];

pub(crate) const fn spell_jar_reward_experience(tier_two_threshold: i32) -> i32 {
    let sign = tier_two_threshold >> 31;
    (tier_two_threshold - (sign << 9) + sign) >> 9
}

pub(crate) const fn spell_jar_reward_experience_sequence(
    source: [i32; SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT],
) -> [i32; SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT] {
    let mut result = [0; SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT];
    let mut index = 0;
    while index < SPELL_JAR_REWARD_SOURCE_FAMILY_COUNT {
        result[index] = spell_jar_reward_experience(source[index]);
        index += 1;
    }
    result
}
