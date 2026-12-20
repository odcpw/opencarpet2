#[cfg(test)]
use super::test_trace::{
    ActorContactTrace, CREATURE17_TRACE, CURRENT_ACTOR_CONTACT_SOURCE, Creature17CallbackReceipt,
};
use super::{ResolvedSourceVisit, award_family_spell_experience, award_source_spell_experience};
use crate::campaign::dispatch::ExistingHandler;
use crate::campaign::source_arena::SourceArena;
#[cfg(test)]
use crate::campaign::source_arena::SourceEntityHandle;
use crate::native_world::{
    GoatPlayerTarget, ArenaObjectKind, EconomyEvent, WorldObjectState,
    Mc2DispatchEvent, Mc2Simulation, SourceAudioCallTag, area_damage, creatures, mark_source_audio_call, source_target,
};
use crate::{FlightEvent, Position};

impl Mc2Simulation {
    pub(super) fn visit_creature27(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        self.flush_shared_effects();
        let mut sounds = Vec::new();
        let mut sound_error = None;
        let outcome = {
            let live = &mut self.session.state.live;
            let empty_models = std::array::from_fn(|_| Vec::new());
            let (families, class3) = if effect_lists.is_current(&live.arena) {
                (pass_start_class5_model_slots, pass_start_class3_slots)
            } else {
                (&empty_models, &[][..])
            };
            let targets = source_target::Context {
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
                collision_shapes: self.session.definition.collision_shapes(),
                ..source_target::Context::new(
                    &live.goats,
                    &live.ordinary.houses,
                    &live.ordinary.villagers,
                )
            };
            let mut prepare_sound = |arena: &SourceArena, slot, sound_id, site| {
                let prepared = (|| -> std::result::Result<_, String> {
                    let audio = if slot == 0 {
                        // Source's centered sentinel bypasses entity,
                        // silence and listener reads entirely.
                        crate::prepare_event_sound_command(
                            Position::default(),
                            0,
                            Position::default(),
                            sound_id,
                            0,
                            0,
                            0,
                        )
                    } else {
                        let emitter = source_target::read(arena, targets, slot)?
                            .ok_or_else(|| format!("Hydra sound lost emitter slot{slot}"))?;
                        let listener = source_target::read(arena, targets, player_entity_index)?
                            .ok_or("Hydra sound lost the current local listener")?;
                        let yaw = listener.yaw.ok_or("Hydra listener yaw is unavailable")?;
                        // Source15/17/22/23 all have fixed pitch; their
                        // preparation does not consume RNG or action.
                        (emitter.control_flags & 0x80 == 0)
                            .then(|| {
                                crate::prepare_event_sound_command(
                                    listener.position,
                                    yaw,
                                    emitter.position,
                                    sound_id,
                                    0,
                                    emitter.source_id,
                                    0,
                                )
                            })
                            .flatten()
                    };
                    Ok((
                        FlightEvent::PrepareSound {
                            #[cfg(test)]
                            audio_site: match site {
                                creatures::creature_27::SoundSite::HeadRegrowth => {
                                    crate::MissionAudioSite::HydraHeadRegrowth
                                }
                                creatures::creature_27::SoundSite::AfterAttack => {
                                    crate::MissionAudioSite::HydraAfterAttack
                                }
                                creatures::creature_27::SoundSite::Projectile => {
                                    crate::MissionAudioSite::HydraProjectile
                                }
                                creatures::creature_27::SoundSite::Relocation => {
                                    crate::MissionAudioSite::HydraRelocation
                                }
                            },
                            entity_index: slot,
                            player_index: -1,
                            sound_id,
                        },
                        audio,
                    ))
                })();
                #[cfg(not(test))]
                let _ = site;
                match prepared {
                    Ok(sound) => sounds.push(sound),
                    Err(error) if sound_error.is_none() => sound_error = Some(error),
                    Err(_) => {}
                }
            };
            let shared = &mut live.shared_spells;
            let players = &mut live.core.players;
            let fire = &mut live.core.context.spell_fire;
            let mut feedback = |arena: &SourceArena, owner, family| {
                award_family_spell_experience(
                    arena,
                    shared,
                    players,
                    fire.as_mut(),
                    owner,
                    family,
                    1,
                );
            };
            creatures::creature_27::mc2::step_row(
                &mut live.arena,
                &mut live.core.runtime,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                targets,
                &mut feedback,
                source_slot,
                class3,
                families,
                creatures::creature_27::PROPERTIES.root_target_range,
                creatures::creature_27::PROPERTIES.root_target_half_angle,
                u16::from(live.source_setting_30.value()),
                &mut prepare_sound,
            )?
        };
        if let Some(error) = sound_error {
            return Err(error);
        }
        let sound_events_start = self.session.state.live.arena.events().len();
        for (sound_slot, sound) in outcome.sounds {
            self.session.state.live.arena.prepare_sound(
                sound_slot,
                sound_slot,
                -1,
                u16::from(sound),
            );
        }
        self.mark_economy_sounds_published_from(sound_events_start);
        for (event, audio) in sounds {
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_creature22(
        &mut self,
        pass: u8,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        let listener = (self.state.position, self.state.yaw);
        let empty_models = std::array::from_fn(|_| Vec::new());
        let (models, players) = if effect_lists.is_current(&self.session.state.live.arena) {
            (pass_start_class5_model_slots, pass_start_class3_slots)
        } else {
            (&empty_models, &[][..])
        };
        let outcome = {
            let live = &mut self.session.state.live;
            let mut context = creatures::creature_22::mc2::Context {
                arena: &mut live.arena,
                runtime: &mut live.core.runtime,
                terrain: &mut live.terrain,
                particles: &self.session.definition.presentation.particles,
                players: &live.core.players,
                families: models,
                class3: players,
                outcome: Default::default(),
                error: None,
            };
            creatures::creature_22::mc2::step(&mut context, source_slot)?;
            context.finish()?
        };
        for sound in outcome.sounds {
            let sound_id = match sound.sample {
                4 | 48 => u16::from(sound.sample),
                other => return Err(format!("model22 emitted unsupported source sound {other}")),
            };
            self.session
                .state
                .live
                .arena
                .prepare_sound(source_slot, sound.slot, -1, sound_id);
            self.mark_last_economy_sound_published();
            // Source26F10/26D20 name the current player for sound4;
            // 272C0 names the actor after movement for sound48. Freeze
            // their exact call-time packet before a later allocation
            // can replace that address. Both sounds have fixed pitch,
            // so PrepareEventSound consumes no RNG or action value.
            let audio = (sound.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        listener.0,
                        listener.1,
                        sound.position,
                        sound_id,
                        0,
                        sound.source_id,
                        0,
                    )
                })
                .flatten();
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: if sound.sample == 4 {
                    crate::MissionAudioSite::Creature22Ownership
                } else {
                    crate::MissionAudioSite::Creature22Oscillation
                },
                entity_index: sound.slot,
                player_index: -1,
                sound_id,
            };
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
        }
        for (owner, family) in outcome.feedback {
            award_source_spell_experience(&mut self.session.state.live, owner, family, 1);
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_imported_creature(
        &mut self,
        pass: u8,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
        player_entity_index: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        #[cfg(test)]
        let credit_source =
            creatures::creature_18::mc2::kill_credit_trace_enabled().then(|| SourceEntityHandle {
                source_slot,
                generation: self.session.state.live.arena.slot_generation(source_slot),
            });
        #[cfg(test)]
        let _contact_trace =
            matches!(
                visit.handler,
                ExistingHandler::Creature17
                    | ExistingHandler::Spider
                    | ExistingHandler::Creature24
                    | ExistingHandler::Creature28
            )
            .then(|| {
                ActorContactTrace(CURRENT_ACTOR_CONTACT_SOURCE.with(|source| {
                    source.replace(self.session.state.live.arena.handle(source_slot))
                }))
            });
        if visit.handler == ExistingHandler::Creature17
            && let Some(sound_id) = creatures::creature_17::mc2::prepare_callback_sound(
                &mut self.session.state.live.arena,
                source_slot,
            )
        {
            self.mark_last_economy_sound_published();
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::ManticorePursuit,
                entity_index: source_slot,
                player_index: -1,
                sound_id,
            });
            self.append_new_economy_events(pass, source_slot);
        }
        // Source25E40 prepares sound32 after its non-null target
        // check, before attack movement, damage or NewEvent can
        // change the emitter's current pose or fixed-address occupant.
        if visit.handler == ExistingHandler::Spider
            && let Some(sound) = creatures::spider::mc2::prepare_callback_sound(
                &self.session.state.live.arena,
                source_slot,
            )?
        {
            let sound_id = creatures::spider::mc2::CALLBACK_SOUND;
            let live = &self.session.state.live;
            let audio = (sound.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        live.core.state.position,
                        live.core.state.yaw,
                        sound.position,
                        sound_id,
                        0,
                        sound.source_id,
                        0,
                    )
                })
                .flatten();
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::SpiderAttack,
                entity_index: sound.slot,
                player_index: -1,
                sound_id,
            };
            self.session
                .state
                .live
                .arena
                .prepare_sound(source_slot, sound.slot, -1, sound_id);
            self.mark_last_economy_sound_published();
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
            self.append_new_economy_events(pass, source_slot);
        }
        // Source28C60 prepares sound37 before pursuit can move,
        // change action or allocate. Publish the queued call while
        // its current source pose still belongs to that boundary.
        if visit.handler == ExistingHandler::Cymmerian
            && creatures::creature_25::mc2::prepare_callback_sound(
                &mut self.session.state.live.arena,
                source_slot,
            )
        {
            self.mark_last_economy_sound_published();
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::CymmerianPursuit,
                entity_index: source_slot,
                player_index: -1,
                sound_id: 37,
            });
            self.append_new_economy_events(pass, source_slot);
        }
        // Source28570 prepares sound7 before sub1C310 can consume
        // damage, move or resolve its current target.
        if visit.handler == ExistingHandler::Creature24
            && let Some(sound) = creatures::creature_24::mc2::prepare_callback_sound(
                &self.session.state.live.arena,
                source_slot,
            )?
        {
            let sound_id = creatures::creature_24::mc2::CALLBACK_SOUND;
            let live = &self.session.state.live;
            // Sound7 uses fixed pitch and flags0, without reading
            // the source action or consuming the RNG stream.
            let audio = (sound.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        live.core.state.position,
                        live.core.state.yaw,
                        sound.position,
                        sound_id,
                        0,
                        sound.source_id,
                        0,
                    )
                })
                .flatten();
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::Creature24Attack,
                entity_index: sound.slot,
                player_index: -1,
                sound_id,
            };
            self.session
                .state
                .live
                .arena
                .prepare_sound(source_slot, sound.slot, -1, sound_id);
            self.mark_last_economy_sound_published();
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
            self.append_new_economy_events(pass, source_slot);
        }
        // Source28FF0 prepares62 at entry, including a visit that
        // consumes fatal damage before it can move or drain mana.
        if visit.handler == ExistingHandler::Creature26
            && let Some(sound) = creatures::creature_26::mc2::prepare_callback_sound(
                &self.session.state.live.arena,
                source_slot,
            )?
        {
            let sound_id = creatures::creature_26::mc2::CALLBACK_SOUND;
            let live = &self.session.state.live;
            // Sound62 has fixed pitch and flags0. Freeze its physical
            // source pose and silence bit without spending source RNG.
            let audio = (sound.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        live.core.state.position,
                        live.core.state.yaw,
                        sound.position,
                        sound_id,
                        0,
                        sound.source_id,
                        0,
                    )
                })
                .flatten();
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::Creature26Drain,
                entity_index: sound.slot,
                player_index: -1,
                sound_id,
            };
            self.session
                .state
                .live
                .arena
                .prepare_sound(source_slot, sound.slot, -1, sound_id);
            self.mark_last_economy_sound_published();
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
            self.append_new_economy_events(pass, source_slot);
        }
        // Source27E00/27C10 prepare sound59 before movement, target
        // reads or NewEvent. Publish that call-time packet here so
        // later work cannot replace its source pose or identity.
        if visit.handler == ExistingHandler::Creature23
            && let Some(sound) = creatures::creature_23::mc2::prepare_callback_sound(
                &self.session.state.live.arena,
                source_slot,
            )?
        {
            let sound_id = creatures::creature_23::mc2::CALLBACK_SOUND;
            let live = &self.session.state.live;
            // Sound59 has fixed pitch and flags0; PrepareEventSound
            // does not consume an action-dependent or RNG value.
            let audio = (sound.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        live.core.state.position,
                        live.core.state.yaw,
                        sound.position,
                        sound_id,
                        0,
                        sound.source_id,
                        0,
                    )
                })
                .flatten();
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: if live.arena.entities[usize::from(source_slot)].action == 186 {
                    crate::MissionAudioSite::Creature23Attack
                } else {
                    crate::MissionAudioSite::Creature23ManaPursuit
                },
                entity_index: sound.slot,
                player_index: -1,
                sound_id,
            };
            self.session
                .state
                .live
                .arena
                .prepare_sound(source_slot, sound.slot, -1, sound_id);
            self.mark_last_economy_sound_published();
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
            self.append_new_economy_events(pass, source_slot);
        }
        let empty_models = std::array::from_fn(|_| Vec::new());
        let (models, players) = if effect_lists.is_current(&self.session.state.live.arena) {
            (pass_start_class5_model_slots, pass_start_class3_slots)
        } else {
            (&empty_models, &[][..])
        };
        let mut model21_audio = None;
        let mut model28_audio = None;
        let model28_listener = (self.state.position, self.state.yaw);
        let (melee, kill_credit, feedback, sound, music_target) = {
            let live = &mut self.session.state.live;
            if visit.handler == ExistingHandler::Creature18 {
                let targets = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                let outcome = creatures::creature_18::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                    targets,
                )?;
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (None, outcome.kill_credit, outcome.feedback, None, None)
            } else if visit.handler == ExistingHandler::Creature21 {
                let targets = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                let outcome = creatures::creature_21::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                    targets,
                )?;
                model21_audio = outcome.sound_position.zip(outcome.sound_identity);
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (
                    None,
                    outcome.kill_credit,
                    outcome.feedback,
                    outcome.sound,
                    outcome.target_music,
                )
            } else if visit.handler == ExistingHandler::Creature28 {
                let targets = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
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
                let policy = self.session.definition.ground_properties_for_source(&live.arena, source_slot);
                let outcome = creatures::creature_28::mc2::step_row(
                    &mut live.arena,
                    &live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    targets,
                    &live.source_animations,
                    Some(&mut animation_action),
                    source_slot,
                    players,
                    models,
                    policy,
                )?;
                model28_audio = outcome.sound.zip(outcome.sound_origin);
                for (owner, family) in outcome.feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                let melee = outcome.melee.map(|hit| {
                    (
                        hit.target_slot,
                        i32::from(hit.damage),
                        hit.attacker_source_id,
                    )
                });
                (melee, outcome.kill_credit, None, outcome.sound, None)
            } else if visit.handler == ExistingHandler::Cymmerian {
                let targets = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                let outcome = creatures::creature_25::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.source_player_result,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                    targets,
                )?;
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (None, outcome.kill_credit, outcome.feedback, None, None)
            } else if visit.handler == ExistingHandler::Creature26 {
                let targets = source_target::Context {
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                #[cfg(test)]
                let internal_credit_before = credit_source.map(|source| {
                    (
                        source,
                        live.arena.authored_bee_kill_census(player_entity_index),
                    )
                });
                let outcome = creatures::creature_26::mc2::step_row(
                    &mut live.arena,
                    &mut live.shared_spells,
                    &live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    targets,
                    source_slot,
                    players,
                    models,
                )?;
                #[cfg(test)]
                if let Some((source, before_count)) = internal_credit_before {
                    let after_count = live.arena.authored_bee_kill_census(player_entity_index);
                    if after_count != before_count {
                        creatures::creature_18::mc2::record_kill_credit_receipt(
                            creatures::creature_18::mc2::SentinelKillCreditReceipt {
                                source,
                                killer: player_entity_index,
                                before_count,
                                after_count,
                            },
                        );
                    }
                }
                if let Some(victim) = outcome.committed_theft_victim
                    && live.arena.handle(victim.source_slot) == Some(victim)
                    && let Some(victim_row) = live
                        .arena
                        .entities
                        .get(usize::from(victim.source_slot))
                        .filter(|row| {
                            row.active
                                && row.index == victim.source_slot
                                && row.class == 3
                                && row.model == 0
                        })
                {
                    if let Some(source_player) =
                        creatures::creature_26::mc2::player_state(victim_row, &live.shared_spells)
                        && let Some(player) = live
                            .core
                            .players
                            .iter_mut()
                            .find(|player| player.slot == source_player.slot)
                    {
                        player.sync_spell_acquisition_from(source_player);
                    }
                }
                live.shared_spells
                    .sync_typed_spell_parent_caches_from_player_entity();
                if let Some(fire) = live.core.context.spell_fire.as_mut()
                    && fire.caster.entity_index == live.shared_spells.player_entity.index
                {
                    fire.caster.mana = live.shared_spells.player_mana;
                }
                let handles: Vec<_> = live
                    .rival_wizards
                    .iter()
                    .map(|(handle, _)| handle)
                    .collect();
                for handle in handles {
                    if live.arena.handle(handle.source_slot) == Some(handle)
                        && let Some(row) =
                            live.arena.entities.get(usize::from(handle.source_slot))
                        && let Some(dispatcher) = live.rival_wizards.get_mut(handle)
                    {
                        dispatcher.sync_spell_target_resources(row);
                    }
                }
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (None, None, outcome.feedback, outcome.sound, None)
            } else if visit.handler == ExistingHandler::Creature23 {
                let mana_slots = effect_lists
                    .mana_chain()
                    .current_slots(&live.arena, &live.arena.entities);
                let targets = source_target::Context {
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::default()
                };
                let mut player_feedback = source_target::Creature23PlayerFeedback {
                    shared: &mut live.shared_spells,
                    core_players: &mut live.core.players,
                    fire: live.core.context.spell_fire.as_mut(),
                    local_state: &mut live.core.state,
                    domains: Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_collision_shapes(self.session.definition.collision_shapes()),
                    ),
                };
                let outcome = creatures::creature_23::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    targets,
                    &mut player_feedback,
                    source_slot,
                    players,
                    models,
                    &mana_slots,
                )?;
                (None, outcome.kill_credit, None, None, None)
            } else if visit.handler == ExistingHandler::Creature17 {
                #[cfg(test)]
                let trace_before = CREATURE17_TRACE.with(|trace| {
                    trace.borrow().as_ref().and_then(|_| {
                        let source = live.arena.handle(source_slot)?;
                        let before = creatures::creature_17::mc2::load(
                            &live.arena.entities[usize::from(source_slot)],
                            source.generation,
                        );
                        let entry_writer = area_damage::current_actor_mailbox_writer(
                            source,
                            (before.pending_damage, before.pending_attacker),
                        );
                        Some((source, before, entry_writer))
                    })
                });
                let targets = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                let outcome = creatures::creature_17::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                    targets,
                )?;
                #[cfg(test)]
                if let Some((source, before, entry_writer)) = trace_before {
                    let after = (live.arena.handle(source_slot) == Some(source)
                        && (
                            live.arena.entities[usize::from(source_slot)].class,
                            live.arena.entities[usize::from(source_slot)].model,
                        ) == (5, 17))
                        .then(|| {
                            creatures::creature_17::mc2::load(
                                &live.arena.entities[usize::from(source_slot)],
                                source.generation,
                            )
                        });
                    let melee = outcome.melee.and_then(|(target, damage, attacker)| {
                        live.arena
                            .handle(target)
                            .map(|target| (target, damage, attacker))
                    });
                    let projectile = outcome.projectile_slot.and_then(|slot| {
                        live.arena.handle(slot).map(|handle| {
                            (handle, live.arena.entities[usize::from(slot)].clone())
                        })
                    });
                    CREATURE17_TRACE.with(|trace| {
                        if let Some(trace) = trace.borrow_mut().as_mut()
                            && trace.callbacks.len() < 64
                        {
                            trace.callbacks.push(Creature17CallbackReceipt {
                                source,
                                before,
                                entry_writer,
                                after,
                                melee,
                                projectile,
                            });
                        }
                    });
                }
                for (owner, family) in outcome.feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (
                    outcome.melee,
                    outcome.kill_credit,
                    None,
                    outcome.sound,
                    None,
                )
            } else if visit.handler == ExistingHandler::Wyvern {
                let outcome = creatures::creature_16::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                )?;
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (
                    None,
                    outcome.kill_credit,
                    outcome.feedback,
                    outcome.sound,
                    outcome.target_music,
                )
            } else if visit.handler == ExistingHandler::Spider {
                let policy = self.session.definition.ground_properties_for_source(&live.arena, source_slot);
                let targets = source_target::Context {
                    participant_flights: &live.core.participant_flights,
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::default()
                };
                let mut player_feedback = source_target::Creature23PlayerFeedback {
                    shared: &mut live.shared_spells,
                    core_players: &mut live.core.players,
                    fire: live.core.context.spell_fire.as_mut(),
                    local_state: &mut live.core.state,
                    domains: Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_collision_shapes(self.session.definition.collision_shapes()),
                    ),
                };
                let outcome = creatures::spider::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                    policy,
                    targets,
                    &mut player_feedback,
                )?;
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (
                    outcome.melee,
                    outcome.kill_credit,
                    outcome.feedback,
                    outcome.sound,
                    // The current target's A4 music write already
                    // happened synchronously after web NewEvent.
                    None,
                )
            } else {
                let policy = self.session.definition.ground_properties_for_source(&live.arena, source_slot);
                let outcome = creatures::creature_24::mc2::step_row(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    players,
                    models,
                    policy,
                )?;
                if let Some((owner, family)) = outcome.earlier_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                (
                    outcome.melee,
                    outcome.kill_credit,
                    outcome.feedback,
                    None,
                    None,
                )
            }
        };
        if music_target == Some(player_entity_index) {
            self.state.music_countdown = 100;
        }
        if let Some((sound, origin)) = model28_audio {
            // sub_2B260's state3 sound is reached only after damage
            // and form selection. Freeze that source-time packet;
            // the following actor movement cannot move its emitter.
            let sound_id = u16::from(sound);
            let audio = (origin.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        model28_listener.0,
                        model28_listener.1,
                        origin.position,
                        sound_id,
                        0,
                        origin.source_id,
                        origin.action,
                    )
                })
                .flatten();
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::Creature28Attack,
                entity_index: source_slot,
                player_index: -1,
                sound_id,
            };
            self.session
                .state
                .live
                .arena
                .prepare_sound(source_slot, source_slot, -1, sound_id);
            self.mark_last_economy_sound_published();
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
            self.append_new_economy_events(pass, source_slot);
        }
        if let Some((target, damage, attacker)) = melee {
            if target == player_entity_index {
                self.queue_player_contact_damage(damage, attacker);
            } else {
                let live = &mut self.session.state.live;
                let teams = live.core.coop_teams();
                area_damage::contact(
                    &mut live.arena,
                    Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_coop_teams(teams),
                    ),
                    target,
                    damage as u16,
                    attacker,
                )?;
            }
        }
        if let Some(killer) = kill_credit {
            #[cfg(test)]
            let credit_before = credit_source.map(|source| {
                (
                    source,
                    self.session
                        .state
                        .live
                        .arena
                        .authored_bee_kill_census(killer),
                )
            });
            self.session
                .state
                .live
                .arena
                .record_authored_creature_kill(killer);
            #[cfg(test)]
            if let Some((source, before_count)) = credit_before {
                creatures::creature_18::mc2::record_kill_credit_receipt(
                    creatures::creature_18::mc2::SentinelKillCreditReceipt {
                        source,
                        killer,
                        before_count,
                        after_count: self
                            .session
                            .state
                            .live
                            .arena
                            .authored_bee_kill_census(killer),
                    },
                );
            }
        }
        if let Some((owner, family)) = feedback {
            award_source_spell_experience(&mut self.session.state.live, owner, family, 1);
        }
        if let Some(sound) = sound.filter(|_| {
            !matches!(
                visit.handler,
                ExistingHandler::Creature17
                    | ExistingHandler::Spider
                    | ExistingHandler::Creature26
                    | ExistingHandler::Creature28
            )
        }) {
            self.session.state.live.arena.prepare_sound(
                source_slot,
                source_slot,
                -1,
                u16::from(sound),
            );
            if visit.handler == ExistingHandler::Creature21
                && let Some((position, (source_id, action, flags))) = model21_audio
            {
                self.mark_last_economy_sound_published();
                // Source42 is prepared at jump state9, before the
                // vertical/water tail can change the source address.
                // The emitter's actual identity and silence flags
                // were captured at that same source sound boundary.
                let event = FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::Model21Jump,
                    entity_index: source_slot,
                    player_index: -1,
                    sound_id: u16::from(sound),
                };
                self.flush_shared_effects();
                let audio = (flags & 0x80 == 0)
                    .then(|| {
                        crate::prepare_event_sound_command(
                            self.state.position,
                            self.state.yaw,
                            position,
                            u16::from(sound),
                            self.session.state.live.arena.global_rng,
                            source_id,
                            action,
                        )
                    })
                    .flatten();
                let turn = self.session.state.live.core.runtime.global_turn;
                self.effect_journal_mut()
                    .append_prepared_flight(turn, event, audio);
                Vec::push(&mut self.session.state.live.shared_spells.events, event);
            } else if visit.handler == ExistingHandler::Wyvern {
                self.mark_last_economy_sound_published();
                // sub24510 prepares sound39 after movement and its
                // projectile constructor, before the common phase tail.
                // The economy receipt alone is a dispatch event; freeze
                // the actual positional command for the native client.
                self.push_flight_effect(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::WyvernAttack,
                    entity_index: source_slot,
                    player_index: -1,
                    sound_id: u16::from(sound),
                });
            }
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_dragon(
        &mut self,
        pass: u8,
        source_slot: u16,
        goat_players: &[GoatPlayerTarget],
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let action = self
            .session
            .state
            .live
            .arena
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .map(|source| source.action)
            .ok_or_else(|| format!("Dragon source slot {source_slot} is absent"))?;
        if action == crate::native_world::creatures::dragon::DRAGON_STAGE_ACTION {
            let projectiles = self.current_dragon_projectile_threats();
            let live = &mut self.session.state.live;
            let targets = source_target::Context {
                spells: Some(&live.shared_spells),
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
                collision_shapes: self.session.definition.collision_shapes(),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            let stage_mode = live
                .arena
                .objects
                .authored_dragons()
                .iter()
                .find(|state| state.source_entity_index == source_slot)
                .map(|state| state.stage_var2)
                .ok_or_else(|| format!("Dragon {source_slot} lost its stage state"))?;
            let retained = if stage_mode == 14 {
                let outcome = crate::native_world::creatures::dragon::step_alliance_stage_slot(
                    &mut live.arena,
                    source_slot,
                    &pass_start_class5_model_slots[0],
                    &projectiles,
                    &mut live.terrain,
                    targets,
                )?;
                for (owner, family) in outcome.spell_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                outcome.retained_for_epilogue
            } else if matches!(stage_mode, 1 | 2 | 6) {
                let outcome = crate::native_world::creatures::dragon::step_authored_stage_in_arena(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    source_slot,
                    goat_players,
                    &pass_start_class5_model_slots[0],
                    &projectiles,
                    targets,
                )?;
                for (owner, family) in outcome.spell_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                outcome.retained_for_epilogue
            } else {
                let outcome = crate::native_world::creatures::dragon::step_boss_stage_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    source_slot,
                    goat_players,
                    pass_start_class3_slots,
                    &pass_start_class5_model_slots
                        [usize::from(crate::native_world::creatures::dragon::DRAGON_MODEL)],
                    &projectiles,
                    targets,
                )?;
                if let Some((owner, family)) = outcome.spell_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                outcome.retained_for_epilogue
            };
            self.append_new_economy_events(pass, source_slot);
            if retained {
                self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                    pass,
                    source_slot,
                    kind: ArenaObjectKind::AuthoredClass5,
                });
            }
            return Ok(());
        }
        let frozen_model0_slots =
            &pass_start_class5_model_slots[usize::from(crate::native_world::creatures::dragon::DRAGON_MODEL)];
        let lifecycle = {
            let live = &mut self.session.state.live;
            crate::native_world::creatures::dragon::step_lifecycle_in_arena(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
            )?
        };
        if lifecycle.handled {
            if let Some(killer_entity_index) = lifecycle.pre_kill_credit {
                let qualifying_killer = killer_entity_index != source_slot
                    && self
                        .session
                        .state
                        .live
                        .arena
                        .entities
                        .iter()
                        .any(|entity| {
                            entity.index == killer_entity_index
                                && entity.active
                                && entity.life >= 0
                                && entity.class == 3
                                && entity.model == 0
                                && !entity.drawing_disabled()
                        });
                if qualifying_killer {
                    let _ = self
                        .session
                        .state
                        .live
                        .arena
                        .record_authored_creature_kill(killer_entity_index);
                }
            }
            self.append_new_economy_events(pass, source_slot);
            if lifecycle.retained_for_epilogue {
                self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                    pass,
                    source_slot,
                    kind: ArenaObjectKind::AuthoredClass5,
                });
            }
            return Ok(());
        }
        // sub_1F0C0 searches live map chains, so resolve current
        // projectile carriers here rather than at the pass prefix.
        let projectiles = self.current_dragon_projectile_threats();
        let terrain = &self.session.state.live.terrain;
        let live = match action {
            crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION => self
                .session
                .state
                .live
                .arena
                .step_authored_dragon_roam_slot(
                    source_slot,
                    goat_players,
                    frozen_model0_slots,
                    terrain,
                    &projectiles,
                )?,
            crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION => {
                let step = {
                    let live = &mut self.session.state.live;
                    let targets = source_target::Context {
                        spells: Some(&live.shared_spells),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((
                            live.core.state.entity_index,
                            live.core.state.position,
                            live.player_life,
                        )),
                        player_orientation: Some((
                            live.core.state.yaw,
                            live.core.state.roll_accumulator,
                        )),
                        collision_shapes: self.session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    crate::native_world::creatures::dragon::step_attack_in_arena(
                        &mut live.arena,
                        &mut live.terrain,
                        source_slot,
                        frozen_model0_slots,
                        targets,
                    )?
                };
                if let Some(launch) = step.fireball {
                    let sound = {
                        let live = &mut self.session.state.live;
                        let targets = source_target::Context {
                            spells: Some(&live.shared_spells),
                            map_type: Some(live.terrain.map_type()),
                            player: Some((
                                live.core.state.entity_index,
                                live.core.state.position,
                                live.player_life,
                            )),
                            player_orientation: Some((
                                live.core.state.yaw,
                                live.core.state.roll_accumulator,
                            )),
                            collision_shapes: self.session.definition.collision_shapes(),
                            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                        };
                        crate::native_world::creatures::dragon::produce_attack_fireball(
                            &mut live.arena,
                            &mut live.terrain,
                            &self.session.definition.presentation.particles,
                            targets,
                            source_slot,
                            launch,
                        )?
                    };
                    if let Some(sound) = sound {
                        self.push_flight_effect(sound);
                    }
                }
                let threats = self.current_dragon_projectile_threats();
                let live = &mut self.session.state.live;
                crate::native_world::creatures::dragon::finish_attack_in_arena(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    &threats,
                )?
            }
            crate::native_world::creatures::dragon::DRAGON_LINK_ACTION => self
                .session
                .state
                .live
                .arena
                .step_authored_dragon_link_slot(
                    source_slot,
                    frozen_model0_slots,
                    terrain,
                    &projectiles,
                )?,
            _ => {
                return Err(format!(
                    "Dragon source slot {source_slot} reached unimplemented action {action}"
                ));
            }
        };
        if live {
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: ArenaObjectKind::AuthoredClass5,
            });
        }
        Ok(())
    }

    pub(super) fn step_dynamic_bee_creature(
        &mut self,
        pass: u8,
        source_slot: u16,
        settlement_memberships: Option<(&[Vec<u16>; 29], &[u16])>,
    ) -> bool {
        let fallback_models;
        let fallback_players;
        let (models, players) = if let Some(memberships) = settlement_memberships {
            memberships
        } else {
            fallback_models = self.session.state.live.arena.rebuilt_class5_model_slots();
            fallback_players = self
                .session
                .state
                .live
                .arena
                .entities
                .iter()
                .filter(|row| row.active && row.class == 3 && row.life >= 0)
                .map(|row| row.index)
                .collect::<Vec<_>>();
            (&fallback_models, fallback_players.as_slice())
        };
        let live = &mut self.session.state.live;
        let state = live.core.state;
        let local = Some((
            state.entity_index,
            state.position,
            state.yaw,
            state.roll_accumulator,
        ));
        let result = creatures::bee::mc2::step_in_arena(
            &mut live.arena,
            &live.core.runtime,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            models,
            players,
            local,
            Some(area_damage::ActorDomains::new(
                &mut live.goats,
                &mut live.ordinary,
            )),
        );
        let effects = match result {
            Ok(effects) => effects,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
        };
        if let Some(contact) = effects.contact {
            if contact.target == state.entity_index {
                self.queue_player_contact_damage(contact.damage, contact.attacker);
            } else {
                let live = &mut self.session.state.live;
                let teams = live.core.coop_teams();
                if let Err(message) = area_damage::contact(
                    &mut live.arena,
                    Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_coop_teams(teams),
                    ),
                    contact.target,
                    contact.damage as u16,
                    contact.attacker,
                ) {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    return false;
                }
            }
        }
        if let Some((owner, family)) = effects.experience_award {
            award_source_spell_experience(&mut self.session.state.live, owner, family, 1);
        }
        if let Some(sound) = effects.sound {
            let (tag, sound_id) = match sound {
                creatures::bee::BeeSound::Acquire(id) => {
                    (SourceAudioCallTag::BeeAction17Acquire, id)
                }
                creatures::bee::BeeSound::Contact(id) => {
                    (SourceAudioCallTag::BeeAction18Contact, id)
                }
            };
            mark_source_audio_call(tag);
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::BeeAttack,
                entity_index: source_slot,
                player_index: -1,
                sound_id,
            });
        }
        effects.callback_executed
    }

    pub(super) fn step_dynamic_authored_class5(
        &mut self,
        pass: u8,
        source_slot: u16,
        settlement_memberships: Option<(&[Vec<u16>; 29], &[u16])>,
        settlement_buildings: Option<&[u16]>,
    ) -> bool {
        let source = self
            .session
            .state
            .live
            .arena
            .authored_class5()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .copied();
        if source.is_some_and(|source| source.model == crate::native_world::creatures::archer::mc2::ARCHER_MODEL) {
            let models = self.session.state.live.arena.rebuilt_class5_model_slots();
            let players = self
                .session
                .state
                .live
                .arena
                .entities
                .iter()
                .filter(|row| row.active && row.class == 3 && row.life >= 0)
                .map(|row| row.index)
                .collect::<Vec<_>>();
            return match self.step_archer_source(source_slot, &models, &players) {
                Ok(live) => live,
                Err(message) => {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    false
                }
            };
        }
        if let Some(source) = source
            && source.model == crate::native_world::creatures::settlements::trader::TRADER_MODEL
            && matches!(source.action, 112..=119)
        {
            let Some(runtime) = self
                .session
                .state
                .live
                .arena
                .authored_class5_runtime()
                .iter()
                .find(|state| state.source_entity_index == source_slot)
                .copied()
            else {
                return false;
            };
            let target_index = if source.pending_word_0x62 != 0 {
                source.pending_word_0x62
            } else {
                source.word_0x96_150
            };
            let target = self.trader_target(target_index);
            let linked = self.trader_linked_rows(runtime.linked_head);
            let buildings = self.trader_building_candidates(settlement_buildings);
            let fallback_models;
            let fallback_players;
            let (models, players) = if let Some(memberships) = settlement_memberships {
                memberships
            } else {
                fallback_models = self.session.state.live.arena.rebuilt_class5_model_slots();
                fallback_players = self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .iter()
                    .filter(|row| row.active && row.class == 3 && row.life >= 0)
                    .map(|row| row.index)
                    .collect::<Vec<_>>();
                (&fallback_models, fallback_players.as_slice())
            };
            let live = &mut self.session.state.live;
            let step = live.arena.step_authored_trader_slot(
                source_slot,
                target,
                runtime.pending_damage,
                runtime.linked_head,
                &linked,
                &buildings,
                &mut live.terrain,
                &mut live.core.runtime,
                models,
                players,
                &self.session.definition.presentation.particles,
                &mut live.ordinary.villagers,
            );
            let step = match step {
                Ok(Some(step)) => step,
                Ok(None) => return false,
                Err(message) => {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    return false;
                }
            };
            for (owner, family) in &step.effects.spell_awards {
                award_source_spell_experience(&mut self.session.state.live, *owner, *family, 1);
            }
            if let Some(target) = step.target {
                self.apply_trader_target(target);
            }
            if let Some(entity_index) = step.effects.player_feedback_entity {
                if self.lockstep_tick.is_some()
                    && self.human_slot_for_entity(entity_index).is_some()
                {
                    creatures::archer::mc2::set_player_alert_ticks(
                        &mut self.session.state.live.arena,
                        entity_index,
                    );
                }
                if let Some(handle) = self.session.state.live.arena.handle(entity_index)
                    && let Some(dispatcher) =
                        self.session.state.live.rival_wizards.get_mut(handle)
                {
                    let _ = dispatcher.apply_class5_player_feedback(entity_index);
                }
            }
            return step.map_synced;
        }
        let target = source.and_then(|source| {
            if source.model == 3 && source.action == 25 {
                return self.model3_class3_target(&source);
            }
            let target_index = if source.pending_word_0x62 != 0 && source.byte_0x3b != 0 {
                source.pending_word_0x62
            } else {
                source.word_0x96_150
            };
            (target_index != 0)
                .then(|| {
                    self.session
                        .state
                        .live
                        .arena
                        .entities
                        .get(usize::from(target_index))
                        .cloned()
                })
                .flatten()
        });
        if source.is_some_and(|source| {
            source.model == 3 && matches!(source.action, 25 | 26 | 27 | 28 | 29)
        }) {
            let pre_kill_credit = source
                .filter(|source| source.action == 28)
                .map(|source| source.word_0x24)
                .filter(|killer| *killer != 0);
            let event_start = self.session.state.live.arena.events.len();
            let hit_target = source
                .filter(|source| source.action == 26)
                .and_then(|_| target.as_ref().map(|target| target.index));
            let terrain = &self.session.state.live.terrain;
            let live = self
                .session
                .state
                .live
                .arena
                .step_authored_class5_model3_slot_with_target(source_slot, target, terrain);
            let entered_kill = self
                .session
                .state
                .live
                .arena
                .authored_class5()
                .iter()
                .any(|source| source.source_entity_index == source_slot && source.action == 29);
            if entered_kill && let Some(killer_entity_index) = pre_kill_credit {
                let qualifying_killer =
                    self.session
                        .state
                        .live
                        .arena
                        .entities
                        .iter()
                        .any(|entity| {
                            entity.index == killer_entity_index
                                && entity.class == 3
                                && entity.model == 0
                                && entity.source_id != source_slot
                        });
                if qualifying_killer {
                    let _ = self
                        .session
                        .state
                        .live
                        .arena
                        .record_authored_creature_kill(killer_entity_index);
                }
            }
            let hit = self.session.state.live.arena.events[event_start..]
                .iter()
                .any(|event| {
                    matches!(
                        event,
                        EconomyEvent::AuthoredClass5Model3Sound {
                            source_entity_index,
                            sound_id: 8,
                        } if *source_entity_index == source_slot
                    )
                });
            if hit {
                if let Some(target_index) = hit_target {
                    let _ = WorldObjectState::apply_creature_fireball_target_feedback(
                        &mut self.session.state.live.arena.entities,
                        target_index,
                    );
                }
            }
            return live;
        }
        let terrain = &self.session.state.live.terrain;
        self.session
            .state
            .live
            .arena
            .step_authored_class5_slot_with_target(source_slot, target, terrain)
    }
}
