//! Worm behavior across the authored/dynamic and imported package carriers.
//!
//! The enclosing campaign retains the sole source arena, numeric scheduler,
//! effect journal, reset authority, and following-pass cleanup. These modules
//! own only the carrier-specific Worm constructor and transition callbacks.

pub(crate) mod dynamic;
pub(in crate::native_world) mod imported;
pub(crate) mod mc2;
pub(crate) mod projectile;
pub(crate) mod stage;

#[cfg(test)]
mod dynamic_tests;

#[cfg(test)]
mod encounter_tests;

use crate::Position;

/// The source terrain probe reads the current actor packet and its descriptor.
#[derive(Clone, Copy, Default)]
pub(crate) struct CaveClearance<'a> {
    pub(crate) descriptors: &'a [[u8; crate::native_world::ENTITY_PARAMETER_BYTES]],
    pub(crate) historical_orientation: bool,
}

impl CaveClearance<'_> {
    fn above_ground(self, actor: &crate::native_world::EntitySnapshot) -> i32 {
        if self.historical_orientation {
            return i32::from(actor.fov);
        }

        let descriptor_clearance = actor
            .parameter_relation
            .and_then(|index| self.descriptors.get(usize::from(index)))
            .map_or(crate::level_definition::WORM_PROPERTIES.ground_clearance, |row| {
                i16::from_le_bytes([row[12], row[13]])
            });
        i32::from(actor.array_fov()) + i32::from(descriptor_clearance)
    }
}

/// Root actions shared by imported and dynamic multipart carriers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RootAction {
    Action24,
    Action25,
    Attack,
    Action27,
    Action28,
    Action29,
    Action31,
}

pub(crate) fn root_action(class: u8, action: u8) -> Option<RootAction> {
    if class != 5 {
        return None;
    }
    match action {
        24 => Some(RootAction::Action24),
        25 => Some(RootAction::Action25),
        26 => Some(RootAction::Attack),
        27 => Some(RootAction::Action27),
        28 => Some(RootAction::Action28),
        29 => Some(RootAction::Action29),
        31 => Some(RootAction::Action31),
        _ => None,
    }
}

/// The model-3-only words which are present in the source class-5 carrier but
/// are not part of the shared model-4/model-9/trader projection.  The source
/// slot remains the sole identity joining this sidecar to its root; no second
/// class-5 root is created here.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WormRuntime {
    pub source_entity_index: u16,
    pub entity_id: u16,
    pub stage_var1: u8,
    pub stage_var2: u8,
    pub stage_relation: u16,
    pub parent_entity_index: u16,
    pub stage_remaining: i16,
    pub alliance_duration: u16,
    pub damage_dword_0x5e_94: i32,
    pub word_0x32: u16,
    pub word_0x34: u16,
    pub word_0x36: i16,
    pub control_flags: u32,
    pub byte_0x43: u8,
    pub byte_0x44: u8,
    pub word_0x2c: i16,
    pub descriptor_index: u16,
    pub last_child_root_phase: u8,
    /// Particle-array pose installed by `SetEntityIndexAndRot_49CD0`; this is
    /// collision/render configuration, not the root entity orientation.
    pub render_yaw: i16,
    pub render_pitch: i16,
    pub render_roll: i16,
    pub render_fov: i16,
}

/// A linked child allocated by `sub_4B6F0` for a class-5/model-3 root.  The
/// raw chain words and action-local mailbox are retained because the child is
/// itself visited by the source cursor and participates in deterministic
/// damage, peer selection, movement, reset, and hashing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WormSegment {
    pub source_entity_index: u16,
    /// Immutable package record which constructed the model-3 root. Linked
    /// children remain scheduled after the root can enter its hide/reclaim
    /// tail, so this provenance belongs to each child at construction.
    pub root_authored_index: u16,
    pub entity_rng: u16,
    /// Source player-owner relation copied by qmemcpy and cleared by the
    /// per-body KillEntity callback after its mana conversion attempt.
    pub player_owner_entity_index: u16,
    pub parent_entity_index: u16,
    pub word_0x32: u16,
    pub word_0x34: u16,
    pub word_0x36: i16,
    pub word_0x24: u16,
    pub pending_word_0x62: u16,
    pub word_0x26: u16,
    pub word_0x96: u16,
    pub damage_dword_0x5e_94: i32,
    pub dword_0x10: i32,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub actual_speed: i16,
    pub max_life: i32,
    pub life: i32,
    pub mana: i32,
    pub control_flags: u32,
    pub model: u8,
    pub action: u8,
    pub source_byte_3e: u8,
    /// Source byte 0x39 copied from the root by `sub_4B6F0` before the
    /// constructor applies the child-specific action/phase overrides.
    pub source_byte_39: u8,
    pub byte_0x3b: u8,
    pub byte_0x43: u8,
    pub byte_0x44: u8,
    pub byte_0x46: u8,
    pub word_0x2c: i16,
    pub particle_index: u16,
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub fov: i16,
    pub render_yaw: i16,
    pub render_pitch: i16,
    pub render_roll: i16,
    pub render_fov: i16,
    pub shift_rot_x: i16,
    pub shift_rot_y: i16,
    pub position: Position,
    pub phase: u8,
    pub drawing_enabled: bool,
    pub active: bool,
}
