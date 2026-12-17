#[cfg(test)]
use super::test_trace::{CREATURE17_TRACE, Creature17FlightReceipt};
use crate::native_world::{
    EntitySpecialRelation, EconomyEvent, Mc2Simulation, SourceAudioCallTag, area_damage,
    mark_source_audio_call, player_damage,
};
use crate::{FlightEvent, Position};

impl Mc2Simulation {
    pub(super) fn visit_player_flight(
        &mut self,
        pass: u8,
        latched_command: crate::LatchedCommand,
        flight_tuning: crate::FlightTuning,
        evidence: &mut Vec<crate::StepEvidence>,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        // The player source owns mailbox consumption.  A Bee
        // contact written by a later source slot therefore stays
        // pending until the next outer pass, while an earlier
        // source consumes it in this pass.
        // The qualified local player body is class 3/model 0;
        // model-2 diagnostic rows use the same entity slot for a
        // wind/mailbox target and must remain on that callback.
        let local_player_body = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(player_entity_index))
            .is_some_and(|entity| {
                entity.index == player_entity_index && entity.class == 3 && entity.model == 0
            });
        if local_player_body {
            // The source Cave test reads the live entity's collision axis,
            // not the unrelated entity orientation FOV used by the camera.
            let collision_half_height = self.session.state.live.arena.entities
                [usize::from(player_entity_index)].array_fov();
            self.session.state.live.core.context.cave_collision_half_height =
                Some(collision_half_height);
            let player_action_at_visit =
                self.session.state.live.arena.entities[usize::from(player_entity_index)].action;
            // `AddPlayer03_00_5E010` tests the Castle shift AABB
            // against the entity-111 position before the generic
            // body updates position. Preserve that source-time
            // observation for the following upkeep write.
            let live = &self.session.state.live;
            let coop_shelter = live.core.active_coop().map(|_| live.flight_castle_index());
            let castle_shift_overlap = coop_shelter.map_or_else(
                || live.arena.entities.iter()
                    .find(|entity| entity.index == live.core.state.entity_index)
                    .is_some_and(|player| live.flight_castle_overlap(player)),
                |castle| castle != 0,
            );
            if player_action_at_visit == 0 {
                let protected = self.step_player_castle_protection(castle_shift_overlap);
                if !protected {
                    self.consume_directional_actor_mailbox(pass, source_slot)?;
                    if let Some((damage, attacker, lethal)) = self.consume_player_damage() {
                        self.session.state.live.arena.events.push(
                            EconomyEvent::DamageApplied {
                                target_entity_index: player_entity_index,
                                attacker_entity_index: attacker,
                                damage,
                                lethal,
                            },
                        );
                    }
                }
            }
            self.append_new_economy_events(pass, source_slot);

            let flight_body_updates_orientation = matches!(player_action_at_visit, 0 | 2)
                && self.session.state.live.arena.entities[usize::from(player_entity_index)]
                    .control_flags
                    & 0x800
                    == 0;
            if matches!(player_action_at_visit, 0 | 2) {
                // The source body consumes the current arena latch at
                // its numeric visit, including wind writes earlier in
                // this pass and expiry clears since the previous one.
                let live = &mut self.session.state.live;
                let player = &mut live.arena.entities[usize::from(player_entity_index)];
                live.core.state.skip_flight_once = player.control_flags & 0x800 != 0;
                player.set_control_flags(player.control_flags & !0x800);
                live.shared_spells.sync_player_entity_from_authority(player);
            }

            if player_action_at_visit == 2 {
                // remc2 action 2 calls the recovered sub_5D530 body
                // directly: no new PlayerEvents input or spell-fire
                // command is latched while the player is dying.
                let profile = self.session.definition.profile;
                let context_event_start = self.session.state.live.core.context.events.len();
                let tether_before = self.prepare_duel_tether()?;
                let body = {
                    let campaign = &mut self.session.state;
                    let core = &mut campaign.live.core;
                    let terrain = &campaign.live.terrain;
                    crate::step_entity_body_with_context(
                        &mut core.state,
                        profile,
                        terrain,
                        &mut core.context,
                    )
                };
                self.commit_duel_tether_target(tether_before);
                let context_events =
                    self.session.state.live.core.context.events[context_event_start..].to_vec();
                self.append_context_effects(context_events);
                self.step_player_dying_action(
                    pass,
                    source_slot,
                    body.proposed,
                    effect_lists.mana_chain(),
                )?;
                *player_position = self.session.state.live.core.state.position;
                evidence.push(body);
            } else if matches!(
                player_action_at_visit,
                crate::world::portals::EXIT_PLAYER_ACTION
                    | crate::world::portals::SECRET_EXIT_PLAYER_ACTION
            ) {
                self.step_level_exit_player_action(pass, source_slot)?;
                *player_position = self.session.state.live.core.state.position;
            } else if player_action_at_visit == 0 {
                // `UpdateEntities_57730` reaches the local player at
                // source slot 111 before the later Possession holder
                // (116) and Castle (117). Keep the complete generic
                // flight/player callback here so its selected spell,
                // movement, and upkeep writes are visible to those
                // later source handlers in this same pass.
                self.refresh_spell_fire_holder_projection();
                let profile = self.session.definition.profile;
                let context_event_start = self.session.state.live.core.context.events.len();
                let tether_before = self.prepare_duel_tether()?;
                let flight_evidence = {
                    let live = &mut self.session.state.live;
                    let terrain = &live.terrain;
                    #[cfg(test)]
                    let trace_before = CREATURE17_TRACE.with(|trace| {
                        trace.borrow().as_ref().and_then(|_| {
                            Some((
                                live.arena.handle(player_entity_index)?,
                                live.core.state.clone(),
                                live.core.context.tether,
                            ))
                        })
                    });
                    let movement = crate::step_entity_pass_with_context_and_tuning(
                        &mut live.core.state,
                        latched_command,
                        profile,
                        terrain,
                        &mut live.core.context,
                        flight_tuning,
                    );
                    #[cfg(test)]
                    if let Some((target, before, tether)) = trace_before {
                        let after = live.core.state.clone();
                        let palette_submode = live
                            .core
                            .context
                            .effects
                            .as_ref()
                            .map_or(0, |effects| effects.palette_submode);
                        CREATURE17_TRACE.with(|trace| {
                            if let Some(trace) = trace.borrow_mut().as_mut()
                                && trace.flight.len() < 64
                            {
                                trace.flight.push(Creature17FlightReceipt {
                                    target,
                                    before,
                                    after,
                                    evidence: movement,
                                    tether,
                                    palette_submode,
                                });
                            }
                        });
                    }
                    movement
                };
                evidence.push(flight_evidence);
                self.commit_duel_tether_target(tether_before);
                let context_events =
                    self.session.state.live.core.context.events[context_event_start..].to_vec();
                self.append_context_effects(context_events);
                self.sync_spell_fire_authority(latched_command.flags);
                self.set_entity_position(
                    self.session.state.live.core.state.entity_index,
                    self.session.state.live.core.state.position,
                )
                .expect("qualified Level 2 local-player map carrier remains valid");
                let player_alive_at_upkeep =
                    self.session.state.live.shared_spells.player_entity.life >= 0;
                if self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .get(usize::from(source_slot))
                    .is_some_and(|row| {
                        row.special_relation == EntitySpecialRelation::GlobalSpecialState
                    })
                {
                    // AddPlayer03_00 advances byte340 through its
                    // current A4 before the life-gated upkeep tail.
                    let auxiliary = &mut self
                        .session
                        .state
                        .live
                        .shared_spells
                        .global_special_state
                        .cast_auxiliary;
                    if *auxiliary < 200 {
                        *auxiliary += 1;
                    }
                }
                let castle_index = coop_shelter.unwrap_or_else(|| {
                    self.session.state.live.flight_castle_index()
                });
                self.session
                    .state
                    .live
                    .shared_spells
                    .step_local_player_unboosted_upkeep(
                        castle_index,
                        castle_shift_overlap,
                        self.session
                            .state
                            .live
                            .arena
                            .owner_max_mana
                            .get(&self.session.state.live.core.state.entity_index)
                            .copied(),
                    );
                if player_alive_at_upkeep {
                    let live = &mut self.session.state.live;
                    if let Some(request) = live.core.context.effects.as_ref().and_then(|effects| {
                        crate::world::fields::status::palette_after_flight(
                            &live.core.state,
                            effects,
                        )
                    }) {
                        live.arena.fields.palette.request(request);
                    }
                    crate::native_world::creatures::archer::mc2::advance_player_target_ticks(
                        &mut live.arena,
                        live.core.state.entity_index,
                    );
                }
                // Publish this wizard's upkeep to the numeric arena before
                // the next callback reads the player body.
                let player_after_upkeep =
                    self.session.state.live.shared_spells.player_entity.clone();
                self.session.state.live.player_life = player_after_upkeep.life;
                let live = &mut self.session.state.live;
                let numeric_player =
                    &mut live.arena.entities[usize::from(player_after_upkeep.index)];
                numeric_player.set_life(player_after_upkeep.life);
                numeric_player.set_mana(player_after_upkeep.mana);
                numeric_player.set_mana_regen(player_after_upkeep.mana_regen);
                numeric_player.max_mana = player_after_upkeep.max_mana;
                numeric_player.record[144..148]
                    .copy_from_slice(&player_after_upkeep.max_mana.to_le_bytes());
                numeric_player.set_control_flags(player_after_upkeep.control_flags);
                // AddPlayer03_00 enters its death action after the
                // flight body whenever life is negative, including
                // direct keyboard loss with no damage mailbox.
                // Mailbox deaths already entered action 2 earlier.
                if player_after_upkeep.life < 0 && numeric_player.action == 0 {
                    numeric_player.set_player_death_state();
                    live.shared_spells
                        .sync_player_entity_from_authority(numeric_player);
                }
                self.session
                    .state
                    .live
                    .shared_spells
                    .sync_typed_spell_parent_caches_from_player_entity();
                self.sync_spell_fire_context();
                // AddPlayer03_00 checks authoritative post-body life.
                // Shield publishes its own damage effect, so absence
                // of a second damage receipt cannot imply survival.
                if self.session.state.live.player_life < 0 {
                    mark_source_audio_call(SourceAudioCallTag::PlayerDeath);
                    self.push_flight_effect(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::PlayerDeath,
                        entity_index: player_entity_index,
                        player_index: -1,
                        sound_id: 16,
                    });
                    // `Scene::DEAD` is the fifth variant in the pinned remc2 enum.
                    self.push_scene_change_effect(4);
                }
            } else if player_action_at_visit == 3 {
                self.step_player_banished_action()?;
            }
            // sub_5D530 writes source yaw and pitch during ordinary
            // and dying flight. Spell constructors read this pitch,
            // while movement uses the separate terrain-relative pitch.
            let live = &mut self.session.state.live;
            let yaw = live.core.state.yaw;
            let pitch = live.core.state.display_pitch;
            let player = &mut live.arena.entities[usize::from(player_entity_index)];
            player.set_yaw(yaw);
            if live.lockstep_tick.is_some() {
                player.set_source_roll(live.core.state.roll_accumulator);
            }
            if flight_body_updates_orientation {
                player.set_pitch(pitch);
            }
            live.shared_spells.sync_player_entity_from_authority(player);
            live.shared_spells
                .sync_typed_spell_parent_caches_from_player_entity();
            for player in live.core.players.iter_mut().chain(live.shared_spells.players.iter_mut()) {
                if live.lockstep_tick.is_none() || player.entity_index == player_entity_index {
                    player_damage::publish_flight_feedback(&live.core.state, player);
                }
            }
            player_damage::publish_flight_feedback(
                &live.core.state,
                &mut live.shared_spells.local_player,
            );
        }
        Ok(())
    }
}
