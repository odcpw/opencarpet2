//! Live Castle roots, construction children, and spell projectiles.

use crate::native_world::{Position, ENTITY_DRAW_DISABLED_BIT};

/// State of a Castle root, its construction, defenders, and damage mailbox.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CastleState {
    pub source_entity_index: u16,
    pub(crate) slot_generation: u32,
    pub(crate) owner_slot_generation: u32,
    /// Source `id_0x1A_26` copied into Castle child records. This is kept
    /// separate from the player/owner relation used by economy arbitration.
    pub source_id_entity_index: u16,
    /// Source `playerEntityIndex_0x94_148`, used by `sub_61000` for
    /// mana credit independently of the Castle's owning `id_0x1A_26`.
    pub player_entity_index: u16,
    pub source_class: u8,
    pub source_model: u8,
    pub source_byte_38: u8,
    pub source_particle_parameter: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    /// Pose angles from NewEvent/reset, distinct from the mutable BUILD
    /// collision axes below. Current actor targets read these fields.
    pub source_yaw: i16,
    pub source_roll: i16,
    /// Source `axis_0x9A_154x`: the construction/child anchor is distinct
    /// from the root's terrain-synchronised position.
    pub anchor_position: Position,
    pub life: i32,
    pub max_life: i32,
    pub mana: i32,
    pub mana_capacity: i32,
    pub pending_damage: i32,
    pub pending_attacker_entity_index: u16,
    pub killer_entity_index: u16,
    pub control_flags: u32,
    pub timer: u16,
    pub phase: u8,
    /// Root action (`4` stable, `5` construction, `6` destruction) and the
    /// source construction substate used by `BeginOfCastleCreation_5FA70`.
    pub action: u8,
    pub build_state: u8,
    pub level: u8,
    pub construction_slot: u16,
    pub defense_slot: u16,
    pub construction_model: u8,
    pub construction_action: u8,
    pub construction_control_flags: u32,
    pub construction_parent_slot: u16,
    pub construction_owner_entity_index: u16,
    pub construction_id: u16,
    pub construction_position: Position,
    pub defense_model: u8,
    pub defense_action: u8,
    pub defense_control_flags: u32,
    pub defense_parent_slot: u16,
    pub defense_owner_entity_index: u16,
    pub defense_id: u16,
    pub defense_position: Position,
    pub child_chain_slots: [u16; 2],
    pub child_chain_models: [u8; 2],
    pub child_chain_active: [bool; 2],
    /// Source `word_0x34_52` head/tail and ordered model-79 chain created by
    /// `sub_613D0`.  The fixed array covers the largest pinned stage (eight
    /// controllers) without introducing an allocation into this Copy state.
    pub controller_chain_slots: [u16; 8],
    pub controller_chain_count: u8,
    pub controller_chain_head: u16,
    pub controller_chain_tail: u16,
    /// Source `SetShiftByCastle_49EC0` particle axes.  The destruction tail
    /// then overrides yaw/fov with `-8192/0x4000` before `sub_60810` and
    /// `sub_613D0` run.
    pub shift_pitch: i16,
    pub shift_roll: i16,
    pub shift_yaw: i16,
    pub shift_fov: i16,
    /// Source root words touched by `sub_5FCA0_destroy_castle_level` after
    /// the post-downgrade economy/defender walk.
    pub source_word_2e: u16,
    pub source_word_30: u16,
    /// Source Castle upgrade mailbox (`word_0x7C`/`word_0x80`).  The
    /// class-10/model-43/action-45 product writes the player id here; the
    /// action-4 root consumes it on its next source visit.
    pub source_word_7c: u16,
    pub source_word_80: u16,
    pub upgrade_holder_clear_pending: bool,
    /// Source `sub_5FF50` model-3 holder slots. The pinned stage table
    /// requires at most three defenders; inactive/dead slots are replaced in
    /// source order after a stage transition.
    pub defender_slots: [u16; 3],
    pub defender_count: u8,
    /// Source owner aggregate counters (`dword_0x12E_302` and
    /// `dword_0x13C_316`) rebuilt by `sub_5FF50`.
    pub defender_total_mana: i32,
    pub defender_total_max_mana: i32,
    /// Per-holder source `word_0x96_150` target relation: Castle root slot
    /// or the selected nearest mana-sphere slot.
    pub defender_target_spheres: [u16; 3],
    /// Source `sub_5FF50` model-15 tail slots (`array_0x5C_92`).
    #[serde(with = "crate::snapshot_serde::array")]
    pub auxiliary_slots: [u16; 34],
    pub auxiliary_count: u8,
    pub auxiliary_cooldown: u8,
    #[serde(with = "crate::snapshot_serde::array")]
    pub auxiliary_positions: [Position; 34],
    #[serde(with = "crate::snapshot_serde::array")]
    pub auxiliary_yaws: [u16; 34],
    #[serde(with = "crate::snapshot_serde::array")]
    pub auxiliary_rolls: [u16; 34],
    #[serde(with = "crate::snapshot_serde::array")]
    pub auxiliary_player_entity_indices: [u16; 34],
    pub construction_child_active: bool,
    pub defense_child_active: bool,
    pub active: bool,
}

/// The ordinary human Castle spell flyer created by `sub_69AB0`.
///
/// This class-9/model-10 row is deliberately separate from the later
/// class-3/model-2 Castle seed.  A failed root allocation leaves this flyer
/// live so the source collision callback can retry it on a later pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CastleProjectile {
    pub source_entity_index: u16,
    pub entity_rng: u16,
    pub owner_entity_index: u16,
    pub holder_entity_index: u16,
    /// Source holder `subSpellIndex_0x2E` copied by `sub_69AB0` after the
    /// successful class-9/model-10 allocation.
    pub source_subspell_index: u16,
    /// Source holder `mana_0x94` copied into the new flyer payload.
    pub source_mana: i32,
    /// Source parent `Type_str_164.byte_0x154`, transferred to the flyer and
    /// cleared on the parent only after allocation succeeds.
    pub source_a4_byte_154: u8,
    pub position: Position,
    /// Source `axis_0x9A_154x` target used after the gate-only first tick.
    pub axis_position: Position,
    pub target_position: Position,
    pub target_anchor: Position,
    pub source_class: u8,
    pub source_model: u8,
    pub source_byte_43: u8,
    pub source_byte_44: u8,
    pub source_word_96: u16,
    pub target_castle_slot: u16,
    /// Source flyer orientation used by 66D00's landing bounce.
    pub yaw: i16,
    pub pitch: i16,
    /// Source roll/fov hold the last desired guidance angles.
    pub(crate) source_roll: i16,
    pub(crate) source_fov: i16,
    /// SetEntityIndexAndRot binds these collision axes from particle 18.
    pub(crate) collision_shape: crate::combat::area::Shape,
    pub actual_speed: i16,
    pub minimum_speed: i16,
    pub life: i32,
    pub max_life: i32,
    pub control_flags: u32,
    pub site_rejected: bool,
    pub active: bool,
    pub drawing_disabled: bool,
}

/// One source-linked construction/defense child record. The root keeps the
/// current slots for quick dispatch, while this ordered chain mirrors the
/// source `next_0` walk used by state 4's model-42 scan.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CastleChild {
    pub source_entity_index: u16,
    /// Source `NewEvent_4A050` rand_0x14 seed (slot + global D41A0 rand).
    pub entity_rng: u16,
    pub id_entity_index: u16,
    /// Source allocation class.  The model-15 auxiliary tail is class 5;
    /// construction, controller, and defense children use source class 10.
    pub source_class: u8,
    pub parent_entity_index: u16,
    pub owner_entity_index: u16,
    /// Source playerEntityIndex relation.  For model-15 auxiliary rows this
    /// is copied from the Castle root id.
    pub player_entity_index: u16,
    pub position: Position,
    /// Source `axis_0x9A_154x`. The model-79 defense callback captures its
    /// pre-hover position here before applying the signed six-unit height
    /// adjustment; it is distinct from the live entity position.
    pub axis_position: Position,
    pub model: u8,
    pub action: u8,
    pub mana: i32,
    pub max_mana: i32,
    /// Source `NewEvent_4A050` life/speed defaults retained for the typed
    /// model-3/action-9 `AddBallon_60AB0` holder path.
    pub life: i32,
    pub max_life: i32,
    /// Source `actSpeed_0x82_130`. Model-15 action 121 starts at its fixed
    /// descriptor minimum of 30 and action 122 sets it to zero while aiming.
    pub speed: i16,
    /// Source `word_0x96_150`. Castle defenders use it for a ManaSphere;
    /// model-15 auxiliaries use the same raw relation for their player target.
    pub target_sphere_slot: u16,
    /// Source damage mailbox `dword_0x5E_94` / `word_0x62_98` and the two
    /// attacker relations written by `sub_23C40` / `sub_23E60`.
    pub pending_damage: i32,
    pub pending_attacker_entity_index: u16,
    pub damage_attacker_entity_index: u16,
    pub killer_entity_index: u16,
    /// Source `byte_0x3E_62`, advanced by the common entity epilogue.
    /// Castle defender retargeting is gated by the parent Castle's phase.
    pub source_byte_3e: u8,
    /// Source constructor cadence byte `byte_0x39_57`. A non-zero value gates
    /// the action-121 class-3 target scan.
    pub source_byte_39: u8,
    /// Source `byte_0x3B_59`, kept distinct from the source map-chain byte.
    pub source_byte_3b: u8,
    /// Source `byte_0x46_70`: the MSPRD stage for class-10/model-41, or the
    /// DATA_BUILD stage selector for class-10/model-42; it is also reused as
    /// the Cave defender's sound debounce timer in `sub_60D50`.
    pub cave_collision_cooldown: u8,
    /// Source construction callback clock (`dword_0x10_16`).
    pub source_dword_10: i32,
    /// Source construction callback height word (`word_0x2E_46`).
    pub source_word_2e: i16,
    /// Source construction callback target (`subSpellIndex_0x2A_42`).
    pub construction_target_height: i16,
    /// Source `subSpellIndex_0x2A_42` for non-construction child products.
    pub source_subspell_index: u16,
    pub yaw: u16,
    pub roll: u16,
    /// Source particle/visual selector written by `SetEntityIndexAndRot`.
    pub visual_index: u16,
    pub control_flags: u32,
    /// Source `word_0x32_50` / `word_0x34_52` links.  `chain_previous_slot`
    /// is the root or prior model-79 child; `chain_next_slot` is updated on
    /// that predecessor when the next child is committed.
    pub chain_previous_slot: u16,
    pub chain_next_slot: u16,
    /// Raw model-79 fields written by `sub_613D0`: byte `0x43` carries the
    /// selected player stage coefficient and word `0x4A` carries the BUILD
    /// stage index.  The fixed profile binds byte `0x43` to the imported
    /// player `array_0x24E[9 + level]` coefficient; it defaults to the
    /// explicit identity value `1` when that nested player export is absent.
    pub source_byte_43: u8,
    pub source_word_4a: u16,
    pub active: bool,
}

impl CastleChild {
    #[must_use]
    pub(crate) const fn drawing_disabled(&self) -> bool {
        self.control_flags & ENTITY_DRAW_DISABLED_BIT != 0
    }
}

impl crate::native_world::WorldObjectState {
    #[must_use]
    pub fn castle(&self) -> Option<CastleState> {
        if self.local_player_entity_index == 0 {
            return None;
        }
        {
            self.castle_for_owner(self.local_player_entity_index)
                .copied()
                .or_else(|| {
                    self.castle
                        .iter()
                        .filter(|castle| {
                            castle.owner_entity_index == self.local_player_entity_index
                                && self.slot_generation(castle.owner_entity_index)
                                    == castle.owner_slot_generation
                                && (castle.level == 0 || !castle.active)
                                && self.slot_generation(castle.source_entity_index)
                                    == castle.slot_generation
                        })
                        .max_by_key(|castle| castle.active)
                        .copied()
                })
        }
    }

    /// Resolve a live Castle by its source slot, rather than assuming that
    /// the local player's Castle is the target of every world interaction.
    pub(crate) fn castle_at(&self, slot: u16) -> Option<&CastleState> {
        self.castle_entry(slot).filter(|castle| castle.active)
    }

    pub(crate) fn castle_at_mut(&mut self, slot: u16) -> Option<&mut CastleState> {
        self.castle_entry_mut(slot).filter(|castle| castle.active)
    }

    pub(crate) fn castle_entry(&self, slot: u16) -> Option<&CastleState> {
        let generation = self.slot_generation(slot);
        self.castle.iter().find(|castle| {
            castle.source_entity_index == slot && castle.slot_generation == generation
        })
    }

    pub(crate) fn castle_entry_mut(&mut self, slot: u16) -> Option<&mut CastleState> {
        let generation = self.slot_generation(slot);
        self.castle.iter_mut().find(|castle| {
            castle.source_entity_index == slot && castle.slot_generation == generation
        })
    }

    pub(crate) fn live_castles(&self) -> impl Iterator<Item = &CastleState> {
        self.castle.iter().filter(|castle| {
            castle.active
                && self.slot_generation(castle.source_entity_index) == castle.slot_generation
        })
    }

    pub(crate) fn castle_for_owner(&self, owner: u16) -> Option<&CastleState> {
        let &(owner_generation, slot, root_generation) = self.castle_links.get(&owner)?;
        if self.slot_generation(owner) != owner_generation
            || self.slot_generation(slot) != root_generation
        {
            return None;
        }
        self.castle_at(slot).filter(|castle| {
            castle.owner_entity_index == owner && castle.owner_slot_generation == owner_generation
        })
    }

    pub(crate) fn bind_local_castle_owner(&mut self, owner: u16) {
        self.local_player_entity_index = owner;
    }

    pub(super) fn link_castle_owner(&mut self, owner: u16, slot: u16) {
        let owner_generation = self.slot_generation(owner);
        let root_generation = self.slot_generation(slot);
        self.castle_links
            .insert(owner, (owner_generation, slot, root_generation));
    }

    #[cfg(test)]
    pub(crate) fn set_castle_mana_prerequisite_for_test(
        &mut self,
        castle_slot: u16,
        mana: i32,
    ) -> bool {
        let Some(castle) = self.castle_at_mut(castle_slot) else {
            return false;
        };
        // This cfg(test)-only seam stages the complete upstream Castle-mana
        // prerequisite. Preserve the injected payload through the ordinary
        // Castle upkeep callback instead of letting a level-one capacity cap
        // turn a downstream objective/gate test into a Castle-upgrade test.
        castle.mana_capacity = castle.mana_capacity.max(mana);
        castle.mana = mana;
        true
    }

}
