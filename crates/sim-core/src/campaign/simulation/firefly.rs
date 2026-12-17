use super::award_source_spell_experience;
#[cfg(test)]
use super::test_trace::{
    ActorContactTrace, CURRENT_ACTOR_CONTACT_SOURCE, FIREFLY_ATTACK_TRACE,
    FireflyFireballLaunchReceipt,
};
use crate::FlightEvent;
use crate::native_world::{
    FireballProjectileOrigin, GoatPlayerTarget, ArenaObjectKind, WorldObjectState,
    Mc2DispatchEvent, Mc2Simulation, SourceAudioCallTag, area_damage, guided_projectile,
    mark_source_audio_call, source_target,
};

impl Mc2Simulation {
    #[cfg(test)]
    pub(crate) fn visit_firefly_for_test(
        &mut self,
        pass: u8,
        source_slot: u16,
        goat_players: &[GoatPlayerTarget],
        model_slots: &[Vec<u16>; 29],
        class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        self.visit_firefly(pass, source_slot, goat_players, model_slots, class3_slots)
    }

    pub(super) fn visit_firefly(
        &mut self,
        pass: u8,
        source_slot: u16,
        goat_players: &[GoatPlayerTarget],
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let (action, target_entity_index) = self
            .session
            .state
            .live
            .arena
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .map(|source| (source.action, source.word_0x96_150))
            .ok_or_else(|| format!("Firefly source slot {source_slot} is absent"))?;
        let lifecycle = {
            let live = &mut self.session.state.live;
            crate::native_world::creatures::firefly::step_lifecycle_in_arena(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                goat_players,
            )?
        };
        if lifecycle.handled {
            if let Some(mode) = lifecycle.post_stage_scan {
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
                crate::native_world::creatures::firefly::finish_stage_hit_in_arena(
                    &mut live.arena,
                    &live.core.runtime,
                    source_slot,
                    mode,
                    pass_start_class3_slots,
                    targets,
                )?;
            }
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
        if action == crate::native_world::creatures::firefly::FIREFLY_STAGE_ACTION
            && self
                .session
                .state
                .live
                .arena
                .objects
                .authored_fireflies()
                .iter()
                .any(|state| {
                    state.source_entity_index == source_slot
                        && matches!(state.stage_var2, 13 | 14 | 16 | 17)
                })
        {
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
            let alliance = live
                .arena
                .objects
                .authored_fireflies()
                .iter()
                .any(|state| state.source_entity_index == source_slot && state.stage_var2 == 14);
            let retained = if alliance {
                let outcome = crate::native_world::creatures::firefly::step_alliance_stage_slot(
                    &mut live.arena,
                    source_slot,
                    &pass_start_class5_model_slots
                        [usize::from(crate::native_world::creatures::firefly::FIREFLY_MODEL)],
                    &mut live.terrain,
                    targets,
                )?;
                for (owner, family) in outcome.spell_feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                outcome.retained_for_epilogue
            } else {
                let outcome = crate::native_world::creatures::firefly::step_summoned_stage_slot(
                    &mut live.arena,
                    source_slot,
                    goat_players,
                    pass_start_class3_slots,
                    &pass_start_class5_model_slots
                        [usize::from(crate::native_world::creatures::firefly::FIREFLY_MODEL)],
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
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
        let frozen_model19_slots =
            &pass_start_class5_model_slots[usize::from(crate::native_world::creatures::firefly::FIREFLY_MODEL)];
        let live = match action {
            crate::native_world::creatures::firefly::FIREFLY_STAGE_ACTION
                if self
                    .session
                    .state
                    .live
                    .arena
                    .objects
                    .authored_fireflies()
                    .iter()
                    .any(|state| {
                        state.source_entity_index == source_slot
                            && matches!(state.stage_var2, 3..=9)
                    }) =>
            {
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
                crate::native_world::creatures::firefly::step_actor_stage_in_arena(
                    &mut live.arena,
                    &live.core.runtime,
                    &mut live.terrain,
                    source_slot,
                    pass_start_class5_model_slots,
                    targets,
                )?
            }
            crate::native_world::creatures::firefly::FIREFLY_IDLE_ACTION => {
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
                crate::native_world::creatures::firefly::step_idle_in_arena(
                    &mut live.arena,
                    &live.terrain,
                    source_slot,
                    frozen_model19_slots,
                    targets,
                )?
            }
            crate::native_world::creatures::firefly::FIREFLY_STAGE_ACTION => {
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
                crate::native_world::creatures::firefly::step_stage_in_arena(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    frozen_model19_slots,
                    pass_start_class3_slots,
                    targets,
                )?
            }
            crate::native_world::creatures::firefly::FIREFLY_ROAM_ACTION => {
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
                crate::native_world::creatures::firefly::step_roam_in_arena(
                    &mut live.arena,
                    &live.terrain,
                    source_slot,
                    frozen_model19_slots,
                    pass_start_class3_slots,
                    targets,
                )?
            }
            crate::native_world::creatures::firefly::FIREFLY_LINKED_ACTION => {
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
                crate::native_world::creatures::firefly::step_linked_in_arena(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    frozen_model19_slots,
                    targets,
                )?
            }
            crate::native_world::creatures::firefly::FIREFLY_ATTACK_ACTION => {
                #[cfg(test)]
                let trace_producer = FIREFLY_ATTACK_TRACE.with(|trace| {
                    trace
                        .borrow()
                        .as_ref()
                        .and_then(|_| self.session.state.live.arena.handle(source_slot))
                });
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
                    crate::native_world::creatures::firefly::step_charge_in_arena(
                        &mut live.arena,
                        &mut live.terrain,
                        source_slot,
                        frozen_model19_slots,
                        targets,
                    )?
                };
                if let Some(sound_id) = step.sound_id {
                    mark_source_audio_call(SourceAudioCallTag::FireflyChargeAction154);
                    self.push_flight_effect(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::FireflyCharge,
                        entity_index: source_slot,
                        player_index: -1,
                        sound_id,
                    });
                }
                if let Some(launch) = step.fireball {
                    #[cfg(test)]
                    let trace_target = trace_producer.and_then(|_| {
                        self.session
                            .state
                            .live
                            .arena
                            .handle(launch.target_entity_index)
                    });
                    let live = &mut self.session.state.live;
                    let targets = source_target::Context {
                        spells: Some(&live.shared_spells),
                        player: Some((
                            live.core.state.entity_index,
                            live.core.state.position,
                            live.player_life,
                        )),
                        player_orientation: Some((
                            live.core.state.yaw,
                            live.core.state.roll_accumulator,
                        )),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    let spawned = guided_projectile::boss::construct_creature_fireball(
                        &mut live.arena,
                        &mut live.terrain,
                        &self.session.definition.presentation.particles,
                        targets,
                        source_slot,
                        launch.target_entity_index,
                        FireballProjectileOrigin::Firefly,
                        launch.payload,
                    )?;
                    if spawned.is_some() {
                        #[cfg(test)]
                        if let (Some(producer), Some(slot)) = (trace_producer, spawned) {
                            FIREFLY_ATTACK_TRACE.with(|trace| {
                                if let Some(trace) = trace.borrow_mut().as_mut()
                                    && trace.launches.len() < 64
                                    && let Some(projectile) =
                                        live.arena.fireball_projectiles.iter().find(|row| {
                                            row.active && row.source_entity_index == slot
                                        })
                                    && let Some(handle) = live.arena.handle(slot)
                                {
                                    trace.launches.push(FireflyFireballLaunchReceipt {
                                        producer,
                                        target: trace_target,
                                        projectile: handle,
                                        owner: projectile.owner_entity_index,
                                        payload: projectile.payload,
                                        selector: (
                                            projectile.source_class,
                                            projectile.source_model,
                                        ),
                                        bound_target: projectile.target_source_entity_index,
                                        origin: projectile.origin,
                                    });
                                }
                            });
                        }
                        if source_target::read(&live.arena, targets, launch.target_entity_index)?
                            .is_some_and(|target| (target.class, target.model) == (3, 0))
                        {
                            let _ = WorldObjectState::apply_creature_fireball_target_feedback(
                                &mut live.arena.entities,
                                launch.target_entity_index,
                            );
                        }
                    }
                }
                if let Some(contact) = step.contact {
                    let local_player = self.session.state.live.core.state.entity_index;
                    let attacker_id = self
                        .session
                        .state
                        .live
                        .arena
                        .objects
                        .authored_fireflies()
                        .iter()
                        .find(|state| state.source_entity_index == source_slot)
                        .ok_or_else(|| {
                            format!("Firefly source slot {source_slot} lost its identity")
                        })?
                        .entity_id;
                    if contact.attacker_entity_index != attacker_id {
                        return Err(format!(
                            "Firefly source slot {source_slot} produced mismatched attacker {}",
                            contact.attacker_entity_index
                        ));
                    }
                    if contact.target_entity_index == local_player {
                        #[cfg(test)]
                        let _trace = ActorContactTrace(
                            CURRENT_ACTOR_CONTACT_SOURCE
                                .with(|source| source.replace(trace_producer)),
                        );
                        self.queue_player_contact_damage(
                            contact.damage,
                            contact.attacker_entity_index,
                        );
                    } else {
                        let live = &mut self.session.state.live;
                        let teams = live.core.coop_teams();
                        area_damage::contact(
                            &mut live.arena,
                            Some(
                                area_damage::ActorDomains::new(
                                    &mut live.goats,
                                    &mut live.ordinary,
                                )
                                .with_coop_teams(teams),
                            ),
                            contact.target_entity_index,
                            contact.damage as u16,
                            contact.attacker_entity_index,
                        )?;
                    }
                }
                step.live
            }
            _ => {
                return Err(format!(
                    "Firefly source slot {source_slot} reached unimplemented action {action}"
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
}
