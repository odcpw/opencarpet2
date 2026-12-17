use super::source_spell_census;
#[cfg(test)]
use super::test_trace::CF10_PRODUCTION_SCHEDULE_RECEIPTS;
use crate::campaign::TurnRollback;
use crate::PlayerCommand;
use crate::campaign::state::{CampaignStepError, ResetState, encode_reset_v1_into};
use crate::native_world::{EntitySpecialRelation, Mc2DispatchEvent, Mc2Simulation};
use std::collections::BTreeSet;

impl Mc2Simulation {
    pub(super) fn advance_source_player_events_phase(&mut self) {
        // PlayerEvents_51BB0 decrements both global bytes before dispatch;
        // an accepted31/32 in this pass subsequently publishes eight again.
        for remaining in &mut self
            .session
            .state
            .live
            .core
            .context
            .hand_selection_flash_ticks
        {
            *remaining = remaining.saturating_sub(1);
        }
        let (color_phase_1, color_phase_2) = self
            .session
            .state
            .live
            .shared_spells
            .step_day_hud_player_events();
        self.session.state.live.source_frame_timing_index = self
            .session
            .state
            .live
            .source_frame_timing_index
            .wrapping_add(1);
        self.session.state.live.source_setting_30.advance();
        self.session.state.scratch.day_hud_color_phase_1 = color_phase_1;
        self.session.state.scratch.day_hud_color_phase_2 = color_phase_2;
        self.sync_day_hud_player_projection();
    }

    /// Execute one source outer turn against the Day terrain and reset state.
    pub fn step_outer_turn(
        &mut self,
        command: PlayerCommand,
        speed_index: u8,
    ) -> Vec<crate::StepEvidence> {
        self.step_outer_turn_with_tuning(command, speed_index, crate::FlightTuning::CLASSIC, TurnRollback::RestoreInPlace)
    }

    pub(crate) fn advance_elapsed_centiseconds(&mut self, elapsed: u32) {
        self.session.state.live.elapsed_centiseconds = self
            .session
            .state
            .live
            .elapsed_centiseconds
            .wrapping_add(elapsed);
    }

    /// A new or revived player invokes sub_5CF40, whose final sub_574A0
    /// visit replaces the global local-player census from the remaining rows.
    pub(super) fn refresh_source_spell_census(&mut self) {
        let baseline = source_spell_census(
            &self.session.baseline.mission,
            &self.session.baseline.shared_spells.local_player,
            &BTreeSet::new(),
        );
        let live = &mut self.session.state.live;
        let available = source_spell_census(
            &live.mission,
            &live.shared_spells.local_player,
            &live.activation.consumed,
        );
        live.source_spell_census_override = (available != baseline)
            .then_some((available, !self.session.replay_policy.legacy_source_results));
    }

    /// Execute the bounded source prefix and outer objective/presentation
    /// service that remain live while `UpdateEntities` is paused. No source
    /// callback, player input or flight tick is advanced. PlayerEvents still
    /// advances the source outer turn and HUD phases; the captured view stays.
    pub(crate) fn service_paused_outer_frame(&mut self) {
        self.advance_campaign_palette_frame();
        self.session.state.scratch.dispatch_events.clear();
        self.session.state.scratch.nyphur_dispatch_traces.clear();
        self.session.state.live.arena.advance_global_rng();
        self.advance_source_player_events_phase();
        if self.session.state.scratch.source_hud_tail_legacy {
            self.advance_player_hit_indicator();
        }
        let class5_model_present = self
            .session
            .state
            .live
            .arena
            .rebuilt_class5_model_presence();
        let model45_building_selectors = self
            .session
            .state
            .live
            .source_model45_building_selectors
            .clone();
        if let Err(message) =
            self.advance_objectives(&class5_model_present, &model45_building_selectors)
        {
            self.session
                .state
                .scratch
                .dispatch_events
                .push(Mc2DispatchEvent::Error {
                    pass: 0,
                    source_slot: 0,
                    message,
                });
            return;
        }
        if self.debug_cheats.god_mode {
            self.restore_debug_vitals(true, None);
        }
        self.flush_shared_effects();
        if !self.session.state.scratch.source_hud_tail_deferred
            && !self.session.state.scratch.source_hud_tail_legacy
        {
            self.finish_source_hud_frame(true);
        }
    }

    pub(super) fn advance_campaign_palette_frame(&mut self) {
        let field_speed_gate = self
            .session
            .state
            .live
            .arena
            .fields
            .palette
            .advance_frame();
        if self.session.state.live.level_exit.active {
            let mode = self.session.state.live.arena.fields.palette.mode();
            self.session.state.live.level_exit.palette_submode = mode;
            if let Some(effects) = self.session.state.live.core.context.effects.as_mut() {
                effects.palette_submode = mode;
            }
        }
        let source_policy = self.field_palette().source_phase().is_some();
        if let Some(effects) = self.session.state.live.core.context.effects.as_mut() {
            if source_policy {
                effects.move_speed_flag = u8::from(field_speed_gate);
            } else if field_speed_gate {
                effects.move_speed_flag = 1;
            }
        }
    }

    pub(crate) fn step_outer_turn_with_tuning(
        &mut self,
        command: PlayerCommand,
        speed_index: u8,
        flight_tuning: crate::FlightTuning,
        rollback: TurnRollback,
    ) -> Vec<crate::StepEvidence> {
        self.step_outer_turn_batch(
            sim_session::TurnBatch::single(command), speed_index, flight_tuning, rollback,
        )
    }

    pub(crate) fn step_outer_turn_batch(
        &mut self,
        batch: sim_session::TurnBatch<PlayerCommand>,
        mut speed_index: u8,
        flight_tuning: crate::FlightTuning,
        rollback: TurnRollback,
    ) -> Vec<crate::StepEvidence> {
        let command = batch.commands[0].unwrap_or_default();
        #[cfg(test)]
        CF10_PRODUCTION_SCHEDULE_RECEIPTS.with(|receipts| receipts.borrow_mut().clear());
        let first_effect = self
            .effect_journal()
            .cursor(self.session.generation)
            .next_sequence;
        let state_before = (rollback == TurnRollback::RestoreInPlace).then(|| self.session.state.clone());
        let restore_on_error = |state: &mut crate::campaign::state::CampaignState| {
            if let Some(previous) = state_before { *state = previous; }
        };
        self.session.state.live.core.context.source_speed_index = speed_index;
        if self.lockstep_tick.is_some() {
            self.session.state.live.core.runtime.player_inputs[0] = command;
            self.advance_elapsed_centiseconds(5);
        }
        self.advance_campaign_palette_frame();
        self.session.state.scratch.dispatch_events.clear();
        self.session.state.scratch.nyphur_dispatch_traces.clear();
        // DrawAndEventsInGame services the preceding draw once before
        // PlayerEvents/UpdateEntities, independently of the speed's pass count.
        let live = &mut self.session.state.live;
        if let Err(message) =
            live.source_animation_clocks
                .advance_unpaused(&live.source_animations, |selector| {
                    live.source_animation_payloads
                        .get(usize::from(selector))
                        .map(AsRef::as_ref)
                })
        {
            let source_slot = live.core.state.entity_index;
            restore_on_error(&mut self.session.state);
            self.session.state.scratch.dispatch_events.clear();
            self.session
                .state
                .scratch
                .dispatch_events
                .push(Mc2DispatchEvent::Error {
                    pass: 0,
                    source_slot,
                    message,
                });
            return Vec::new();
        }
        self.session
            .state
            .scratch
            .economy_publication
            .reset(self.session.state.live.arena.events().len());
        // The campaign/C ABI flight carrier writes `state.position` before
        // entering the source outer turn. `UpdateEntities_57730` observes
        // that same local-player position from the entity row, including the
        // Castle shift-AABB probe that precedes the player body at slot 111.
        // Synchronize the row before any source callback; the later slot-111
        // write remains responsible for publishing the post-body position.
        self.set_entity_position(
            self.session.state.live.core.state.entity_index,
            self.session.state.live.core.state.position,
        )
        .expect("qualified Level 2 local-player map carrier remains valid");
        // `PlayerEvents_51BB0` handles cheat command 0x1e/9 before
        // `UpdateEntities_57730`: toggle the same session-global bit before
        // any source-pass SetSpell callback can observe it. Other 0x1e
        // subcommands remain outside this bounded packet.
        if command.opcode == 0x1e && command.argument_1 == 9 {
            self.session.state.live.shared_spells.free_spell_usage =
                !self.session.state.live.shared_spells.free_spell_usage;
        }
        if command.opcode == 0x0f {
            let revival = self.revive_player_at_castle();
            if matches!(revival, Ok(true)) {
                speed_index = 0;
                self.session.state.live.core.context.source_speed_index = 0;
            }
            if let Err(error) = revival {
                restore_on_error(&mut self.session.state);
                self.session.state.scratch.dispatch_events.clear();
                self.session
                    .state
                    .scratch
                    .dispatch_events
                    .push(Mc2DispatchEvent::Error {
                        pass: 0,
                        source_slot: self.session.state.live.core.state.entity_index,
                        message: error.to_string(),
                    });
                return Vec::new();
            }
        }
        if command.opcode == 42 {
            self.session.state.live.request_castle_stage_removal();
        }
        {
            let live = &mut self.session.state.live;
            let slot = live.core.state.entity_index;
            if live
                .arena
                .entities
                .get(usize::from(slot))
                .is_some_and(|row| {
                    row.special_relation == EntitySpecialRelation::GlobalSpecialState
                })
            {
                // PlayerEvents_51BB0 writes through the current A4 pointer;
                // reclaim alone retains PlayerState, NewEvent rebinds it.
                live.shared_spells.global_special_state.input_yaw =
                    command.argument_6.cast_signed();
                live.shared_spells.global_special_state.input_pitch =
                    command.argument_8.cast_signed();
            } else {
                live.shared_spells.set_beyond_sight_player_input(
                    slot,
                    command.argument_6,
                    command.argument_8,
                );
            }
        }
        self.advance_source_player_events_phase();
        if command.opcode == 29 && self.core.active_coop().is_none() {
            let live = &mut self.session.state.live;
            let slot = usize::from(live.core.runtime.local_player_slot);
            let valid = live
                .core
                .runtime
                .player_inputs
                .get(slot)
                .is_some_and(|input| input.opcode == 29)
                && live
                    .core
                    .players
                    .get_mut(slot)
                    .map(|player| player.record_player_event_29_banishment())
                    .is_some();
            if !valid {
                restore_on_error(&mut self.session.state);
                self.session.state.scratch.dispatch_events.clear();
                self.session
                    .state
                    .scratch
                    .dispatch_events
                    .push(Mc2DispatchEvent::Error {
                        pass: 0,
                        source_slot: self.session.state.live.core.state.entity_index,
                        message: "source action 29 lacks its admitted player input or player state"
                            .to_owned(),
                    });
                return Vec::new();
            }
            if !live.source_player_result.record_player_event_0x1d(
                u16::try_from(slot).expect("source player slot fits u16"),
                live.mission.profile().internal_level,
            ) {
                restore_on_error(&mut self.session.state);
                self.session.state.scratch.dispatch_events.clear();
                self.session
                    .state
                    .scratch
                    .dispatch_events
                    .push(Mc2DispatchEvent::Error {
                        pass: 0,
                        source_slot: self.session.state.live.core.state.entity_index,
                        message: "source action 29 result belongs to another player slot"
                            .to_owned(),
                    });
                return Vec::new();
            }
            live.core.runtime.player_inputs[slot].opcode = 0;
        }
        self.sync_spell_fire_context();
        let context_event_start = self.session.state.live.core.context.events.len();
        let core = self.campaign_state_mut().core_mut();
        let latched_command =
            crate::latch_command_with_context(&mut core.state, command, &mut core.context);
        self.commit_full_stop_speed(command);
        let context_events =
            self.session.state.live.core.context.events[context_event_start..].to_vec();
        self.append_context_effects(context_events);
        if let Err((source_slot, message)) = self.reconcile_spell_menu_command(command) {
            restore_on_error(&mut self.session.state);
            self.session.state.scratch.dispatch_events.clear();
            self.session.state.scratch.nyphur_dispatch_traces.clear();
            self.session
                .state
                .scratch
                .dispatch_events
                .push(Mc2DispatchEvent::Error {
                    pass: 0,
                    source_slot,
                    message,
                });
            return Vec::new();
        }
        self.capture_source_camera_pose();
        let additional_commands = if self.lockstep_tick.is_some() {
            match self.latch_additional_humans(batch.commands) {
                Ok(commands) => Some(commands),
                Err((source_slot, message)) => {
                    restore_on_error(&mut self.session.state);
                    self.session.state.scratch.dispatch_events.clear();
                    self.session.state.scratch.dispatch_events.push(Mc2DispatchEvent::Error {
                        pass: 0,
                        source_slot,
                        message,
                    });
                    return Vec::new();
                }
            }
        } else {
            None
        };
        let mut evidence = Vec::new();
        // Unsupported speed bytes skip UpdateEntities but the following
        // objective service still observes the last source membership lists.
        // Replace them only after an actual pass-start rebuild.
        let mut pass_start_class5_model_present = self
            .session
            .state
            .live
            .arena
            .rebuilt_class5_model_presence();
        let mut pass_start_model45_building_selectors = self
            .session
            .state
            .live
            .source_model45_building_selectors
            .clone();
        // DrawAndEventsInGame: PlayerEvents -> subtract old light footprints
        // -> all UpdateEntities passes -> recompute lighting -> objectives.
        {
            let live = &mut self.session.state.live;
            crate::world::effects::lighting::before_updates(
                &live.arena.dynamic_lighting,
                &mut live.terrain,
            );
        }
        for pass in 0..crate::entity_passes_for_speed_index(speed_index) {
            // UpdateEntities performs the source 57F20 reclaim prologue
            // immediately before each entity pass. A landed 10/43/45
            // product therefore remains live and mapped for the rest of its
            // landing pass, then is released at the next pass boundary.
            self.session
                .state
                .live
                .arena
                .reclaim_castle_upgrade_products_at_source_boundary();
            match self.step_source_pass_with_commands(
                u8::try_from(pass).unwrap_or(u8::MAX),
                latched_command,
                flight_tuning,
                &mut evidence,
                additional_commands,
            ) {
                Ok((present, selectors)) => {
                    pass_start_class5_model_present = present;
                    pass_start_model45_building_selectors = selectors;
                }
                Err((source_slot, message)) => {
                    restore_on_error(&mut self.session.state);
                    self.session.state.scratch.dispatch_events.clear();
                    self.session.state.scratch.nyphur_dispatch_traces.clear();
                    self.session
                        .state
                        .scratch
                        .dispatch_events
                        .push(Mc2DispatchEvent::Error {
                            pass: u8::try_from(pass).unwrap_or(u8::MAX),
                            source_slot,
                            message,
                        });
                    return Vec::new();
                }
            }
        }
        let lighting_result = {
            let live = &mut self.session.state.live;
            let targets = crate::native_world::source_target::Context {
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                collision_shapes: self.session.definition.collision_shapes(),
                ..crate::native_world::source_target::Context::new(
                    &live.goats,
                    &live.ordinary.houses,
                    &live.ordinary.villagers,
                )
            };
            let mut lighting = std::mem::take(&mut live.arena.dynamic_lighting);
            let result = crate::world::effects::lighting::after_updates(
                &mut lighting,
                &live.arena,
                &mut live.terrain,
                targets,
            );
            live.arena.dynamic_lighting = lighting;
            result
        };
        if let Err(message) = lighting_result {
            restore_on_error(&mut self.session.state);
            self.session.state.scratch.dispatch_events.clear();
            self.session.state.scratch.nyphur_dispatch_traces.clear();
            self.session
                .state
                .scratch
                .dispatch_events
                .push(Mc2DispatchEvent::Error {
                    pass: 0,
                    source_slot: 0,
                    message,
                });
            return Vec::new();
        }
        if self.session.state.scratch.source_hud_tail_legacy {
            self.advance_player_hit_indicator();
        }
        // remc2 evaluates objectives after the complete entity update and
        // before the next outer turn's authored switch pass.  Keep that
        // ordering so model-32 sees the newly completed stage only on the
        // following turn, exactly as the source does.
        if let Err(message) = self.advance_objectives(
            &pass_start_class5_model_present,
            &pass_start_model45_building_selectors,
        ) {
            restore_on_error(&mut self.session.state);
            self.session.state.scratch.dispatch_events.clear();
            self.session.state.scratch.nyphur_dispatch_traces.clear();
            self.session
                .state
                .scratch
                .dispatch_events
                .push(Mc2DispatchEvent::Error {
                    pass: 0,
                    source_slot: 0,
                    message,
                });
            return Vec::new();
        }
        // sub_57570 runs after objectives on an unpaused outer frame. The
        // source bit is independent of the later exit cinematic and may
        // coexist with a no-Castle recovery request in this same frame.
        if !self.session.replay_policy.legacy_objective_result {
            let live = &mut self.session.state.live;
            let coop = live.core.active_coop().is_some();
            let player = if coop { 0 } else { usize::from(live.source_player_result.source_player_slot()) };
            if live
                .core
                .runtime
                .objectives
                .get(player)
                .is_some_and(|objective| objective.is_level_end != 0)
            {
                live.source_player_result.record_completed_objectives();
            }
            for (slot, participant) in live.human_participants.iter_mut().enumerate() {
                if let Some(participant) = participant
                    && live.core.runtime.objectives.get(if coop { 0 } else { slot })
                        .is_some_and(|objective| objective.is_level_end != 0)
                {
                    participant.source_player_result.record_completed_objectives();
                }
            }
        }
        let live = &mut self.session.state.live;
        if let Some(config) = live.core.active_coop()
            && live.coop_roster_is_down(config)
            && !live.coop_exit_started()
            && live.allied_castles().next().is_none()
        {
            live.record_coop_wipe();
        }
        self.flush_shared_effects();
        if !self.session.state.scratch.source_hud_tail_deferred
            && !self.session.state.scratch.source_hud_tail_legacy
        {
            self.finish_source_hud_frame(true);
        }
        if let Some(tick) = &mut self.session.state.live.lockstep_tick {
            *tick = tick.wrapping_add(1);
        }
        let tick = self.lockstep_tick.unwrap_or(self.state.tick);
        self.effect_journal_mut()
            .publish_economy_tick(first_effect, tick);
        evidence
    }

    pub(super) fn commit_full_stop_speed(&mut self, command: PlayerCommand) {
        if command.opcode == 0x27 && command.argument_1 != 0 {
            // Full stop mutates Speed during PlayerEvents, before any holder
            // visit. Preserve that mutation when source projections refresh.
            let live = &mut self.session.state.live;
            if let Some((slot, active_value)) = live
                .core
                .context
                .speed_spell_holder
                .as_ref()
                .map(|holder| (holder.entity_index, holder.active_value))
            {
                if let Some(holder) = live.shared_spells.pickup_mut(slot) {
                    holder.active_value = active_value;
                    holder.record[50..52].copy_from_slice(&active_value.to_le_bytes());
                }
                if live.shared_spells.speed.entity_index == slot {
                    live.shared_spells.speed.active_value = active_value;
                }
                if let Some(holder) = live
                    .arena
                    .entities
                    .get_mut(usize::from(slot))
                    .filter(|row| row.active && row.class == 15 && row.model == 3)
                {
                    holder.active_value = active_value;
                    holder.record[50..52].copy_from_slice(&active_value.to_le_bytes());
                }
            }
        }
    }

    /// Execute one outer turn against an isolated candidate and publish it
    /// only after the complete reset receipt fits the caller's buffer.
    pub(crate) fn step_outer_turn_transactional(
        &mut self,
        expected_generation: u64,
        command: PlayerCommand,
        speed_index: u8,
        output: &mut [u8],
    ) -> std::result::Result<(Vec<crate::StepEvidence>, usize), CampaignStepError> {
        let actual_generation = self.campaign_state().scratch.validity_epoch;
        if expected_generation != actual_generation {
            return Err(CampaignStepError::StaleGeneration {
                expected: expected_generation,
                actual: actual_generation,
            });
        }

        let slot = self.session.state.live.core.runtime.local_player_slot;
        let expected_entity = self.session.state.live.core.state.entity_index;
        let actual_entity = self
            .session
            .state
            .live
            .core
            .players
            .get(usize::from(slot))
            .map(|player| player.entity_index);
        if actual_entity != Some(expected_entity) {
            return Err(CampaignStepError::InvalidLocalPlayerBinding {
                slot,
                expected_entity,
                actual_entity,
            });
        }

        let mut candidate = self.clone();
        let evidence = candidate.step_outer_turn(command, speed_index);
        let observed = ResetState::from_simulation(&candidate);
        let written = encode_reset_v1_into(&observed, output).map_err(CampaignStepError::Encode)?;
        let campaign = candidate.campaign_state_mut();
        campaign.scratch.valid = true;
        campaign.scratch.dispatch_receipt = observed.core.effect_journal.receipt();
        campaign.live = observed;
        *self = candidate;
        Ok((evidence, written))
    }

    /// Restore every mutable session projection to the decoded frame zero.
    pub fn reset(&mut self) {
        self.session.reset();
    }
}
