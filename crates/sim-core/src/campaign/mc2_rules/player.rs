//! MC2 player source behavior and parameters.

use crate::Position;

pub const PLAYER_OUTDOOR_MANA_REGEN: i32 = 100;
pub const PLAYER_OUTDOOR_LIFE_REGEN: i32 = 5;
pub const PLAYER_RECHARGE_MINIMUM_MANA_REGEN: i32 = 1_000;

/// Mana upkeep shared by human and rival source participants. Their life
/// regeneration uses separate rules.
pub(crate) fn participant_mana_regen(max_mana: i32, sheltered: bool) -> i32 {
    if sheltered {
        (max_mana / 200).max(PLAYER_RECHARGE_MINIMUM_MANA_REGEN)
    } else {
        (max_mana / 2_000).max(PLAYER_OUTDOOR_MANA_REGEN)
    }
}
pub const PLAYER_HIT_FRAME_TICKS: u8 = 4;
pub const PLAYER_REGEN_BLOCK_TICKS: u16 = 16;
pub const PLAYER_HIT_AUX_TICKS: u16 = 64;
pub const PLAYER_SURVIVED_FEEDBACK: u16 = 100;
pub const PLAYER_PAIN_SOUND_BASE: u16 = 54;
pub const PLAYER_DEATH_SOUND: u16 = 16;
pub const PLAYER_ACTION_ACTIVE: u8 = 0;
pub const PLAYER_ACTION_DYING: u8 = 2;
pub const PLAYER_ACTION_BANISHED: u8 = 3;
pub const PLAYER_DIED_NOTIFICATION_ID: u16 = 374;
pub const PLAYER_DIED_NOTIFICATION_STATE: u8 = 1;
pub const PLAYER_DIED_NOTIFICATION_TIMER: i16 =
    crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES.death_notice_frames;
pub const PLAYER_BANISHED_ACTION_TIMER: i32 =
    crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES.revival_wait_visits;
pub const PLAYER_DEATH_MARKER_CLASS: u8 = 10;
pub const PLAYER_DEATH_MARKER_MODEL: u8 = 40;
pub const PLAYER_DEATH_MARKER_ACTION: u8 = 42;
pub const PLAYER_DEATH_MARKER_BYTE_38: u8 = 2;
pub const PLAYER_DEATH_MARKER_LIFE: i32 = 300;
pub const PLAYER_DEATH_MARKER_PARTICLE_PARAMETER: u16 = 65;
pub const PLAYER_DEATH_BURST_MAX_LIFE: i32 = 1;
pub const PLAYER_DEATH_BURST_SUBSPELL_INDEX: u16 = 400;
pub const PLAYER_DEATH_BURST_DYNAMIC_LIGHT_RADIUS: u8 = 128;
pub const PLAYER_DEATH_BURST_DYNAMIC_LIGHT_KIND: u8 = 7;
pub const PLAYER_LIFECYCLE_TRACE_PALETTE_REQUEST: u8 = 10;
pub const PLAYER_LIFECYCLE_TRACE_MENU_CLOSE: u8 = 11;
pub const PLAYER_LIFECYCLE_TRACE_REBUILD: u8 = 1;
pub const PLAYER_LIFECYCLE_TRACE_SCORE_CHECK: u8 = 2;
pub const PLAYER_LIFECYCLE_TRACE_MAILBOX_CLEAR: u8 = 3;
pub const PLAYER_LIFECYCLE_TRACE_NOTIFICATION: u8 = 4;
pub const PLAYER_LIFECYCLE_TRACE_HOLDER_FAMILY: u8 = 5;
pub const PLAYER_LIFECYCLE_TRACE_MARKER_RESULT: u8 = 6;
pub const PLAYER_LIFECYCLE_TRACE_REDIRECT: u8 = 7;
pub const PLAYER_LIFECYCLE_TRACE_HIDE: u8 = 8;
pub const PLAYER_LIFECYCLE_TRACE_ALLOCATOR_DECREMENT: u8 = 9;
pub(crate) const PLAYER_COLLISION_HALF_WIDTH: i16 = 121;
pub(crate) const PLAYER_COLLISION_VERTICAL_OFFSET: i16 = 100;
pub(crate) const PLAYER_COLLISION_HALF_HEIGHT: i16 = 100;
pub(crate) const PLAYER_BANISHED_PALETTE_REQUEST: u8 = 7;
pub(crate) const PLAYER_BANISHED_PALETTE_EFFECT: u8 = 6;

/// The class-10/model-40 entity allocated at exact dying-ground contact.
///
/// The source rewrites every model-39 owner relation to this slot only after
/// the constructor succeeds. A failed constructor leaves action 2 live so
/// the complete contact side-effect sequence can retry on the next turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerDeathMarker {
    pub source_entity_index: u16,
    /// Trigger provenance only; remc2 does not write an owner relation.
    pub trigger_player_entity_index: u16,
    pub position: Position,
    /// Source dispatch byte `byte_0x3E`; the constructor does not overwrite it.
    pub dispatch_phase: u8,
    /// Constructor `dword_0x10`, independently seeded from the allocated slot.
    pub constructor_phase: u32,
    pub byte_38: u8,
    pub max_life: i32,
    pub life: i32,
    pub particle_parameter_index: u16,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReleasedSpellHolder {
    pub family: u8,
    pub source_entity_index: u16,
    pub position: Position,
    pub action: u8,
    pub life: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerLifecycleTraceEntry {
    pub step: u8,
    pub detail: i32,
}

/// The state installed by remc2's `sub_5EFA0` when the player consumes a
/// non-shielded damage mailbox before the current action-0 flight body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerHitReaction {
    pub attacker_entity_index: u16,
    pub raw_damage: i32,
    pub applied_damage: i32,
    pub recoil_yaw: i16,
    pub recoil_pitch: i16,
    pub recoil_speed: i16,
    pub pain_sound_id: u16,
    pub hit_frame_ticks: u8,
    pub regen_block_ticks: u16,
    pub hit_aux_ticks: u16,
    pub survived_feedback: u16,
    pub killer_entity_index: u16,
    pub lethal: bool,
}
