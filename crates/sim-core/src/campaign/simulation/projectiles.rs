#[cfg(test)]
use super::test_trace::{
    ArcherChildDamageSource, ArcherChildDamageTrace, CREATURE17_TRACE,
    CURRENT_ARCHER_CHILD_DAMAGE_SOURCE, Creature17ImpactReceipt, MeteorAcquisitionReceipt,
    MeteorImpactBirthReceipt, SourceSpellImpactReceipt,
};
use super::{ResolvedSourceVisit, award_source_spell_experience, publish_spell_progression};
use crate::campaign::dispatch::ExistingHandler;
use crate::native_world::{
    EntitySnapshot, EconomyEvent, Mc2DispatchEvent, Mc2Simulation, SourceAudioCallTag,
    area_damage, creatures, disaster_spells, field_spells, guided_projectile, late_spells,
    lightning, mark_source_audio_call, meteor, source_target, summon_army,
};
#[cfg(test)]
use crate::native_world::{
    LEVEL2_FIREBALL_COLLISION_HALF_HEIGHT, LEVEL2_FIREBALL_COLLISION_HALF_WIDTH,
    LEVEL2_FIREBALL_COLLISION_VERTICAL_OFFSET, ArenaObjectKind,
};
use crate::{FlightEvent, Position};

impl Mc2Simulation {
    pub(super) fn visit_spell_projectile(
        &mut self,
        pass: u8,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
        player_entity_index: u16,
        player_position: &mut Position,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
        pass_start_capture_slots: &[u16],
    ) -> std::result::Result<(), String> {
        if self.session.state.live.arena.entities[usize::from(source_slot)].class == 10
            && self.session.state.live.arena.entities[usize::from(source_slot)].model == 38
        {
            self.flush_shared_effects();
        }
        let live = &mut self.session.state.live;
        let sound_listener = (live.core.state.position, live.core.state.yaw);
        let mut storm_sounds = Vec::new();
        let mut freeze_storm_sound = |emitter: &EntitySnapshot, sound_id| {
            // Source35640 prepares the first child's sound before
            // allocating its sibling. Freeze the actual child here;
            // the second NewEvent may reuse that physical address.
            let audio = (emitter.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        sound_listener.0,
                        sound_listener.1,
                        emitter.position,
                        sound_id,
                        0,
                        emitter.source_id,
                        emitter.action,
                    )
                })
                .flatten();
            storm_sounds.push((
                FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::StormChild,
                    entity_index: emitter.index,
                    player_index: -1,
                    sound_id,
                },
                audio,
            ));
        };
        let owner_range = live
            .arena
            .entities
            .get(usize::from(source_slot))
            .and_then(|row| live.arena.entities.get(usize::from(row.source_id)))
            .and_then(|owner| owner.parameter_relation)
            .and_then(|index| {
                self.session
                    .definition
                    .presentation
                    .entity_parameters
                    .get(usize::from(index))
            })
            .map_or(0, |row| u16::from_le_bytes([row[28], row[29]]));
        let empty_models = std::array::from_fn(|_| Vec::new());
        let valid_heads = effect_lists.is_current(&live.arena);
        let teams = live.core.coop_teams();
        let projectile = &live.arena.entities[usize::from(source_slot)];
        let owner = projectile.source_id;
        let class3 = crate::combat::projectile::hostile_guidance_slots(
            if valid_heads { pass_start_class3_slots } else { &[] },
            &live.arena,
            teams,
            owner,
        );
        if matches!(projectile.class, 9)
            && teams.is_some_and(|teams| teams.allied_targets(
                &live.arena, owner, projectile.source_word_96(),
            ))
        {
            let projectile = &mut live.arena.entities[usize::from(source_slot)];
            projectile.set_source_word_96(0);
            projectile.set_control_flags(projectile.control_flags & !2);
        }
        let targets = guided_projectile::Targets {
            class3: &class3,
            class5: if valid_heads {
                pass_start_class5_model_slots
            } else {
                &empty_models
            },
            class10: if valid_heads {
                pass_start_capture_slots
            } else {
                &[]
            },
            owner_target_range: owner_range,
        };
        let context = source_target::Context {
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
        #[cfg(test)]
        let spell_trace_projectile = matches!(
            visit.handler,
            ExistingHandler::MeteorProjectile | ExistingHandler::DisasterSpellProjectile
        )
        .then(|| {
            CREATURE17_TRACE.with(|trace| {
                trace
                    .borrow()
                    .as_ref()
                    .and_then(|_| live.arena.handle(source_slot))
            })
        })
        .flatten();
        let outcome = if visit.handler == ExistingHandler::SummonArmyProjectile {
            summon_army::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                context,
            )?
        } else if visit.handler == ExistingHandler::Creature17Projectile {
            #[cfg(test)]
            let trace_projectile = CREATURE17_TRACE.with(|trace| {
                trace
                    .borrow()
                    .as_ref()
                    .and_then(|_| live.arena.handle(source_slot))
            });
            let outcome = creatures::creature_17::mc2::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                context,
            )?;
            #[cfg(test)]
            if let Some(projectile) = trace_projectile
                && let Some(slot) = outcome.impact_slot
                && let Some(impact) = live.arena.handle(slot)
            {
                let packet = live.arena.entities[usize::from(slot)].clone();
                CREATURE17_TRACE.with(|trace| {
                    if let Some(trace) = trace.borrow_mut().as_mut()
                        && trace.impacts.len() < 64
                    {
                        trace.impacts.push(Creature17ImpactReceipt {
                            projectile,
                            impact,
                            packet,
                        });
                    }
                });
            }
            outcome
        } else if visit.handler == ExistingHandler::MeteorProjectile {
            #[cfg(test)]
            let trace_projectile = CREATURE17_TRACE.with(|trace| {
                trace
                    .borrow()
                    .as_ref()
                    .and_then(|_| live.arena.handle(source_slot))
            });
            #[cfg(test)]
            if let Some(projectile) = trace_projectile {
                let packet = &live.arena.entities[usize::from(source_slot)];
                if packet.control_flags & 2 == 0 && packet.source_word_96() == 0 {
                    let current28 = live.arena.rebuilt_class5_model_slots()[28].clone();
                    let mut slots = pass_start_class5_model_slots[28].clone();
                    slots.extend(current28.iter().copied());
                    slots.sort_unstable();
                    slots.dedup();
                    let receipt = MeteorAcquisitionReceipt {
                        projectile,
                        packet: packet.clone(),
                        valid_heads,
                        frozen28: pass_start_class5_model_slots[28].clone(),
                        passed28: targets.class5[28].clone(),
                        current28,
                        candidates: slots
                            .into_iter()
                            .map(|slot| {
                                (
                                    slot,
                                    guided_projectile::observe_acquisition_candidate(
                                        &live.arena,
                                        context,
                                        packet,
                                        slot,
                                    ),
                                )
                            })
                            .collect(),
                        ordinary_free: live.arena.free_slot_count(),
                        list_epoch: live.arena.source_list_epoch(),
                    };
                    CREATURE17_TRACE.with(|trace| {
                        if let Some(trace) = trace.borrow_mut().as_mut()
                            && trace.meteor_acquisitions.len() < 64
                        {
                            trace.meteor_acquisitions.push(receipt);
                        }
                    });
                }
            }
            let outcome = meteor::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                context,
            )?;
            #[cfg(test)]
            if let Some(projectile) = trace_projectile
                && let Some(slot) = outcome.impact_slot
                && let Some(impact) = live.arena.handle(slot)
                && live.arena.live_arena_kind(slot)
                    == Some(ArenaObjectKind::AuthoredModel17)
                && let Some(state) = live
                    .arena
                    .authored_model17()
                    .iter()
                    .find(|state| state.active && state.source_entity_index == slot)
                    .copied()
            {
                CREATURE17_TRACE.with(|trace| {
                    if let Some(trace) = trace.borrow_mut().as_mut()
                        && trace.meteor_impacts.len() < 64
                    {
                        trace.meteor_impacts.push(MeteorImpactBirthReceipt {
                            projectile,
                            impact,
                            collision_target: outcome.collision_target,
                            state,
                        });
                    }
                });
            }
            outcome
        } else if visit.handler == ExistingHandler::FieldSpellProjectile {
            field_spells::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                context,
            )?
        } else if visit.handler == ExistingHandler::DirectionalSpellProjectile {
            crate::native_world::directional_spells::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                context,
            )?
        } else if visit.handler == ExistingHandler::AllianceProjectile {
            crate::native_world::alliance_spell::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                &self.session.definition.presentation.entity_parameters,
                context,
            )?
        } else if visit.handler == ExistingHandler::DisasterSpellProjectile {
            disaster_spells::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                context,
            )?
        } else if visit.handler == ExistingHandler::MagicMineProjectile {
            crate::native_world::magic_mine_spell::step_projectile(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                &targets,
                &self.session.definition.presentation.entity_parameters,
            )?
            .callback
        } else if live.arena.entities[usize::from(source_slot)].class == 10
            && live.arena.entities[usize::from(source_slot)].model == 23
        {
            #[cfg(test)]
            let _source_trace = area_damage::trace_effect_source(source_slot);
            let teams = live.core.coop_teams();
            let mut actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                .with_coop_teams(teams);
            lightning::step_endpoint(&mut live.arena, source_slot, |arena, pulse| {
                area_damage::apply_effect(
                    arena,
                    Some(actors.reborrow()),
                    Some((player_entity_index, *player_position)),
                    self.session.definition.collision_masks.as_ref(),
                    effect_lists,
                    pulse,
                )
            })?
        } else {
            lightning::step(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                Some(&targets),
                context,
                &mut freeze_storm_sound,
            )?
        };
        #[cfg(test)]
        if let Some(projectile) = spell_trace_projectile
            && let Some(slot) = outcome.impact_slot
            && let Some(impact) = live.arena.handle(slot)
        {
            let packet = live.arena.entities[usize::from(slot)].clone();
            CREATURE17_TRACE.with(|trace| {
                if let Some(trace) = trace.borrow_mut().as_mut()
                    && trace.spell_impacts.len() < 64
                {
                    trace.spell_impacts.push(SourceSpellImpactReceipt {
                        projectile,
                        impact,
                        collision_target: outcome.collision_target,
                        packet,
                    });
                }
            });
        }
        if outcome.impact_slot.is_some_and(|slot| {
            live.arena
                .entities
                .get(usize::from(slot))
                .is_some_and(|row| (row.class, row.model) == (10, 9))
        }) {
            live.core.runtime.clear_alternate_volcano();
        }
        if let Some((owner, family, count)) = outcome.experience {
            award_source_spell_experience(live, owner, family, i32::from(count));
        }
        for (slot, mana) in outcome.mana_updates {
            if let Some(player) = live.arena.entities.get_mut(usize::from(slot)) {
                player.set_mana(mana);
                live.shared_spells.sync_player_entity_from_authority(player);
                if slot == player_entity_index {
                    live.shared_spells.player_mana = mana;
                    live.shared_spells.caster.mana = mana;
                    live.shared_spells
                        .sync_typed_spell_parent_caches_from_player_entity();
                    if let Some(fire) = live.core.context.spell_fire.as_mut() {
                        fire.caster.mana = mana;
                    }
                }
            }
        }
        if outcome.music_player == Some(player_entity_index) {
            live.core.state.music_countdown = 100;
        }
        if let Some((owner, hit)) = outcome.accuracy {
            for player in live
                .core
                .players
                .iter_mut()
                .chain(live.shared_spells.players.iter_mut())
                .filter(|player| player.entity_index == owner)
            {
                player.projectile_attempts = player.projectile_attempts.wrapping_add(1);
                if hit {
                    player.projectile_hits = player.projectile_hits.wrapping_add(1);
                }
            }
            if live.shared_spells.local_player.entity_index == owner
                && let Some(player) = live
                    .shared_spells
                    .players
                    .iter()
                    .find(|player| player.entity_index == owner)
            {
                live.shared_spells.local_player = player.clone();
            }
        }
        if let Some(slot) = outcome.captured_holder {
            if let Some(holder) = live.shared_spells.pickup_mut(slot) {
                holder.active_value = 1;
                holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
            }
            if let Some(fire) = live.core.context.spell_fire.as_mut()
                && let Some(holder) = fire
                    .holders
                    .iter_mut()
                    .find(|holder| holder.entity_index == slot)
            {
                holder.active_value = 1;
            }
        }
        let storm_events_start = live.arena.events().len();
        for (slot, sound) in outcome.sounds {
            live.arena.prepare_sound(slot, slot, -1, sound);
        }
        self.mark_economy_sounds_published_from(storm_events_start);
        for (event, audio) in storm_sounds {
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_class10_effect(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        let source = self.session.state.live.arena.entities[usize::from(source_slot)].clone();
        if (source.class, source.model, source.action) == (10, 72, 79) {
            let live = &mut self.session.state.live;
            summon_army::step_ring_with_family(
                &mut live.arena,
                &mut live.core.runtime,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
            )?;
            self.append_new_economy_events(pass, source_slot);
        } else if matches!(
            (source.class, source.model, source.action),
            (10, 25, 25) | (10, 26, 26)
        ) {
            crate::native_world::directional_spells::step_field(
                &mut self.session.state.live.arena,
                source_slot,
            )?;
        } else if (source.class, source.model, source.action) == (10, 57, 62) {
            let live = &mut self.session.state.live;
            let context = source_target::Context {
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
            late_spells::step_sphere_slot(
                &mut live.shared_spells,
                &mut live.core.players,
                live.core.context.spell_fire.as_mut(),
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                context,
            )?;
            self.append_new_economy_events(pass, source_slot);
        } else if (source.class, source.model, source.action) == {
            let binding = sim_definition::adapter::REWARD_JAR_SOURCE_BINDING;
            (binding.class, binding.model, binding.action)
        } {
            let live = &mut self.session.state.live;
            let coop_reward = live.core.active_coop().map(|config| {
                (live.arena.events().len(), config.player_count)
            });
            crate::world::items::reward_source::step(
                &mut live.arena,
                &mut live.terrain,
                &mut live.shared_spells,
                player_entity_index,
                source_slot,
                &self.session.definition.presentation.particles,
            )?;
            if let Some((start, player_count)) = coop_reward {
                live.scale_coop_reward_spheres(start, player_count);
            }
            if source.phase & 1 == 0 {
                for family in 0..26 {
                    publish_spell_progression(live, player_entity_index, family);
                }
            }
            self.append_new_economy_events(pass, source_slot);
        } else if crate::world::effects::source_kind(
            self.session.state.live.arena.entities[usize::from(source_slot)].model,
        )
        .is_some()
        {
            self.step_shared_effect_source(
                source_slot,
                None,
                effect_lists,
                player_entity_index,
                *player_position,
            )?;
            self.append_new_economy_events(pass, source_slot);
        } else {
            crate::world::effects::summon_expiry::step_visual(
                &mut self.session.state.live.arena.entities[usize::from(source_slot)],
            )?;
        }
        Ok(())
    }

    pub(super) fn step_dynamic_model17_spawned_child(&mut self, source_slot: u16) -> bool {
        let terrain = &self.session.state.live.terrain;
        let step = self
            .session
            .state
            .live
            .arena
            .step_model17_spawned_child_slot(source_slot, terrain);
        if step.first_impact {
            if step.damage_pulse {
                #[cfg(test)]
                let trace = area_damage::begin_model0_damage_trace(
                    &mut self.session.state.live.arena,
                    source_slot,
                    crate::world::effects::DamagePulse {
                        position: step.position,
                        owner: step.owner_entity_index,
                        payload: step.payload,
                        half_width: LEVEL2_FIREBALL_COLLISION_HALF_WIDTH,
                        vertical_offset: LEVEL2_FIREBALL_COLLISION_VERTICAL_OFFSET,
                        half_height: LEVEL2_FIREBALL_COLLISION_HALF_HEIGHT,
                        continuous: false,
                        selector: (u8::MAX, u8::MAX),
                    },
                );
                self.apply_class10_model0_damage(step);
                #[cfg(test)]
                area_damage::finish_model0_damage_trace(&self.session.state.live.arena, trace);
            }
            mark_source_audio_call(SourceAudioCallTag::Class10Action00FirstEligibleSound);
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::FireballImpact,
                entity_index: source_slot,
                player_index: -1,
                sound_id: 3,
            });
        }
        step.live
    }

    pub(super) fn step_dynamic_authored_class5_model3_child(&mut self, source_slot: u16) -> bool {
        let predecessor_fallback = self
            .session
            .state
            .live
            .arena
            .authored_class5_model3_children()
            .iter()
            .find(|child| child.source_entity_index == source_slot)
            .and_then(|child| {
                self.session
                    .state
                    .live
                    .arena
                    .entities
                    .get(usize::from(child.word_0x32))
            })
            .cloned();
        let terrain = &self.session.state.live.terrain;
        self.session
            .state
            .live
            .arena
            .step_authored_class5_model3_child_slot(source_slot, predecessor_fallback, terrain)
    }

    pub(super) fn step_dynamic_authored_class5_archer_child(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> bool {
        #[cfg(test)]
        let damage_source = {
            let arena = &self.session.state.live.arena;
            arena
                .authored_class5_archer_children()
                .iter()
                .find(|child| child.active && child.source_entity_index == source_slot)
                .map(|child| ArcherChildDamageSource {
                    child: arena.handle(source_slot).expect("scheduled Archer child"),
                    parent: arena.handle(child.parent_entity_index),
                })
        };
        // AddArcherArrow prepares its first sound before movement or
        // collision can hide/reuse the typed arrow. Freeze that source
        // pose here; its inactive raw shadow is not the audio carrier.
        let sound_source = self
            .session
            .state
            .live
            .arena
            .authored_class5_archer_children()
            .iter()
            .find(|child| {
                child.active
                    && child.source_entity_index == source_slot
                    && child.action == 13
                    && child.control_flags & 2 == 0
            })
            .copied();
        let sound_start = self.session.state.live.arena.events().len();
        let frame = {
            let live = &self.session.state.live;
            let context = source_target::Context {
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
            source_target::arrow_collision_frame(&live.arena, source_slot, context)
        };
        let frame = match frame {
            Ok(frame) => frame,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
        };
        let (live, damage, reflection) = {
            let live = &mut self.session.state.live;
            live.arena
                .objects
                .step_authored_class5_archer_child_with_frame(source_slot, &live.terrain, &frame)
        };
        if let Some(source) = sound_source {
            let sound = self.session.state.live.arena.events()[sound_start..]
                .iter()
                .enumerate()
                .find_map(|(offset, event)| match *event {
                    EconomyEvent::PreparedSound {
                        source_entity_index,
                        sound_id: sound_id @ (33 | 34),
                        ..
                    } if source_entity_index == source_slot => {
                        Some((sound_start + offset, sound_id))
                    }
                    _ => None,
                });
            if let Some((event_index, sound_id)) = sound {
                self.session
                    .state
                    .scratch
                    .economy_publication
                    .mark_sound(event_index);
                let audio = (source.control_flags & 0x80 == 0)
                    .then(|| {
                        crate::prepare_event_sound_command(
                            self.state.position,
                            self.state.yaw,
                            source.position,
                            sound_id,
                            0,
                            source.entity_id,
                            source.action,
                        )
                    })
                    .flatten();
                self.flush_shared_effects();
                let turn = self.session.state.live.core.runtime.global_turn;
                self.effect_journal_mut().append_prepared_flight(
                    turn,
                    FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::ArcherArrow,
                        entity_index: source_slot,
                        player_index: -1,
                        sound_id,
                    },
                    audio,
                );
            }
        }
        if let Some(damage) = damage {
            let child = self
                .session
                .state
                .live
                .arena
                .authored_class5_archer_children()
                .iter()
                .find(|child| child.source_entity_index == source_slot)
                .unwrap();
            #[cfg(test)]
            let _damage_trace = ArcherChildDamageTrace(
                CURRENT_ARCHER_CHILD_DAMAGE_SOURCE.with(|source| source.replace(damage_source)),
            );
            self.apply_damage_pulse(
                damage,
                (
                    child.collision_half_width,
                    child.collision_vertical_offset,
                    child.collision_half_height,
                ),
                (child.xtype, child.xsubtype),
            );
        }
        if let Some(target) = reflection {
            award_source_spell_experience(&mut self.session.state.live, target, 8, 1);
        }
        live
    }
}
