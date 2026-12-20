//! MC2 Speed holder and trail parameters.

pub(crate) use crate::level_definition::{SPEED_SPELL_PROFILES, SpeedSpellProfile};

pub const SPEED_SPELL_FAMILY: u8 = 3;
pub const SPEED_SPELL_MANA_COST: i32 = SPEED_SPELL_PROFILES[0].mana_cost;
pub const SPEED_TIER_THRESHOLDS_SINGLE_PLAYER: [i32; 3] = crate::level_definition::SPELL_TIER_THRESHOLDS[3];
pub const SPEED_SPELL_ACTIVATION_TICKS: u16 = SPEED_SPELL_PROFILES[0].activation_ticks;
pub const SPEED_SPELL_TIER_MULTIPLIER: i16 = SPEED_SPELL_PROFILES[0].selector;

#[cfg(test)]
pub(crate) const SPEED_SOUND_LATCH_FLAG: u32 = 0x80;
pub(crate) const SPEED_SPELL_MAX_TIER: i8 = 2;
pub const SPEED_TRAIL_CLASS: u8 = 10;
pub const SPEED_TRAIL_MODEL: u8 = 2;
pub const SPEED_TRAIL_ACTION: u8 = 2;
pub const SPEED_TRAIL_LIFE: i16 = 32;
pub const SPEED_PICKUP_SOUND: u16 = 18;

pub(crate) fn speed_spell_profile(tier: i8) -> SpeedSpellProfile {
    let index = usize::try_from(tier.clamp(0, SPEED_SPELL_MAX_TIER))
        .expect("clamped Speed tier is nonnegative");
    SPEED_SPELL_PROFILES[index]
}
