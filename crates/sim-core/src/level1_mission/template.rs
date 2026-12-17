//! Decode the opening mission and instantiate its runtime state.

use crate::campaign::mc2_rules::archer::{ARCHER_ACTION, ARCHER_LIFE, ARCHER_MODEL};
use crate::campaign::mc2_rules::exit::{
    EXIT_MOVEMENT_NOT_ATTEMPTED, EXIT_PALETTE_EFFECT_NONE, EXIT_PALETTE_NONE,
};
use crate::campaign::mc2_rules::firefly::{FIREFLY_MODEL, FIREFLY_STAGE_ACTION};
use crate::campaign::mc2_rules::multipart::{
    MULTIPART_LIFE, MULTIPART_MODEL, MULTIPART_ROAM_ACTION,
};
use crate::campaign::mc2_rules::player::{
    PLAYER_ACTION_ACTIVE, PLAYER_OUTDOOR_LIFE_REGEN, PLAYER_OUTDOOR_MANA_REGEN,
};
use crate::campaign::mc2_rules::scenery::{
    CHECKPOINT_EMITTER_ACTION, CHECKPOINT_EMITTER_CLASS, CHECKPOINT_EMITTER_MODEL, STONE_ACTION,
    STONE_CLASS, STONE_MODEL, TREE_CLASS, TREE_LIVE_ACTION, TREE_MODEL,
};
use crate::campaign::source_record::{RawSourceState, SourceSlot};
use crate::combat::collision::{CollisionTarget, SourceCollisionTarget};
use crate::{FlightWorld, Position};

use super::actors::{Level1Actor, Level1ActorKind, actor_from_feature};
use super::ambient::{Level1AmbientEntity, validate_initial_ambient_entities};
use super::objectives::synthetic_initial_switch;
use super::source_pool::{
    AuthoredAllocation, AuthoredAllocationState, Level1SourcePool, SourceOccupant,
};
use super::targeting::class_5_counts_toward_census;
use super::{
    CASTLE_JAR_FEATURE, ENTITY_POOL_SIZE, LEVEL1_EXIT_SWITCH_FEATURE,
    LEVEL1_FIRST_WAYPOINT_SWITCH_CENTER, LEVEL1_FIRST_WAYPOINT_SWITCH_PHASE,
    LEVEL1_INITIAL_ZONE_SWITCH_CENTER, LEVEL1_INITIAL_ZONE_SWITCH_PHASE,
    LEVEL1_SYNTHETIC_RESET_OCCUPIED_SLOTS, Level1MissionState, MISSION_ACTOR_CLASS,
    REQUIRED_RESIDENT_BEHAVIOR_MASK, SPEED_JAR_FEATURE,
};
use crate::dynamic_lighting::DynamicLightingState;
use crate::level_definition::FIREFLY_CLASS_PROPERTIES;
use crate::mission_content::authored_feature::parse_authored_features;
use crate::renderable_map_chain::RenderableMapChains;
use crate::spells::castle::source::{
    CASTLE_ROOT_ACTION, CastleBuildFootprint, CastlePlacementBlocker,
};
use crate::spells::fireball::FIREBALL_MANA_COST;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Level1MissionTemplate {
    actors: Box<[Level1Actor]>,
    pub(super) authored_allocations: Box<[AuthoredAllocation]>,
    pub(super) initial_class_5_census: u32,
    global_mana_denominator: i32,
    initial_global_rng: u32,
    pub(super) initial_source_slots: Box<[SourceSlot]>,
    initial_raw_source_states: Box<[RawSourceState]>,
    initial_ambient_entities: Box<[Level1AmbientEntity]>,
    initial_castle_blockers: Box<[CastlePlacementBlocker]>,
    initial_building_blockers: Box<[CastlePlacementBlocker]>,
    pub(super) initial_possession_targets: Box<[CollisionTarget]>,
    initial_source_collision_targets: Box<[SourceCollisionTarget]>,
    initial_objective_presentation_phase: u8,
    initial_objective_textbox_ticks: u8,
    pub(super) castle_stage_one_footprint: Option<CastleBuildFootprint>,
}

impl Level1MissionTemplate {
    /// Bind raw reset fields preserved by the owner export. Synthetic callers
    /// may retain the deterministic index/zero defaults installed by decode.
    pub fn bind_initial_raw_source_states(
        &mut self,
        states: &[RawSourceState],
    ) -> Result<(), String> {
        if states.len() != self.initial_source_slots.len() {
            return Err(format!(
                "raw source state count is {}, expected {}",
                states.len(),
                self.initial_source_slots.len()
            ));
        }
        for (index, state) in states.iter().copied().enumerate() {
            if usize::from(state.index) != index {
                return Err(format!(
                    "raw source state index mismatch at {index}: {}",
                    state.index
                ));
            }
        }
        self.initial_raw_source_states = states.to_vec().into_boxed_slice();
        Ok(())
    }

    /// Decode and validate the narrow authored Level 1 content contract.
    ///
    /// # Errors
    ///
    /// Returns an error when the package no longer contains the exact four
    /// group-3 Archers, five group-6 Fireflies, or the two teaching jars.
    pub fn decode<W: FlightWorld>(bytes: &[u8], world: &W) -> Result<Self, String> {
        Self::decode_with_mana_denominator(bytes, world, 19_577)
    }

    /// Decode Level 1 while binding the denominator reconstructed by
    /// remc2's `sub_60F00` qualifying-entity scan.
    ///
    /// # Errors
    ///
    /// Returns an error when the denominator is non-positive or the authored
    /// Level 1 content no longer matches the narrow mission contract.
    pub fn decode_with_mana_denominator<W: FlightWorld>(
        bytes: &[u8],
        world: &W,
        global_mana_denominator: i32,
    ) -> Result<Self, String> {
        let initial_free_entity_slots = (1..ENTITY_POOL_SIZE)
            .rev()
            .filter(|index| !LEVEL1_SYNTHETIC_RESET_OCCUPIED_SLOTS.contains(index))
            .map(|index| u16::try_from(index).expect("entity pool index fits u16"))
            .collect::<Vec<_>>();
        Self::decode_with_runtime_context(
            bytes,
            world,
            global_mana_denominator,
            0,
            &initial_free_entity_slots,
        )
    }

    /// Decode Level 1 with the remc2 runtime RNG and the source-ordered free
    /// entity-slot stack reconstructed from the owner-data reset package.
    ///
    /// `initial_free_entity_slots` must be in allocation-stack order: the
    /// next (lowest available) source slot is the final element. The present
    /// mission state tracks every authored allocation in the reachable Level
    /// 1 group chain, including switches, trees, and the stone. The C ABI
    /// retains its allocation-gap bit until the already-live group-0 switches
    /// and transient effect allocations share this same pool.
    pub fn decode_with_runtime_context<W: FlightWorld>(
        bytes: &[u8],
        world: &W,
        global_mana_denominator: i32,
        initial_global_rng: u32,
        initial_free_entity_slots: &[u16],
    ) -> Result<Self, String> {
        let mut slots = (0..ENTITY_POOL_SIZE)
            .map(|index| SourceSlot {
                index: u16::try_from(index).expect("source pool index fits u16"),
                active: index != 0,
                class: u8::from(index != 0),
                model: 0,
                action: 0,
                phase: 0,
                entity_rng: 0,
                control_flags: 0,
            })
            .collect::<Vec<_>>();
        for &slot in initial_free_entity_slots {
            let index = usize::from(slot);
            if slot == 0 || index >= ENTITY_POOL_SIZE || !slots[index].active {
                return Err(format!(
                    "Level 1 free entity-slot stack contains invalid or duplicate slot {slot}"
                ));
            }
            slots[index].active = false;
            slots[index].class = 0;
        }
        Self::decode_with_source_slots(
            bytes,
            world,
            global_mana_denominator,
            initial_global_rng,
            &slots,
        )
    }

    /// Decode Level 1 with the complete reset-time source arena. This is the
    /// owner-data path used by `NativeWorld`; unlike the compatibility free
    /// stack entry point it preserves class/model/action/phase/entity RNG and
    /// the replaceable allocation flag for all 1,000 slots.
    pub fn decode_with_source_slots<W: FlightWorld>(
        bytes: &[u8],
        world: &W,
        global_mana_denominator: i32,
        initial_global_rng: u32,
        initial_source_slots: &[SourceSlot],
    ) -> Result<Self, String> {
        Self::decode_with_source_slots_and_placement_blockers(
            bytes,
            world,
            global_mana_denominator,
            initial_global_rng,
            initial_source_slots,
            &[],
            &[],
            &[],
            &[],
            &[],
            0,
            33,
            None,
        )
    }

    /// Owner-data entry point that additionally retains the exact two
    /// reset-time blocker lists traversed by remc2's `sub_11CB0` and the
    /// dynamically selected BUILD stage-one footprint.
    pub fn decode_with_source_slots_and_placement_blockers<W: FlightWorld>(
        bytes: &[u8],
        world: &W,
        global_mana_denominator: i32,
        initial_global_rng: u32,
        initial_source_slots: &[SourceSlot],
        initial_ambient_entities: &[Level1AmbientEntity],
        initial_castle_blockers: &[CastlePlacementBlocker],
        initial_building_blockers: &[CastlePlacementBlocker],
        initial_possession_targets: &[CollisionTarget],
        initial_source_collision_targets: &[SourceCollisionTarget],
        initial_objective_presentation_phase: u8,
        initial_objective_textbox_ticks: u8,
        castle_stage_one_footprint: Option<CastleBuildFootprint>,
    ) -> Result<Self, String> {
        if global_mana_denominator <= 0 {
            return Err("Level 1 global mana denominator must be positive".to_owned());
        }
        Level1SourcePool::from_reset_slots(initial_source_slots)?;
        validate_initial_ambient_entities(initial_source_slots, initial_ambient_entities)?;
        let features = parse_authored_features(bytes)?;
        crate::level1_parity::validate_authored_features(&features)?;
        let mut actors = Vec::with_capacity(45);
        let mut authored_allocations = Vec::new();
        let initial_class_11_slots = initial_source_slots
            .iter()
            .filter(|slot| slot.active && slot.class == 11)
            .collect::<Vec<_>>();
        let initial_class_11_count = features
            .iter()
            .filter(|feature| feature.kind == 11 && feature.activation_group == 0)
            .count();
        if initial_class_11_count != 0 && initial_class_11_count != initial_class_11_slots.len() {
            return Err(format!(
                "Level 1 initial class-11 census mismatch: {initial_class_11_count} authored switches, {} reset entities",
                initial_class_11_slots.len()
            ));
        }
        let mut initial_class_11_slots = initial_class_11_slots.into_iter();
        let initial_class_5_census = features
            .iter()
            .filter(|feature| {
                feature.activation_group == 0
                    && feature.kind == 5
                    && class_5_counts_toward_census(feature.subtype)
            })
            .count() as u32;

        for feature in features.iter().copied() {
            let initial_switch = feature.kind == 11 && feature.activation_group == 0;
            if feature.kind != 0 && (feature.activation_group > 0 || initial_switch) {
                let mut position = feature.world_position(0);
                position.z = world.ground_height(position);
                let initial_slot = initial_switch.then(|| {
                    initial_class_11_slots
                        .next()
                        .expect("initial class-11 census was validated")
                });
                if let Some(slot) = initial_slot
                    && (slot.model != feature.subtype as u8 || slot.action != feature.subtype as u8)
                {
                    return Err(format!(
                        "Level 1 switch {} model/action mismatch: authored {}, reset {}/{}",
                        feature.index, feature.subtype, slot.model, slot.action
                    ));
                }
                authored_allocations.push(AuthoredAllocation {
                    authored_index: feature.index,
                    kind: feature.kind,
                    subtype: feature.subtype,
                    activation_group: feature.activation_group,
                    word_10: feature.word_10,
                    stage_tag: feature.stage_tag,
                    parameter_1: feature.parameter_1,
                    parameter_2: feature.parameter_2,
                    parameter_3: feature.parameter_3,
                    position,
                    source_entity_index: initial_slot.map_or(0, |slot| slot.index),
                    phase: initial_slot.map_or(0, |slot| slot.phase),
                    state_timer: 0,
                    consumed: false,
                    state: if initial_slot.is_some() {
                        AuthoredAllocationState::Active
                    } else {
                        AuthoredAllocationState::Dormant
                    },
                });
            }
            let actor = match (
                feature.kind,
                feature.subtype,
                feature.activation_group,
                feature.index,
            ) {
                (5, 4, 3, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::Archer,
                    MISSION_ACTOR_CLASS,
                    ARCHER_MODEL,
                    ARCHER_ACTION,
                    ARCHER_LIFE,
                    world,
                )),
                (5, 19, 6 | 33, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::Firefly,
                    MISSION_ACTOR_CLASS,
                    FIREFLY_MODEL,
                    FIREFLY_STAGE_ACTION,
                    FIREFLY_CLASS_PROPERTIES.max_life,
                    world,
                )),
                (5, 3, 4 | 34, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::MultipartHead,
                    MISSION_ACTOR_CLASS,
                    MULTIPART_MODEL,
                    MULTIPART_ROAM_ACTION,
                    MULTIPART_LIFE,
                    world,
                )),
                // All five reachable class-14/model-5 records use remc2's
                // `sub_51610` constructor and `UpdateScroll_59C80` action.
                // Their positions come directly from the owner-data feature
                // table; none may be silently dropped.
                (14, 5, 4, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::ExperienceScroll,
                    14,
                    5,
                    10,
                    0,
                    world,
                )),
                (10, 59, 4 | 12, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::CheckpointSmokeEmitter,
                    CHECKPOINT_EMITTER_CLASS,
                    CHECKPOINT_EMITTER_MODEL,
                    CHECKPOINT_EMITTER_ACTION,
                    0,
                    world,
                )),
                (15, 2, 1, CASTLE_JAR_FEATURE) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::CastleSpellJar,
                    15,
                    2,
                    7,
                    0,
                    world,
                )),
                (15, 3, 11, SPEED_JAR_FEATURE) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::SpeedSpellJar,
                    15,
                    3,
                    10,
                    0,
                    world,
                )),
                (14, 3, 4, 132) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::ExitTarget,
                    14,
                    3,
                    8,
                    0,
                    world,
                )),
                (11, 12, 4, LEVEL1_EXIT_SWITCH_FEATURE) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::ExitSwitch,
                    11,
                    12,
                    12,
                    0,
                    world,
                )),
                (2, 0, 1, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::Tree,
                    TREE_CLASS,
                    TREE_MODEL,
                    TREE_LIVE_ACTION,
                    0,
                    world,
                )),
                (2, 1, 6, _) => Some(actor_from_feature(
                    feature,
                    Level1ActorKind::Stone,
                    STONE_CLASS,
                    STONE_MODEL,
                    STONE_ACTION,
                    300,
                    world,
                )),
                _ => None,
            };
            if let Some(actor) = actor {
                actors.push(actor);
            }
        }

        let archers = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Archer)
            .count();
        let fireflies = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Firefly)
            .count();
        let castle_jars = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
            .count();
        let speed_jars = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
            .count();
        let exit_targets = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::ExitTarget)
            .count();
        let exit_switches = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::ExitSwitch)
            .count();
        let multipart_heads = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::MultipartHead)
            .count();
        let experience_scrolls = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::ExperienceScroll)
            .count();
        let trees = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Tree)
            .count();
        let stones = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Stone)
            .count();
        let checkpoint_smoke_emitters = actors
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::CheckpointSmokeEmitter)
            .count();
        if (
            archers,
            fireflies,
            castle_jars,
            speed_jars,
            exit_targets,
            exit_switches,
            multipart_heads,
            experience_scrolls,
            trees,
            stones,
            checkpoint_smoke_emitters,
        ) != (4, 6, 1, 1, 1, 1, 4, 5, 18, 1, 3)
        {
            return Err(format!(
                "Level 1 mission content mismatch: {archers} Archers, {fireflies} Fireflies, {castle_jars} Castle jars, {speed_jars} Speed jars, {exit_targets} exit targets, {exit_switches} exit switches, {multipart_heads} multipart heads, {experience_scrolls} experience scrolls, {trees} trees, {stones} stones, {checkpoint_smoke_emitters} checkpoint smoke emitters"
            ));
        }
        actors.sort_by_key(|actor| actor.authored_index);
        authored_allocations.sort_by_key(|allocation| allocation.authored_index);
        Ok(Self {
            actors: actors.into_boxed_slice(),
            authored_allocations: authored_allocations.into_boxed_slice(),
            initial_class_5_census,
            global_mana_denominator,
            initial_global_rng,
            initial_source_slots: initial_source_slots.to_vec().into_boxed_slice(),
            initial_raw_source_states: initial_source_slots
                .iter()
                .map(|slot| RawSourceState {
                    index: slot.index,
                    source_id: slot.index,
                    life: 0,
                    building_index: 0,
                    axis: Position { x: 0, y: 0, z: 0 },
                    word_24: 0,
                    word_26: 0,
                    word_2e: 0,
                })
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            initial_ambient_entities: initial_ambient_entities.to_vec().into_boxed_slice(),
            initial_castle_blockers: initial_castle_blockers.to_vec().into_boxed_slice(),
            initial_building_blockers: initial_building_blockers.to_vec().into_boxed_slice(),
            initial_possession_targets: initial_possession_targets.to_vec().into_boxed_slice(),
            initial_source_collision_targets: initial_source_collision_targets
                .to_vec()
                .into_boxed_slice(),
            initial_objective_presentation_phase,
            initial_objective_textbox_ticks,
            castle_stage_one_footprint,
        })
    }

    #[must_use]
    pub fn session(&self, player_life: i32, player_mana: i32) -> Level1MissionState {
        self.session_with_fireball_cost(player_life, player_mana, FIREBALL_MANA_COST)
    }

    #[must_use]
    pub fn session_with_fireball_cost(
        &self,
        player_life: i32,
        player_mana: i32,
        fireball_mana_cost: i32,
    ) -> Level1MissionState {
        let mut actors = self.actors.to_vec();
        for actor in &mut actors {
            actor.active = false;
        }
        let mut source_pool = Level1SourcePool::from_reset_slots(&self.initial_source_slots)
            .expect("template validated the Level 1 source pool");
        let mut ambient_entities = vec![None; ENTITY_POOL_SIZE].into_boxed_slice();
        for ambient in self.initial_ambient_entities.iter().copied() {
            source_pool.replace_occupant(
                ambient.source_entity_index,
                SourceOccupant::Ambient(ambient.source_entity_index),
            );
            ambient_entities[usize::from(ambient.source_entity_index)] = Some(ambient);
        }
        let mut authored_allocations = self.authored_allocations.to_vec();
        if !authored_allocations.iter().any(|allocation| {
            allocation.kind == 11
                && allocation.activation_group == 0
                && allocation.state == AuthoredAllocationState::Active
        }) {
            // Compatibility sessions do not carry the owner reset's complete
            // class-11 rows. Keep their three synthetic reset switches in the
            // same generic dispatcher; no authored-index branch is involved.
            authored_allocations.extend([
                synthetic_initial_switch(
                    2,
                    48,
                    1,
                    1,
                    64,
                    LEVEL1_INITIAL_ZONE_SWITCH_CENTER,
                    LEVEL1_INITIAL_ZONE_SWITCH_PHASE,
                ),
                synthetic_initial_switch(
                    111,
                    112,
                    4,
                    4,
                    0,
                    Position::default(),
                    self.initial_source_slots[112].phase,
                ),
                synthetic_initial_switch(
                    252,
                    151,
                    0,
                    12,
                    22,
                    LEVEL1_FIRST_WAYPOINT_SWITCH_CENTER,
                    LEVEL1_FIRST_WAYPOINT_SWITCH_PHASE,
                ),
            ]);
            authored_allocations.sort_by_key(|allocation| allocation.authored_index);
        }
        let state = Level1MissionState {
            arena: super::source_pool::MissionSourceArena::from_reset(
                source_pool,
                &self.initial_source_slots,
                &self.initial_raw_source_states,
            ),
            current_stage: 0,
            current_text_selector: 48,
            objective_presentation_phase: self.initial_objective_presentation_phase,
            // The exporter stops after the first source frame: InGameLoop
            // initializes paletteMod to zero and that frame's PaletteChanges
            // increments it once before the captured handoff.
            objective_presentation_palette_mod: 1,
            objective_textbox_ticks: self.initial_objective_textbox_ticks,
            level_completed: false,
            exit_sequence_active: false,
            exit_sequence_complete: false,
            exit_sequence_phase: 0,
            exit_sequence_timer: 0,
            exit_result_code: 0,
            exit_player_action: 0,
            exit_target_source_entity_index: 0,
            exit_target_valid: false,
            exit_end_sequence_flag: false,
            exit_player_status_flags: 0,
            exit_palette_submode: EXIT_PALETTE_NONE,
            exit_palette_effect: EXIT_PALETTE_EFFECT_NONE,
            exit_palette_weight: 0,
            exit_palette_denominator: 0,
            exit_palette_step: 0,
            exit_palette_fade_started: false,
            exit_palette_fade_effect: EXIT_PALETTE_EFFECT_NONE,
            exit_palette_count: 0,
            exit_last_movement_resolution: EXIT_MOVEMENT_NOT_ATTEMPTED,
            exit_display_blank: false,
            exit_blur_mode: 0,
            objective_states: [1; 5],
            objective_pause: 0,
            group_7_villager_release_pending: false,
            class_5_census: self.initial_class_5_census,
            stage_group_broadcasts: Vec::new(),
            source_pool_rebuild_count: 0,
            pending_source_slot_releases: Vec::new(),
            reclaimed_imported_source_slots: Vec::new(),
            player_life,
            player_max_life: player_life,
            player_pending_damage: 0,
            player_pending_attacker: 0,
            player_life_regen_cooldown: 0,
            player_mana_regen: PLAYER_OUTDOOR_MANA_REGEN,
            player_life_regen: PLAYER_OUTDOOR_LIFE_REGEN,
            dolmen_recharge_contact: false,
            player_hit_frame_ticks: 0,
            player_hit_aux_ticks: 0,
            player_survived_feedback: 0,
            player_archer_target_ticks: 0,
            player_killer_entity_index: 0,
            player_scores_by_entity: BTreeMap::new(),
            player_creature_kills: BTreeMap::new(),
            pending_player_hit_reaction: None,
            last_player_hit_reaction: None,
            player_action0_prepared_for_flight: false,
            player_damage_suppression: 0,
            source_turn_player_start_position: Position::default(),
            source_turn_counter: 0,
            source_color_phase_6: false,
            player_mana,
            player_max_mana: player_mana,
            player_action: PLAYER_ACTION_ACTIVE,
            player_fall_velocity: 0,
            player_action_timer: 0,
            player_notification_active: false,
            player_notification_id: 0,
            player_notification_state: 0,
            player_notification_timer: 0,
            player_death_marker: None,
            player_spell_holder_registry: [0; 26],
            released_spell_holders: [None; 26],
            player_lifecycle_trace: Vec::new(),
            player_entity_roll: 0,
            player_banished_camera_active: false,
            player_menu_state: 0,
            player_menu_close_requested: false,
            has_fireball: true,
            fireball_mana_cost,
            has_possession: true,
            fireball_experience: 0,
            fireball_tier: 0,
            possession_experience: 0,
            possession_tier: 0,
            projectile_accuracy_attempts: 0,
            projectile_accuracy_hits: 0,
            has_castle_spell: false,
            castle_experience: 0,
            castle_tier: 0,
            has_speed_spell: false,
            speed_experience: 0,
            speed_tier: 0,
            active_speed_profile: None,
            spell_acquisition_order: Vec::new(),
            spell_pickup_hand_overrides: BTreeMap::new(),
            spell_acquisition_hand_overrides: BTreeMap::new(),
            spell_jar_reward_experience_order: Vec::new(),
            castle_exists: false,
            castle_source_entity_index: 0,
            castle_presentation_id: 0,
            castle_owner_entity_index: 0,
            castle_action: CASTLE_ROOT_ACTION,
            castle_build_state: 0,
            castle_level: 0,
            castle_position: Position::default(),
            castle_construction_anchor: Position::default(),
            castle_life: 0,
            castle_max_life: 0,
            castle_mana: 0,
            castle_mana_capacity: 0,
            castle_pending_damage: 0,
            castle_pending_attacker: 0,
            castle_killer_entity_index: 0,
            castle_owner_hit_feedback: 0,
            castle_association_owner_entity_index: 0,
            castle_association_timer: 0,
            pending_castle_cast_hand: None,
            secured_mana_component: 0,
            global_mana_denominator: self.global_mana_denominator,
            initial_castle_blockers: self.initial_castle_blockers.to_vec(),
            initial_building_blockers: self.initial_building_blockers.to_vec(),
            initial_possession_targets: self.initial_possession_targets.to_vec(),
            initial_source_collision_targets: self.initial_source_collision_targets.to_vec(),
            possessed_buildings: Vec::new(),
            speed_trails: Vec::new(),
            building_mailboxes: Vec::new(),
            actors,
            authored_houses: vec![None; ENTITY_POOL_SIZE].into_boxed_slice(),
            ambient_entities,
            dynamic_residents: vec![None; ENTITY_POOL_SIZE].into_boxed_slice(),
            required_resident_behavior_mask: REQUIRED_RESIDENT_BEHAVIOR_MASK,
            observed_resident_behavior_mask: 0,
            multipart_segments: Vec::new(),
            external_collision_targets: Vec::new(),
            authored_allocations,
            projectiles: Vec::new(),
            castle_associations: Vec::new(),
            impacts: Vec::new(),
            dynamic_lighting: DynamicLightingState::reset(),
            pending_ambient_loop_5_distance: None,
            mana_spheres: Vec::new(),
            mana_sphere_map_chains: RenderableMapChains::empty(),
            mana_carrier: None,
            death_bursts: Vec::new(),
            castle_construction: None,
            house_completion_constructions: Vec::new(),
            castle_defense_controllers: Vec::new(),
            castle_defense_shots: Vec::new(),
            next_effect_id: 1,
            global_rng: self.initial_global_rng,
            #[cfg(test)]
            global_rng_trace: Vec::new(),
            #[cfg(test)]
            global_rng_trace_current_pass: 0,
            #[cfg(test)]
            global_rng_trace_next_pass: 0,
            source_turn_active: false,
            targeting_source_views: Arc::new(Vec::new()),
            targeting_imported_lists_sampled: false,
            targeting_snapshot_builds_this_turn: 0,
            targeting_row_refreshes_this_turn: 0,
            source_turn_fallback_allocation_count: 0,
            archers_present_at_turn_start: false,
            fireflies_present_at_turn_start: false,
            pending_builder_house_rollbacks: Vec::new(),
            model_phase_counters: [0; 256],
            events: Vec::new(),
            house_construction_effects: Vec::new(),
            castle_terrain_updates: Vec::new(),
            castle_stage_one_footprint: self.castle_stage_one_footprint.clone(),
        };
        state
    }

    #[must_use]
    pub fn actors(&self) -> &[Level1Actor] {
        &self.actors
    }

    #[must_use]
    pub fn ambient_entities(&self) -> impl Iterator<Item = &Level1AmbientEntity> {
        self.initial_ambient_entities.iter()
    }

    #[must_use]
    pub fn castle_placement_blockers(
        &self,
    ) -> (&[CastlePlacementBlocker], &[CastlePlacementBlocker]) {
        (
            &self.initial_castle_blockers,
            &self.initial_building_blockers,
        )
    }

    #[must_use]
    pub fn castle_stage_one_footprint(&self) -> Option<&CastleBuildFootprint> {
        self.castle_stage_one_footprint.as_ref()
    }

    #[must_use]
    pub fn possession_targets(&self) -> &[CollisionTarget] {
        &self.initial_possession_targets
    }
}
