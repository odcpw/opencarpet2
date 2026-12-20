//! Opening mission source-turn sequencing and global RNG.

use super::events::Level1MissionEvent;
use super::source_pool::SourceOccupant;
use super::source_views::{replace_source_view, source_view};
use super::targeting::TargetingSourceLists;
use super::{ENTITY_POOL_SIZE, Level1MissionState, next_rng32};
use crate::campaign::mc2_rules::player::PLAYER_ACTION_ACTIVE;
use crate::campaign::source_record::SOURCE_DISABLED_FLAG;
use crate::spells::castle::source::CASTLE_DEFENSE_ACTION;
use crate::{FlightState, FlightWorld, Position};
use crate::{
    campaign::source_record::SourceEntityView, level1_mission::actors::Level1ActorKind,
    world::settlement::SettlementEffect,
};
use std::sync::Arc;

use crate::campaign::source_rng::GlobalRngSite;

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct GlobalRngTraceEntry {
    pub pass_index: u16,
    pub source_slot: u16,
    pub site: GlobalRngSite,
    pub before: u32,
    pub after: u32,
}

impl Level1MissionState {
    #[must_use]
    pub fn events(&self) -> &[Level1MissionEvent] {
        &self.events
    }

    #[must_use]
    pub const fn global_rng(&self) -> u32 {
        self.global_rng
    }

    #[must_use]
    pub const fn source_turn_counter(&self) -> u32 {
        self.source_turn_counter
    }

    #[must_use]
    pub const fn source_color_phase_6(&self) -> bool {
        self.source_color_phase_6
    }

    pub fn set_source_turn_counter(&mut self, source_turn: u32) {
        self.source_turn_counter = source_turn;
        self.source_color_phase_6 = (source_turn / 6) & 1 != 0;
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    pub fn step<W: FlightWorld>(&mut self, world: &W, player: &FlightState) {
        self.step_with_fireball(world, player, false);
    }

    pub fn step_with_fireball<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        spawn_fireball: bool,
    ) {
        self.step_with_spells(world, player, spawn_fireball, false, None);
    }

    pub fn step_with_spells<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        spawn_fireball: bool,
        spawn_possession: bool,
        castle_cast_yaw: Option<i16>,
    ) {
        self.begin_source_turn_at(player.position);
        for source_slot in 1..ENTITY_POOL_SIZE {
            self.dispatch_source_slot(
                world,
                player,
                u16::try_from(source_slot).expect("Level 1 source cursor fits u16"),
                spawn_fireball,
                spawn_possession,
                castle_cast_yaw,
            );
        }
        self.finish_source_turn(player);
    }

    pub(super) fn begin_global_rng_pass(&mut self) {
        #[cfg(test)]
        {
            self.global_rng_trace_current_pass = self.global_rng_trace_next_pass;
            self.global_rng_trace_next_pass = self.global_rng_trace_next_pass.wrapping_add(1);
        }
    }

    #[inline]
    pub(super) fn advance_global_rng(&mut self, source_slot: u16, site: GlobalRngSite) {
        #[cfg(test)]
        let before = self.global_rng;
        self.global_rng = next_rng32(self.global_rng);
        #[cfg(test)]
        self.global_rng_trace.push(GlobalRngTraceEntry {
            pass_index: self.global_rng_trace_current_pass,
            source_slot,
            site,
            before,
            after: self.global_rng,
        });
        #[cfg(not(test))]
        let _ = (source_slot, site);
    }

    /// Execute the source-visible prefix of `UpdateEntities_57730` while the
    /// game is paused. remc2 stores this draw before its pause gate; no entity
    /// action body is dispatched afterward.
    pub fn advance_paused_update_rng(&mut self) {
        self.begin_global_rng_pass();
        self.advance_global_rng(0, GlobalRngSite::UpdateEntities);
    }

    /// Start the outer presentation path that remains live while entity
    /// dispatch is paused.
    pub fn begin_paused_outer_presentation(&mut self) {
        self.events.clear();
        self.advance_exit_palette_frame();
    }

    /// Complete paused objectives and presentation after UpdateEntities has
    /// consumed its pre-pause RNG draw. No entity action body runs.
    pub fn finish_paused_outer_presentation(&mut self, player: &FlightState) {
        let archers_present = self.class_5_model_present_at_turn_start(4);
        let fireflies_present = self.count_alive(Level1ActorKind::Firefly) != 0;
        self.evaluate_objective(player.position, archers_present, fireflies_present);
        if self.objective_textbox_ticks != 0 {
            // The 1 -> 0 edge calls `sub_88BA0`; its body is guarded by
            // source `showHelp`, which is false in the canonical profile.
            self.objective_textbox_ticks -= 1;
        }
        self.service_objective_presentation_normalized_speech_disabled(player.position);
    }

    pub fn begin_source_turn(&mut self) {
        self.events.clear();
        self.house_construction_effects.clear();
        self.pending_ambient_loop_5_distance = None;
        self.player_menu_close_requested = false;
        self.player_action0_prepared_for_flight = false;
        self.source_turn_active = true;
        self.source_turn_counter = self.source_turn_counter.wrapping_add(1);
        self.source_color_phase_6 = (self.source_turn_counter / 6) & 1 != 0;

        // `UpdateEntities_57730` advances the shared 32-bit generator before
        // its pause check and has no player-action guard. Action 2/3 suppress
        // only ordinary player input; every other source row keeps advancing.
        self.begin_global_rng_pass();
        self.advance_global_rng(0, GlobalRngSite::UpdateEntities);
        self.archers_present_at_turn_start = self.class_5_model_present_at_turn_start(4);
        self.fireflies_present_at_turn_start = self.count_alive(Level1ActorKind::Firefly) != 0;

        self.clear_replaced_authored_projections();
        self.cleanup_pending_allocations();
        self.arena.targeting = TargetingSourceLists::default();
        self.targeting_source_views = Arc::new(Vec::new());
        self.targeting_imported_lists_sampled = false;
        self.targeting_snapshot_builds_this_turn = 0;
        self.targeting_row_refreshes_this_turn = 0;
        self.source_turn_fallback_allocation_count = self.arena.pool.fallback_allocation_count;
        self.advance_firefly_stage_rows();
    }

    /// Begin a source turn while preserving the player position sampled before
    /// `sub_5F380` flight. Castle shelter uses this position even though hit
    /// recoil is computed from the post-flight position.
    pub fn begin_source_turn_at(&mut self, player_start_position: Position) {
        self.source_turn_player_start_position = player_start_position;
        self.begin_source_turn();
    }

    pub(super) fn prepare_source_dispatch_views(
        &mut self,
        player: &FlightState,
        source_views: &[SourceEntityView],
        source_slot: u16,
    ) -> Arc<Vec<SourceEntityView>> {
        // `UpdateEntities_57730` binds membership and traversal links once
        // from the complete typed turn-start arena. Later source dispatches
        // update only the current player/current source row by value.
        if self.targeting_imported_lists_sampled {
            debug_assert_eq!(self.targeting_snapshot_builds_this_turn, 1);
            if player.entity_index != 0 {
                let fallback =
                    source_view(self.targeting_source_views.as_ref(), player.entity_index);
                self.refresh_targeting_source_view(player, player.entity_index, fallback);
            }
            if source_slot != player.entity_index {
                let imported_fallback = source_view(source_views, source_slot);
                self.refresh_targeting_source_view(player, source_slot, imported_fallback);
            }
        } else {
            let mut current_source_views = self.complete_turn_start_source_views(source_views);
            if player.entity_index != 0 {
                let fallback = source_view(&current_source_views, player.entity_index);
                let player_view =
                    self.current_source_entity_view(player, player.entity_index, fallback);
                replace_source_view(&mut current_source_views, player.entity_index, player_view);
            }
            self.arena.targeting = Self::targeting_source_lists_from_views(&current_source_views);
            self.targeting_source_views = Arc::new(current_source_views);
            self.targeting_imported_lists_sampled = true;
            self.targeting_snapshot_builds_this_turn =
                self.targeting_snapshot_builds_this_turn.saturating_add(1);
            debug_assert_eq!(self.targeting_snapshot_builds_this_turn, 1);
        }
        Arc::clone(&self.targeting_source_views)
    }

    pub(super) fn step_source_occupant<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        current_source_views: &[SourceEntityView],
        source_slot: u16,
    ) -> (Option<SourceOccupant>, bool, Vec<SettlementEffect>) {
        let occupant = self.arena.pool.occupant(source_slot);
        let mut source_effects = Vec::new();
        let handled = match occupant {
            Some(SourceOccupant::Authored(authored_index)) => {
                self.step_authored_slot(
                    world,
                    player,
                    current_source_views,
                    source_slot,
                    authored_index,
                    &mut source_effects,
                );
                true
            }
            Some(SourceOccupant::SpellPickup { .. }) => {
                self.step_actor_slot(world, player, current_source_views, source_slot);
                true
            }
            Some(
                SourceOccupant::PlayerFireball(_)
                | SourceOccupant::ArcherArrow(_)
                | SourceOccupant::FireflyFireball(_)
                | SourceOccupant::CastleBuild(_)
                | SourceOccupant::Possession(_),
            ) => {
                self.step_projectile_slot(world, player, source_slot);
                true
            }
            Some(
                SourceOccupant::PossessionImpact(_)
                | SourceOccupant::GroundFire(_)
                | SourceOccupant::PossessionAttraction(_)
                | SourceOccupant::StrongPossessionImpact(_)
                | SourceOccupant::FireballImpact(_)
                | SourceOccupant::WaterSplash(_)
                | SourceOccupant::CheckpointSmoke(_),
            ) => {
                self.step_impact_slot(world, player, source_slot);
                true
            }
            Some(SourceOccupant::ManaSphere(_)) => {
                self.step_mana_sphere_slot(world, player.entity_index, source_slot);
                true
            }
            Some(SourceOccupant::ManaCarrier(_)) => {
                self.step_mana_carrier_slot(world, source_slot);
                true
            }
            Some(SourceOccupant::DeathBurst(_)) => {
                self.step_death_burst_slot(source_slot);
                true
            }
            Some(SourceOccupant::SpeedTrail(_)) => {
                self.step_speed_trail_slot(source_slot);
                true
            }
            Some(SourceOccupant::MultipartSegment(_)) => {
                self.step_multipart_segment_slot(world, source_slot);
                true
            }
            Some(SourceOccupant::CastleRoot(_)) => {
                self.step_castle_root_slot(world, source_slot);
                true
            }
            Some(SourceOccupant::CastleConstruction(_)) => {
                self.step_castle_construction_slot(player, source_slot);
                true
            }
            Some(SourceOccupant::CastleDefense(_)) => {
                self.step_castle_defense_slot(world, source_slot);
                true
            }
            Some(SourceOccupant::PlayerDeathMarker(_) | SourceOccupant::CastleDefenseShot(_)) => {
                true
            }
            Some(SourceOccupant::CastleAssociation(_)) => {
                self.step_castle_association_slot(source_slot);
                true
            }
            Some(SourceOccupant::Resident { .. }) => {
                source_effects = self.step_dynamic_resident_slot(
                    world,
                    player,
                    current_source_views,
                    source_slot,
                );
                true
            }
            Some(SourceOccupant::Ambient(_)) => {
                self.step_ambient_slot(world, source_slot);
                true
            }
            Some(SourceOccupant::Reserved | SourceOccupant::ImportedLive) | None => false,
        };
        (occupant, handled, source_effects)
    }

    pub(super) fn sync_dispatched_authored_source_slot(
        &mut self,
        source_slot: u16,
        authored_index: u16,
    ) {
        if let Some(actor) = self
            .actors
            .iter()
            .find(|actor| actor.authored_index == authored_index)
        {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = actor.action;
            record.phase = actor.phase;
            record.entity_rng = actor.entity_rng;
            if !actor.active {
                record.control_flags |= SOURCE_DISABLED_FLAG;
            }
        } else if let Some(house) = self.authored_houses[usize::from(source_slot)] {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = house.action;
            record.phase = house.phase;
            record.entity_rng = house.rng;
            record.control_flags = house.control_flags;
        } else if let Some(ambient) = self.ambient_entities[usize::from(source_slot)] {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = ambient.action;
            record.phase = ambient.phase;
            record.entity_rng = ambient.entity_rng;
            record.control_flags = ambient.control_flags;
        } else {
            self.arena.slots[usize::from(source_slot)].phase = self.arena.slots
                [usize::from(source_slot)]
            .phase
            .wrapping_add(1);
        }
        let phase = self.arena.slots[usize::from(source_slot)].phase;
        if let Some(allocation) = self
            .authored_allocations
            .iter_mut()
            .find(|allocation| allocation.authored_index == authored_index)
        {
            allocation.phase = phase;
        }
    }

    pub(super) fn sync_dispatched_source_slot(
        &mut self,
        source_slot: u16,
        occupant: Option<SourceOccupant>,
        handled: bool,
    ) {
        if !handled || self.arena.pool.occupant(source_slot) != occupant {
            return;
        }
        if let Some(SourceOccupant::Authored(authored_index)) = occupant {
            self.sync_dispatched_authored_source_slot(source_slot, authored_index);
        } else if let Some(SourceOccupant::SpellPickup { .. }) = occupant
            && let Some(actor) = self
                .actors
                .iter()
                .find(|actor| actor.source_entity_index == source_slot)
        {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = actor.action;
            record.phase = actor.phase;
            record.entity_rng = actor.entity_rng;
            if !actor.active {
                record.control_flags |= SOURCE_DISABLED_FLAG;
            }
        } else if let Some(SourceOccupant::MultipartSegment(_)) = occupant
            && let Some(segment) = self
                .multipart_segments
                .iter()
                .find(|segment| segment.source_entity_index == source_slot)
        {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = segment.action;
            record.phase = segment.phase;
            if !segment.active {
                record.control_flags |= SOURCE_DISABLED_FLAG;
            }
        } else if let Some(SourceOccupant::CastleDefense(_)) = occupant
            && let Some(controller) = self
                .castle_defense_controllers
                .iter()
                .find(|controller| controller.source_entity_index == source_slot)
        {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = CASTLE_DEFENSE_ACTION;
            record.phase = record.phase.wrapping_add(1);
            record.entity_rng = controller.entity_rng;
            if !controller.active {
                record.control_flags |= SOURCE_DISABLED_FLAG;
            }
        } else if let Some(SourceOccupant::Resident { .. }) = occupant
            && let Some(resident) = self.dynamic_residents[usize::from(source_slot)]
        {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = resident.action;
            record.phase = resident.phase;
            record.entity_rng = resident.entity_rng;
            if !resident.active {
                record.control_flags |= SOURCE_DISABLED_FLAG;
            }
        } else if let Some(SourceOccupant::Ambient(_)) = occupant
            && let Some(ambient) = self.ambient_entities[usize::from(source_slot)]
        {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.action = ambient.action;
            record.phase = ambient.phase;
            record.entity_rng = u16::try_from(ambient.search_radius & u32::from(u16::MAX))
                .expect("masked ambient search radius fits the source low word");
            record.control_flags = ambient.control_flags;
        } else {
            self.arena.slots[usize::from(source_slot)].phase = self.arena.slots
                [usize::from(source_slot)]
            .phase
            .wrapping_add(1);
        }
    }

    pub fn dispatch_source_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_slot: u16,
        spawn_fireball: bool,
        spawn_possession: bool,
        castle_cast_yaw: Option<i16>,
    ) {
        let effects = self.dispatch_source_slot_with_views_and_look(
            world,
            player,
            &[],
            source_slot,
            spawn_fireball,
            spawn_possession,
            castle_cast_yaw,
            0,
            0,
        );
        for effect in effects {
            self.apply_local_source_effect(effect)
                .expect("mission-local resident effect");
        }
    }

    /// Dispatch one source slot with the supplied camera look.
    ///
    /// # Panics
    ///
    /// Panics if a returned effect is not mission-local.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_source_slot_with_look<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_slot: u16,
        spawn_fireball: bool,
        spawn_possession: bool,
        castle_cast_yaw: Option<i16>,
        camera_look_yaw: i16,
        camera_look_pitch: i16,
    ) {
        let effects = self.dispatch_source_slot_with_views_and_look(
            world,
            player,
            &[],
            source_slot,
            spawn_fireball,
            spawn_possession,
            castle_cast_yaw,
            camera_look_yaw,
            camera_look_pitch,
        );
        for effect in effects {
            self.apply_local_source_effect(effect)
                .expect("mission-local resident effect");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_source_slot_with_views_and_look<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_views: &[SourceEntityView],
        source_slot: u16,
        spawn_fireball: bool,
        spawn_possession: bool,
        castle_cast_yaw: Option<i16>,
        camera_look_yaw: i16,
        camera_look_pitch: i16,
    ) -> Vec<SettlementEffect> {
        if !self.source_turn_active {
            return Vec::new();
        }
        let current_source_views =
            self.prepare_source_dispatch_views(player, source_views, source_slot);
        self.consume_building_possession_mailbox(player, source_slot);
        if source_slot == player.entity_index {
            if self.imported_source_slot_is_live(source_slot) {
                let record = &mut self.arena.slots[usize::from(source_slot)];
                record.active = true;
                record.phase = player.entity_phase;
            }
            // Player action 12 bypasses the normal action-0 damage, regen, and
            // spell branches. Whether it begins this turn depends on whether
            // the exit switch's source slot dispatched before this player.
            if !self.exit_sequence_owns_player_action()
                && self.player_action == PLAYER_ACTION_ACTIVE
            {
                let sheltered =
                    self.player_inside_stage_one_castle(self.source_turn_player_start_position);
                // Direct focused dispatches lack the production pre-flight
                // hook, so preserve the source action-0 order here as a
                // non-flight fallback.
                if !self.player_action0_prepared_for_flight {
                    if sheltered {
                        self.forward_sheltered_player_damage_to_castle();
                    }
                    if self.player_damage_suppression != 0 {
                        self.player_pending_damage = 0;
                        self.player_pending_attacker = 0;
                        self.player_damage_suppression -= 1;
                    } else {
                        self.consume_player_damage_mailbox(player);
                        // Focused direct dispatch has no following flight body.
                        // Consume the invocation-local driving copy so it
                        // cannot be replayed by a later production turn.
                        self.pending_player_hit_reaction = None;
                    }
                    if self.player_life < 0 {
                        self.enter_player_dying(player);
                    }
                }
                if self.player_action == PLAYER_ACTION_ACTIVE {
                    self.player_mana = self
                        .player_mana
                        .saturating_add(self.player_mana_regen)
                        .min(self.player_max_mana);
                    if self.player_life_regen_cooldown != 0 {
                        self.player_life_regen_cooldown -= 1;
                    } else {
                        self.player_life = self
                            .player_life
                            .saturating_add(self.player_life_regen)
                            .min(self.player_max_life);
                    }
                    if sheltered || self.dolmen_recharge_contact {
                        self.player_mana_regen = crate::campaign::mc2_rules::player::participant_mana_regen(self.player_max_mana, true);
                        self.player_life_regen = self.player_max_life / 250;
                        self.dolmen_recharge_contact = false;
                    } else {
                        self.player_mana_regen = crate::campaign::mc2_rules::player::participant_mana_regen(self.player_max_mana, false);
                        self.player_life_regen = self.player_max_life / 2_000;
                    }
                    if self.player_hit_aux_ticks != 0 {
                        self.player_hit_aux_ticks -= 1;
                    }
                    if spawn_fireball {
                        self.spawn_fireball_with_look(player, camera_look_yaw, camera_look_pitch);
                    }
                    if spawn_possession {
                        self.spawn_possession_with_look(player, camera_look_yaw, camera_look_pitch);
                    }
                    if let Some(combined_yaw) = castle_cast_yaw {
                        self.cast_accepted_initial_castle(world, player, combined_yaw);
                    }
                }
            }
            self.player_action0_prepared_for_flight = false;
        }
        self.step_switch_slot_in_world(world, player, source_slot);
        self.update_spell_pickup_slot(world, player, &current_source_views, source_slot);
        self.update_experience_scroll_slot(world, player, source_slot);
        let source_position = current_source_views
            .binary_search_by_key(&source_slot, |view| view.source_entity_index)
            .ok()
            .map_or_else(
                || {
                    self.source_entity_position(source_slot, player)
                        .unwrap_or_default()
                },
                |index| current_source_views[index].position,
            );
        self.update_spell_jar_reward_slot(world, player, source_slot, source_position);
        let (occupant, handled, source_effects) =
            self.step_source_occupant(world, player, &current_source_views, source_slot);
        self.sync_dispatched_source_slot(source_slot, occupant, handled);
        drop(current_source_views);
        let imported_fallback = source_view(source_views, source_slot);
        self.refresh_targeting_source_view(player, source_slot, imported_fallback);
        debug_assert!(usize::from(self.targeting_row_refreshes_this_turn) <= ENTITY_POOL_SIZE * 3);
        source_effects
    }

    pub fn finish_source_turn(&mut self, player: &FlightState) {
        if !self.source_turn_active {
            return;
        }
        // The objective textbox clock and presentation service live outside
        // UpdateEntities, so speed-index 0/1/2 still service them once after
        // the complete 1/4/8-pass batch.
        self.evaluate_objective(
            player.position,
            self.archers_present_at_turn_start,
            self.fireflies_present_at_turn_start,
        );
        if self.objective_textbox_ticks != 0 {
            // As above, the source expiry callback is a profile-proven no-op
            // when `showHelp` is false.
            self.objective_textbox_ticks -= 1;
        }
        self.service_objective_presentation_normalized_speech_disabled(player.position);
        self.clear_replaced_authored_projections();
        self.projectiles.retain(|projectile| projectile.active());
        self.impacts.retain(|impact| impact.active);
        self.clear_replaced_ambient_projections();
        self.source_turn_active = false;
    }
}
