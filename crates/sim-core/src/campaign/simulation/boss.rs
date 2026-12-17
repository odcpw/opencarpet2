use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    CampaignSpellState, Mc2Simulation, RuntimeSnapshot, SessionTerrain, area_damage,
    creatures, source_target,
};
use crate::{FlightEvent, FlightWorld, Position};

#[cfg(test)]
use super::test_trace::{BossSoundBoundaryReceipt, CREATURE17_TRACE};

impl Mc2Simulation {
    pub(super) fn visit_final_boss(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class9_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        self.flush_shared_effects();
        let mut sounds = Vec::new();
        let mut boss_published_indices = Vec::new();
        #[cfg(test)]
        let mut sound_boundaries = Vec::new();
        let mut pressure_position = None;
        let result = {
            let live = &mut self.session.state.live;
            let empty_models = std::array::from_fn(|_| Vec::new());
            let (families, class9) = if effect_lists.is_current(&live.arena) {
                (pass_start_class5_model_slots, pass_start_class9_slots)
            } else {
                (&empty_models, &[][..])
            };
            let presentation = &self.session.definition.presentation;
            let particles = &presentation.particles;
            let profile = self.session.definition.profile;
            let player_life = live.player_life;
            let historical_cave_collision_extent = live.core.context.historical_cave_collision_extent;
            let state = &mut live.core.state;
            let core_players = &mut live.core.players;
            let spell_fire = &mut live.core.context.spell_fire;
            let flight_effects = &mut live.core.context.effects;
            let level_exit = &mut live.level_exit;
            let mut actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                .with_collision_shapes(crate::native_world::ParticleCollisionShapes::from_source(particles));
            let mut apply_world = |arena: &mut SourceArena,
                                   terrain: &mut SessionTerrain,
                                   runtime: &mut RuntimeSnapshot,
                                   player_spells: &mut CampaignSpellState,
                                   action| {
                use creatures::creature_10::mc2::{
                    EncounterAction, EncounterResponse, SoundEmitter, SoundSite,
                };
                match action {
                    EncounterAction::ClearFootprint {
                        position,
                        width,
                        height,
                        owner,
                    } => {
                        crate::world::terrain::disasters::mc2::burial::footprint(
                            arena,
                            Some(actors.reborrow()),
                            position,
                            width,
                            height,
                            owner,
                        )?;
                        Ok(EncounterResponse::Done)
                    }
                    EncounterAction::PlayerFeedback { slot } => {
                        let targets = source_target::Context {
                            map_type: Some(terrain.map_type()),
                            player: Some((player_entity_index, state.position, player_life)),
                            player_orientation: Some((state.yaw, state.roll_accumulator)),
                            ..source_target::Context::default()
                        };
                        let mut feedback = source_target::Creature23PlayerFeedback {
                            shared: player_spells,
                            core_players: &mut *core_players,
                            fire: spell_fire.as_mut(),
                            local_state: &mut *state,
                            domains: Some(actors.reborrow()),
                        };
                        feedback.apply(arena, targets, slot)?;
                        Ok(EncounterResponse::Done)
                    }
                    EncounterAction::Approach(mode) => area_damage::apply_encounter_world_action(
                        arena,
                        effect_lists,
                        area_damage::EncounterManaAction::Approach(mode),
                        particles,
                    )
                    .map(|()| EncounterResponse::Done),
                    EncounterAction::Refresh => area_damage::apply_encounter_world_action(
                        arena,
                        effect_lists,
                        area_damage::EncounterManaAction::Refresh,
                        particles,
                    )
                    .map(|()| EncounterResponse::Done),
                    EncounterAction::KillCreatures { player } => {
                        area_damage::apply_encounter_creature_kills(
                            arena,
                            Some(actors.reborrow()),
                            effect_lists,
                            families,
                            player,
                        )
                        .map(|()| EncounterResponse::Done)
                    }
                    EncounterAction::ReadPlayer { slot } => {
                        let targets = source_target::Context {
                            map_type: Some(terrain.map_type()),
                            player: Some((player_entity_index, state.position, player_life)),
                            player_orientation: Some((state.yaw, state.roll_accumulator)),
                            ..actors.source_target_context()
                        };
                        let player = source_target::read(arena, targets, slot)?
                            .ok_or_else(|| format!("boss facing lost current player{slot}"))?;
                        Ok(EncounterResponse::PlayerPose {
                            position: player.position,
                            yaw: player.yaw.ok_or("boss facing current player has no yaw")?,
                        })
                    }
                    EncounterAction::ReadPlayerId { slot } => {
                        if slot == 0 {
                            // Entities[0] is the authoritative source sentinel,
                            // not an absent player or a predecessor's shadow.
                            return arena
                                .entities
                                .first()
                                .map(|sentinel| EncounterResponse::PlayerId(sentinel.source_id))
                                .ok_or_else(|| "boss death lost the source sentinel".to_owned());
                        }
                        let targets = source_target::Context {
                            map_type: Some(terrain.map_type()),
                            player: Some((player_entity_index, state.position, player_life)),
                            player_orientation: Some((state.yaw, state.roll_accumulator)),
                            ..actors.source_target_context()
                        };
                        let player =
                            source_target::read(arena, targets, slot)?.ok_or_else(|| {
                                format!("boss death lost current player address{slot}")
                            })?;
                        Ok(EncounterResponse::PlayerId(player.source_id))
                    }
                    EncounterAction::Pressure(pressure) => {
                        if let Some(mode) = pressure.palette_submod {
                            level_exit.palette_submode = mode;
                            if let Some(effects) = flight_effects.as_mut() {
                                effects.palette_submode = mode;
                            }
                        }
                        if !runtime.set_final_boss_pressure_speed(pressure.speed) {
                            return Err("final encounter pressure-speed word is absent".to_owned());
                        }
                        let from = state.position;
                        terrain.set_source_predicted_position(pressure.proposed_position);
                        let collision_half_height = if historical_cave_collision_extent {
                            state.entity_fov
                        } else {
                            arena.entities[usize::from(player_entity_index)].array_fov()
                        };
                        let movement = crate::resolve_legacy_movement_with_collision_height(
                            state,
                            from,
                            pressure.proposed_position,
                            profile,
                            terrain,
                            collision_half_height,
                        );
                        if let crate::MovementResolution::Accept(position)
                        | crate::MovementResolution::Redirect(position) = movement
                        {
                            let mut position = position;
                            let clearance = arena.entities[usize::from(player_entity_index)]
                                .parameter_relation
                                .and_then(|index| {
                                    presentation.entity_parameters.get(usize::from(index))
                                })
                                .map_or(0, |row| i16::from_le_bytes([row[12], row[13]]));
                            position.z = position
                                .z
                                .max(terrain.ground_height(position).wrapping_add(clearance));
                            terrain.set_source_predicted_position(position);
                            state.position = position;
                            arena.entities[usize::from(player_entity_index)].set_position(position);
                            crate::world::effects::sync_position(
                                arena,
                                terrain,
                                player_entity_index,
                                position,
                                true,
                                false,
                            )?;
                            *player_position = position;
                            pressure_position = Some(position);
                        }
                        Ok(EncounterResponse::Done)
                    }
                    EncounterAction::Sound {
                        site,
                        emitter,
                        sample,
                    } => {
                        #[cfg(test)]
                        let rng_before = arena.objects.global_rng;
                        #[cfg(test)]
                        let mut boundary_source = None;
                        #[cfg(test)]
                        let mut boundary_listener = None;
                        let targets = source_target::Context {
                            map_type: Some(terrain.map_type()),
                            player: Some((player_entity_index, state.position, player_life)),
                            player_orientation: Some((state.yaw, state.roll_accumulator)),
                            ..actors.source_target_context()
                        };
                        let emitter = match emitter {
                            SoundEmitter::Slot(slot) => slot,
                            SoundEmitter::CurrentSourceId(slot) => {
                                source_target::read(arena, targets, slot)?
                                    .ok_or_else(|| format!("boss sound lost current caller{slot}"))?
                                    .source_id
                            }
                        };
                        let sound_id = u16::from(sample);
                        let audio = if emitter == 0 {
                            // Source's null call bypasses emitter silence and listener reads.
                            crate::prepare_event_sound_command(
                                Position::default(),
                                0,
                                Position::default(),
                                sound_id,
                                0,
                                0,
                                0,
                            )
                            .map(|mut prepared| {
                                prepared.command.rate_delta_percent = 0;
                                prepared
                            })
                        } else {
                            let source =
                                source_target::read(arena, targets, emitter)?.ok_or_else(|| {
                                    format!("boss sound lost current emitter{emitter}")
                                })?;
                            #[cfg(test)]
                            {
                                boundary_source = arena.handle(emitter).map(|handle| {
                                    (
                                        handle,
                                        source.position,
                                        source.source_id,
                                        source.control_flags,
                                    )
                                });
                            }
                            if source.control_flags & 0x80 != 0 {
                                None
                            } else {
                                let listener =
                                    source_target::read(arena, targets, player_entity_index)?
                                        .ok_or("boss sound lost the current local listener")?;
                                let yaw = listener.yaw.ok_or("boss listener yaw is unavailable")?;
                                #[cfg(test)]
                                {
                                    boundary_listener = arena
                                        .handle(player_entity_index)
                                        .map(|handle| (handle, listener.position, yaw));
                                }
                                crate::prepare_event_sound_command(
                                    listener.position,
                                    yaw,
                                    source.position,
                                    sound_id,
                                    arena.objects.global_rng,
                                    source.source_id,
                                    0,
                                )
                            }
                        };
                        arena
                            .objects
                            .prepare_sound(source_slot, emitter, -1, sound_id);
                        if let Some(index) = arena.objects.events().len().checked_sub(1) {
                            boss_published_indices.push(index);
                        }
                        #[cfg(test)]
                        sound_boundaries.push(BossSoundBoundaryReceipt {
                            caller: arena.handle(source_slot),
                            site,
                            emitter,
                            sample: sound_id,
                            source: boundary_source,
                            listener: boundary_listener,
                            rng_before,
                            rng_after: arena.objects.global_rng,
                            journal_sequence: 0,
                            player_music: (
                                state.music_countdown,
                                player_spells
                                    .players
                                    .get(usize::from(player_spells.local_player().slot))
                                    .and_then(|player| player.source_music_countdown),
                                core_players
                                    .iter()
                                    .find(|player| player.slot == player_spells.local_player().slot)
                                    .and_then(|player| player.source_music_countdown),
                            ),
                        });
                        let event = FlightEvent::PrepareSound {
                            #[cfg(test)]
                            audio_site: match site {
                                SoundSite::Attack if sample == 37 => {
                                    crate::MissionAudioSite::BossCymmerianSummon
                                }
                                SoundSite::Attack => crate::MissionAudioSite::BossAttack,
                                SoundSite::Pressure => crate::MissionAudioSite::BossPressure,
                                SoundSite::Approach => crate::MissionAudioSite::BossApproach,
                                SoundSite::DeathRumble => crate::MissionAudioSite::BossDeathRumble,
                                SoundSite::DeathPeriodic => {
                                    crate::MissionAudioSite::BossDeathPeriodic
                                }
                            },
                            entity_index: emitter,
                            player_index: -1,
                            sound_id,
                        };
                        #[cfg(not(test))]
                        let _ = site;
                        // Freeze at the source call, before any later NewEvent or player move.
                        sounds.push((event, audio));
                        Ok(EncounterResponse::Done)
                    }
                }
            };
            let mut animation_action = |selector, finish| {
                if live.source_animation_payloads.is_empty() {
                    return Ok(());
                }
                live.source_animation_clocks.reset_or_finish(
                    selector,
                    finish,
                    &live.source_animations,
                    |id| {
                        live.source_animation_payloads
                            .get(usize::from(id))
                            .map(AsRef::as_ref)
                    },
                )
            };
            creatures::creature_10::mc2::scheduled_step(
                &mut live.arena,
                &mut live.core.runtime,
                &mut live.terrain,
                &mut live.shared_spells,
                particles,
                &presentation.entity_parameters,
                &live.source_animations,
                Some(&mut animation_action),
                source_slot,
                player_entity_index,
                families,
                class9,
                live.source_setting_30.value(),
                live.source_frame_timing_index,
                &mut apply_world,
            )
        };
        if let Some(position) = pressure_position {
            self.session
                .state
                .live
                .shared_spells
                .player_entity
                .set_position(position);
        }
        for (sound_index, (event, audio)) in sounds.into_iter().enumerate() {
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            self.session.state.live.shared_spells.events.push(event);
            #[cfg(test)]
            {
                let mut boundary = sound_boundaries[sound_index];
                boundary.journal_sequence = self
                    .effect_journal()
                    .records()
                    .last()
                    .expect("the prepared boss sound was just appended")
                    .sequence;
                CREATURE17_TRACE.with(|trace| {
                    if let Some(trace) = trace.borrow_mut().as_mut()
                        && trace.boss_sound_calls.len() < 64
                    {
                        trace.boss_sound_calls.push(boundary);
                    }
                });
            }
            #[cfg(not(test))]
            let _ = sound_index;
        }
        self.session
            .state
            .scratch
            .economy_publication
            .mark_sounds(boss_published_indices);
        // Reached source sound prefixes survive a later callback error.
        let outcome = result?;
        if let Some(killer) = outcome.kill_credit {
            self.session
                .state
                .live
                .arena
                .record_authored_creature_kill(killer);
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }
}
