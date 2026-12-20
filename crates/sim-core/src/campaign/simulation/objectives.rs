use super::{source_spell_census, world_dispatch};
use crate::FlightEvent;
use crate::campaign::state::ResetReceipt;
use crate::level_definition::SceneryKind;
use crate::native_world::{
    LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX, LevelExitSequence, Mc2DispatchEvent, Mc2Simulation,
    NativeWorldError, RenderableMapSeed, Result, SourceAudioCallTag, mark_source_audio_call,
    source_target,
};
use std::collections::BTreeSet;

impl Mc2Simulation {
    /// Select the authored Level 2 campaign entry objective for the C ABI
    /// campaign route. Generic inspection resets intentionally preserve the
    /// package's raw selector; the campaign route binds its own entry state
    /// before the first generation is exposed.
    pub fn select_campaign_entry_stage(&mut self) {
        let rebase_initial_definition = self.session.generation == 0
            && ResetReceipt::from_state(&self.session.state.live) == self.session.baseline_hash;
        self.session
            .state
            .live
            .core
            .runtime
            .set_objective_text_selector_for(0, LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX);
        if rebase_initial_definition {
            self.session.rebase();
        }
    }

    /// Set the selected objective stage value consumed by source model-32
    /// switches. Values other than the source's completion sentinel are
    /// retained for negative-path testing but never complete the switch.
    pub fn set_selected_objective_stage_state(&mut self, state: u8) -> Result<()> {
        if state > 2 {
            return Err(NativeWorldError::new(format!(
                "Level 2 objective stage state {state} is out of bounds"
            )));
        }
        self.session
            .state
            .live
            .selected_objective_stage_state = state;
        self.session
            .state
            .live
            .core
            .runtime
            .set_objective_stage_state(state);
        Ok(())
    }

    /// Evaluate the authoritative owners' remaining mission objectives
    /// stage after the entity pass. This mirrors the source
    /// `sub_58F00_game_objectives` walk: stage selectors at one are eligible,
    /// a successful predicate writes two, and the first remaining one becomes
    /// the next objective-text selector (or sets `IsLevelEnd` when none remain).
    pub(in crate::native_world) fn advance_objectives(
        &mut self,
        pass_start_class5_model_present: &[bool; 29],
        pass_start_model45_building_selectors: &[u8],
    ) -> std::result::Result<(), String> {
        let coop_participants = self.core.active_coop().map(|_| {
            self.human_targets().collect::<Vec<_>>()
        });
        let coop_castle_mana = self.core.active_coop().map(|_| {
            self.session.state.live.allied_castles()
                .map(|castle| i64::from(castle.mana)).sum()
        });
        let live = &mut self.session.state.live;
        let state = &live.core.state;
        let targets = source_target::Context {
            spells: Some(&live.shared_spells),
            collision_shapes: self.session.definition.collision_shapes(),
            player: Some((state.entity_index, state.position, live.player_life)),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let human_slots = live.lockstep_tick.map(|_| {
            (0..sim_session::PARTICIPANT_SLOT_COUNT)
                .filter(|&slot| live.core.participant_flight(slot).is_some())
                .collect::<Vec<_>>()
        });
        world_dispatch::ObjectivePass {
            definition: &self.session.definition,
            arena: &live.arena,
            players: &live.core.players,
            runtime: &mut live.core.runtime,
            selected_stage: &mut live.selected_objective_stage_state,
            targets,
            human_slots: human_slots.as_deref(),
            coop_participants: coop_participants.as_deref(),
            coop_castle_mana,
            frame: live.source_frame_timing_index,
        }
        .advance(
            pass_start_class5_model_present,
            pass_start_model45_building_selectors,
        )
    }

    #[must_use]
    pub const fn selected_objective_stage_state(&self) -> u8 {
        self.session
            .state
            .live
            .selected_objective_stage_state
    }

    #[must_use]
    pub const fn objective_pause(&self) -> u8 {
        self.session.state.live.objective_pause
    }

    #[must_use]
    pub const fn objective_done(&self) -> bool {
        self.session.state.live.objective_done
    }

    #[must_use]
    pub const fn level_exit_sequence(&self) -> LevelExitSequence {
        self.session.state.live.level_exit
    }

    #[must_use]
    pub const fn mission_rewards(&self) -> crate::campaign::rewards::MissionRewards {
        self.session.state.live.shared_spells.mission_rewards()
    }

    /// Bind the actual completed-entry context before the candidate is
    /// published. Reset returns to this same initial policy.
    pub(crate) fn install_initial_mission_rewards(
        &mut self,
        policy: crate::campaign::rewards::MissionRewards,
    ) -> std::result::Result<(), String> {
        if self.campaign_tick() != 0 || self.session.generation != 0 {
            return Err("mission rewards require an unpublished mission".to_owned());
        }
        if self.mission_rewards() != policy {
            self.session
                .state
                .live
                .shared_spells
                .set_mission_rewards(policy);
            self.session.rebase();
        }
        Ok(())
    }

    /// Install the validated campaign-map continuation before publishing or
    /// replaying a candidate. Reset must restore the same source exit route.
    pub(crate) fn install_initial_ordinary_exit_route(
        &mut self,
        route: crate::world::portals::OrdinaryExitRoute,
    ) -> std::result::Result<(), String> {
        let exit = self.session.state.live.level_exit;
        if self.campaign_tick() != 0 || self.session.generation != 0 || exit.active || exit.complete
        {
            return Err("ordinary exit route requires an unpublished mission".to_owned());
        }
        if exit.ordinary_exit_route != route {
            self.session.state.live.level_exit.ordinary_exit_route = route;
            self.session.rebase();
        }
        Ok(())
    }

    /// A completed source secret result from action 11 or a validated
    /// unfinished-secret continuation through the ordinary action-12 portal.
    /// The package adapter still resolves and verifies its mission association.
    #[must_use]
    pub(crate) fn secret_entry_ready(&self) -> bool {
        let live = &self.session.state.live;
        live.level_exit.complete
            && live.level_exit.result_code == 26
            && live.source_player_result.result_byte() == 26
            && self.exit_player_action().is_some_and(|action| {
                action == crate::world::portals::SECRET_EXIT_PLAYER_ACTION
                    || (action == crate::world::portals::EXIT_PLAYER_ACTION
                        && live.level_exit.ordinary_exit_route
                            == crate::world::portals::OrdinaryExitRoute::UnfinishedSecretContinuation)
            })
    }

    pub(crate) fn exit_player_action(&self) -> Option<u8> {
        let live = &self.session.state.live;
        live.arena
            .entities
            .get(usize::from(live.core.state.entity_index))
            .map(|player| player.action)
    }

    pub(super) fn step_level_exit_player_action(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let player_action = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .map(|player| player.action)
            .ok_or_else(|| format!("exit player source slot {source_slot} is absent"))?;
        let secret_entry = player_action == crate::world::portals::SECRET_EXIT_PLAYER_ACTION;
        if !self.session.state.live.level_exit.active
            && !self.session.state.live.level_exit.complete
        {
            return Err(format!(
                "player source slot {source_slot} selected exit action {player_action} without an active semantic exit sequence"
            ));
        }

        let portal_entity_index = self.session.state.live.level_exit.portal_entity_index;
        let portal_position = self
            .session
            .state
            .live
            .arena
            .objects
            .authored_class14()
            .iter()
            .find(|portal| {
                portal.active
                    && portal.source_entity_index == portal_entity_index
                    && if secret_entry {
                        portal.model == 4
                    } else {
                        self.scenery_kind_for_source_slot(portal.source_entity_index)
                            == Some(SceneryKind::ExitPortal)
                    }
            })
            .map(|portal| portal.position);
        let phase_before = self.session.state.live.level_exit.phase;
        let palette_before = self.session.state.live.level_exit.palette_submode;
        let speed_holder_index = self.session.state.live.core.state.speed_spell_holder_index;
        let effects = {
            let live = &mut self.session.state.live;
            if secret_entry {
                live.level_exit.advance_secret(
                    &live.terrain,
                    self.session.definition.profile,
                    &mut live.core.state,
                    &mut live.core.context,
                    portal_position,
                )
            } else {
                live.level_exit.advance(
                    &live.terrain,
                    self.session.definition.profile,
                    &mut live.core.state,
                    &mut live.core.context,
                    portal_position,
                )
            }
        };

        if phase_before == 0 && speed_holder_index != 0 {
            if let Some(holder) = self
                .session
                .state
                .live
                .shared_spells
                .pickup_mut(speed_holder_index)
            {
                holder.active_value = 0;
                holder.record[50..52].fill(0);
            }
            if let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut()
                && let Some(holder) = fire
                    .holders
                    .iter_mut()
                    .find(|holder| holder.entity_index == speed_holder_index)
            {
                holder.active_value = 0;
            }
        }

        let palette_after = self.session.state.live.level_exit.palette_submode;
        if palette_after != palette_before && matches!(palette_after, 5 | 6) {
            self.session.state.live.arena.fields.palette.request(
                crate::world::fields::PaletteRequest {
                    mode: palette_after,
                    count: 0,
                },
            );
        }
        if let Some(effect_state) = self.session.state.live.core.context.effects.as_mut() {
            effect_state.palette_submode = self.session.state.live.level_exit.palette_submode;
        }
        let player_entity_index = self.session.state.live.core.state.entity_index;
        let player_position = self.session.state.live.core.state.position;
        let player_yaw = self.session.state.live.core.state.yaw;
        let player_speed = self.session.state.live.core.state.actual_speed;
        let exit_phase = self.session.state.live.level_exit.phase;
        for player in self
            .session
            .state
            .live
            .arena
            .entities
            .iter_mut()
            .filter(|player| player.index == player_entity_index)
        {
            player.set_position(player_position);
            player.set_yaw(player_yaw);
            player.set_actual_speed(player_speed);
            player.set_source_action(player_action);
            player.set_source_byte_46(exit_phase);
        }
        for player in std::iter::once(&mut self.session.state.live.shared_spells.player_entity)
            .chain(
                self.session
                    .state
                    .live
                    .shared_spells
                    .player_entities
                    .iter_mut(),
            )
            .filter(|player| player.index == player_entity_index)
        {
            player.set_position(player_position);
            player.set_yaw(player_yaw);
            player.set_actual_speed(player_speed);
            player.set_source_action(player_action);
            player.set_source_byte_46(exit_phase);
        }
        self.session
            .state
            .live
            .arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: player_entity_index,
                active: true,
                x: player_position.x,
                y: player_position.y,
            })?;

        for effect in effects {
            match effect {
                crate::world::portals::LevelExitEffect::PrepareSound { sound_id, .. } => {
                    if sound_id == crate::world::portals::EXIT_SWITCH_SOUND {
                        mark_source_audio_call(SourceAudioCallTag::ExitSequenceSwitch);
                    } else {
                        mark_source_audio_call(SourceAudioCallTag::ExitAcceleration);
                    }
                    self.push_flight_effect(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: if sound_id == crate::world::portals::EXIT_SWITCH_SOUND {
                            crate::MissionAudioSite::ExitSequenceSwitch
                        } else if exit_phase == 7 {
                            crate::MissionAudioSite::ExitAccelerationPhase6
                        } else {
                            crate::MissionAudioSite::ExitAccelerationPhase8
                        },
                        entity_index: player_entity_index,
                        player_index: -1,
                        sound_id,
                    });
                }
                crate::world::portals::LevelExitEffect::Completed { result_code } => {
                    self.session
                        .state
                        .live
                        .source_player_result
                        .record_exit_result(result_code);
                    if self.core.active_coop().is_some() {
                        self.session.state.live.complete_coop_exit(player_action, result_code);
                    }
                    if secret_entry {
                        self.session
                            .state
                            .live
                            .shared_spells
                            .set_mission_rewards(crate::campaign::rewards::MissionRewards::Enabled);
                    }
                    self.push_dispatch_effect(Mc2DispatchEvent::LevelExitSequenceCompleted {
                        pass,
                        player_entity_index,
                        result_code,
                    });
                }
            }
        }
        Ok(())
    }

    pub(crate) fn completion_statistics(&self) -> sim_session::GameCompletionStatistics {
        use crate::campaign::completion_statistics::{SourceCompletionCounters, collect};
        let live = &self.session.state.live;
        let player = &live.shared_spells.local_player;
        let available = live.source_spell_census_override.map_or_else(
            || {
                source_spell_census(
                    &self.session.baseline.mission,
                    &self.session.baseline.shared_spells.local_player,
                    &BTreeSet::new(),
                )
            },
            |(available, _)| available,
        );
        let castle = live.arena.castle().filter(|castle| {
            castle.active && castle.source_entity_index == live.arena.player_castle_entity_index()
        });
        collect(SourceCompletionCounters {
            available_spell_types: available,
            found_spell_types: player.acquired_spell_flags.map(|flag| flag != 0),
            creatures_killed: live.arena.authored_bee_kill_census(player.entity_index) as i32,
            total_creatures: live.arena.source_creature_population as i32,
            projectile_attempts: player.projectile_attempts as i32,
            projectile_hits: player.projectile_hits as i32,
            owned_mana: live.arena.owner_mana_aggregate(player.entity_index),
            castle_mana: castle.map(|castle| castle.mana),
            global_mana_counter: live.arena.owner_mana_global(),
            start_clock: 0,
            completion_clock: live.elapsed_centiseconds,
        })
    }

    pub(crate) fn secret_announcement(
        &self,
    ) -> crate::campaign::objective_speech::SecretAnnouncementState {
        self.session.state.live.core.runtime.secret_announcement
    }

    pub(crate) fn install_initial_secret_announcement(
        &mut self,
        state: crate::campaign::objective_speech::SecretAnnouncementState,
    ) -> Result<()> {
        if self.state.tick != 0 {
            return Err(NativeWorldError::new(
                "initial secret announcement requires an unpublished mission",
            ));
        }
        self.session.state.live.core.runtime.secret_announcement = state;
        self.session.rebase();
        Ok(())
    }

    /// The descriptor owns the source level identity. Service PresentObjective
    /// once after the outer objective pass, including paused frames.
    pub(crate) fn service_campaign_objective_presentation(
        &mut self,
        source_level: u16,
        speech_enabled: bool,
        show_foreign_text: bool,
    ) {
        use crate::campaign::objective_speech::{
            ObjectivePresentationActions, ObjectivePresentationInput,
        };
        let runtime = &self.session.state.live.core.runtime;
        let player_slot = usize::from(runtime.local_player_slot);
        let Some(objective) = runtime
            .objectives
            .get(player_slot)
            .copied()
        else {
            return;
        };
        let input = ObjectivePresentationInput {
            palette_mod: runtime.objective_presentation_palette_mod,
            objective_index: objective.text_selector,
            level_ended: objective.is_level_end != 0,
            speech_enabled,
            show_foreign_text,
            source_level: u8::try_from(source_level).unwrap_or(u8::MAX),
            secret_announcement_count: runtime
                .secret_announcement
                .active
                .then_some(runtime.secret_announcement.collected_count),
        };
        let context_help = runtime.objective_expiry_help(self.help_enabled(), objective);
        let source_palette_phase = self.field_palette().source_phase();
        let actions = self
            .session
            .state
            .live
            .core
            .runtime
            .service_campaign_objective_presentation(input, source_palette_phase);
        if let Some(request) = context_help {
            // PresentObjective calls sub_88BA0 before processing a new phase.
            // Keep this request ordered ahead of that phase's sound/speech.
            self.push_flight_effect(request.event());
            self.flush_shared_effects();
        }
        if actions == ObjectivePresentationActions::default() {
            return;
        }
        if actions.palette_flash {
            self.session
                .state
                .live
                .arena
                .fields
                .palette
                .request(crate::world::fields::PaletteRequest { mode: 8, count: 0 });
        }
        if let Some(sound_id) = actions.sound_id {
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::ObjectiveAnnouncement,
                entity_index: 0,
                player_index: -1,
                sound_id,
            });
        }
        self.flush_shared_effects();
        let turn = self.session.state.live.core.runtime.global_turn;
        self.effect_journal_mut()
            .append_objective_presentation(turn, actions);
    }
}
