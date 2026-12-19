//! Authored class-5/model-19 Firefly construction, patrol, roaming, and charge.
//!
//! The ordinary actions 159, 153, 154, and 155 plus the 156/157 death tail are
//! implemented here. Fireball emission, death conversion, and reclaim use the
//! shared dynamic arena rather than a Level-1-only creature path.

use crate::native_world::{ImportedCreature, ImportedCreatureRuntime, next_rng16};

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

pub(crate) mod portable;
pub(crate) mod linked;

#[cfg(feature = "mc2")]
use super::super::{
    ENTITY_DRAW_DISABLED_BIT, EntitySnapshot,
    ArenaObjectKind,
    EconomyEvent, WorldObjectState, RenderableMapSeed, RuntimeRelation,
};
#[cfg(feature = "mc2")]
use crate::campaign::source_arena::{CreatureRootOrigin, SourceArena, SourceEntityHandle};
#[cfg(feature = "mc2")]
use crate::goat::GoatPlayerTarget;
use crate::level_definition::FIREFLY_CLASS_PROPERTIES;
#[cfg(feature = "mc2")]
use crate::native_world::{ParticleParameter, RuntimeSnapshot, SessionTerrain};
use crate::{FlightWorld, Position};

pub(crate) const FIREFLY_MODEL: u8 = 19;
pub(crate) const FIREFLY_IDLE_ACTION: u8 = 152;
pub(crate) const FIREFLY_ROAM_ACTION: u8 = 153;
pub(crate) const FIREFLY_ATTACK_ACTION: u8 = 154;
pub(crate) const FIREFLY_LINKED_ACTION: u8 = 155;
pub(crate) const FIREFLY_PRE_KILL_ACTION: u8 = 156;
pub(crate) const FIREFLY_KILL_ACTION: u8 = 157;
pub(crate) const FIREFLY_STAGE_ACTION: u8 = 159;
/// MC2 source selectors and sprite dimensions supplied to Firefly consumers.
pub(crate) struct Mc2FireflyAssets {
    pub(crate) descriptor: u16,
    pub(crate) particle: u16,
    pub(crate) shift_x: i16,
    pub(crate) shift_y: i16,
    pub(crate) charge_sound_base: u16,
}

pub(crate) const MC2_FIREFLY_ASSETS: Mc2FireflyAssets = Mc2FireflyAssets {
    descriptor: 88,
    particle: 287,
    shift_x: 85,
    shift_y: 51,
    charge_sound_base: 43,
};

const FIREFLY_GUARD_REACH: i32 = 3_072;
const FIREFLY_LINKED_SEPARATION: i32 = 256;
const FIREFLY_ORBIT_RADIUS: i16 = 2_048;
const FIREFLY_ORBIT_REACHED_DISTANCE: u32 = 1_280;
pub(crate) const FIREFLY_CHARGE_DURATION: i32 = 24;
pub(crate) const FIREFLY_CHARGE_CONTACT_RANGE: u32 = 768;
/// Imported reset roots have source-slot identity, not an authored placement
/// index. Keep that provenance disjoint from the 1,200 authored records.
pub(crate) const IMPORTED_FIREFLY_AUTHORED_INDEX: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyAttackTarget {
    pub(crate) entity_index: u16,
    pub(crate) class: u8,
    pub(crate) model: u8,
    pub(crate) position: Position,
    pub(crate) yaw: i16,
    pub(crate) live: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct FireflyAttackStep {
    pub(crate) live: bool,
    pub(crate) sound_id: Option<u16>,
    pub(crate) contact: Option<FireflyContact>,
    pub(crate) fireball: Option<FireflyFireballLaunch>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyContact {
    pub(crate) target_entity_index: u16,
    pub(crate) attacker_entity_index: u16,
    pub(crate) damage: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyFireballLaunch {
    pub(crate) owner_entity_index: u16,
    pub(crate) target_entity_index: u16,
    pub(crate) target_class: u8,
    pub(crate) target_model: u8,
    pub(crate) constructor_position: Position,
    pub(crate) position: Position,
    pub(crate) target_position: Position,
    pub(crate) yaw: i16,
    pub(crate) pitch: i16,
    pub(crate) payload: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyStageRoute {
    pub(crate) stage_var1: u8,
    pub(crate) stage_var2: u8,
    pub(crate) target: Position,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct FireflyLifecycleStep {
    pub(crate) handled: bool,
    pub(crate) retained_for_epilogue: bool,
    pub(crate) pre_kill_credit: Option<u16>,
    pub(crate) post_stage_scan: Option<u8>,
    pub(crate) death_due: bool,
}

/// Current child-chain outcome after the direct mailbox write, and the
/// source class/model at the resulting attacker address.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FireflyDamageObservation {
    child: Option<(i32, u16)>,
    attacker_is_firefly: bool,
}

impl FireflyDamageObservation {
    pub(crate) fn without_child(attacker_is_firefly: bool) -> Self {
        Self { child: None, attacker_is_firefly }
    }
}

fn leave_firefly_link(source: &mut ImportedCreature, state: &mut AuthoredFireflyRuntime) {
    source.action = FIREFLY_ROAM_ACTION;
    state.linked_entity_index = 0;
}

fn apply_firefly_wander(source: &mut ImportedCreature) {
    portable::wander(source);
}

use crate::combat::collision::squared_wrapping_xy_distance;

fn firefly_distance_3d(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    let dz = i32::from(right.z.wrapping_sub(left.z));
    crate::legacy_sqrt(
        dx.wrapping_mul(dx)
            .cast_unsigned()
            .wrapping_add(dy.wrapping_mul(dy).cast_unsigned())
            .wrapping_add(dz.wrapping_mul(dz).cast_unsigned()),
    )
}

#[cfg(all(test, feature = "mc2"))]
#[path = "firefly/tests.rs"]
mod tests;

/// Mutable state specific to authored class-5/model-19 Fireflies. The generic
/// class-5 root remains the source entity authority; this sidecar carries the
/// StageVar, descriptor, movement, and peer-link fields used by their actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredFireflyRuntime {
    pub source_entity_index: u16,
    /// Source `id_0x1A`; distinct from the player/mana owner at word 0x94.
    pub entity_id: u16,
    /// Authored record identity, absent for imported and summoned Fireflies.
    pub authored_index: Option<u16>,
    /// Source parentId word (compact source record offset 44).
    pub parent_entity_index: u16,
    /// Generation of the parent when the child was created.
    pub parent_generation: u32,
    /// Source word_0x2E countdown (compact source record offset 50).
    pub word_0x2e: u16,
    /// Source word_0x30, the original Alliance duration used for blinking.
    pub alliance_duration: u16,
    /// Source word_0x4A, preserving the stage to restore after Alliance.
    pub stage_relation: u16,
    /// Source `word_0x32`, the Firefly peer-follow relation. This is not the
    /// class-5 child-chain `word_0x34` carried by the generic runtime state.
    pub linked_entity_index: u16,
    pub control_flags: u32,
    pub byte_0x38: u8,
    pub xtype: u8,
    pub descriptor_index: u16,
    pub stage_var1: u8,
    pub stage_var2: u8,
    pub stage_target: Position,
    pub movement_blocked: bool,
}
