//! NightSpire opening mission state.

mod actor_motion;
mod actors;
mod ambient;
mod archers;
mod authored_load;
mod castle;
mod economy;
mod events;
mod feature_oracle;
mod fireflies;
mod impacts;
mod lighting;
mod map_projection;
mod multipart;
mod objectives;
mod player;
mod projectiles;
mod render_inputs;
mod reset_comparator;
mod settlements;
mod source_pool;
mod source_views;
mod spell_holders;
mod sprites;
mod state_hash;
mod targeting;
mod template;

#[cfg(test)]
#[path = "level1_mission_tests/support.rs"]
mod test_support;
mod turn;

pub use actors::{
    Level1Actor, Level1ActorKind, Level1MultipartSegment, Level1PossessedBuilding, Level1SpeedTrail,
};
pub use ambient::Level1AmbientEntity;
pub use events::Level1MissionEvent;
pub use projectiles::Level1Projectile;
pub use reset_comparator::{
    LEVEL1_FEATURE_COMPARATOR_SCHEMA, LEVEL1_FRAME_ZERO_ACTIVE_ENTITY_COUNT,
    LEVEL1_RESET_COMPARATOR_FIELD_COVERAGE, LEVEL1_RESET_COMPARATOR_FIELD_LAYOUT,
    LEVEL1_RESET_COMPARATOR_SCHEMA, Level1FeatureGenerationReport, Level1FeatureOracleBytes,
    Level1ResetDivergence, Level1ResetDivergenceKind, Level1ResetFieldLayout,
    Level1ResetFromAuthoredProductionReport, Level1ResetFromAuthoredReport,
    compare_level1_reset_from_authored, compare_level1_reset_from_authored_with_feature_oracle,
    level1_reset_harness_error_json, level1_reset_production_report_json, level1_reset_report_json,
};
pub use template::Level1MissionTemplate;

use crate::Position;
use crate::campaign::mc2_rules::effects::DeathBurst;
use crate::campaign::mc2_rules::player::{
    PlayerDeathMarker, PlayerHitReaction, PlayerLifecycleTraceEntry, ReleasedSpellHolder,
};
use crate::campaign::source_record::SourceEntityView;
#[cfg(test)]
use crate::campaign::source_rng::GlobalRngSite;
use crate::campaign::source_rng::{next_rng16, next_rng32};
use crate::combat::collision::{CollisionTarget, SourceCollisionTarget};
use crate::dynamic_lighting::DynamicLightingState;
use crate::house::HouseState;
use crate::renderable_map_chain::RenderableMapChains;
use crate::spells::castle::source::{
    CastleAssociationEffect, CastleBuildFootprint, CastleCastHand, CastleConstruction,
    CastleDefenseController, CastleDefenseShot, CastlePlacementBlocker, CastleTerrainUpdate,
};
use crate::spells::fireball::FireballImpact;
use crate::spells::speed::SpeedSpellProfile;
use crate::world::mana::{ManaCarrier, ManaSphere};
use crate::world::settlement::{DynamicResidentState, HouseConstructionSourceEffect};
use actors::Level1BuildingMailbox;
use events::{
    mark_class10_action00_first_eligible_sound, mark_exit_acceleration_source_call,
    mark_projectile_delivery_source_call, mark_water_splash_action05_first_update,
};
use source_pool::{AuthoredAllocation, BuilderHouseAllocationRollback};
use std::collections::BTreeMap;
use std::sync::Arc;
#[cfg(test)]
pub(crate) use turn::GlobalRngTraceEntry;

pub const LEVEL1_FIRST_WAYPOINT: Position = Position {
    x: 29_440,
    y: 54_272,
    z: 0,
};

pub const LEVEL1_SECOND_WAYPOINT: Position = Position {
    x: 49_664,
    y: 54_528,
    z: 0,
};

pub const LEVEL1_REACH_TOLERANCE: u16 = 768;

pub const LEVEL1_CASTLE_MANA_PERCENT: u8 = 15;

/// Level 1's owned reset fixes the source dynamic-light option on.
pub const LEVEL1_SOURCE_DYNAMIC_LIGHTS_ENABLED: bool = true;

/// Level 1 is authored as a Night map, satisfying `AddEvent2_847D0`'s
/// Night/Cave predicate.
pub const LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE: bool = true;

pub const REQUIRED_RESIDENT_BEHAVIOR_MASK: u8 = 0x0f;

const RESIDENT_ARCHER_OBSERVATION: u8 = 0x01;

const RESIDENT_BUILDER_OBSERVATION: u8 = 0x02;

const RESIDENT_VILLAGER_OBSERVATION: u8 = 0x04;

const RESIDENT_TRADER_OBSERVATION: u8 = 0x08;

const MISSION_ACTOR_CLASS: u8 = 5;

const CASTLE_JAR_FEATURE: u16 = 31;

const SPEED_JAR_FEATURE: u16 = 100;

const ENTITY_POOL_SIZE: usize = 1_000;

const LEVEL1_SYNTHETIC_RESET_OCCUPIED_SLOTS: [usize; 4] = [48, 112, 151, 152];

const LEVEL1_INITIAL_ZONE_SWITCH_CENTER: Position = Position {
    x: (74 << 8) + 128,
    y: (212 << 8) + 128,
    z: 4_896,
};

const LEVEL1_INITIAL_ZONE_SWITCH_PHASE: u8 = 49;

const LEVEL1_FIRST_WAYPOINT_SWITCH_CENTER: Position = Position {
    x: (116 << 8) + 128,
    y: (213 << 8) + 128,
    z: 0,
};

const LEVEL1_FIRST_WAYPOINT_SWITCH_PHASE: u8 = 152;

const LEVEL1_EXIT_SWITCH_FEATURE: u16 = 137;

const LEVEL1_PALETTE_HIT_REQUEST: u8 = 2;

const LEVEL1_PALETTE_SLOWING_REQUEST: u8 = 3;

const LEVEL1_PALETTE_OBJECTIVE_REQUEST: u8 = 8;

const LEVEL1_PALETTE_OBJECTIVE_FADE: u8 = 9;

const LEVEL1_PALETTE_EFFECT_HIT: u8 = 3;

const LEVEL1_PALETTE_EFFECT_SLOWING: u8 = 4;

const LEVEL1_PALETTE_EFFECT_OBJECTIVE: u8 = 5;

const fn low_u16(value: u32) -> u16 {
    let bytes = value.to_le_bytes();
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Level1MissionState {
    pub current_stage: u8,
    pub current_text_selector: u8,
    pub objective_presentation_phase: u8,
    pub objective_presentation_palette_mod: u8,
    pub objective_textbox_ticks: u8,
    pub level_completed: bool,
    pub exit_sequence_active: bool,
    pub exit_sequence_complete: bool,
    pub exit_sequence_phase: u8,
    pub exit_sequence_timer: i16,
    pub exit_result_code: u8,
    pub exit_player_action: u8,
    pub exit_target_source_entity_index: u16,
    pub exit_target_valid: bool,
    pub exit_end_sequence_flag: bool,
    pub exit_player_status_flags: u8,
    pub exit_palette_submode: u8,
    pub exit_palette_effect: u8,
    pub exit_palette_weight: u8,
    pub exit_palette_denominator: u8,
    exit_palette_step: u8,
    exit_palette_fade_started: bool,
    exit_palette_fade_effect: u8,
    exit_palette_count: i16,
    pub exit_last_movement_resolution: u8,
    pub exit_display_blank: bool,
    pub exit_blur_mode: u8,
    objective_states: [u8; 5],
    objective_pause: u8,
    group_7_villager_release_pending: bool,
    class_5_census: u32,
    stage_group_broadcasts: Vec<i16>,
    source_pool_rebuild_count: u32,
    pending_source_slot_releases: Vec<u16>,
    reclaimed_imported_source_slots: Vec<u16>,
    pub player_life: i32,
    pub player_max_life: i32,
    player_pending_damage: i32,
    player_pending_attacker: u16,
    player_life_regen_cooldown: u16,
    player_mana_regen: i32,
    player_life_regen: i32,
    dolmen_recharge_contact: bool,
    player_hit_frame_ticks: u8,
    player_hit_aux_ticks: u16,
    player_survived_feedback: u16,
    /// Player control word `word_0x248_584`, set to 200 by model-4 action 34.
    player_archer_target_ticks: u16,
    player_killer_entity_index: u16,
    player_scores_by_entity: BTreeMap<u16, [u16; 8]>,
    /// Source Type_str_164::creaturesKilledPercent, owned by this NativeSession.
    player_creature_kills: BTreeMap<u16, i32>,
    /// Future-driving reaction waiting to be installed into the current
    /// action-0 flight invocation.
    pending_player_hit_reaction: Option<PlayerHitReaction>,
    /// Non-driving inspection copy of the most recently consumed mailbox.
    last_player_hit_reaction: Option<PlayerHitReaction>,
    player_action0_prepared_for_flight: bool,
    player_damage_suppression: u8,
    source_turn_player_start_position: Position,
    source_turn_counter: u32,
    source_color_phase_6: bool,
    pub player_mana: i32,
    pub player_max_mana: i32,
    pub player_action: u8,
    pub player_fall_velocity: i16,
    pub player_action_timer: i32,
    pub player_notification_active: bool,
    pub player_notification_id: u16,
    pub player_notification_state: u8,
    pub player_notification_timer: i16,
    player_death_marker: Option<PlayerDeathMarker>,
    player_spell_holder_registry: [u16; 26],
    released_spell_holders: [Option<ReleasedSpellHolder>; 26],
    player_lifecycle_trace: Vec<PlayerLifecycleTraceEntry>,
    pub player_entity_roll: i16,
    pub player_banished_camera_active: bool,
    pub player_menu_state: u8,
    pub player_menu_close_requested: bool,
    pub has_fireball: bool,
    fireball_mana_cost: i32,
    pub has_possession: bool,
    pub fireball_experience: i32,
    pub fireball_tier: i8,
    pub possession_experience: i32,
    pub possession_tier: i8,
    /// Source player `dword_0x165`: successful eligible projectile outputs.
    pub projectile_accuracy_attempts: i32,
    /// Source player `dword_0x169`: outputs whose acquired and struck ids match.
    pub projectile_accuracy_hits: i32,
    pub has_castle_spell: bool,
    pub castle_experience: i32,
    pub castle_tier: i8,
    pub has_speed_spell: bool,
    pub speed_experience: i32,
    pub speed_tier: i8,
    /// Tier fields copied into the active class-15/action-9 cast.
    ///
    /// `SetSpell_6D5E0` queues selection changes while `word_0x2E` is
    /// nonzero, so an in-flight Speed cast keeps its original selector,
    /// countdown, mana cost, and Castle-mana requirement.
    active_speed_profile: Option<SpeedSpellProfile>,
    /// Source-dispatch order in which class-15 world holders were acquired.
    ///
    /// `sub_68FF0` assigns a hand before returning from the current source
    /// slot. Keeping that order separate from authored-table order is
    /// necessary when multiple overlapping jars are collected in one turn.
    spell_acquisition_order: Vec<u16>,
    /// Source class-15 `word_0x4A` overrides waiting on world pickups.
    ///
    /// Two forces the acquired holder into the left hand; every other
    /// nonzero value forces the right hand. Acquisition consumes the source
    /// value before the constructor/replacement tail.
    spell_pickup_hand_overrides: BTreeMap<u16, u8>,
    /// Consumed hand choice retained with each collected holder so projection
    /// into a newly created `FlightContext` remains deterministic.
    spell_acquisition_hand_overrides: BTreeMap<u16, u8>,
    /// Original `SPELLS.DAT` family index and signed award, in the exact
    /// ascending order committed by each even-phase action-98 dispatch.
    spell_jar_reward_experience_order: Vec<(u8, i32)>,
    pub castle_exists: bool,
    pub castle_source_entity_index: u16,
    pub castle_presentation_id: u32,
    pub castle_owner_entity_index: u16,
    pub castle_action: u8,
    pub castle_build_state: i16,
    pub castle_level: u8,
    pub castle_position: Position,
    pub castle_construction_anchor: Position,
    pub castle_life: i32,
    pub castle_max_life: i32,
    pub castle_mana: i32,
    pub castle_mana_capacity: i32,
    castle_pending_damage: i32,
    castle_pending_attacker: u16,
    castle_killer_entity_index: u16,
    castle_owner_hit_feedback: u8,
    pub castle_association_owner_entity_index: u16,
    pub castle_association_timer: i16,
    pending_castle_cast_hand: Option<CastleCastHand>,
    pub secured_mana_component: i32,
    pub global_mana_denominator: i32,
    initial_castle_blockers: Vec<CastlePlacementBlocker>,
    initial_building_blockers: Vec<CastlePlacementBlocker>,
    initial_possession_targets: Vec<CollisionTarget>,
    initial_source_collision_targets: Vec<SourceCollisionTarget>,
    possessed_buildings: Vec<Level1PossessedBuilding>,
    speed_trails: Vec<Level1SpeedTrail>,
    building_mailboxes: Vec<Level1BuildingMailbox>,
    castle_stage_one_footprint: Option<CastleBuildFootprint>,
    arena: source_pool::MissionSourceArena,
    actors: Vec<Level1Actor>,
    authored_houses: Box<[Option<HouseState>]>,
    ambient_entities: Box<[Option<Level1AmbientEntity>]>,
    dynamic_residents: Box<[Option<DynamicResidentState>]>,
    required_resident_behavior_mask: u8,
    observed_resident_behavior_mask: u8,
    multipart_segments: Vec<Level1MultipartSegment>,
    external_collision_targets: Vec<CollisionTarget>,
    authored_allocations: Vec<AuthoredAllocation>,
    projectiles: Vec<Level1Projectile>,
    castle_associations: Vec<CastleAssociationEffect>,
    impacts: Vec<FireballImpact>,
    dynamic_lighting: DynamicLightingState,
    pending_ambient_loop_5_distance: Option<i32>,
    mana_spheres: Vec<ManaSphere>,
    mana_sphere_map_chains: RenderableMapChains,
    mana_carrier: Option<ManaCarrier>,
    death_bursts: Vec<DeathBurst>,
    castle_construction: Option<CastleConstruction>,
    house_completion_constructions: Vec<CastleConstruction>,
    castle_defense_controllers: Vec<CastleDefenseController>,
    castle_defense_shots: Vec<CastleDefenseShot>,
    next_effect_id: u32,
    global_rng: u32,
    #[cfg(test)]
    global_rng_trace: Vec<GlobalRngTraceEntry>,
    #[cfg(test)]
    global_rng_trace_current_pass: u16,
    #[cfg(test)]
    global_rng_trace_next_pass: u16,
    source_turn_active: bool,
    /// Current values for those source identities, refreshed before dispatch.
    targeting_source_views: Arc<Vec<SourceEntityView>>,
    /// The complete host turn-start snapshot is bound on the first typed
    /// dispatch. Later dispatches may refresh values, but never list membership
    /// or order.
    targeting_imported_lists_sampled: bool,
    /// Diagnostic proof that the complete arena projection is bound once per
    /// source turn rather than rebuilt for every source-slot dispatch.
    targeting_snapshot_builds_this_turn: u8,
    /// Bounded O(1)/single-row refresh work performed after the frozen bind.
    targeting_row_refreshes_this_turn: u16,
    /// Fallback allocation generation sampled when the seeker lists are
    /// rebuilt. A later fallback clears every remc2 list head for this turn.
    source_turn_fallback_allocation_count: u32,
    archers_present_at_turn_start: bool,
    fireflies_present_at_turn_start: bool,
    /// Host-commit rollback metadata for the one Builder allocation emitted
    /// by action 96. This is consumed by the production effect sink before
    /// the source cursor advances.
    pending_builder_house_rollbacks: Vec<(u16, BuilderHouseAllocationRollback)>,
    model_phase_counters: [u8; 256],
    events: Vec<Level1MissionEvent>,
    house_construction_effects: Vec<HouseConstructionSourceEffect>,
    castle_terrain_updates: Vec<CastleTerrainUpdate>,
}

#[cfg(test)]
include!("level1_mission_tests/marker_stone.rs");

#[cfg(test)]
#[path = "level1_mission_tests/mod.rs"]
mod tests;
