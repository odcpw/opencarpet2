//! Exact renderer-free reconstruction of remc2 `sub_5F660` and its two small
//! state helpers (`sub_5F7B0`, `sub_5F7E0`).

#[cfg(test)]
use crate::MissionAudioSite;
use crate::{FlightEvent, SourceAudioCallTag, mark_source_audio_call};

pub(crate) mod fireball;
pub(crate) mod morph;
pub(crate) mod possession;

const DIRECTION_BITS: u32 = 0x0300;
const POINTER_ACTION_BIT: u32 = 0x0020;
const NOT_ENOUGH_MANA_SOUND: u16 = 29;
const NOT_ENOUGH_MANA_HINT: u16 = 41;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpellCasterState {
    pub entity_index: u16,
    pub model: u8,
    pub mana: i32,
    pub control_flags: u32,
    pub player_color_index: u8,
    /// Player-state byte `0x1BF`; this controls whether activation clears the
    /// source pointer/action bit.
    pub control_mode: u8,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpellActivationHolder {
    pub entity_index: u16,
    pub model: u8,
    /// Signed source field `byte_0x46_70`.
    pub level_gate: i8,
    /// Signed active timer/counter `word_0x2E_46`.
    pub active_value: i16,
    /// Unsigned reset value `word_0x30_48`, copied bit-for-bit into the signed
    /// active field.
    pub activation_value: u16,
    /// Source field `maxMana_0x8C_140`, used here as the activation cost.
    pub mana_cost: i32,
    /// Source field `byte_0x3C_60`, set by the active model-1 path.
    pub action_marker: i8,
}

/// Narrow owner inputs for source directional spell constructors.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ProjectileSpellCastInput {
    pub aim_yaw: i16,
    pub aim_pitch: i16,
    pub auxiliary_byte: u8,
    pub castle_mana: Option<i32>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ProjectileSpellHolderOutcome {
    pub clear_player_aux: Option<u16>,
    /// First successful product; additional linked shots remain in the arena.
    pub projectile: Option<u16>,
}

/// Renderer-free input for one `GetScroll_69DB0` Speed-holder visit.
///
/// The caller owns source-slot scheduling, player lookup, experience, audio,
/// and `NewEvent` allocation. This kernel owns only the ordered scalar writes
/// shared by the sealed Level 1 adapter and descriptor campaign sessions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeedSpellStepInput {
    pub active_value: i16,
    pub activation_value: i16,
    pub holder_phase: u8,
    pub holder_control_flags: u32,
    pub presentation_timer: u16,
    pub parent_valid: bool,
    pub source_gate_passed: bool,
    pub speed_changed: bool,
    pub direction: i16,
    pub minimum_speed: i16,
    pub multiplier: i16,
    pub parent_mana_regen: i32,
    pub mana_cost: i32,
    /// Model-0 players clear the sound latch two active visits after launch;
    /// model-1 players use the source's 64-visit offset.
    pub latch_clear_offset: i16,
}

/// Ordered scalar result from one Speed-holder visit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeedSpellStepOutcome {
    pub active_value: i16,
    pub holder_control_flags: u32,
    pub presentation_timer: u16,
    /// The active pulse precedes trail allocation and the expiry reset.
    pub pulse_speed: Option<i16>,
    pub requested_speed: Option<i16>,
    pub actual_speed: Option<i16>,
    pub parent_mana_regen: Option<i32>,
    pub prepare_sound_19: bool,
    pub award_experience: bool,
    pub request_trail: bool,
    pub expired: bool,
}

const SPEED_SOUND_LATCH: u32 = 0x80;

/// Resolve an admitted Speed pulse against the current parent's mana carrier.
pub(crate) const fn speed_spell_mana_regen(
    first_active_tick: bool,
    parent_mana_regen: i32,
    mana_cost: i32,
) -> Option<i32> {
    if first_active_tick {
        Some(if parent_mana_regen >= 0 {
            mana_cost.wrapping_neg()
        } else {
            parent_mana_regen.wrapping_sub(mana_cost)
        })
    } else if parent_mana_regen > 0 {
        Some(0)
    } else {
        None
    }
}

/// Apply the source `GetScroll_69DB0` scalar transition for one numeric
/// holder visit.
///
/// Allocation failure is intentionally outside this function: the source
/// still applies sound, speed, mana-regeneration, and countdown writes when
/// the optional class-10/model-2 constructor returns null.
#[must_use]
pub fn step_speed_spell(input: SpeedSpellStepInput) -> SpeedSpellStepOutcome {
    let mut outcome = SpeedSpellStepOutcome {
        active_value: input.active_value,
        holder_control_flags: input.holder_control_flags,
        presentation_timer: input.presentation_timer.saturating_sub(1),
        pulse_speed: None,
        requested_speed: None,
        actual_speed: None,
        parent_mana_regen: None,
        prepare_sound_19: false,
        award_experience: false,
        request_trail: false,
        expired: false,
    };
    if input.active_value <= 0 || !input.parent_valid {
        return outcome;
    }

    if input.speed_changed {
        outcome.active_value = 1;
    } else if input.source_gate_passed {
        let first_active_tick = input.active_value == input.activation_value;
        if first_active_tick {
            if outcome.holder_control_flags & SPEED_SOUND_LATCH == 0 {
                outcome.holder_control_flags |= SPEED_SOUND_LATCH;
                outcome.prepare_sound_19 = true;
            }
            outcome.award_experience = true;
        }
        if input.active_value
            == input
                .activation_value
                .wrapping_sub(input.latch_clear_offset)
        {
            outcome.holder_control_flags &= !SPEED_SOUND_LATCH;
        }
        let multiplier = if first_active_tick {
            input.multiplier.wrapping_add(1)
        } else {
            input.multiplier
        };
        let speed = input
            .direction
            .wrapping_mul(input.minimum_speed)
            .wrapping_mul(multiplier);
        outcome.pulse_speed = Some(speed);
        outcome.requested_speed = Some(speed);
        outcome.actual_speed = Some(speed);
        outcome.request_trail = input.holder_phase & 3 == 0;
        outcome.parent_mana_regen = speed_spell_mana_regen(
            first_active_tick,
            input.parent_mana_regen,
            input.mana_cost,
        );
    }

    outcome.active_value = outcome.active_value.wrapping_sub(1);
    if outcome.active_value == 0 {
        let speed = input.direction.wrapping_mul(input.minimum_speed);
        outcome.requested_speed = Some(speed);
        outcome.actual_speed = Some(speed);
        outcome.holder_control_flags &= !SPEED_SOUND_LATCH;
        outcome.expired = true;
    }
    outcome
}

/// Result of one `CastSpeedSpell_31100` trail visit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpeedTrailStepOutcome {
    pub life: i32,
    pub disable_drawing: bool,
}

/// Apply the signed class-10/model-2 trail lifetime transition.
///
/// The row is hidden only after the decrement crosses below `-1`; its owner
/// retains the disabled row until the following source-boundary reclaim.
#[must_use]
pub const fn step_speed_trail(life: i32) -> SpeedTrailStepOutcome {
    let life = life.wrapping_sub(1);
    SpeedTrailStepOutcome {
        life,
        disable_drawing: life < -1,
    }
}

pub use morph::{MorphSpellStepInput, MorphSpellStepOutcome, step_morph_spell};

/// The four source action roles used by the 26-family physical spell table.
///
/// `sub_692A0` passes `action - 1` to the common acquisition helper, while
/// `sub_69250` passes `action - 2` and creates a replacement persistent row.
/// Keeping the roles explicit prevents the Level 2 pickup seam from silently
/// reusing a Level 1 family-specific action constant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhysicalSpellActionRole {
    Active,
    OrdinaryPickup,
    PersistentPickup,
    DetachedReturn,
}

/// Return the source action for one of remc2's 26 physical spell families.
///
/// This is the direct data-driven relation used by the source constructors:
/// active `3 * family`, ordinary pickup `3 * family + 1`, persistent pickup
/// `3 * family + 2`, and detached return `78`. The detached action is shared
/// by every family, but the family is still validated so unauthored values
/// cannot enter the generic Level 2 seam.
#[must_use]
pub const fn physical_spell_action(family: u8, role: PhysicalSpellActionRole) -> Option<u8> {
    if family >= 26 {
        return None;
    }
    let base = family.saturating_mul(3);
    Some(match role {
        PhysicalSpellActionRole::Active => base,
        PhysicalSpellActionRole::OrdinaryPickup => base.saturating_add(1),
        PhysicalSpellActionRole::PersistentPickup => base.saturating_add(2),
        PhysicalSpellActionRole::DetachedReturn => 78,
    })
}

/// Apply the upper-bound clamp performed by `SetSpell_6D5E0` to the holder
/// payload while retaining the raw non-negative player selector separately.
/// The source only clamps the value used to index `SPELLS.DAT`; the selected
/// hand/subspell record keeps the caller's raw selector.
#[must_use]
pub const fn applied_spell_tier(raw_tier: i8) -> Option<u8> {
    if raw_tier < 0 {
        None
    } else if raw_tier > 2 {
        Some(2)
    } else {
        Some(raw_tier as u8)
    }
}

/// The player-visible hand selected by the source acquisition helper.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SpellHand {
    Left,
    Right,
}

/// Mutable, renderer-free state for the generic Level 2 holder acquisition
/// transition. It mirrors only the source fields touched by `sub_68FF0` and
/// `sub_69250`/`sub_692A0`; active Shield/Invisible/Beyond Sight lifecycles
/// are implemented by their respective runtime handlers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpellHolderAcquisitionState {
    pub family: u8,
    pub source_slot: u16,
    /// Authored feature index which materialised this live source row. Zero
    /// denotes a reset-time source (for example family 12 at slot 38).
    pub authored_source_index: u16,
    pub owner_entity_index: u16,
    pub source_action: u8,
    pub holder_action: u8,
    pub replacement_action: Option<u8>,
    pub parent_entity_index: u16,
    /// Source `word_0x36_54`, set to 64 by `sub_68FF0`.
    pub presentation_timer: u16,
    /// Player `SpellEnabled[family]` relation.
    pub holder_relation: u16,
    /// Player `array_0x3B5` hand-side byte (1 = left, 2 = right).
    pub eligibility: u8,
    /// Player `array_0x403` learned/acquired byte at compact record 476+family,
    /// kept separate from the `array_0x3B5` hand-side projection.
    pub learned: u8,
    pub left_spell_slot: i16,
    pub right_spell_slot: i16,
    pub left_subspell_index: i8,
    pub right_subspell_index: i8,
    pub selected_tier: i8,
    /// Lossless `SetSpell_6D5E0` source projection. These fields mirror the
    /// authored entity bytes which are copied into the holder record when the
    /// pickup is acquired (subSpellIndex, word_0x30, byte_0x3B, and mana
    /// bookkeeping respectively).
    pub subspell_index: u16,
    pub word_0x30: u16,
    pub byte_0x3b: u8,
    pub byte_0x3c: u8,
    pub font_type_index: u8,
    pub mana_regen: i32,
    pub max_mana: i32,
    pub mana: i32,
    /// Source pickup life/cadence state consumed by `sub_68FF0` before the
    /// player scan.  Any nonzero value is decremented and suppresses the scan
    /// for that pulse; reaching zero disables drawing while retaining the
    /// source entity in the arena for the next source pulse.
    pub source_life: i32,
    pub source_draw_enabled: bool,
    /// Source `word_0x4A_74`: a non-zero value requests the return-side hand
    /// (1 = right, 2 = left) and is cleared by acquisition.
    pub return_side: i16,
}

impl SpellHolderAcquisitionState {
    #[must_use]
    pub const fn new(
        family: u8,
        source_slot: u16,
        owner_entity_index: u16,
        source_action: u8,
        selected_tier: i8,
    ) -> Self {
        Self {
            family,
            source_slot,
            authored_source_index: 0,
            owner_entity_index,
            source_action,
            holder_action: 0,
            replacement_action: None,
            parent_entity_index: 0,
            presentation_timer: 0,
            holder_relation: 0,
            eligibility: 0,
            learned: 0,
            left_spell_slot: -1,
            right_spell_slot: -1,
            left_subspell_index: 0,
            right_subspell_index: 0,
            selected_tier,
            subspell_index: 0,
            word_0x30: 0,
            byte_0x3b: 0,
            byte_0x3c: 0,
            font_type_index: 0,
            mana_regen: 0,
            max_mana: 0,
            mana: 0,
            source_life: 0,
            source_draw_enabled: true,
            return_side: 0,
        }
    }

    /// Apply the life/drawing prefix of `sub_68FF0`. Only an old life of one
    /// hides the source and skips its scan; other nonzero values decrement
    /// before the same visit continues to terrain and collision checks.
    pub fn step_source_life(&mut self) -> bool {
        if self.source_life != 0 {
            self.source_life = self.source_life.wrapping_sub(1);
            if self.source_life == 0 {
                self.source_draw_enabled = false;
                return false;
            }
        }
        true
    }
}

/// The source row projection consumed by `SetSpell_6D5E0`. Tier changes must
/// apply the selected rules rather than reuse frame-zero pickup bytes. The
/// focused family definitions below retain loaded owner SPELLS.DAT values
/// and applicable SetDefaultSpells overrides.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpellTierProfile {
    pub subspell_index: u16,
    pub word_0x30: u16,
    pub byte_0x3b: u8,
    pub mana_regen: i32,
    pub max_mana: i32,
    pub mana: i32,
}

/// Loaded owner SPELLS.DAT tier labels, followed by LevelInit's two
/// environment-dependent substitutions. These are source language record
/// selectors, not localized text or a second client spell-name table.
#[must_use]
pub const fn spell_menu_title_records(family: u8, map_type: u8) -> Option<[u16; 3]> {
    use crate::level_definition::late_spells::{
        ALLIANCE_PROPERTIES, FOOLS_MANA_PROPERTIES, MAGIC_MINE_PROPERTIES, LateSpellProperties,
    };
    const fn late_titles(properties: LateSpellProperties) -> [u16; 3] {
        [
            properties.tiers[0].hint_text as u16,
            properties.tiers[1].hint_text as u16,
            properties.tiers[2].hint_text as u16,
        ]
    }
    const RECORDS: [[u16; 3]; 26] = [
        [186, 187, 188], [189, 190, 191], [192, 193, 194],
        [195, 196, 197], [199, 200, 201], [202, 203, 204],
        [205, 206, 207], [208, 209, 210], [211, 212, 213],
        [214, 215, 216], [217, 218, 219], [220, 221, 222],
        [223, 224, 225], [226, 227, 228], [229, 230, 231],
        [232, 233, 234], [235, 236, 237], [238, 239, 240],
        [241, 242, 243], [245, 246, 247], [248, 249, 250],
        [251, 252, 253], late_titles(FOOLS_MANA_PROPERTIES), late_titles(MAGIC_MINE_PROPERTIES),
        late_titles(ALLIANCE_PROPERTIES), [263, 264, 265],
    ];
    if family >= 26 || map_type > 2 {
        return None;
    }
    let mut records = RECORDS[family as usize];
    if map_type == 0 {
        if family == 4 { records[0] = 198; }
        if family == 19 { records[0] = 244; }
    }
    Some(records)
}

/// Return the pinned owner `SPELLS.DAT` profile after applicable
/// `SetDefaultSpells_5C0A0` overrides for a physical family/tier.
/// This is the table cost before GetSpellManaCost_6D710 follows the owner's
/// Castle relation. The runtime resolves that dynamic cost at SetSpell.
#[must_use]
pub const fn spell_tier_profile(family: u8, tier: u8) -> Option<SpellTierProfile> {
    if family == 0 && tier < 3 {
        let rule = crate::level_definition::FIREBALL_PROPERTIES.tiers[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.power,
            word_0x30: rule.cooldown,
            byte_0x3b: ((rule.font_type & 1) == 0) as u8,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family == 1 && tier < 3 {
        let rule = crate::level_definition::POSSESSION_PROPERTIES.tiers[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.power,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family == 19 && tier < 3 {
        use crate::level_definition::{MC2_SOURCE_SUMMON_ARMY_PROPERTIES, SummonArmyTier};
        let source_tier = match SummonArmyTier::from_level_gate(tier as i8) {
            Some(value) => value,
            None => return None,
        };
        let rule = MC2_SOURCE_SUMMON_ARMY_PROPERTIES.tier_properties(source_tier);
        return Some(SpellTierProfile {
            subspell_index: rule.power,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family >= 22 && family <= 24 && tier < 3 {
        use crate::level_definition::late_spells::{
            ALLIANCE_PROPERTIES, FOOLS_MANA_PROPERTIES, MAGIC_MINE_PROPERTIES,
        };
        let properties = match family {
            22 => FOOLS_MANA_PROPERTIES,
            23 => MAGIC_MINE_PROPERTIES,
            _ => ALLIANCE_PROPERTIES,
        };
        let rule = properties.tiers[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.subspell_index as u16,
            word_0x30: rule.cooldown as u16,
            byte_0x3b: ((rule.font_type & 1) == 0) as u8,
            mana_regen: rule.runtime_castle_mana_limit,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if (family == 20 || family == 21) && tier < 3 {
        let rule = if family == 20 {
            crate::level_definition::GRAVITY_WELL_TIERS[tier as usize]
        } else {
            crate::level_definition::WHIRLWIND_TIERS[tier as usize]
        };
        return Some(SpellTierProfile {
            subspell_index: rule.power,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if (family == 13 || family == 14) && tier < 3 {
        let rule = if family == 13 {
            crate::level_definition::STEAL_MANA_TIERS[tier as usize]
        } else {
            crate::level_definition::DUEL_TIERS[tier as usize]
        };
        return Some(SpellTierProfile {
            subspell_index: rule.power,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family >= 15 && family <= 18 && tier < 3 {
        let properties = match family {
            15 => crate::level_definition::TREMOR_PROPERTIES,
            16 => crate::level_definition::CRATER_PROPERTIES,
            17 => crate::level_definition::EARTHQUAKE_PROPERTIES,
            _ => crate::level_definition::VOLCANO_PROPERTIES,
        };
        let rule = properties.tiers[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.damage,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family == 7 && tier < 3 {
        let rule = crate::level_definition::LIGHTNING_PROPERTIES.tiers[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.damage,
            word_0x30: rule.cooldown,
            // SetDefaultSpells sets fontType bit0 for Lightning tier0.
            byte_0x3b: if tier == 0 { 0 } else { 1 },
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family == 9 && tier < 3 {
        let rule = crate::level_definition::METEOR_PROPERTIES.tiers[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.damage,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if family == 25 && tier < 3 {
        return Some(holder_tier_profile(crate::level_definition::CAVE_IN_TIERS[tier as usize]));
    }
    if let Some(profile) = support_spell_profile(family, tier) {
        return Some(profile);
    }
    if tier < 3 {
        let index = tier as usize;
        if family == 2 {
            let rule = crate::spells::castle::source::CASTLE_SPELL_PROFILES[index];
            return Some(SpellTierProfile {
                subspell_index: rule.product,
                word_0x30: rule.cooldown,
                byte_0x3b: 1,
                mana_regen: 0,
                max_mana: rule.mana_cost,
                mana: rule.mana_cost / rule.cooldown as i32,
            });
        }
        if family == 3 {
            let rule = crate::spells::speed::SPEED_SPELL_PROFILES[index];
            return Some(SpellTierProfile {
                subspell_index: rule.selector as u16,
                word_0x30: rule.activation_ticks,
                byte_0x3b: 1,
                mana_regen: rule.max_mana_requirement,
                max_mana: rule.mana_cost,
                mana: rule.mana_cost / rule.activation_ticks as i32,
            });
        }
        if family == 6 {
            let rule = SHIELD_TIERS[index];
            return Some(SpellTierProfile {
                subspell_index: rule.subspell_index as u16,
                word_0x30: rule.activation_ticks as u16,
                byte_0x3b: 1,
                mana_regen: [0, 25_000, 60_000][index],
                max_mana: rule.mana_cost,
                mana: rule.mana_cost / rule.activation_ticks as i32,
            });
        }
        if family == 11 {
            let rule = INVISIBLE_TIERS[index];
            return Some(SpellTierProfile {
                subspell_index: 0,
                word_0x30: rule.activation_ticks as u16,
                byte_0x3b: 1,
                mana_regen: rule.mana_regen_requirement,
                max_mana: rule.mana_cost,
                mana: rule.mana_cost / rule.activation_ticks as i32,
            });
        }
    }
    if tier < 3 && family == 4 {
        let rule = crate::level_definition::MORPH_SPELL_TIERS[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: rule.power,
            word_0x30: rule.cooldown,
            byte_0x3b: 1,
            mana_regen: rule.castle_mana_required,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.cooldown as i32,
        });
    }
    if tier < 3 && family == BEYOND_SIGHT_FAMILY {
        let rule = BEYOND_SIGHT_TIERS[tier as usize];
        return Some(SpellTierProfile {
            subspell_index: 0,
            word_0x30: rule.activation_ticks as u16,
            byte_0x3b: 1,
            mana_regen: rule.mana_regen_requirement,
            max_mana: rule.mana_cost,
            mana: rule.mana_cost / rule.activation_ticks as i32,
        });
    }
    None
}

/// MC2 SPELLS.DAT defaults for the self-targeted support families. Numeric
/// identities stay at this compatibility boundary; behavior uses typed rules.
#[must_use]
pub const fn support_spell_profile(family: u8, tier: u8) -> Option<SpellTierProfile> {
    if tier > 2 {
        return None;
    }
    let tiers = match family {
        crate::spells::support::HEAL_SPELL_FAMILY => crate::level_definition::HEAL_TIERS,
        8 => crate::level_definition::REBOUND_TIERS,
        10 => crate::level_definition::TELEPORT_TIERS,
        _ => return None,
    };
    Some(holder_tier_profile(tiers[tier as usize]))
}

const fn holder_tier_profile(rule: crate::level_definition::SpellHolderTier) -> SpellTierProfile {
    SpellTierProfile {
        subspell_index: rule.power,
        word_0x30: rule.activation_ticks,
        byte_0x3b: 1,
        mana_regen: rule.castle_mana_required,
        max_mana: rule.mana_cost,
        mana: rule.mana_cost / rule.activation_ticks as i32,
    }
}

#[must_use]
pub const fn support_spell_rule(
    family: u8,
    tier: u8,
    power: u16,
) -> Option<crate::spells::support::SupportSpellRule> {
    use crate::spells::support::{ReboundMode, SupportSpellRule, TeleportMode};
    if tier > 2 {
        return None;
    }
    match family {
        crate::spells::support::HEAL_SPELL_FAMILY => Some(SupportSpellRule::Heal { percent: power }),
        8 => Some(SupportSpellRule::Rebound(if tier == 2 {
            ReboundMode::DoubleDamage
        } else {
            ReboundMode::Reflect
        })),
        10 => Some(SupportSpellRule::Teleport(match tier {
            0 => TeleportMode::Castle,
            1 => TeleportMode::Return,
            _ => TeleportMode::CycleCastles,
        })),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SpellHolderAcquisitionFailure {
    UnsupportedFamily,
    InvalidSourceSlot,
    InvalidOwner,
    InvalidSourceAction,
    InvalidTier,
    NoOverlap,
    AlreadyOwned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpellHolderAcquisitionOutcome {
    pub family: u8,
    pub source_slot: u16,
    pub holder_action: u8,
    pub replacement_action: Option<u8>,
    pub parent_entity_index: u16,
    pub presentation_timer: u16,
    pub hand: SpellHand,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SpellHolderAcquisitionResult {
    Acquired(SpellHolderAcquisitionOutcome),
    Rejected(SpellHolderAcquisitionFailure),
}

/// Apply remc2's generic physical holder acquisition transition.
///
/// The source has no family-specific branches in `sub_68FF0`; every family
/// admitted by the pinned profile table uses the same relation/hand/timer
/// writes. The caller supplies the source overlap predicate because its
/// collision helper (`sub_106C0`) belongs to the owning entity dispatcher.
pub fn acquire_spell_holder(
    state: &mut SpellHolderAcquisitionState,
    role: PhysicalSpellActionRole,
    overlaps: bool,
) -> SpellHolderAcquisitionResult {
    acquire_spell_holder_with_return_side(state, role, overlaps, state.return_side)
}

/// `sub_68FF0` with its source return-side override made explicit for the
/// production entity dispatcher.  The compatibility wrapper above preserves
/// the original renderer-free test seam while this path carries
/// `word_0x4A_74` losslessly.
pub fn acquire_spell_holder_with_return_side(
    state: &mut SpellHolderAcquisitionState,
    role: PhysicalSpellActionRole,
    overlaps: bool,
    return_side: i16,
) -> SpellHolderAcquisitionResult {
    if !matches!(state.family, 0..=25) {
        return SpellHolderAcquisitionResult::Rejected(
            SpellHolderAcquisitionFailure::UnsupportedFamily,
        );
    }
    if state.source_slot == 0 {
        return SpellHolderAcquisitionResult::Rejected(
            SpellHolderAcquisitionFailure::InvalidSourceSlot,
        );
    }
    let Some(applied_tier) = applied_spell_tier(state.selected_tier) else {
        return SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::InvalidTier);
    };
    if state.owner_entity_index == 0 {
        return SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::InvalidOwner);
    }
    let Some(expected_source_action) = physical_spell_action(state.family, role) else {
        return SpellHolderAcquisitionResult::Rejected(
            SpellHolderAcquisitionFailure::UnsupportedFamily,
        );
    };
    if state.source_action != expected_source_action {
        return SpellHolderAcquisitionResult::Rejected(
            SpellHolderAcquisitionFailure::InvalidSourceAction,
        );
    }
    if !overlaps {
        return SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::NoOverlap);
    }
    if state.holder_relation != 0 {
        return SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::AlreadyOwned);
    }

    let Some(profile) = spell_tier_profile(state.family, applied_tier) else {
        return SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::InvalidTier);
    };
    state.subspell_index = profile.subspell_index;
    state.word_0x30 = profile.word_0x30;
    state.byte_0x3b = profile.byte_0x3b;
    state.byte_0x3c = 0;
    state.font_type_index = 0;
    state.mana_regen = profile.mana_regen;
    state.max_mana = profile.max_mana;
    state.mana = profile.mana;

    // `sub_68FF0` writes the active action and owner relation first. The
    // persistent path then allocates an action-3f+2 replacement in source
    // order; allocation itself remains owned by the arena dispatcher.
    let holder_action = physical_spell_action(state.family, PhysicalSpellActionRole::Active)
        .expect("validated Level 2 family has an active action");
    state.source_action = holder_action;
    state.holder_action = holder_action;
    state.replacement_action =
        matches!(role, PhysicalSpellActionRole::PersistentPickup).then(|| {
            physical_spell_action(state.family, PhysicalSpellActionRole::PersistentPickup)
                .expect("validated Level 2 family has a persistent action")
        });
    state.parent_entity_index = state.owner_entity_index;
    state.presentation_timer = 64;
    state.holder_relation = state.source_slot;
    state.learned = 1;

    // Exact source hand order: a remembered return-side flag wins and is
    // consumed.  Otherwise choose left when it is empty or the right hand is
    // already occupied; otherwise choose right.  This deliberately preserves
    // the source's full-hand overwrite behavior.
    let hand = if return_side == 2
        || (return_side == 0 && (state.left_spell_slot < 0 || state.right_spell_slot >= 0))
    {
        state.left_spell_slot = i16::from(state.family);
        state.left_subspell_index = state.selected_tier;
        SpellHand::Left
    } else {
        state.right_spell_slot = i16::from(state.family);
        state.right_subspell_index = state.selected_tier;
        SpellHand::Right
    };
    state.eligibility = match hand {
        SpellHand::Left => 1,
        SpellHand::Right => 2,
    };
    state.return_side = 0;

    SpellHolderAcquisitionResult::Acquired(SpellHolderAcquisitionOutcome {
        family: state.family,
        source_slot: state.source_slot,
        holder_action,
        replacement_action: state.replacement_action,
        parent_entity_index: state.parent_entity_index,
        presentation_timer: state.presentation_timer,
        hand,
    })
}

/// Apply the exact bounded state transition of `sub_5F660`.
///
/// `None` represents the source sentinel/invalid-holder condition. The return
/// value is the original routine's success byte. Presentation calls are
/// journaled in source order instead of being executed by the simulation.
pub fn activate_spell(
    caster: &mut SpellCasterState,
    holder: Option<&mut SpellActivationHolder>,
    direction_mask: u16,
    help_enabled: bool,
    events: &mut Vec<FlightEvent>,
) -> bool {
    let Some(holder) = holder else {
        return false;
    };
    let special_caster = caster.model == 1;
    let direction_mask = if special_caster { 0 } else { direction_mask };

    match holder.model {
        0 if holder.level_gate >= 2 && holder.active_value != 0 => return false,
        1 if holder.active_value > 0 => {
            holder.action_marker = 1;
            set_cast_direction(caster, direction_mask);
            clear_pointer_action(caster, holder.model);
            return true;
        }
        2 if holder.active_value > 0 => {
            if !special_caster {
                journal_mana_sound(caster, events, SourceAudioCallTag::NotEnoughManaImmediate);
            }
            return false;
        }
        4 | 6 | 8 | 0x0b | 0x0c | 0x0e if caster.model == 0 && holder.active_value > 0 => {
            holder.active_value = if holder.model == 4 { 7 } else { 1 };
            return false;
        }
        4 | 6 | 8 | 0x0b | 0x0c | 0x0e if caster.model != 0 && holder.active_value != 0 => {
            return false;
        }
        7 if holder.level_gate >= 1 && holder.active_value != 0 => return false,
        9 | 0x0a | 0x0d | 0x0f..=0x18 if holder.active_value != 0 => return false,
        _ => {}
    }

    if caster.mana < holder.mana_cost {
        if !special_caster {
            if help_enabled {
                events.push(FlightEvent::ShowHelpHint {
                    hint_index: NOT_ENOUGH_MANA_HINT,
                    state: 6,
                });
            }
            journal_mana_sound(caster, events, SourceAudioCallTag::NotEnoughManaFallback);
        }
        return false;
    }

    holder.active_value = holder.activation_value.cast_signed();
    set_cast_direction(caster, direction_mask);
    clear_pointer_action(caster, holder.model);
    true
}

/// Source family-6 (Shield) tier data from the loaded owner `SPELLS.DAT` table.
///
/// `word_0x18` is copied to the holder's `word_0x30_48` by `SetSpell_6D5E0`;
/// `life_0x1A` selects the two status-bit branches in `sub_6A480`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShieldTierProfile {
    pub mana_cost: i32,
    pub activation_ticks: i16,
    pub life_mode: u8,
    pub subspell_index: i32,
}

const SHIELD_TIERS: [ShieldTierProfile; 3] = [
    ShieldTierProfile {
        mana_cost: 1_000,
        activation_ticks: 101,
        life_mode: 0,
        subspell_index: 100,
    },
    ShieldTierProfile {
        mana_cost: 5_000,
        activation_ticks: 201,
        life_mode: 0,
        subspell_index: 100,
    },
    ShieldTierProfile {
        mana_cost: 10_000,
        activation_ticks: 301,
        life_mode: 1,
        subspell_index: 100,
    },
];

pub const SHIELD_FAMILY: u8 = 6;
pub const SHIELD_ACTIVE_ACTION: u8 = 18;
pub const SHIELD_PERSISTENT_ACTION: u8 = 20;
pub const SHIELD_MANA_STATUS_BIT: u32 = 0x0000_4000;
pub const SHIELD_INVULNERABLE_STATUS_BIT: u32 = 0x0040_0000;

#[must_use]
pub const fn shield_tier_profile(tier: u8) -> Option<ShieldTierProfile> {
    match tier {
        0..=2 => Some(SHIELD_TIERS[tier as usize]),
        _ => None,
    }
}

/// The renderer-free production seam for class-15/model-6 Shield action 18.
///
/// Holder acquisition is separate from this state machine.
/// Once a holder exists, this state owns the exact source countdown/status
/// transition (`sub_6A480`), and the damage consumer's two Shield branches.
/// `parent_status_flags` uses the source dword layout: byte 1 bit 6 is the
/// quarter-damage/mana-drain phase and byte 2 bit 6 is the full-invulnerability
/// phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShieldState {
    pub holder_entity_index: u16,
    pub parent_entity_index: u16,
    pub tier: u8,
    pub action: u8,
    pub active_value: i16,
    pub activation_value: i16,
    pub mana_cost: i32,
    pub parent_mana: i32,
    pub parent_life: i32,
    pub parent_mana_regen: i32,
    pub parent_status_flags: u32,
    pub countdown: i16,
    pub experience_awarded: i32,
    pub cleanup_requested: bool,
}

impl ShieldState {
    /// Construct the source family-6 holder after `SetSpell_6D5E0`.
    #[must_use]
    pub fn new(
        tier: u8,
        holder_entity_index: u16,
        parent_entity_index: u16,
        parent_mana: i32,
        parent_life: i32,
    ) -> Option<Self> {
        let profile = shield_tier_profile(tier)?;
        Some(Self {
            holder_entity_index,
            parent_entity_index,
            tier,
            action: SHIELD_ACTIVE_ACTION,
            active_value: 0,
            activation_value: profile.activation_ticks,
            mana_cost: profile.mana_cost,
            parent_mana,
            parent_life,
            parent_mana_regen: 0,
            parent_status_flags: 0,
            // `sub_68FF0` installs the post-acquisition presentation cadence.
            countdown: 64,
            experience_awarded: 0,
            cleanup_requested: false,
        })
    }

    /// Activate through the shared `sub_5F660` reconstruction, retaining the
    /// source model-6 active/rearm and mana-gate behavior.
    pub fn activate(
        &mut self,
        direction_mask: u16,
        help_enabled: bool,
        events: &mut Vec<FlightEvent>,
    ) -> bool {
        let mut caster = SpellCasterState {
            entity_index: self.parent_entity_index,
            mana: self.parent_mana,
            control_flags: self.parent_status_flags,
            ..SpellCasterState::default()
        };
        let mut holder = SpellActivationHolder {
            entity_index: self.holder_entity_index,
            model: SHIELD_FAMILY,
            level_gate: self.tier as i8,
            active_value: self.active_value,
            activation_value: self.activation_value as u16,
            mana_cost: self.mana_cost,
            ..SpellActivationHolder::default()
        };
        let accepted = activate_spell(
            &mut caster,
            Some(&mut holder),
            direction_mask,
            help_enabled,
            events,
        );
        self.parent_mana = caster.mana;
        self.parent_status_flags = caster.control_flags;
        self.active_value = holder.active_value;
        if accepted {
            self.action = SHIELD_ACTIVE_ACTION;
            self.cleanup_requested = false;
        }
        accepted
    }

    /// Advance one source `sub_6A480` pulse, including the unconditional
    /// `word_0x36_54` countdown decrement. The caller evaluates the physical
    /// holder's Castle-mana requirement against the current parent A4 and
    /// supplies the current selected source-table life mode.
    pub fn step(&mut self, castle_gate_passed: bool, life_mode: u8) -> ShieldStep {
        let active_before = self.active_value;
        let status_before = self.parent_status_flags;
        let countdown_before = self.countdown;
        let mut sustained = false;

        if self.parent_entity_index != 0 && self.active_value > 0 && life_mode <= 1 {
            // `sub_68D50` only rechecks the parent's mana on the first pulse;
            // subsequent pulses are allowed to consume the active countdown.
            let mana_ok =
                self.active_value != self.activation_value || self.parent_mana >= self.mana_cost;
            if self.parent_life >= 0 && self.parent_mana >= 0 && mana_ok && castle_gate_passed {
                sustained = true;
                if life_mode == 0 {
                    self.parent_status_flags |= SHIELD_MANA_STATUS_BIT;
                } else if self.active_value == self.activation_value {
                    self.parent_status_flags |= SHIELD_INVULNERABLE_STATUS_BIT;
                }
                // sub_6A480 charges life-mode 0 before its decrement. Only
                // life-mode 1 decrements before calling sub_68DE0.
                if life_mode == 1 {
                    self.active_value -= 1;
                }
                if self.active_value == self.activation_value {
                    self.parent_mana_regen = if self.parent_mana_regen >= 0 {
                        self.mana_cost.wrapping_neg()
                    } else {
                        self.parent_mana_regen.wrapping_sub(self.mana_cost)
                    };
                } else if self.active_value != 0 && self.parent_mana_regen > 0 {
                    self.parent_mana_regen = 0;
                }
                if life_mode == 0 {
                    self.active_value -= 1;
                }
            } else {
                self.active_value = 0;
            }
        }

        if self.parent_entity_index != 0 && active_before > 0 && self.active_value == 0 {
            self.parent_status_flags &= !(SHIELD_MANA_STATUS_BIT | SHIELD_INVULNERABLE_STATUS_BIT);
            self.cleanup_requested = true;
        }
        if self.countdown != 0 {
            self.countdown = self.countdown.wrapping_sub(1);
        }
        ShieldStep {
            active_before,
            active_after: self.active_value,
            status_before,
            status_after: self.parent_status_flags,
            countdown_before,
            countdown_after: self.countdown,
            sustained,
            cleanup_requested: self.cleanup_requested,
        }
    }

    /// Apply the source damage consumer's Shield status branches.
    ///
    /// Callers should invoke this only after the source hit mailbox has
    /// identified a real incoming hit; non-positive values are a no-op. The
    /// mailbox/attacker identity remains owned by the mission dispatcher.
    pub fn absorb_damage(&mut self, raw_damage: i32) -> ShieldDamage {
        let status_before = self.parent_status_flags;
        let mut applied_damage = raw_damage.max(0);
        let mut mana_drained = 0;
        if applied_damage > 0
            && status_before & (SHIELD_MANA_STATUS_BIT | SHIELD_INVULNERABLE_STATUS_BIT) != 0
        {
            self.experience_awarded = self.experience_awarded.wrapping_add(1);
            if status_before & SHIELD_MANA_STATUS_BIT != 0 {
                mana_drained = applied_damage / 4;
                self.parent_mana = self.parent_mana.wrapping_sub(mana_drained);
                applied_damage = mana_drained;
                self.parent_status_flags &= !SHIELD_MANA_STATUS_BIT;
            } else {
                applied_damage = 0;
                self.parent_status_flags &= !SHIELD_INVULNERABLE_STATUS_BIT;
                self.parent_status_flags |= SHIELD_MANA_STATUS_BIT;
            }
        }
        self.parent_life = self.parent_life.wrapping_sub(applied_damage);
        ShieldDamage {
            raw_damage,
            applied_damage,
            mana_drained,
            experience_awarded: self.experience_awarded,
            status_before,
            status_after: self.parent_status_flags,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShieldStep {
    pub active_before: i16,
    pub active_after: i16,
    pub status_before: u32,
    pub status_after: u32,
    pub countdown_before: i16,
    pub countdown_after: i16,
    pub sustained: bool,
    pub cleanup_requested: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShieldDamage {
    pub raw_damage: i32,
    pub applied_damage: i32,
    pub mana_drained: i32,
    pub experience_awarded: i32,
    pub status_before: u32,
    pub status_after: u32,
}

/// Source family-11 (Invisible) tier data from loaded owner `SPELLS.DAT`.
///
/// The three records retain the loaded family-11 rows: the holder
/// consumes 9,000/18,000/36,000 mana, its source countdown is 181/183/183
/// ticks, and `life_0x1A` writes 1/2/3 to the owner's visibility byte.  The
/// `mana_regen_requirement` is the source `maxManaLimit_A` value checked by
/// `sub_68D50` while an Invisible entity is active.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvisibleTierProfile {
    pub mana_cost: i32,
    pub mana_regen_requirement: i32,
    pub activation_ticks: i16,
    pub owner_visibility_mode: u8,
    pub experience_award: i32,
}

const INVISIBLE_TIERS: [InvisibleTierProfile; 3] = [
    InvisibleTierProfile {
        mana_cost: 9_000,
        mana_regen_requirement: 20_000,
        activation_ticks: 181,
        owner_visibility_mode: 1,
        experience_award: 1,
    },
    InvisibleTierProfile {
        mana_cost: 18_000,
        mana_regen_requirement: 30_000,
        activation_ticks: 183,
        owner_visibility_mode: 2,
        experience_award: 1,
    },
    InvisibleTierProfile {
        mana_cost: 36_000,
        mana_regen_requirement: 40_000,
        activation_ticks: 183,
        owner_visibility_mode: 3,
        experience_award: 1,
    },
];

pub const INVISIBLE_FAMILY: u8 = 11;
pub const INVISIBLE_ACTIVE_ACTION: u8 = 33;
/// `struct_byte_0xc_12_15.byte[0]` bit set on the spell entity at first
/// activation.  The source clears this bit on the parent at termination,
/// which is intentionally represented separately below.
pub const INVISIBLE_STATUS_BIT: u32 = 0x20;

#[must_use]
pub const fn invisible_tier_profile(tier: u8) -> Option<InvisibleTierProfile> {
    match tier {
        0..=2 => Some(INVISIBLE_TIERS[tier as usize]),
        _ => None,
    }
}

/// Renderer-free state for source family-11/model-11 action 33
/// (`sub_6B1C0`, `AddSpell11_33_51300`).
///
/// The state deliberately keeps owner and spell-entity flags separate.  The
/// pinned source sets the spell entity's bit 0x20 when the first pulse starts,
/// but clears bit 0x20 on the owner when the pulse countdown terminates.  This
/// asymmetry is observable and must not be normalized away by a presentation
/// layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InvisibleState {
    pub holder_entity_index: u16,
    pub parent_entity_index: u16,
    pub tier: u8,
    pub action: u8,
    pub active_value: i16,
    pub activation_value: i16,
    pub mana_cost: i32,
    pub mana_regen_requirement: i32,
    pub parent_mana: i32,
    pub parent_life: i32,
    pub parent_mana_regen: i32,
    pub parent_status_flags: u32,
    pub spell_status_flags: u32,
    pub countdown: i16,
    pub experience_awarded: i32,
    pub cleanup_requested: bool,
}

impl InvisibleState {
    /// Construct an uncast family-11 holder after `SetSpell_6D5E0`.
    #[must_use]
    pub fn new(
        tier: u8,
        holder_entity_index: u16,
        parent_entity_index: u16,
        parent_mana: i32,
        parent_life: i32,
    ) -> Option<Self> {
        let profile = invisible_tier_profile(tier)?;
        Some(Self {
            holder_entity_index,
            parent_entity_index,
            tier,
            action: INVISIBLE_ACTIVE_ACTION,
            active_value: 0,
            activation_value: profile.activation_ticks,
            mana_cost: profile.mana_cost,
            mana_regen_requirement: profile.mana_regen_requirement,
            parent_mana,
            parent_life,
            parent_mana_regen: 0,
            parent_status_flags: 0,
            spell_status_flags: 0,
            // `sub_68FF0` installs the post-acquisition presentation cadence.
            countdown: 64,
            experience_awarded: 0,
            cleanup_requested: false,
        })
    }

    /// Activate through the shared `sub_5F660` reconstruction.
    pub fn activate(
        &mut self,
        direction_mask: u16,
        help_enabled: bool,
        events: &mut Vec<FlightEvent>,
    ) -> bool {
        let mut caster = SpellCasterState {
            entity_index: self.parent_entity_index,
            mana: self.parent_mana,
            control_flags: self.parent_status_flags,
            ..SpellCasterState::default()
        };
        let mut holder = SpellActivationHolder {
            entity_index: self.holder_entity_index,
            model: INVISIBLE_FAMILY,
            level_gate: self.tier as i8,
            active_value: self.active_value,
            activation_value: self.activation_value as u16,
            mana_cost: self.mana_cost,
            ..SpellActivationHolder::default()
        };
        let accepted = activate_spell(
            &mut caster,
            Some(&mut holder),
            direction_mask,
            help_enabled,
            events,
        );
        self.parent_mana = caster.mana;
        self.parent_status_flags = caster.control_flags;
        self.active_value = holder.active_value;
        if accepted {
            self.action = INVISIBLE_ACTIVE_ACTION;
            self.cleanup_requested = false;
        }
        accepted
    }

    /// The source `sub_68D50` predicate.  `None` means that the parent has no
    /// valid castle entity; a non-zero `maxManaLimit_A` then fails closed just
    /// as the original `!CastleEntityIndex` branch does.
    #[must_use]
    pub fn authoritative_predicate(&self, parent_castle_mana: Option<i32>) -> bool {
        if self.parent_mana < 0 || self.parent_life < 0 {
            return false;
        }
        if self.mana_regen_requirement != 0 {
            let Some(castle_mana) = parent_castle_mana else {
                return false;
            };
            if self.mana_regen_requirement > castle_mana {
                return false;
            }
        }
        self.active_value != self.activation_value || self.parent_mana >= self.mana_cost
    }

    /// Advance one source `sub_6B1C0` pulse.  The caller supplies the current
    /// castle mana because the source predicate follows the parent's castle
    /// relation rather than reading a global wallet.
    pub fn step(&mut self, parent_castle_mana: Option<i32>) -> InvisibleStep {
        let active_before = self.active_value;
        let owner_flags_before = self.parent_status_flags;
        let spell_flags_before = self.spell_status_flags;
        let countdown_before = self.countdown;
        let mut sustained = false;
        let mut experience_awarded = 0;
        let mut special_state_write = None;

        if self.active_value > 0 {
            if self.parent_entity_index != 0 {
                if self.authoritative_predicate(parent_castle_mana) {
                    sustained = true;
                    if self.active_value == self.activation_value {
                        // `sub_6D8B0(parent, 0xB, 1)` awards Invisible
                        // experience exactly once per fresh activation.
                        let profile =
                            invisible_tier_profile(self.tier).expect("validated Invisible tier");
                        self.experience_awarded = self
                            .experience_awarded
                            .wrapping_add(profile.experience_award);
                        experience_awarded = profile.experience_award;
                        self.spell_status_flags |= INVISIBLE_STATUS_BIT;
                        // NewEvent leaves this nonplayer holder's A4 pointing
                        // at unk_F42B0x, not at its parent's player state.
                        special_state_write = Some(InvisibleSpecialWrite {
                            clear_protection: true,
                            visibility_mode: profile.owner_visibility_mode,
                        });
                    } else if self.spell_status_flags & INVISIBLE_STATUS_BIT == 0 {
                        // Source forces a one-tick cooldown if the spell entity
                        // never reached its initial visibility transition.
                        self.active_value = 1;
                    }
                    // `sub_68DE0`: charge the owner through its regen field;
                    // the source does not immediately subtract parent mana.
                    if self.active_value == self.activation_value {
                        self.parent_mana_regen = if self.parent_mana_regen >= 0 {
                            self.mana_cost.wrapping_neg()
                        } else {
                            self.parent_mana_regen.wrapping_sub(self.mana_cost)
                        };
                    } else if self.active_value != 0 && self.parent_mana_regen > 0 {
                        self.parent_mana_regen = 0;
                    }
                } else {
                    self.active_value = 1;
                }
            }

            self.active_value -= 1;
            if self.active_value == 0 {
                // Preserve the source asymmetry: termination clears the owner
                // bit and holder A4 life mode; the spell entity bit is left as-is
                // until the entity is removed by `sub_6D880`.
                if self.parent_entity_index != 0 {
                    self.parent_status_flags &= !INVISIBLE_STATUS_BIT;
                }
                special_state_write = Some(InvisibleSpecialWrite {
                    clear_protection: special_state_write
                        .is_some_and(|write| write.clear_protection),
                    visibility_mode: 0,
                });
                self.cleanup_requested = true;
            }
        }

        if self.countdown != 0 {
            self.countdown = self.countdown.wrapping_sub(1);
        }
        InvisibleStep {
            active_before,
            active_after: self.active_value,
            owner_flags_before,
            owner_flags_after: self.parent_status_flags,
            spell_flags_before,
            spell_flags_after: self.spell_status_flags,
            special_state_write,
            countdown_before,
            countdown_after: self.countdown,
            experience_awarded,
            sustained,
            cleanup_requested: self.cleanup_requested,
        }
    }

    /// Reset active state after a source-level entity removal/rebuild.
    pub fn reset(&mut self) {
        self.action = INVISIBLE_ACTIVE_ACTION;
        self.active_value = 0;
        self.parent_mana_regen = 0;
        self.parent_status_flags = 0;
        self.spell_status_flags = 0;
        self.countdown = 64;
        self.experience_awarded = 0;
        self.cleanup_requested = false;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvisibleSpecialWrite {
    pub clear_protection: bool,
    pub visibility_mode: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvisibleStep {
    pub active_before: i16,
    pub active_after: i16,
    pub owner_flags_before: u32,
    pub owner_flags_after: u32,
    pub spell_flags_before: u32,
    pub spell_flags_after: u32,
    /// Immediate write through the holder's A4. The caller resolves that
    /// pointer; this result is not a second persistent visibility authority.
    pub special_state_write: Option<InvisibleSpecialWrite>,
    pub countdown_before: i16,
    pub countdown_after: i16,
    pub experience_awarded: i32,
    pub sustained: bool,
    pub cleanup_requested: bool,
}

/// Source family-12 (Beyond Sight) tier data from the pinned `Spells.cpp`
/// table.  The active callback is deliberately separate from Invisible:
/// Beyond Sight does not set the Invisible parent/entity status bits, but it
/// does charge the same owner/castle predicate and awards family-12
/// experience on its first pulse (`sub_6B310`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BeyondSightTierProfile {
    pub mana_cost: i32,
    pub mana_regen_requirement: i32,
    pub activation_ticks: i16,
    pub experience_award: i32,
}

const BEYOND_SIGHT_TIERS: [BeyondSightTierProfile; 3] = [
    BeyondSightTierProfile {
        mana_cost: 10_000,
        mana_regen_requirement: 0,
        activation_ticks: 151,
        experience_award: 1,
    },
    BeyondSightTierProfile {
        mana_cost: 20_000,
        mana_regen_requirement: 20_000,
        activation_ticks: 261,
        experience_award: 1,
    },
    BeyondSightTierProfile {
        mana_cost: 30_000,
        mana_regen_requirement: 40_000,
        activation_ticks: 361,
        experience_award: 1,
    },
];

pub const BEYOND_SIGHT_FAMILY: u8 = 12;
pub const BEYOND_SIGHT_ACTIVE_ACTION: u8 = 36;
pub const BEYOND_SIGHT_XP_THRESHOLDS: [i32; 3] = crate::level_definition::SPELL_TIER_THRESHOLDS[12];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SpellPulseAdmission {
    Allowed,
    ParentUnavailable,
    InsufficientCasterMana,
    InsufficientCastleMana,
}

/// Shared by Beyond Sight, terrain spells and the read-only spell menu.
/// The live holder supplies both prices. Only the first pulse pays the
/// caster cost, but every pulse requires a sufficiently funded castle.
#[must_use]
pub(crate) fn spell_pulse_admission(
    parent_mana: i32,
    parent_life: i32,
    mana_cost: i32,
    castle_mana_required: i32,
    fresh_pulse: bool,
    castle_mana: Option<i32>,
) -> SpellPulseAdmission {
    if parent_mana < 0 {
        return SpellPulseAdmission::InsufficientCasterMana;
    }
    if parent_life < 0 {
        return SpellPulseAdmission::ParentUnavailable;
    }
    if castle_mana_required != 0 && castle_mana.is_none_or(|mana| mana < castle_mana_required) {
        return SpellPulseAdmission::InsufficientCastleMana;
    }
    if fresh_pulse && parent_mana < mana_cost {
        return SpellPulseAdmission::InsufficientCasterMana;
    }
    SpellPulseAdmission::Allowed
}

#[must_use]
pub fn beyond_sight_unlocked_tier(total_experience: i32) -> i8 {
    BEYOND_SIGHT_XP_THRESHOLDS
        .iter()
        .rposition(|threshold| total_experience >= *threshold)
        .unwrap_or(0) as i8
}

#[must_use]
pub const fn beyond_sight_tier_profile(tier: u8) -> Option<BeyondSightTierProfile> {
    match tier {
        0..=2 => Some(BEYOND_SIGHT_TIERS[tier as usize]),
        _ => None,
    }
}

/// Renderer-free state for source class-15/family-12 action 36
/// (`sub_6B310`).  Class-10/model-74/action-72 is a separate source path and
/// is never a consumer or reveal effect of this state. This state owns the
/// exact holder, owner/castle predicate, charge, experience, countdown and
/// SetSpell cleanup transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BeyondSightState {
    pub holder_entity_index: u16,
    pub parent_entity_index: u16,
    pub tier: u8,
    pub action: u8,
    pub active_value: i16,
    pub activation_value: i16,
    pub mana_cost: i32,
    pub mana_regen_requirement: i32,
    pub parent_mana: i32,
    pub parent_life: i32,
    pub parent_mana_regen: i32,
    pub countdown: i16,
    pub experience_awarded: i32,
    pub cleanup_requested: bool,
}

impl BeyondSightState {
    #[must_use]
    pub fn new(
        tier: u8,
        holder_entity_index: u16,
        parent_entity_index: u16,
        parent_mana: i32,
        parent_life: i32,
    ) -> Option<Self> {
        let profile = beyond_sight_tier_profile(tier)?;
        Some(Self {
            holder_entity_index,
            parent_entity_index,
            tier,
            action: BEYOND_SIGHT_ACTIVE_ACTION,
            active_value: 0,
            activation_value: profile.activation_ticks,
            mana_cost: profile.mana_cost,
            mana_regen_requirement: profile.mana_regen_requirement,
            parent_mana,
            parent_life,
            parent_mana_regen: 0,
            countdown: 64,
            experience_awarded: 0,
            cleanup_requested: false,
        })
    }

    pub fn activate(
        &mut self,
        direction_mask: u16,
        help_enabled: bool,
        events: &mut Vec<FlightEvent>,
    ) -> bool {
        let mut caster = SpellCasterState {
            entity_index: self.parent_entity_index,
            mana: self.parent_mana,
            ..SpellCasterState::default()
        };
        let mut holder = SpellActivationHolder {
            entity_index: self.holder_entity_index,
            model: BEYOND_SIGHT_FAMILY,
            level_gate: self.tier as i8,
            active_value: self.active_value,
            activation_value: self.activation_value as u16,
            mana_cost: self.mana_cost,
            ..SpellActivationHolder::default()
        };
        let accepted = activate_spell(
            &mut caster,
            Some(&mut holder),
            direction_mask,
            help_enabled,
            events,
        );
        self.parent_mana = caster.mana;
        self.active_value = holder.active_value;
        if accepted {
            self.action = BEYOND_SIGHT_ACTIVE_ACTION;
            self.cleanup_requested = false;
        }
        accepted
    }

    #[must_use]
    pub fn authoritative_predicate(&self, parent_castle_mana: Option<i32>) -> bool {
        spell_pulse_admission(
            self.parent_mana,
            self.parent_life,
            self.mana_cost,
            self.mana_regen_requirement,
            self.active_value == self.activation_value,
            parent_castle_mana,
        ) == SpellPulseAdmission::Allowed
    }

    /// Apply the source `sub_6D8B0(parent, 12, 1)` first-pulse award. The
    /// caller may publish the owning player's XP/level projection before the
    /// later `sub_68D50` predicate runs.
    pub fn award_experience_if_fresh_pulse(&mut self) -> i32 {
        if self.parent_entity_index == 0 || self.active_value != self.activation_value {
            return 0;
        }
        let profile = beyond_sight_tier_profile(self.tier).expect("validated Beyond Sight tier");
        self.experience_awarded = self
            .experience_awarded
            .wrapping_add(profile.experience_award);
        profile.experience_award
    }

    pub fn step(&mut self, parent_castle_mana: Option<i32>) -> BeyondSightStep {
        let experience_awarded = self.award_experience_if_fresh_pulse();
        self.step_after_experience_award(parent_castle_mana, experience_awarded)
    }

    /// Complete one source pulse after the ordered XP award has been applied.
    pub fn step_after_experience_award(
        &mut self,
        parent_castle_mana: Option<i32>,
        experience_awarded: i32,
    ) -> BeyondSightStep {
        let active_before = self.active_value;
        let countdown_before = self.countdown;
        let mut sustained = false;
        if self.active_value > 0 {
            if self.parent_entity_index != 0 {
                if self.authoritative_predicate(parent_castle_mana) {
                    sustained = true;
                    if self.active_value == self.activation_value {
                        self.parent_mana_regen = if self.parent_mana_regen >= 0 {
                            self.mana_cost.wrapping_neg()
                        } else {
                            self.parent_mana_regen.wrapping_sub(self.mana_cost)
                        };
                    } else if self.active_value != 0 && self.parent_mana_regen > 0 {
                        self.parent_mana_regen = 0;
                    }
                } else {
                    self.active_value = 1;
                }
            }
            self.active_value -= 1;
            if self.active_value == 0 {
                self.cleanup_requested = true;
            }
        }
        if self.countdown != 0 {
            self.countdown = self.countdown.wrapping_sub(1);
        }
        BeyondSightStep {
            active_before,
            active_after: self.active_value,
            countdown_before,
            countdown_after: self.countdown,
            experience_awarded,
            sustained,
            cleanup_requested: self.cleanup_requested,
        }
    }

    pub fn reset(&mut self) {
        self.action = BEYOND_SIGHT_ACTIVE_ACTION;
        self.active_value = 0;
        self.parent_mana_regen = 0;
        self.countdown = 64;
        self.experience_awarded = 0;
        self.cleanup_requested = false;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BeyondSightStep {
    pub active_before: i16,
    pub active_after: i16,
    pub countdown_before: i16,
    pub countdown_after: i16,
    pub experience_awarded: i32,
    pub sustained: bool,
    pub cleanup_requested: bool,
}

fn set_cast_direction(caster: &mut SpellCasterState, direction_mask: u16) {
    caster.control_flags = (caster.control_flags & !DIRECTION_BITS) | u32::from(direction_mask);
}

fn clear_pointer_action(caster: &mut SpellCasterState, holder_model: u8) {
    if caster.control_mode < 2 || (caster.control_mode == 2 && holder_model != 1) {
        caster.control_flags &= !POINTER_ACTION_BIT;
    }
}

fn journal_mana_sound(
    caster: &SpellCasterState,
    events: &mut Vec<FlightEvent>,
    source_call: SourceAudioCallTag,
) {
    mark_source_audio_call(source_call);
    events.push(FlightEvent::PrepareSound {
        #[cfg(test)]
        audio_site: MissionAudioSite::NotEnoughMana,
        entity_index: 0,
        player_index: i16::from(caster.player_color_index),
        sound_id: NOT_ENOUGH_MANA_SOUND,
    });
}

#[cfg(test)]
mod tests;
