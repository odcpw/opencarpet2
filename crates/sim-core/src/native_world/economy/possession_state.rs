//! Possession projectiles and ownership effects in the source arena.

use crate::native_world::Position;

/// The ordinary tier-0 Possession flyer created by `sub_69900`.
///
/// This deliberately carries its source class/model/action and output tuple
/// instead of sharing Castle or Fireball state. `CastPosses_65F60` only
/// retires the flyer after its model-12 allocation succeeds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PossessionProjectileRow {
    pub source_entity_index: u16,
    pub entity_rng: u16,
    /// Source `id_0x1A_26`, copied to the model-12 effect.  This is the
    /// mailbox writer identity; it is not a shortcut ownership relation.
    pub source_id_entity_index: u16,
    /// Retained creature targets can hit this flyer after slot reuse.
    /// This contact does not change its guidance or transfer ownership.
    #[serde(default)]
    pub pending_damage: i32,
    #[serde(default)]
    pub pending_attacker_entity_index: u16,
    pub holder_entity_index: u16,
    pub source_class: u8,
    pub source_model: u8,
    pub action: u8,
    pub output_class: u8,
    pub output_model: u8,
    /// Source holder mana and squared subspell radius copied by sub_69640.
    pub source_mana: i32,
    pub source_dword_10: i32,
    /// Source `word_0x96`: the arena slot selected by the one-shot
    /// `sub_67CB0` acquisition. Zero is the sentinel; keeping only the slot
    /// deliberately preserves source reuse semantics.
    pub target_source_entity_index: u16,
    /// Source control-byte bit 0x02. A failed initial acquisition is not
    /// retried on later callbacks.
    pub acquisition_attempted: bool,
    /// Source control-byte-1 bit `0x20`, set by the pass-wide `sub_159E0`
    /// threat accounting prepass after both the projectile owner and target
    /// relation resolve. This is independent of the guidance acquisition bit
    /// above and prevents a live projectile from contributing twice.
    pub threat_accounted: bool,
    pub position: Position,
    /// Source `axis_0x9A`, projected 10,240 units from the raw parent
    /// position using the wrapping A4 yaw/pitch sums. CastPosses does not
    /// consume it, but it is part of the persistent model-1 record.
    pub axis_position: Position,
    pub yaw: i16,
    pub pitch: i16,
    /// Source roll/fov carry the desired guidance yaw/pitch separately from
    /// the currently steered yaw/pitch.
    pub roll: i16,
    pub fov: i16,
    pub actual_speed: i16,
    pub minimum_speed: i16,
    pub life: i16,
    pub max_life: i16,
    pub phase: u8,
    pub active: bool,
}

/// The class-10/model-12 ownership mailbox pulse created by `NewAdd0A0C`.
/// `PossesHitMana_320E0` re-scans the live map on every callback; it does not
/// retain the collision candidate that caused the flyer to land.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PossessionEffect {
    pub source_entity_index: u16,
    pub entity_rng: u16,
    /// Source `id_0x1A_26` copied from the flyer and written into every
    /// qualifying model-39 mailbox by this callback.
    pub source_id_entity_index: u16,
    pub projectile_entity_index: u16,
    pub source_class: u8,
    pub source_model: u8,
    pub action: u8,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub life: i16,
    pub max_life: i16,
    /// A creature can still address this slot after its target is reclaimed.
    /// Contact belongs to the pulse, separate from its ownership payload.
    #[serde(default)]
    pub pending_damage: i32,
    #[serde(default)]
    pub pending_attacker_entity_index: u16,
    /// Source `dword_0x10`: actions 12/77 advance it before the life test.
    pub source_dword_10: i32,
    pub phase: u8,
    pub active: bool,
}
