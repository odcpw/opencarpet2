#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub use campaign_bindings::*;

use super::*;
#[cfg(feature = "mc2")]
use crate::game_session::{TerrainSample, TerrainWindowRequest};
#[cfg(feature = "mc2")]
use std::sync::Arc;

#[path = "terrain_topology.rs"]
mod terrain_topology;
use terrain_topology::{terrain_corner_catalog, terrain_generation_table};

/// A fail-closed package or closure validation error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeWorldError(String);

impl NativeWorldError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for NativeWorldError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for NativeWorldError {}

pub(super) type Result<T> = std::result::Result<T, NativeWorldError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MapType {
    Day,
    Night,
    Cave,
}

impl MapType {
    pub(super) fn decode(id: u8, name: &str) -> Result<Self> {
        match (id, name) {
            (0, "Day") => Ok(Self::Day),
            (1, "Night") => Ok(Self::Night),
            (2, "Cave") => Ok(Self::Cave),
            _ => Err(NativeWorldError::new(format!(
                "unsupported or inconsistent map type {id}/{name}"
            ))),
        }
    }

    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::Day => 0,
            Self::Night => 1,
            Self::Cave => 2,
        }
    }

    #[must_use]
    pub const fn profile(self) -> FlightProfile {
        match self {
            Self::Day | Self::Night => FlightProfile::OUTDOOR,
            Self::Cave => FlightProfile::CAVE,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum EntityAuthority {
    Inactive,
    FrozenObserved,
    PlayerFlightLive,
    SpellActivationLive,
    GoatLive,
    VillagerLive,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EntitySnapshot {
    pub index: u16,
    /// Original `id_0x1A_26`, used as the sample arbitration flag for
    /// positional sound IDs 37 and 39. This is distinct from the pool slot.
    pub source_id: u16,
    pub authority: EntityAuthority,
    pub active: bool,
    pub max_life: i32,
    pub life: i32,
    pub next_relation: Option<u16>,
    pub class: u8,
    pub model: u8,
    pub control_flags: u32,
    pub entity_rng: u16,
    pub action: u8,
    pub action_marker: i8,
    pub level_gate: i8,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub fov: i16,
    pub phase: u8,
    /// Source `subSpellIndex_0x2A_42` (the low word exported at bytes
    /// 46..48 after the four-byte entity header). `SetSpell_6D5E0` carries
    /// this into allocated spell holders.
    pub subspell_index: u16,
    /// Source `byte_0x3B_59`, exported at byte 63 after the four-byte entity
    /// header and written by `SetSpell_6D5E0`.
    pub byte_3b: u8,
    /// Source `byte_0x3C_60`, reset by `SetSpell_6D5E0`.
    pub byte_3c: u8,
    /// Source `fontTypeIndex_0x3D_61`, reset by `SetSpell_6D5E0`.
    pub font_type_index: u8,
    pub active_value: i16,
    pub activation_value: u16,
    /// Source `manaRegen_0x88_136`, exported at bytes 140..144 after the
    /// four-byte entity header.
    pub mana_regen: i32,
    pub actual_speed: i16,
    /// Source `maxMana_0x8C_140`, exported at bytes 144..148. `mana_cost`
    /// remains as the historical activation-cost name for callers that use
    /// the lossless entity projection.
    pub max_mana: i32,
    pub mana_cost: i32,
    pub mana: i32,
    /// Signed source field at record offset 94. Active renderable rows use a
    /// non-negative index into the 347-row particle presentation table.
    pub particle_parameter_index: Option<u16>,
    pub parameter_relation: Option<u16>,
    pub special_relation: EntitySpecialRelation,
    pub(crate) record: Box<[u8]>,
}

impl EntitySnapshot {
    #[must_use]
    pub fn record_bytes(&self) -> &[u8] {
        &self.record
    }

    /// Bind the reset-time XY half extents consumed by imported switch
    /// overlap callbacks. These are render-pose fields in the source record,
    /// but class-11 model-0/model-1 callbacks use them as their strict
    /// horizontal overlap bounds.
    pub(crate) fn set_source_overlap_half_extents(&mut self, half_width: i16, half_depth: i16) {
        self.record[88..90].copy_from_slice(&half_width.to_le_bytes());
        self.record[90..92].copy_from_slice(&half_depth.to_le_bytes());
    }

    /// Raw source `playerEntityIndex_0x94_148`, exported four bytes after the
    /// original source offset because the package record carries a four-byte
    /// header.  This relation is distinct from `parentId_0x28` and from the
    /// presentation `source_id`.
    #[must_use]
    pub fn source_player_entity_index(&self) -> u16 {
        u16::from_le_bytes([self.record[152], self.record[153]])
    }

    /// Keep the source `playerEntityIndex_0x94_148` relation in the lossless
    /// record when an authoritative callback claims a dynamic target.
    pub(crate) fn set_source_player_entity_index(&mut self, player_entity_index: u16) {
        self.record[152..154].copy_from_slice(&player_entity_index.to_le_bytes());
    }

    /// Return the source draw-disable state written by
    /// `DisableEntityDrawing04_57F10`. This is byte 17 bit 2 (the 0x400 bit
    /// of the control dword), not byte 16 bit 0 used by pickup ownership.
    #[must_use]
    pub const fn drawing_disabled(&self) -> bool {
        self.control_flags & ENTITY_DRAW_DISABLED_BIT != 0
    }

    /// Apply the source draw-disable write to both the typed control dword
    /// and its lossless exported record bytes.
    pub(crate) fn disable_drawing(&mut self) {
        self.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        self.record[16..20].copy_from_slice(&self.control_flags.to_le_bytes());
    }

    pub(crate) fn set_map_links(&mut self, old: u16, next: u16) {
        self.record[26..28].copy_from_slice(&old.to_le_bytes());
        self.record[28..30].copy_from_slice(&next.to_le_bytes());
    }

    /// Retain the packet after `sub_57F20`: its caller unlinks the actual map
    /// chain, then `SetMapEntity_57E50`'s map bit and the source class are zero.
    pub(crate) fn reclaim_source_row(&mut self) {
        self.set_control_flags(self.control_flags & !4);
        self.active = false;
        self.authority = EntityAuthority::Inactive;
        self.class = 0;
        self.record[2] = 0;
        self.record[67] = 0;
    }

    /// Preserve model39's physical fields through sub57F20. Its next_0
    /// remains readable by the current source list until NewEvent resets it.
    pub(crate) fn retain_mana_sphere_source(&mut self, source: &ManaSphere) {
        self.model = 39;
        self.record[68] = 39;
        self.set_source_action(source.action);
        self.set_position(source.position);
        self.set_entity_rng(source.entity_rng);
        self.set_yaw(source.yaw);
        self.set_source_roll(source.roll);
        self.set_actual_speed(source.actual_speed);
        self.set_life(source.life);
        self.set_max_life(source.max_life);
        self.set_phase(source.phase);
        self.set_source_word_2c(source.vertical_velocity);
        self.set_mana(source.mana);
        self.set_source_player_entity_index(source.player_entity_index);
        self.set_source_word_96(source.assigned_defender_slot);
        self.set_control_flags(source.control_flags);
        self.record[86..88].copy_from_slice(&source.collision_yaw.to_le_bytes());
        self.set_source_overlap_half_extents(source.collision_pitch, source.collision_roll);
        self.record[92..94].copy_from_slice(&source.collision_fov.to_le_bytes());
        self.reclaim_source_row();
    }

    /// Update the source position while keeping the lossless record projection
    /// in lockstep.  Level 2 switch tests and the future objective bridge use
    /// this seam instead of mutating a typed cache and leaving stale bytes.
    pub(crate) fn set_position(&mut self, position: Position) {
        self.position = position;
        self.record[80..82].copy_from_slice(&position.x.to_le_bytes());
        self.record[82..84].copy_from_slice(&position.y.to_le_bytes());
        self.record[84..86].copy_from_slice(&position.z.to_le_bytes());
    }

    /// Keep the source orientation field in lockstep with a callback write.
    pub(crate) fn clear_orientation(&mut self) {
        self.set_yaw(0);
        self.set_pitch(0);
        self.set_source_roll(0);
        self.set_fov(0);
    }

    pub(crate) fn set_yaw(&mut self, yaw: i16) {
        self.yaw = yaw;
        self.record[32..34].copy_from_slice(&yaw.to_le_bytes());
    }

    /// Keep the source entity pitch in lockstep with a callback write.
    pub(crate) fn set_pitch(&mut self, pitch: i16) {
        self.pitch = pitch;
        self.record[34..36].copy_from_slice(&pitch.to_le_bytes());
    }

    /// Keep the source `roll_0x20_32` field in lockstep with the Nyphur
    /// movement helper's target-heading write.
    pub(super) fn set_source_roll(&mut self, roll: i16) {
        self.record[36..38].copy_from_slice(&roll.to_le_bytes());
    }

    /// Raw source `roll_0x20_32`, kept separate from the exported fov word.
    pub(crate) fn source_roll(&self) -> i16 {
        i16::from_le_bytes([self.record[36], self.record[37]])
    }

    /// Keep the source entity FOV word in lockstep with a callback write.
    pub(super) fn set_fov(&mut self, fov: i16) {
        self.fov = fov;
        self.record[38..40].copy_from_slice(&fov.to_le_bytes());
    }

    /// Keep the source callback speed field in lockstep with its typed cache.
    pub(crate) fn set_actual_speed(&mut self, actual_speed: i16) {
        self.actual_speed = actual_speed;
        self.record[134..136].copy_from_slice(&actual_speed.to_le_bytes());
    }

    /// Raw source `minSpeed_0x84_132`, exported four bytes after the source
    /// offset and consumed by the Nyphur movement callbacks.
    pub(crate) fn minimum_speed(&self) -> i16 {
        i16::from_le_bytes([self.record[136], self.record[137]])
    }

    /// Keep the source maximum-life field in lockstep with its typed cache.
    pub(crate) fn set_max_life(&mut self, max_life: i32) {
        self.max_life = max_life;
        self.record[8..12].copy_from_slice(&max_life.to_le_bytes());
    }

    pub(crate) fn set_max_mana(&mut self, max_mana: i32) {
        self.max_mana = max_mana;
        self.record[144..148].copy_from_slice(&max_mana.to_le_bytes());
    }

    /// Bind one immutable semantic frame-zero health value before the live
    /// generation is exposed. Ordinary callbacks retain the narrower setters.
    pub(crate) fn bind_frame_zero_max_life(&mut self, max_life: i32) {
        self.set_max_life(max_life);
        self.set_life(max_life);
    }

    /// Keep the source life field in lockstep with a common AI upkeep write.
    pub(crate) fn set_life(&mut self, life: i32) {
        self.life = life;
        self.record[12..16].copy_from_slice(&life.to_le_bytes());
    }

    /// Keep source `subSpellIndex_0x2A_42` in lockstep with a callback-owned
    /// controller clock.
    pub(crate) fn set_subspell_index(&mut self, subspell_index: u16) {
        self.subspell_index = subspell_index;
        self.record[46..48].copy_from_slice(&subspell_index.to_le_bytes());
    }

    /// Keep the source mana field in lockstep with a common AI upkeep write.
    pub(super) fn set_mana(&mut self, mana: i32) {
        self.mana = mana;
        self.record[148..152].copy_from_slice(&mana.to_le_bytes());
    }

    /// Keep the source mana-regeneration field in lockstep with a common AI
    /// upkeep write.
    pub(super) fn set_mana_regen(&mut self, mana_regen: i32) {
        self.mana_regen = mana_regen;
        self.record[140..144].copy_from_slice(&mana_regen.to_le_bytes());
    }

    /// Borrow the source `str_0x5E_94` payload cleared by `sub_12A70` while
    /// the AI cooldown carrier is active.
    pub(super) fn source_upkeep_mailbox(&self) -> &[u8] {
        &self.record[98..134]
    }

    pub(super) fn source_upkeep_word_7a(&self) -> u16 {
        self.pending_player_effect(crate::combat::actors::PlayerEffectLane::Duel)
            .map_or(0, |hit| hit.attacker)
    }

    /// Safe compatibility adapter for `sub_10C80` modes 3/4. The four-byte
    /// export header is excluded; both six-byte lanes belong to THIS entity.
    /// The effect owner supplies the real source-overlap result.
    pub fn submit_player_effect_contact(
        &mut self,
        lane: crate::combat::actors::PlayerEffectLane,
        payload: u16,
        attacker_source_id: u16,
        overlaps: bool,
    ) -> bool {
        let bytes = (&mut self.record[98..134])
            .try_into()
            .expect("36-byte actor mailbox");
        crate::combat::actors::PlayerEffectMailboxesMut::new(bytes).submit_overlap(
            lane,
            payload,
            attacker_source_id,
            self.source_id,
            self.class,
            overlaps,
        )
    }

    /// Observations and consumers read the same record as effect producers.
    #[must_use]
    pub fn pending_player_effect(
        &self,
        lane: crate::combat::actors::PlayerEffectLane,
    ) -> Option<crate::combat::actors::PlayerEffectHit> {
        crate::combat::actors::pending_player_effect(
            self.record[98..134]
                .try_into()
                .expect("36-byte actor mailbox"),
            lane,
        )
    }

    /// `5EFA0` effect order is Duel, StealMana, ordinary damage. Dead players
    /// retain effects; successful consumption clears only the lane's owner.
    /// The spell owner implements the transfer/tether, not an adjacent entity.
    pub fn take_player_effect(
        &mut self,
        lane: crate::combat::actors::PlayerEffectLane,
    ) -> Option<crate::combat::actors::PlayerEffectHit> {
        let bytes = (&mut self.record[98..134])
            .try_into()
            .expect("36-byte actor mailbox");
        crate::combat::actors::PlayerEffectMailboxesMut::new(bytes).take(lane, self.life)
    }

    pub(crate) fn source_upkeep_word_62(&self) -> u16 {
        u16::from_le_bytes([self.record[102], self.record[103]])
    }

    pub(crate) fn source_upkeep_payload(&self) -> i32 {
        i32::from_le_bytes([
            self.record[98],
            self.record[99],
            self.record[100],
            self.record[101],
        ])
    }

    pub(super) fn set_source_upkeep_payload(&mut self, value: i32) {
        self.record[98..102].copy_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn clear_source_upkeep_owner(&mut self) {
        self.record[102..104].fill(0);
    }

    /// Apply the source `memset(str_0x5E_94, 0, 36)` operation.
    pub(super) fn clear_source_upkeep_mailbox(&mut self) {
        self.record[98..134].fill(0);
    }

    /// Apply the source `sub_5EF70` post-contact write.  The qualified
    /// Nyphur row is model 1, so this is deliberately a typed source guard,
    /// not a generic timer write on every AI entity.
    pub(super) fn apply_source_sub_5ef70(&mut self) {
        if self.index != 0 && self.class == 3 && self.model == 0 {
            self.record[58..60].copy_from_slice(&100_i16.to_le_bytes());
        }
    }

    /// Keep the source entity RNG in lockstep with a callback draw.
    pub(crate) fn set_entity_rng(&mut self, entity_rng: u16) {
        self.entity_rng = entity_rng;
        self.record[24..26].copy_from_slice(&entity_rng.to_le_bytes());
    }

    /// Keep the source control dword in lockstep with a callback flag write.
    pub(crate) fn set_control_flags(&mut self, control_flags: u32) {
        self.control_flags = control_flags;
        self.record[16..20].copy_from_slice(&control_flags.to_le_bytes());
    }

    /// Raw source `word_0x30_48` writer used by the wind target callback.
    pub(super) fn set_source_word_30(&mut self, value: u16) {
        self.record[52..54].copy_from_slice(&value.to_le_bytes());
    }

    /// Keep the lossless source cadence byte in sync with a typed callback
    /// projection that reuses an imported frame-zero entity slot.
    pub(crate) fn set_phase(&mut self, phase: u8) {
        self.phase = phase;
        self.record[66] = phase;
    }

    /// Keep the low source word of `dword_0x10` in sync with a callback
    /// cooldown projected onto an imported class-11 root.
    pub(super) fn set_source_word_10(&mut self, value: u16) {
        self.record[20..22].copy_from_slice(&value.to_le_bytes());
    }

    /// Raw source `dword_0x10_16`, used by the Trader when it reserves a
    /// class-10/model-45 building target.
    pub(crate) fn source_dword_10(&self) -> i32 {
        i32::from_le_bytes([
            self.record[20],
            self.record[21],
            self.record[22],
            self.record[23],
        ])
    }

    /// Keep all four bytes of source `dword_0x10_16` in lockstep with a
    /// Trader target-reservation write.
    pub(crate) fn set_source_dword_10(&mut self, value: i32) {
        self.record[20..24].copy_from_slice(&value.to_le_bytes());
    }

    /// Keep the local-player damage/killer words in the lossless source
    /// record when `sub_5EFA0` applies a contact mailbox.
    pub(crate) fn set_damage_result_words(&mut self, killer: u16, attacker: u16) {
        self.record[40..42].copy_from_slice(&killer.to_le_bytes());
        self.record[42..44].copy_from_slice(&attacker.to_le_bytes());
    }

    /// Apply the source death action and clear word-0x2C when the local
    /// player crosses below zero life in `AddPlayer03_00_5E010`.
    pub(super) fn set_player_death_state(&mut self) {
        self.action = 2;
        self.record[48..50].fill(0);
        self.record[73] = 2;
    }

    pub(crate) fn source_word_2c(&self) -> i16 {
        i16::from_le_bytes([self.record[48], self.record[49]])
    }

    pub(crate) fn set_source_word_2c(&mut self, value: i16) {
        self.record[48..50].copy_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn set_source_action(&mut self, action: u8) {
        self.action = action;
        self.record[73] = action;
    }

    /// Keep source `byte_0x46_70` in lockstep with the semantic player
    /// action-12 exit phase.
    pub(crate) fn set_source_byte_46(&mut self, value: u8) {
        self.record[74] = value;
    }

    /// Set source control byte[0] bit 0x20. This is deliberately not the
    /// 0x400 bit installed by `DisableEntityDrawing04_57F10`.
    pub(super) fn set_player_death_hidden_bit(&mut self) {
        self.set_control_flags(self.control_flags | 0x20);
    }

    #[cfg(test)]
    pub(crate) fn with_record_byte(mut self, offset: usize, value: u8) -> Self {
        self.record[offset] = value;
        self
    }

    /// Raw zero-terminated `oldMapEntity_0x16_22` link used by the outdoor
    /// terrain-cell painter traversal.
    #[must_use]
    pub fn old_map_entity(&self) -> u16 {
        // The private package prepends the four-byte exported entity header
        // (slot, active, padding) before the remc2 record body.
        u16::from_le_bytes([self.record[26], self.record[27]])
    }

    /// Raw zero-terminated `nextEntity_0x18_24` link toward the terrain-cell
    /// head. Together with `oldMapEntity`, this validates exact map surgery.
    #[must_use]
    pub fn next_entity(&self) -> u16 {
        u16::from_le_bytes([self.record[28], self.record[29]])
    }

    /// Raw source `dword_0x10` constructor field. Scenery constructors use
    /// this as their deterministic slot modulo eleven value.
    #[must_use]
    pub fn source_word_10(&self) -> u16 {
        u16::from_le_bytes([self.record[20], self.record[21]])
    }

    /// Raw source `word_0x96_150`, the model-4 special-spawn relation used
    /// by `sub_68E50`.
    #[must_use]
    pub fn source_word_96(&self) -> u16 {
        u16::from_le_bytes([self.record[154], self.record[155]])
    }

    /// Raw source `word_0x98_152`, the identity checksum paired with
    /// `word_0x96_150` by the Nyphur target selectors.
    pub(super) fn source_word_98(&self) -> i16 {
        i16::from_le_bytes([self.record[156], self.record[157]])
    }

    /// Apply the source relation clear used by `sub_5EFA0` when a previous
    /// target is no longer a live contact.
    pub(super) fn clear_source_word_96(&mut self) {
        self.record[154..156].fill(0);
    }

    /// Write the source `word_0x96_150` relation used by active physical
    /// spell holders to retain their spawned creature.
    pub(crate) fn set_source_word_96(&mut self, source_slot: u16) {
        self.record[154..156].copy_from_slice(&source_slot.to_le_bytes());
    }

    /// Source `array_0x52_82.yaw`, distinct from the entity orientation yaw.
    #[must_use]
    pub(crate) fn array_yaw(&self) -> i16 {
        i16::from_le_bytes([self.record[86], self.record[87]])
    }

    /// Raw source `array_0x52_82.pitch` consumed by the model-76 target
    /// follower when it retunes the root oscillation envelope from a live
    /// target row.
    #[must_use]
    pub(crate) fn array_pitch(&self) -> i16 {
        i16::from_le_bytes([self.record[88], self.record[89]])
    }

    /// Raw source `array_0x52_82.roll`, the Y half-width used by
    /// `CompareAxisWithShift_10750`.
    #[must_use]
    pub(crate) fn array_roll(&self) -> i16 {
        i16::from_le_bytes([self.record[90], self.record[91]])
    }

    /// Raw source `array_0x52_82.fov`, used by the cave ceiling clamp in
    /// `sub_33340` after the target movement branch.
    #[must_use]
    pub(crate) fn array_fov(&self) -> i16 {
        i16::from_le_bytes([self.record[92], self.record[93]])
    }

    /// Raw source `word_0x24_36` targeted by the action-51 first pass.
    #[must_use]
    pub fn word_24(&self) -> u16 {
        u16::from_le_bytes([self.record[40], self.record[41]])
    }

    /// Raw source `word_0x26_38` targeted by the action-51 first pass.
    #[must_use]
    pub fn word_26(&self) -> u16 {
        u16::from_le_bytes([self.record[42], self.record[43]])
    }

    /// Raw source `word_0x32_50`, the peer-link field consumed by the
    /// class-5 Archer action-35 callback.
    #[must_use]
    pub fn word_32(&self) -> u16 {
        u16::from_le_bytes([self.record[54], self.record[55]])
    }

    /// Raw source `word_0x34_52`, the head/next link used by class-5 child
    /// chains. This is distinct from the class-list `next_relation` field.
    #[must_use]
    pub fn word_34(&self) -> u16 {
        u16::from_le_bytes([self.record[56], self.record[57]])
    }

    /// Raw source `word_0x2E_46` used by `sub_5F890` for the spell-holder
    /// action/cooldown counter. MCE1's four-byte slot/active header places
    /// this field at record offset 50, separately from the public action byte.
    #[must_use]
    pub fn source_word_2e(&self) -> u16 {
        u16::from_le_bytes([self.record[50], self.record[51]])
    }

    /// Raw source `word_0x30_48`, the spell-holder counter copied by
    /// `sub_5F890(a1, 1)` before a Castle stage is reinstalled. The export
    /// header places this field at record offset 52.
    #[must_use]
    pub fn source_word_30(&self) -> u16 {
        u16::from_le_bytes([self.record[52], self.record[53]])
    }

    /// Exported `word_0x30_48` from the spell-holder source struct. The
    /// spell-facing view shares the canonical exported field with the
    /// Castle and wind consumers.
    #[must_use]
    pub fn source_spell_word_30(&self) -> u16 {
        self.source_word_30()
    }

    /// Source SetSpell parent relation written at the holder record's
    /// `word_0x28_40` slot. This is distinct from the terrain oldMapEntity
    /// link, which remains zero for the acquired source pickup.
    #[must_use]
    pub fn source_spell_parent_entity_index(&self) -> u16 {
        u16::from_le_bytes([self.record[44], self.record[45]])
    }

    /// Raw source `dword_0x5E_94`, the spell payload mailbox consumed by
    /// `sub_11900` and the wind parent pulse helper.
    #[must_use]
    pub(super) fn source_wind_spell_payload(&self) -> i32 {
        i32::from_le_bytes(
            self.record[98..102]
                .try_into()
                .expect("entity record payload"),
        )
    }

    /// Raw source `word_0x62_98`, the last source entity that wrote the spell
    /// payload mailbox.
    #[must_use]
    pub(super) fn source_wind_spell_owner(&self) -> u16 {
        u16::from_le_bytes([self.record[102], self.record[103]])
    }

    /// Apply `sub_11900(a1, this, 0, payload)` to a class-10/model-45 row.
    pub(super) fn apply_wind_model45_mailbox(&mut self, parent_entity_id: u16, payload: u16) {
        let next_payload = if self.source_wind_spell_owner() != 0 {
            i32::from(payload)
        } else {
            self.source_wind_spell_payload()
                .wrapping_add(i32::from(payload))
        };
        self.record[98..102].copy_from_slice(&next_payload.to_le_bytes());
        self.record[102..104].copy_from_slice(&parent_entity_id.to_le_bytes());
    }

    /// Apply the model-2 player branch of the wind pulse helper. This writes
    /// the thirty-tick mailbox, source parent relation, and additive payload
    /// exactly where `sub_33710` stores them in the imported entity record.
    pub(crate) fn apply_wind_model2_mailbox(
        &mut self,
        parent_source_slot: u16,
        parent_entity_id: u16,
        payload: u16,
    ) {
        self.activation_value = 30;
        self.record[52..54].copy_from_slice(&30_u16.to_le_bytes());
        self.record[42..44].copy_from_slice(&parent_source_slot.to_le_bytes());
        let next_payload = self
            .source_wind_spell_payload()
            .wrapping_add(i32::from(payload));
        self.record[98..102].copy_from_slice(&next_payload.to_le_bytes());
        self.record[102..104].copy_from_slice(&parent_entity_id.to_le_bytes());
    }

    /// Apply one `sub_10C80(a2 = 0)` Fire-Spheres mailbox write. The model-2,
    /// model-45, and generic map scans share this exact write after their
    /// distinct admission predicates: replace an ownerless payload, otherwise
    /// add, then record the colliding child identity.
    pub(super) fn apply_model76_mailbox(&mut self, owner_entity_id: u16, payload: u16) {
        let next_payload = if self.source_wind_spell_owner() != 0 {
            self.source_wind_spell_payload()
                .wrapping_add(i32::from(payload))
        } else {
            i32::from(payload)
        };
        self.record[98..102].copy_from_slice(&next_payload.to_le_bytes());
        self.record[102..104].copy_from_slice(&owner_entity_id.to_le_bytes());
    }

    /// Raw source `byte_0x38_56`, exported four bytes later in the lossless
    /// entity record. Bit zero admits the `sub_10C80(a2 = 0)` generic scan.
    pub(super) fn source_byte_38(&self) -> u8 {
        self.record[60]
    }

    /// Raw source `word_0x4A_74`, the return-side hand override consumed by
    /// `sub_68FF0` before it installs a holder.
    #[must_use]
    pub fn source_word_4a(&self) -> i16 {
        i16::from_le_bytes([self.record[78], self.record[79]])
    }

    /// Raw reset `animationFrame_0x60_96` used by fixed and base-plus-frame
    /// sprite families.
    #[must_use]
    pub fn animation_frame(&self) -> i8 {
        i8::from_le_bytes([self.record[96]])
    }

    #[must_use]
    pub fn collision_target(&self) -> CollisionTarget {
        CollisionTarget {
            entity_index: self.index,
            position: self.position,
            collision_vertical_offset: i16::from_le_bytes([self.record[86], self.record[87]]),
            collision_half_width: i16::from_le_bytes([self.record[88], self.record[89]]),
            collision_half_height: i16::from_le_bytes([self.record[92], self.record[93]]),
            active: self.active,
        }
    }
}

/// Explicit signed-16 subtraction used by remc2's `sub_58440` and
/// `sub_10630`. Position Z is already stored as `i16`, but spelling out the
/// source truncation keeps the high-bit boundary contract visible.
pub(super) fn signed16_difference(left: i16, right: i16) -> i32 {
    i32::from(i16::from_le_bytes(right.wrapping_sub(left).to_le_bytes()))
}

/// Pinned `sub_58440`: Castle defender sphere arbitration compares the
/// signed-16 X/Y/Z deltas as a squared 3-D distance, not the XY-only arrival
/// metric used by `AddBallon_60AB0`.
pub(super) fn wrapping_source_distance_3d(left: Position, right: Position) -> u32 {
    let dx = i64::from(i32::from(right.x.wrapping_sub(left.x).cast_signed()));
    let dy = i64::from(i32::from(right.y.wrapping_sub(left.y).cast_signed()));
    let dz = i64::from(signed16_difference(left.z, right.z));
    u32::try_from(dx * dx + dy * dy + dz * dz).unwrap_or(u32::MAX)
}

/// `sub_5F810` tests byte 1 bit `0x20` of the source control dword. The
/// little-endian entity export places that bit at dword mask `0x2000`.
#[cfg(feature = "mc2")]
pub(super) use crate::world::mana::MANA_SPHERE_TARGET_SUPPRESSION_BIT;

#[cfg(feature = "mc2")]
pub(super) use crate::world::mana::MANA_SPHERE_SEARCH_OFFSETS;

/// Source `my_sign32` vertical launch calculation shared by
/// `TransformEntityToManaSphere_36BA0` and `sub_5FD00`:
/// `(1024 - height - sign(1024 - height) * 7) >> 3`.
#[must_use]
pub(super) fn mana_sphere_vertical_velocity(height_above_ground: i32) -> i16 {
    let delta = 1_024_i32.saturating_sub(height_above_ground);
    let sign = match delta.cmp(&0) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    i16::try_from((delta - sign * 7) >> 3).expect("mana sphere vertical velocity fits i16")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum EntitySpecialRelation {
    None,
    PlayerState(u8),
    GlobalSpecialState,
}

#[cfg(all(test, feature = "mc2"))]
mod player_banishment_write_tests {
    use super::*;

    #[test]
    fn event29_write_preserves_legacy_bytes_and_strict_projection_admission() {
        let private = std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"));
        let first = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE")
            .map(PathBuf::from)
            .unwrap_or_else(|| private.join("generated/mc-bhq8-level1-collision-v5-night"));
        let second = std::env::var_os("MC_CAMPAIGN_PACKAGE")
            .map(PathBuf::from)
            .unwrap_or_else(|| private.join("generated/mc-level2-vault-successor-closure-20261025"));
        let legacy = crate::campaign::CampaignSession::open(first, crate::campaign::spec::CampaignSelection::LEVEL1).unwrap();
        let mut legacy = legacy.simulation().players()[0].clone();
        let original = legacy.record_bytes().to_vec();
        assert_eq!(legacy.banishment_state_0x006, None);
        assert!(original.get(PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET).is_none());
        assert!(!legacy.set_banishment_state(1));
        assert_eq!(legacy.banishment_state_0x006, None);
        assert_eq!(legacy.record_bytes(), original.as_slice());
        legacy.record_player_event_29_banishment();
        assert_eq!(legacy.banishment_state_0x006, Some(0));
        assert_eq!(legacy.record_bytes(), original.as_slice(), "known source write does not extend or alias the compact record");
        assert!(!legacy.set_banishment_state(1), "generic projection still requires qualified backing");
        assert_eq!(legacy.banishment_state_0x006, Some(0));
        assert_eq!(legacy.record_bytes(), original.as_slice(), "refusal is atomic for Some-without-backing");

        let qualified = crate::campaign::CampaignSession::open(second, crate::campaign::spec::CampaignSelection::LEVEL2).unwrap();
        let mut qualified = qualified.simulation().players()[0].clone();
        let mut expected = qualified.record_bytes().to_vec();
        assert_eq!(expected.get(PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET).copied(), qualified.banishment_state_0x006);
        assert!(qualified.banishment_state_0x006.is_some());
        qualified.record_player_event_29_banishment();
        expected[PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET] = 0;
        assert_eq!(qualified.banishment_state_0x006, Some(0));
        assert_eq!(qualified.record_bytes(), expected.as_slice());
        assert!(qualified.set_banishment_state(1));
        expected[PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET] = 1;
        assert_eq!(qualified.banishment_state_0x006, Some(1));
        assert_eq!(qualified.record_bytes(), expected.as_slice());
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TerrainPlanes {
    pub terrain_types: Box<[u8]>,
    pub ground_heights: Box<[u8]>,
    pub shading: Box<[u8]>,
    pub angles: Box<[u8]>,
    pub secondary_heights: Box<[u8]>,
    pub entity_indices: Box<[i16]>,
}

/// Coherent source-global coordinates, copied by value when a session clones.
#[derive(Default)]
pub(super) struct SourceMovementProposal(std::sync::atomic::AtomicU64);

impl serde::Serialize for SourceMovementProposal {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.0.load(std::sync::atomic::Ordering::Relaxed))
    }
}

impl<'de> serde::Deserialize<'de> for SourceMovementProposal {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = <u64 as serde::Deserialize>::deserialize(deserializer)?;
        if value >> 48 != 0 {
            return Err(serde::de::Error::custom("invalid packed source movement proposal"));
        }
        Ok(Self(std::sync::atomic::AtomicU64::new(value)))
    }
}

impl SourceMovementProposal {
    fn get(&self) -> Position {
        let value = self.0.load(std::sync::atomic::Ordering::Relaxed);
        Position {
            x: value as u16,
            y: (value >> 16) as u16,
            z: (value >> 32) as u16 as i16,
        }
    }

    fn set(&self, position: Position) {
        // One word keeps all three source coordinates coherent. The session
        // scheduler orders accesses; this does not synchronize other state.
        let value = u64::from(position.x)
            | (u64::from(position.y) << 16)
            | (u64::from(position.z as u16) << 32);
        self.0.store(value, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Clone for SourceMovementProposal {
    fn clone(&self) -> Self {
        Self(std::sync::atomic::AtomicU64::new(
            self.0.load(std::sync::atomic::Ordering::Relaxed),
        ))
    }
}

impl std::fmt::Debug for SourceMovementProposal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("SourceMovementProposal")
            .field(&self.get())
            .finish()
    }
}

impl PartialEq for SourceMovementProposal {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl Eq for SourceMovementProposal {}

/// Mutable terrain owned by exactly one play session.
///
/// `NativeWorld` remains immutable and shareable. Castle construction changes
/// these planes immediately after the action-44 source slot so subsequent
/// source entities, flight, collision, and rendering all read the same state.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SessionTerrain {
    pub(super) map_type: MapType,
    pub(super) planes: TerrainPlanes,
    /// Historical replay adapter only; this changes sampling, not terrain.
    pub(super) legacy_cave_interpolation: bool,
    pub(super) terrain_rng: u16,
    pub(super) mutation_sequence: u64,
    /// One session's source-global movement proposal. Movement callbacks borrow
    /// the world immutably, so this ordered runtime scratch uses interior writes.
    /// It is cloned with the session and hashed separately from terrain content.
    pub(super) source_predicted_position: SourceMovementProposal,
    /// Explicitly enabled local voxel geometry. Immutable base data is shared
    /// by read adapters; only real impacts copy the sparse edit set.
    #[cfg(feature = "mc2")]
    pub(super) voxel: Option<SessionVoxels>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HouseRemovalResident {
    pub position: Position,
    pub model: u8,
    pub action: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HouseRemovalOutcome {
    pub final_rng: u16,
    pub final_occupants: i32,
    pub residents: Vec<HouseRemovalResident>,
}

impl SessionTerrain {

    pub(crate) fn from_planes(map_type: MapType, planes: TerrainPlanes, terrain_rng: u16) -> Self {
        Self {
            map_type,
            planes,
            legacy_cave_interpolation: false,
            terrain_rng,
            mutation_sequence: 0,
            source_predicted_position: SourceMovementProposal::default(),
            #[cfg(feature = "mc2")]
            voxel: None,
        }
    }

    pub(crate) const fn map_type(&self) -> MapType {
        self.map_type
    }

    /// Disasters borrow only terrain state, never the campaign session. This
    /// is the same geometry and RNG domain used by buildings and flight.
    pub(crate) fn disaster_parts(&mut self) -> (&mut TerrainPlanes, MapType, &mut u16, &mut u64) {
        (
            &mut self.planes,
            self.map_type,
            &mut self.terrain_rng,
            &mut self.mutation_sequence,
        )
    }

    #[must_use]
    pub const fn planes(&self) -> &TerrainPlanes {
        &self.planes
    }

    #[must_use]
    pub fn ground_heights(&self) -> &[u8] {
        &self.planes.ground_heights
    }

    #[must_use]
    pub const fn terrain_rng(&self) -> u16 {
        self.terrain_rng
    }

    #[must_use]
    pub const fn mutation_sequence(&self) -> u64 {
        self.mutation_sequence
    }

    /// Remove one source action-53 house BUILD footprint.
    ///
    /// Resident selection and height restoration share the house RNG and must
    /// therefore run in the same row-major loop. Terrain topology retains its
    /// independent session RNG. The returned resident requests are already in
    /// exact allocation order.
    ///
    /// # Errors
    ///
    /// Returns an error for a malformed footprint. Mutation is transactional.
    pub fn apply_house_removal(
        &mut self,
        position: Position,
        house_rng: u16,
        occupants: i32,
        produces_residents: bool,
        footprint: &CastleBuildFootprint,
    ) -> std::result::Result<HouseRemovalOutcome, String> {
        self.apply_house_removal_with_births(
            position, house_rng, occupants, produces_residents, footprint, |_, _| {},
        )
    }

    /// Offer each birth the progressively updated terrain just before the
    /// source lowers that resident's current BUILD cell. The scheduler owns
    /// rollback of changes made by the constructor to its actor arena.
    pub(in crate::native_world) fn apply_house_removal_with_births(
        &mut self,
        position: Position,
        mut house_rng: u16,
        mut occupants: i32,
        produces_residents: bool,
        footprint: &CastleBuildFootprint,
        mut birth: impl FnMut(&mut SessionTerrain, HouseRemovalResident),
    ) -> std::result::Result<HouseRemovalOutcome, String> {
        let expected = usize::from(footprint.width) * usize::from(footprint.height);
        if footprint.cells().len() != expected {
            return Err(format!(
                "house BUILD {} has {} cells, expected {expected}",
                footprint.index,
                footprint.cells().len()
            ));
        }
        let mut staged = self.clone();
        let center_x = position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = position.y.wrapping_add(128).to_be_bytes()[0];
        let start_x = center_x.wrapping_sub(footprint.width / 2);
        let start_y = center_y.wrapping_sub(footprint.height / 2);
        let corner_height =
            |x: u8, y: u8| i16::from(staged.planes.ground_heights[terrain_index(x, y)]);
        let z_coefficient = (corner_height(start_x, start_y)
            + corner_height(start_x.wrapping_add(footprint.width), start_y)
            + corner_height(
                start_x.wrapping_add(footprint.width),
                start_y.wrapping_add(footprint.height),
            )
            + corner_height(start_x, start_y.wrapping_add(footprint.height)))
            >> 2;
        let mut residents = Vec::new();
        let mut nonempty_ordinal = 0_u32;
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell == [0xff, 0xff] {
                    continue;
                }
                let x = start_x.wrapping_add(column);
                let y = start_y.wrapping_add(row);
                nonempty_ordinal = nonempty_ordinal.wrapping_add(1);
                let resident_z = if nonempty_ordinal & 7 == 0 {
                    z_coefficient.wrapping_sub(10).wrapping_mul(32)
                } else {
                    z_coefficient.wrapping_mul(32)
                };
                if occupants > 0 {
                    occupants -= 1;
                    if produces_residents {
                        let (model, action) = if occupants == 0 {
                            (12, 97)
                        } else if occupants < 4 {
                            (4, 33)
                        } else {
                            house_rng = next_house_rng(house_rng);
                            match house_rng % 12 {
                                0 | 1 => (4, 33),
                                2 | 3 => (14, 113),
                                4..=8 => (13, 105),
                                9..=11 => (12, 97),
                                _ => unreachable!("modulo twelve"),
                            }
                        };
                        let resident = HouseRemovalResident {
                            position: Position {
                                x: u16::from(x) << 8,
                                y: u16::from(y) << 8,
                                z: resident_z,
                            },
                            model,
                            action,
                        };
                        birth(&mut staged, resident);
                        residents.push(resident);
                    }
                }
                let index = terrain_index(x, y);
                staged.planes.angles[index] = (staged.planes.angles[index] & 0x70) | 1;
                add_building_to_terrain(
                    &mut staged.planes,
                    x,
                    y,
                    staged.map_type,
                    &mut staged.terrain_rng,
                );
                if cell[1] == 0xff {
                    continue;
                }
                let height = staged.planes.ground_heights[index];
                staged.planes.ground_heights[index] =
                    reduce_house_height(height, cell[1], &mut house_rng);
            }
        }
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                smooth_building_height(
                    &mut staged.planes,
                    start_x.wrapping_add(column),
                    start_y.wrapping_add(row),
                    staged.map_type,
                );
            }
        }
        staged.mutation_sequence = staged.mutation_sequence.wrapping_add(1);
        #[cfg(feature = "mc2")]
        staged.sync_source_voxels().map_err(|error| error.to_string())?;
        *self = staged;
        Ok(HouseRemovalOutcome {
            final_rng: house_rng,
            final_occupants: occupants,
            residents,
        })
    }

    /// Source BUILD terrain rules for the actual map and BLDGPRM clearance
    /// policy. Ordinary non-cave callers need no ceiling writes; cave startup
    /// and construction pass the retained flag4 policy explicitly.
    pub fn apply_house_construction_with_clearance(
        &mut self,
        position: Position,
        remaining: Option<i32>,
        footprint: &CastleBuildFootprint,
        open_ceiling: bool,
    ) -> std::result::Result<(), String> {
        let expected = usize::from(footprint.width) * usize::from(footprint.height);
        if footprint.cells().len() != expected {
            return Err(format!(
                "house BUILD {} has {} cells, expected {expected}",
                footprint.index,
                footprint.cells().len()
            ));
        }
        let mut staged = self.clone();
        match remaining {
            Some(remaining) => {
                let remaining = u8::try_from(remaining).map_err(|_| {
                    format!("house action-51 remaining count {remaining} does not fit u8")
                })?;
                if remaining == 0 {
                    return Err(
                        "house action-51 construction pass requires remaining > 0".to_owned()
                    );
                }
                apply_house_sweep(
                    &mut staged.planes,
                    &mut staged.terrain_rng,
                    position,
                    footprint,
                    remaining,
                    staged.map_type,
                    open_ceiling,
                );
            }
            None => {
                apply_house_sweep(
                    &mut staged.planes,
                    &mut staged.terrain_rng,
                    position,
                    footprint,
                    0,
                    staged.map_type,
                    open_ceiling,
                );
                apply_house_edge_smoothing(
                    &mut staged.planes,
                    position,
                    footprint,
                    staged.map_type,
                );
            }
        }
        staged.mutation_sequence = staged.mutation_sequence.wrapping_add(1);
        #[cfg(feature = "mc2")]
        staged.sync_source_voxels().map_err(|error| error.to_string())?;
        *self = staged;
        Ok(())
    }
}

pub(crate) fn reduce_house_height(height: u8, reduction: u8, house_rng: &mut u16) -> u8 {
    if reduction >= height {
        return 0;
    }
    *house_rng = next_house_rng(*house_rng);
    if *house_rng % 0x32 <= 20 {
        height.wrapping_sub(reduction)
    } else {
        *house_rng = next_house_rng(*house_rng);
        height
            .wrapping_sub(reduction)
            .wrapping_add((*house_rng % 0x14) as u8)
    }
}

impl FlightWorld for SessionTerrain {
    fn source_predicted_position(&self) -> Position {
        self.source_predicted_position.get()
    }

    fn set_source_predicted_position(&self, position: Position) {
        self.source_predicted_position.set(position);
    }

    fn ground_height(&self, position: Position) -> i16 {
        #[cfg(feature = "mc2")]
        if let Some(height)=self.voxel_world().and_then(|world|world.terrain_height(i32::from(position.x),i32::from(position.y))) {
            return height.clamp(i32::from(i16::MIN),i32::from(i16::MAX)) as i16;
        }
        interpolate_ground(&self.planes.ground_heights, position.x, position.y) as i16
    }

    fn ceiling_height(&self, position: Position) -> Option<i16> {
        (self.map_type == MapType::Cave).then(|| {
            if self.legacy_cave_interpolation {
                crate::mc2_terrain::interpolate_cave_legacy(
                    &self.planes.secondary_heights, position.x, position.y,
                ) as i16
            } else {
                interpolate_cave(&self.planes.secondary_heights, position.x, position.y) as i16
            }
        })
    }

    fn material_mask(&self, position: Position) -> u32 {
        let x = position.x.to_be_bytes()[0];
        let y = position.y.to_be_bytes()[0];
        material_mask(self.planes.terrain_types[terrain_index(x, y)])
    }

    fn terrain_type(&self, position: Position) -> u8 {
        let x = position.x.to_be_bytes()[0];
        let y = position.y.to_be_bytes()[0];
        self.planes.terrain_types[terrain_index(x, y)]
    }

    fn angle_flags(&self, tile: crate::Tile) -> u8 {
        self.planes.angles[terrain_index(tile.x, tile.y)]
    }
}

pub(super) const TERRAIN_GENERATION_TABLE_PREFIX: [u8; 0x70] = [
    0x1b, 0x00, 0x1b, 0x50, 0x1b, 0x30, 0x1b, 0x60, 0x1a, 0x00, 0x1a, 0x50, 0x1a, 0x30, 0x1a, 0x60,
    0x0a, 0x00, 0x0a, 0x50, 0x0a, 0x30, 0x0a, 0x60, 0x0a, 0x00, 0x0a, 0x50, 0x0a, 0x30, 0x0a, 0x60,
    0x0b, 0x00, 0x0b, 0x50, 0x0b, 0x30, 0x0b, 0x60, 0x0b, 0x00, 0x0b, 0x50, 0x0b, 0x30, 0x0b, 0x60,
    0x0c, 0x00, 0x0c, 0x50, 0x0c, 0x30, 0x0c, 0x60, 0x0c, 0x00, 0x0c, 0x50, 0x0c, 0x30, 0x0c, 0x60,
    0x15, 0x00, 0x15, 0x50, 0x15, 0x30, 0x15, 0x60, 0x16, 0x00, 0x16, 0x50, 0x16, 0x30, 0x16, 0x60,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x00, 0x18, 0x50, 0x18, 0x30, 0x18, 0x60,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x17, 0x00, 0x17, 0x50, 0x17, 0x30, 0x17, 0x60,
];

pub(crate) fn terrain_index(x: u8, y: u8) -> usize {
    usize::from(x) + usize::from(y) * 256
}

pub(crate) fn building_topology_rebuild_required(terrain_type: u8) -> bool {
    matches!(
        terrain_type,
        0 | 0x25 | 0x26 | 0x2c..=0x2f | 0x51 | 0x53 | 0x68 | 0x69 | 0x6d | 0x72 | 0x74
    )
}

pub(crate) fn add_building_to_terrain(
    planes: &mut TerrainPlanes,
    x: u8,
    y: u8,
    map_type: MapType,
    terrain_rng: &mut u16,
) {
    // `AddBuildingToTerrain_46570` unconditionally marks the selected cell
    // and its west, north-west, and north neighbors before rebuilding their
    // topology. Unlike `sub_462A0`, bit 0x80 never suppresses these writes.
    for (mark_x, mark_y) in [
        (x, y),
        (x.wrapping_sub(1), y),
        (x.wrapping_sub(1), y.wrapping_sub(1)),
        (x, y.wrapping_sub(1)),
    ] {
        planes.terrain_types[terrain_index(mark_x, mark_y)] = 1;
    }
    rebuild_marked_building_topology(planes, x, y, 1, 1, map_type, terrain_rng);
}

pub(crate) fn rebuild_building_topology(
    planes: &mut TerrainPlanes,
    start_x: u8,
    start_y: u8,
    end_x: u8,
    end_y: u8,
    map_type: MapType,
    terrain_rng: &mut u16,
) {
    let width = end_x.wrapping_sub(start_x).wrapping_add(1);
    let height = end_y.wrapping_sub(start_y).wrapping_add(1);

    // `sub_462A0` marks every selected cell plus its west, north-west, and
    // north neighbors only when the signed angle byte is non-negative.
    // Material BUILD cells retain bit 0x80 and must not be rewritten here.
    for row in 0..height {
        for column in 0..width {
            let x = start_x.wrapping_add(column);
            let y = start_y.wrapping_add(row);
            for (mark_x, mark_y) in [
                (x, y),
                (x.wrapping_sub(1), y),
                (x.wrapping_sub(1), y.wrapping_sub(1)),
                (x, y.wrapping_sub(1)),
            ] {
                let index = terrain_index(mark_x, mark_y);
                if planes.angles[index].cast_signed() >= 0 {
                    planes.terrain_types[index] = 1;
                }
            }
        }
    }

    rebuild_marked_building_topology(
        planes,
        start_x,
        start_y,
        width,
        height,
        map_type,
        terrain_rng,
    );
}

pub(super) fn rebuild_marked_building_topology(
    planes: &mut TerrainPlanes,
    start_x: u8,
    start_y: u8,
    width: u8,
    height: u8,
    map_type: MapType,
    terrain_rng: &mut u16,
) {
    let topology_width = width.wrapping_add(1);
    let topology_height = height.wrapping_add(1);
    let topology_start_x = start_x.wrapping_sub(1);
    let topology_start_y = start_y.wrapping_sub(1);

    for row in 0..topology_height {
        for column in 0..topology_width {
            let tile_x = topology_start_x.wrapping_add(column);
            let tile_y = topology_start_y.wrapping_add(row);
            let index = terrain_index(tile_x, tile_y);
            if planes.terrain_types[index] != 1 {
                continue;
            }
            let topology_index = 343 * usize::from(planes.angles[index] & 7)
                + 49 * usize::from(
                    planes.angles[terrain_index(tile_x.wrapping_add(1), tile_y)] & 7,
                )
                + 7 * usize::from(
                    planes.angles[terrain_index(tile_x.wrapping_add(1), tile_y.wrapping_add(1))]
                        & 7,
                )
                + usize::from(planes.angles[terrain_index(tile_x, tile_y.wrapping_add(1))] & 7);
            let [terrain_type, rotation] = building_topology_entry(topology_index);
            planes.terrain_types[index] = terrain_type;
            if terrain_type >= 8 {
                // The decompiled source writes `(angle & 0x87) + rotation`.
                planes.angles[index] = (planes.angles[index] & 0x87).wrapping_add(rotation);
            } else {
                *terrain_rng = terrain_rng.wrapping_mul(9_377).wrapping_add(9_439);
                planes.angles[index] =
                    (planes.angles[index] & 0x87).wrapping_add(16 * (*terrain_rng % 7) as u8);
            }
        }
    }

    // Finally recalculate the one-cell-expanded shading neighborhood in the
    // literal source order. The signed eight-bit temporary deliberately wraps.
    for row in 0..topology_height.wrapping_add(1) {
        for column in 0..topology_width.wrapping_add(1) {
            let tile_x = topology_start_x.wrapping_add(column);
            let tile_y = topology_start_y.wrapping_add(row);
            let down_right = planes.ground_heights
                [terrain_index(tile_x.wrapping_add(1), tile_y.wrapping_add(1))];
            let up_left = planes.ground_heights
                [terrain_index(tile_x.wrapping_sub(1), tile_y.wrapping_sub(1))];
            let index = terrain_index(tile_x, tile_y);
            planes.shading[index] = sim_definition::terrain_shading::diagonal_shade(
                up_left,
                down_right,
                map_type == MapType::Day,
            );
            if map_type == MapType::Cave {
                normalize_cave_clearance(planes, index);
            } else {
                planes.angles[index] &= 0xf7;
            }
        }
    }
}

fn apply_house_sweep(
    planes: &mut TerrainPlanes,
    terrain_rng: &mut u16,
    position: Position,
    footprint: &CastleBuildFootprint,
    remaining: u8,
    map_type: MapType,
    open_ceiling: bool,
) {
    let center_x = position.x.wrapping_add(128).to_be_bytes()[0];
    let center_y = position.y.wrapping_add(128).to_be_bytes()[0];
    let start_x = center_x.wrapping_sub(footprint.width / 2);
    let start_y = center_y.wrapping_sub(footprint.height / 2);
    let construction_base = position.z >> 5;

    if remaining == 0 {
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell[0] != 0xff {
                    rebuild_building_topology(
                        planes,
                        start_x.wrapping_add(column),
                        start_y.wrapping_add(row),
                        start_x.wrapping_add(column),
                        start_y.wrapping_add(row),
                        map_type,
                        terrain_rng,
                    );
                }
            }
        }
        return;
    }

    for row in 0..footprint.height {
        for column in 0..footprint.width {
            let cell = footprint.cells()
                [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
            let x = start_x.wrapping_add(column);
            let y = start_y.wrapping_add(row);
            let index = terrain_index(x, y);
            if cell[1] != 0xff {
                let current = i16::from(planes.ground_heights[index]);
                let target = construction_base + i16::from(cell[1]);
                let next = current.wrapping_add((target - current) / i16::from(remaining));
                planes.ground_heights[index] = next.to_le_bytes()[0];
                if planes.angles[index].trailing_zeros() >= 3 {
                    planes.angles[index] = (planes.angles[index] & 0xf0) | 1;
                    rebuild_building_topology(planes, x, y, x, y, map_type, terrain_rng);
                }
            }
            if map_type == MapType::Cave && open_ceiling {
                let desired =
                    (i16::from(planes.ground_heights[index]).max(construction_base) + 80).min(255);
                let ceiling = i16::from(planes.secondary_heights[index]);
                if desired > ceiling {
                    planes.secondary_heights[index] =
                        (ceiling + (desired - ceiling) / i16::from(remaining)) as u8;
                }
                normalize_cave_clearance(planes, index);
            }
        }
    }

    if remaining.is_multiple_of(5) || remaining == 1 {
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell[0] == 0xff {
                    continue;
                }
                let x = start_x.wrapping_add(column);
                let y = start_y.wrapping_add(row);
                let index = terrain_index(x, y);
                planes.angles[index] = (planes.angles[index] & 0xf0) | 1;
                planes.terrain_types[index] = 1;
            }
        }
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell[0] != 0xff {
                    apply_house_material(
                        planes,
                        start_x.wrapping_add(column),
                        start_y.wrapping_add(row),
                        column,
                        cell[0],
                        terrain_rng,
                        map_type,
                    );
                }
            }
        }
    }
}

fn apply_house_edge_smoothing(
    planes: &mut TerrainPlanes,
    position: Position,
    footprint: &CastleBuildFootprint,
    map_type: MapType,
) {
    let center_x = position.x.wrapping_add(128).to_be_bytes()[0];
    let center_y = position.y.wrapping_add(128).to_be_bytes()[0];
    let footprint_start_x = center_x.wrapping_sub(footprint.width / 2);
    let footprint_start_y = center_y.wrapping_sub(footprint.height / 2);
    let half_width = footprint.width / 2;
    let half_height = footprint.height / 2;
    for radius in [2_u8, 5] {
        smooth_house_edges(
            planes,
            footprint_start_x,
            footprint_start_y,
            half_width,
            half_height,
            radius,
            map_type,
        );
    }
}

fn smooth_house_edges(
    planes: &mut TerrainPlanes,
    start_x: u8,
    start_y: u8,
    half_width: u8,
    half_height: u8,
    radius: u8,
    map_type: MapType,
) {
    let boundary_x = start_x.wrapping_sub(half_width);
    let boundary_y = start_y.wrapping_sub(half_height);
    for row in 0..half_height.wrapping_mul(2) {
        for inset in 0..=radius {
            smooth_building_height(
                planes,
                boundary_x.wrapping_sub(radius).wrapping_add(inset),
                boundary_y.wrapping_add(row),
                map_type,
            );
            smooth_building_height(
                planes,
                boundary_x
                    .wrapping_add(half_width.wrapping_mul(2))
                    .wrapping_add(inset),
                boundary_y.wrapping_add(row),
                map_type,
            );
        }
    }
    for column in 0..half_width
        .wrapping_mul(2)
        .wrapping_add(radius.wrapping_mul(2))
    {
        for inset in 0..=radius {
            smooth_building_height(
                planes,
                boundary_x.wrapping_sub(radius).wrapping_add(column),
                boundary_y.wrapping_sub(radius).wrapping_add(inset),
                map_type,
            );
            smooth_building_height(
                planes,
                boundary_x.wrapping_sub(radius).wrapping_add(column),
                boundary_y
                    .wrapping_add(half_height.wrapping_mul(2))
                    .wrapping_add(inset),
                map_type,
            );
        }
    }
}

pub(super) fn smooth_level1_house_height(planes: &mut TerrainPlanes, tile_x: u8, tile_y: u8) {
    let index = terrain_index(tile_x, tile_y);
    if planes.angles[index].trailing_zeros() >= 3
        || planes.ground_heights[index] == 0
        || !level1_house_smoothing_type(
            planes.terrain_types[terrain_index(tile_x.wrapping_sub(1), tile_y.wrapping_sub(1))],
        )
        || !level1_house_smoothing_type(
            planes.terrain_types[terrain_index(tile_x, tile_y.wrapping_sub(1))],
        )
        || !level1_house_smoothing_type(
            planes.terrain_types[terrain_index(tile_x.wrapping_sub(1), tile_y)],
        )
        || !level1_house_smoothing_type(planes.terrain_types[index])
    {
        return;
    }
    let mut height_sum = 0_u32;
    let mut height_count = 0_u32;
    for row in 0..3_u8 {
        for column in 0..3_u8 {
            let neighbor = terrain_index(
                tile_x.wrapping_sub(1).wrapping_add(column),
                tile_y.wrapping_sub(1).wrapping_add(row),
            );
            if level1_house_smoothing_type(planes.terrain_types[neighbor]) {
                height_sum += u32::from(planes.ground_heights[neighbor]);
                height_count += 1;
            }
        }
    }
    if height_count != 0 {
        planes.ground_heights[index] =
            u8::try_from(height_sum / height_count).expect("average of u8 heights fits u8");
    }
}

pub(super) const fn level1_house_smoothing_type(terrain_type: u8) -> bool {
    terrain_type <= 5 || terrain_type > 0x22
}

fn apply_house_material(
    planes: &mut TerrainPlanes,
    x: u8,
    y: u8,
    column: u8,
    material: u8,
    terrain_rng: &mut u16,
    map_type: MapType,
) {
    let index = terrain_index(x, y);
    if material < 8 {
        planes.angles[index] = (planes.angles[index] & 0xf0) | material;
        rebuild_building_topology(planes, x, y, x, y, map_type, terrain_rng);
        return;
    }
    match material {
        8 => planes.terrain_types[index] = 8,
        9 => planes.terrain_types[index] = 9,
        10..=14 => {
            // sub_45BE0 publishes lowDiff for the four current floor
            // corners. sub_45DC0 selects the second eight-entry half at
            // a range of exactly eight as well as on flatter surfaces.
            let heights = [
                planes.ground_heights[index],
                planes.ground_heights[terrain_index(x.wrapping_add(1), y)],
                planes.ground_heights[terrain_index(x.wrapping_add(1), y.wrapping_add(1))],
                planes.ground_heights[terrain_index(x, y.wrapping_add(1))],
            ];
            let minimum = heights.into_iter().min().expect("four source corners");
            let maximum = heights.into_iter().max().expect("four source corners");
            let corner = classify_castle_corner(planes, x, y, column)
                + 8 * usize::from(maximum - minimum <= 8);
            let table_offset = 0x80 + 0x20 * usize::from(material - 10) + 2 * corner;
            let table = terrain_generation_table();
            planes.terrain_types[index] = table[table_offset];
            planes.angles[index] = (planes.angles[index] & 0x8f) | table[table_offset + 1];
        }
        15 => planes.terrain_types[index] = 11,
        16..=19 => {
            let corner = classify_castle_corner(planes, x, y, column);
            let table_offset = match material {
                16 => 2 * corner,
                17 => 0x40 + 2 * corner,
                18 => 0x50 + 2 * (8 * usize::from(x.wrapping_add(y) & 1) + corner),
                19 => 0x60 + 2 * (8 * usize::from(x.wrapping_add(y) & 1) + corner),
                _ => unreachable!(),
            };
            let preserve = material == 16 && matches!(planes.terrain_types[index], 10..=12);
            if !preserve {
                let table = terrain_generation_table();
                planes.terrain_types[index] = table[table_offset];
                planes.angles[index] = (planes.angles[index] & 0x8f) | table[table_offset + 1];
            }
        }
        20..=22 => {
            let corner = classify_castle_corner(planes, x, y, column);
            let table_offset = 0x10 * usize::from(material - 19) + 2 * corner;
            let table = terrain_generation_table();
            planes.terrain_types[index] = table[table_offset];
            planes.angles[index] = (planes.angles[index] & 0x8f) | table[table_offset + 1];
        }
        // The source default still protects the tile and repairs closure.
        _ => {}
    }
    planes.angles[index] |= 0x80;
    for (corner_x, corner_y) in [
        (x, y),
        (x.wrapping_add(1), y),
        (x.wrapping_add(1), y.wrapping_add(1)),
        (x, y.wrapping_add(1)),
    ] {
        let corner = terrain_index(corner_x, corner_y);
        if map_type == MapType::Cave {
            normalize_cave_clearance(planes, corner);
        } else {
            planes.angles[corner] &= 0xf7;
        }
    }
}

pub(super) fn building_topology_entry(index: usize) -> [u8; 2] {
    debug_assert!(index < 7_usize.pow(4));
    let catalog = terrain_corner_catalog();
    for (terrain_type, corners) in catalog.iter().enumerate() {
        if corners.iter().any(|corner| *corner < 0) {
            continue;
        }
        let c = corners.map(|corner| corner as usize);
        for (candidate, rotation) in [
            (343 * c[0] + 49 * c[1] + 7 * c[2] + c[3], 0),
            (343 * c[1] + 49 * c[0] + 7 * c[3] + c[2], 16),
            (343 * c[2] + 49 * c[3] + 7 * c[0] + c[1], 48),
            (343 * c[3] + 49 * c[2] + 7 * c[1] + c[0], 32),
            (343 * c[1] + 49 * c[2] + 7 * c[3] + c[0], 96),
            (343 * c[2] + 49 * c[1] + 7 * c[0] + c[3], 112),
            (343 * c[3] + 49 * c[0] + 7 * c[1] + c[2], 80),
            (343 * c[0] + 49 * c[3] + 7 * c[2] + c[1], 64),
        ] {
            if candidate == index {
                return [terrain_type as u8, rotation];
            }
        }
    }
    [1, 0]
}

pub(super) fn classify_castle_corner(planes: &TerrainPlanes, x: u8, y: u8, fallback: u8) -> usize {
    let heights = [
        planes.ground_heights[terrain_index(x, y)],
        planes.ground_heights[terrain_index(x.wrapping_add(1), y)],
        planes.ground_heights[terrain_index(x.wrapping_add(1), y.wrapping_add(1))],
        planes.ground_heights[terrain_index(x, y.wrapping_add(1))],
    ];
    let mut maximum = 0_u8;
    let mut maximum_corner = 0_usize;
    let mut minimum = u8::MAX;
    for (corner, height) in heights.into_iter().enumerate() {
        if height > maximum {
            maximum = height;
            maximum_corner = corner;
        }
        minimum = minimum.min(height);
    }
    let mut second_maximum = 0_u8;
    let mut second_corner = usize::from(fallback);
    for (corner, height) in heights.into_iter().enumerate() {
        if corner != maximum_corner && height > second_maximum {
            second_maximum = height;
            second_corner = corner;
        }
    }
    if maximum.wrapping_sub(minimum) >= 8 && maximum.wrapping_sub(second_maximum) >= 8 {
        return maximum_corner;
    }
    match maximum_corner {
        0 => {
            if second_corner == 1 {
                4
            } else {
                7
            }
        }
        1 => {
            if second_corner == 2 {
                5
            } else {
                4
            }
        }
        2 => {
            if second_corner == 3 {
                6
            } else {
                5
            }
        }
        3 => {
            if second_corner != 0 {
                6
            } else {
                7
            }
        }
        _ => 0,
    }
}

pub(crate) fn apply_ambient_material(
    planes: &mut TerrainPlanes,
    x: u8,
    y: u8,
    in_type: u8,
    target_type: u8,
    map_type: MapType,
) -> std::result::Result<(), String> {
    let base_offset = match target_type {
        20 => 0x10,
        21 => 0x20,
        22 => 0x30,
        _ => {
            return Err(format!(
                "ambient terrain target {target_type} is outside 20..=22"
            ));
        }
    };
    let corner = classify_castle_corner(planes, x, y, in_type);
    let table_offset = base_offset + 2 * corner;
    let index = terrain_index(x, y);
    planes.terrain_types[index] = TERRAIN_GENERATION_TABLE_PREFIX[table_offset];
    planes.angles[index] =
        (planes.angles[index] & 0x8f) | TERRAIN_GENERATION_TABLE_PREFIX[table_offset + 1];
    planes.angles[index] |= 0x80;
    for (corner_x, corner_y) in [
        (x, y),
        (x.wrapping_add(1), y),
        (x.wrapping_add(1), y.wrapping_add(1)),
        (x, y.wrapping_add(1)),
    ] {
        let index = terrain_index(corner_x, corner_y);
        if map_type == MapType::Cave {
            normalize_cave_clearance(planes, index);
        } else {
            planes.angles[index] &= 0xf7;
        }
    }
    Ok(())
}

pub(super) fn normalize_cave_clearance(planes: &mut TerrainPlanes, index: usize) {
    if planes.secondary_heights[index] > planes.ground_heights[index] {
        planes.angles[index] &= 0xf7;
    } else {
        planes.secondary_heights[index] = planes.ground_heights[index].wrapping_sub(1);
        planes.angles[index] |= 0x08;
    }
}

pub(super) const fn next_house_rng(seed: u16) -> u16 {
    seed.wrapping_mul(9_377).wrapping_add(9_439)
}

pub(super) fn smooth_building_height(planes: &mut TerrainPlanes, x: u8, y: u8, map_type: MapType) {
    let index = terrain_index(x, y);
    let ordinary = |terrain_type: u8| terrain_type <= 5 || terrain_type > 0x22;
    // The pinned FIX_SetHeightmapByBuilding_48B90 guard reads promoted,
    // signed linear indices: negative material lookups return zero. The
    // averaging loop below instead narrows its cursor to a wrapped u16.
    let guard_type = |distance| {
        index
            .checked_sub(distance)
            .map_or(0, |neighbor| planes.terrain_types[neighbor])
    };
    if planes.angles[index] & 7 == 0
        || planes.ground_heights[index] == 0
        || !ordinary(guard_type(0x101))
        || !ordinary(guard_type(0x100))
        || !ordinary(guard_type(1))
        || !ordinary(planes.terrain_types[index])
    {
        return;
    }
    let mut height_sum = 0_u32;
    let mut height_count = 0_u32;
    let mut cursor = (index as u16).wrapping_sub(0x101);
    for _ in 0..3 {
        for _ in 0..3 {
            let neighbor = usize::from(cursor);
            if ordinary(planes.terrain_types[neighbor]) {
                height_sum = height_sum.wrapping_add(u32::from(planes.ground_heights[neighbor]));
                height_count += 1;
            }
            cursor = cursor.wrapping_add(1);
        }
        cursor = cursor.wrapping_add(0xfd);
    }
    if height_count != 0 {
        planes.ground_heights[index] = (height_sum / height_count) as u8;
        if map_type == MapType::Cave {
            normalize_cave_clearance(planes, index);
        }
    }
}

#[cfg(all(test, feature = "mc2"))]
mod building_smoothing_tests {
    use super::{MapType, TerrainPlanes, smooth_building_height};

    fn planes() -> TerrainPlanes {
        TerrainPlanes {
            terrain_types: vec![1; 65_536].into_boxed_slice(),
            ground_heights: vec![100; 65_536].into_boxed_slice(),
            shading: vec![0; 65_536].into_boxed_slice(),
            angles: vec![1; 65_536].into_boxed_slice(),
            secondary_heights: vec![255; 65_536].into_boxed_slice(),
            entity_indices: vec![0; 65_536].into_boxed_slice(),
        }
    }

    #[test]
    fn signed_material_guards_and_packed_neighbor_walk_match_source() {
        let mut north_edge = planes();
        north_edge.ground_heights[10] = 140;
        north_edge.terrain_types[0xff09] = 6;
        north_edge.terrain_types[0xff0a] = 82;
        smooth_building_height(&mut north_edge, 10, 0, MapType::Cave);
        // Negative guard indices admit the point; the wrapped averaging
        // cursor still excludes material6, giving (140 + 7*100)/8.
        assert_eq!(north_edge.ground_heights[10], 105);

        let mut positive_guard = planes();
        positive_guard.ground_heights[0x010a] = 140;
        positive_guard.terrain_types[9] = 6;
        smooth_building_height(&mut positive_guard, 10, 1, MapType::Cave);
        assert_eq!(positive_guard.ground_heights[0x010a], 140);

        let mut west_edge = planes();
        west_edge.ground_heights[0x00ff] = 10;
        west_edge.ground_heights[0x01ff] = 200;
        smooth_building_height(&mut west_edge, 0, 2, MapType::Day);
        // Packed row starts are 00ff/01ff/02ff, including both the 10 and 200
        // samples. Independent byte wrapping produces a different mean.
        assert_eq!(west_edge.ground_heights[0x0200], 101);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum RuntimeRelation {
    Scalar(u32),
    AuthoredFeature(u16),
    LiveEntity(u16),
    LiveEntityIndex(u16),
    AxisScalar(u32),
    Null,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuntimeStageVariable {
    pub kind: i8,
    pub flags: i8,
    pub word_2: u16,
    pub relation: RuntimeRelation,
}

#[cfg(all(test, feature = "mc2"))]
mod target_replacement_tests {
    use super::{RuntimeObjective, RuntimeRelation, RuntimeSnapshot, RuntimeStage};
    use crate::{PlayerCommand, campaign::objectives::ObjectiveState};

    fn runtime(stages: Vec<RuntimeStage>, objectives: Vec<RuntimeObjective>) -> RuntimeSnapshot {
        let bytes = vec![0; 192 + stages.len() * 14].into_boxed_slice();
        RuntimeSnapshot {
            global_turn: 0,
            random_state: 0,
            local_player_slot: 0,
            player_count: 1,
            maptype_music: 0,
            objective_state: ObjectiveState::new(0, 0, 0, objectives.into_boxed_slice()),
            stages: stages.into_boxed_slice(),
            stage_variables: Vec::new().into_boxed_slice(),
            active_stage_variable_count: 0,
            player_inputs: [PlayerCommand::default(); 8],
            bytes,
        }
    }

    #[test]
    fn final_boss_word_36548_updates_only_its_raw_runtime_slice() {
        let mut runtime = runtime(Vec::new(), Vec::new());
        let before = runtime.bytes().to_vec();

        assert_eq!(runtime.final_boss_active_counter(), Some(0));
        assert!(runtime.set_final_boss_active_counter(1));
        assert_eq!(runtime.final_boss_active_counter(), Some(1));
        assert_eq!(&runtime.bytes()[188..190], &1_i16.to_le_bytes());
        assert_eq!(&runtime.bytes()[..188], &before[..188]);
        assert_eq!(&runtime.bytes()[190..], &before[190..]);

        assert!(runtime.set_final_boss_active_counter(0));
        assert_eq!(runtime.final_boss_active_counter(), Some(0));
        assert_eq!(&runtime.bytes()[188..190], &before[188..190]);
    }

    #[test]
    fn final_boss_word_36548_accessor_blocks_a_missing_raw_word() {
        let mut runtime = runtime(Vec::new(), Vec::new());
        runtime.bytes = vec![0; 189].into_boxed_slice();

        assert_eq!(runtime.final_boss_active_counter(), None);
        assert!(!runtime.set_final_boss_active_counter(1));
    }

    #[test]
    fn final_boss_pressure_speed_uses_its_source_word_without_changing_counter() {
        let mut runtime = runtime(Vec::new(), Vec::new());
        assert!(runtime.set_final_boss_active_counter(7));
        assert!(runtime.set_final_boss_pressure_speed(-80));
        assert_eq!(runtime.final_boss_pressure_speed(), Some(-80));
        assert_eq!(&runtime.bytes()[186..188], &(-80_i16).to_le_bytes());
        assert_eq!(runtime.final_boss_active_counter(), Some(7));

        runtime.bytes = vec![0; 187].into_boxed_slice();
        assert_eq!(runtime.final_boss_pressure_speed(), None);
        assert!(!runtime.set_final_boss_pressure_speed(1));
    }

    #[test]
    fn conversion_replaces_only_an_open_bound_type_two_target_and_raw_relation() {
        let mut runtime = runtime(
            vec![
                RuntimeStage {
                    kind: 2,
                    flags: 0,
                    axis_x: 0,
                    axis_y: 0,
                    relation: RuntimeRelation::AuthoredFeature(100),
                },
                RuntimeStage {
                    kind: 2,
                    flags: 1,
                    axis_x: 0,
                    axis_y: 0,
                    relation: RuntimeRelation::LiveEntity(41),
                },
                RuntimeStage {
                    kind: 2,
                    flags: 0,
                    axis_x: 0,
                    axis_y: 0,
                    relation: RuntimeRelation::LiveEntity(41),
                },
                RuntimeStage {
                    kind: 1,
                    flags: 1,
                    axis_x: 0,
                    axis_y: 0,
                    relation: RuntimeRelation::LiveEntity(41),
                },
                RuntimeStage {
                    kind: 2,
                    flags: 1,
                    axis_x: 0,
                    axis_y: 0,
                    relation: RuntimeRelation::LiveEntity(42),
                },
            ],
            vec![
                RuntimeObjective {
                    is_level_end: 0,
                    text_selector: 0,
                    done: 0,
                    stage_selectors: [1, 1, 1, 1, 1, 0, 0, 0],
                },
                RuntimeObjective {
                    is_level_end: 1,
                    text_selector: 0,
                    done: 0,
                    stage_selectors: [0, 1, 0, 0, 0, 0, 0, 0],
                },
            ],
        );
        runtime.stage_index = 5;

        assert_eq!(runtime.bind_authored_stage_entity(100, 41), 1);
        assert_eq!(runtime.bytes[198], 2);
        assert_eq!(
            u32::from_le_bytes(runtime.bytes[202..206].try_into().unwrap()),
            42
        );
        // Both first stages are open type-2 bindings to slot 41. Source
        // sub_59760 visits each eligible stage, not only the first match.
        assert_eq!(runtime.replace_open_type2_target(41, 73), 2);
        assert_eq!(runtime.stages[0].relation, RuntimeRelation::LiveEntity(73));
        assert_eq!(
            u32::from_le_bytes(runtime.bytes[202..206].try_into().unwrap()),
            74
        );
        assert_eq!(runtime.bytes[198], 2);
        assert_eq!(runtime.stages[1].relation, RuntimeRelation::LiveEntity(73));
        assert_eq!(runtime.bytes[212], 2);
        assert_eq!(
            u32::from_le_bytes(runtime.bytes[216..220].try_into().unwrap()),
            74
        );
        assert_eq!(runtime.stages[2].relation, RuntimeRelation::LiveEntity(41));
        assert_eq!(runtime.stages[3].relation, RuntimeRelation::LiveEntity(41));
        assert_eq!(runtime.stages[4].relation, RuntimeRelation::LiveEntity(42));
    }

    #[test]
    fn binding_and_conversion_ignore_inactive_stages_and_rival_objective_rows() {
        let stage = RuntimeStage {
            kind: 2,
            flags: 0,
            axis_x: 0,
            axis_y: 0,
            relation: RuntimeRelation::AuthoredFeature(100),
        };
        let objective = RuntimeObjective {
            is_level_end: 0,
            text_selector: 0,
            done: 0,
            stage_selectors: [1; 8],
        };
        let mut runtime = runtime(vec![stage.clone(), stage], vec![objective, objective]);
        runtime.stage_index = 1;
        assert_eq!(runtime.bind_authored_stage_entity(100, 41), 1);
        assert_eq!(
            runtime.stages[1].relation,
            RuntimeRelation::AuthoredFeature(100)
        );

        // A rival's still-open row cannot retarget a completed local stage.
        runtime.objectives[0].stage_selectors[0] = 2;
        assert_eq!(runtime.replace_open_type2_target(41, 73), 0);
        assert_eq!(runtime.stages[0].relation, RuntimeRelation::LiveEntity(41));
        runtime.objectives[0].stage_selectors[0] = 1;
        assert_eq!(runtime.replace_open_type2_target(41, 73), 1);
        assert_eq!(runtime.stages[0].relation, RuntimeRelation::LiveEntity(73));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParticleParameter {
    pub base_tmap: u16,
    pub word_2: u16,
    pub word_4: u16,
    pub speed: u16,
    pub rotation_speed: u16,
    pub byte_10: u8,
    pub byte_11: i8,
    pub render_mode: u8,
    pub byte_13: u8,
}

#[cfg(all(test, feature = "mc2"))]
mod voxel_contact_tests {
    use super::*;
    use crate::voxel_world::{Grid,Point,Volume,VoxelWorld};

    #[test]
    fn voxelized_house_yields_wall_contact_then_open_path_and_keeps_other_actors() {
        let planes=TerrainPlanes{
            terrain_types:vec![0;65536].into_boxed_slice(),ground_heights:vec![0;65536].into_boxed_slice(),
            shading:vec![0;65536].into_boxed_slice(),angles:vec![0;65536].into_boxed_slice(),
            secondary_heights:vec![0;65536].into_boxed_slice(),entity_indices:vec![0;65536].into_boxed_slice(),
        };
        let mut terrain=SessionTerrain::from_planes(MapType::Day,planes,0);
        let grid=Grid{origin:Point{x:100,y:100,z:100},cell_size:16,dimensions:[1,1,1]};
        terrain.install_voxel_world(VoxelWorld::new(7,vec![Volume::building(38,grid,[[0,0,0]]).unwrap()]).unwrap()).unwrap();
        assert!(terrain.voxelized_building(38,0,10,45));
        assert!(!terrain.voxelized_building(38,1,10,45));
        assert!(!terrain.voxelized_building(39,0,10,45));
        assert!(!terrain.voxelized_building(38,0,5,2));
        let from=Position{x:50,y:108,z:108};let to=Position{x:150,y:108,z:108};
        let contact=terrain.voxel_building_contact(from,to,8,8,0).unwrap().unwrap();
        assert_eq!(contact.projectile_position.x,92);
        assert_eq!(contact.surface,Point{x:100,y:108,z:108});
        assert_eq!(contact.normal,Point{x:-1,y:0,z:0});
        let sequence=terrain.voxel_impact(from,contact.surface,Point{x:100,y:0,z:0},contact.normal,12,4,0,None).unwrap();
        terrain.bind_voxel_impact_child(sequence,55,9);
        let impact=&terrain.voxel_impacts()[0];
        assert!(impact.geometry_changed);
        assert_eq!(impact.velocity,Point{x:100,y:0,z:0});
        assert_eq!(impact.normal,Point{x:-1,y:0,z:0});
        assert_eq!(impact.impact_child,Some((55,9)));
        assert!(terrain.voxel_building_contact(from,to,8,8,0).unwrap().is_none());
        // Source actor selection can now retain a different actor in that path.
        assert!(!terrain.voxelized_building(39,0,5,2));
    }
}
