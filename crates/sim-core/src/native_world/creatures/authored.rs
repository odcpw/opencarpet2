//! Dispatch imported MC2 creature rows to their species-specific constructors and callbacks.
//! The campaign scheduler owns visit order and the source arena owns slot lifetime.

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

use super::super::*;
#[cfg(feature = "mc2")]
use super::{archer::mc2 as archer, dragon, settlements::trader};

/// Update the root's source proximity countdown and return the cadence inherited by its children.
pub(crate) fn step_root_proximity(
    root: &mut ImportedCreature,
    control_flags: u32,
    player: Position,
) -> Option<u8> {
    // These constructors initialize source byte3A to zero and never write it.
    let mut countdown = creatures::proximity::ProximityCountdown {
        remaining: root.source_byte_39,
        delay: 0,
    };
    let inherited = countdown.step(root.life, control_flags, root.position, player);
    root.source_byte_39 = countdown.remaining;
    inherited
}

#[cfg(all(test, feature = "mc2"))]
mod tests;

/// Authored class-5/model-3, model-4, or model-9 source rows reached by a
/// Level 2 producer.  Model 4 is the `AddArchers_4BA10` group-20 constructor;
/// model 3 and model 9 remain the model-45 group-22 creature roots.
/// group-22 callback.  The pinned constructors are live arena entities (not
/// narrative markers): model 3 is the 9,000-life creature root and model 9
/// is the 1,000-life creature root.  Their detailed action callbacks remain
/// a later creature slice, but allocation, source ordering, map linkage,
/// reset, and cursor visits are source-backed here.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportedCreature {
    pub source_entity_index: u16,
    pub entity_rng: u16,
    pub authored_index: u16,
    pub model: u8,
    pub action: u8,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub actual_speed: i16,
    pub max_life: i32,
    pub life: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub subspell_index: u16,
    pub dword_0x10: i32,
    /// Pending `str_0x5E_94.word_0x62_98` consumed by `sub_2A6B0`.
    pub pending_word_0x62: u16,
    /// Current target `word_0x26_38` written by `sub_2A6B0`.
    pub word_0x26: u16,
    /// Fallback/child link `word_0x24_36` written on the byte-0x3B-zero
    /// branch of `sub_2A6B0`.
    pub word_0x24: u16,
    /// Source `byte_0x3B_59`, retained for authored source mailbox branches.
    pub byte_0x3b: u8,
    /// Target relation `word_0x96_150` inspected by the action-25 wrapper.
    pub word_0x96_150: u16,
    /// Source selector `byte_0x46_70` used by the action-25 wrapper.
    pub byte_0x46_70: u8,
    pub particle_index: u16,
    pub source_byte_3e: u8,
    /// AddTrader_4C0B0's fixed byte-0x39 cadence value; other authored
    /// class-5 constructors leave this field at the NewEvent zero.
    pub source_byte_39: u8,
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub fov: i16,
    pub shift_rot_x: i16,
    pub shift_rot_y: i16,
    pub position: Position,
    pub phase: u8,
    pub drawing_enabled: bool,
    pub active: bool,
}

/// Source fields required by class-5 families that are not shared by every
/// class-5 constructor. Keeping this keyed sidecar separate avoids forcing
/// unrelated model-3/model-9 rows to manufacture Trader-only state while the
/// source slot remains the single identity joining both records.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportedCreatureRuntime {
    pub source_entity_index: u16,
    pub byte_0x38: u8,
    pub xtype: u8,
    pub descriptor_index: u16,
    pub pending_damage: i32,
    pub linked_head: u16,
}
