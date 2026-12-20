use super::{ResolvedSourceVisit, SourceRoute, award_source_spell_experience};
use crate::campaign::spec::BehaviorSelector;
use crate::native_world::{
    EconomyEvent, Mc2DispatchEvent, Mc2Simulation, RenderableMapSeed, SourceAudioCallTag,
    area_damage, campaign_multipart, campaign_shared_families, creatures, mark_source_audio_call, source_target,
};
use crate::{FlightEvent, FlightWorld};

#[cfg(test)]
#[path = "multipart_tests.rs"]
mod tests;

fn root_action(visit: &ResolvedSourceVisit) -> Option<creatures::worm::RootAction> {
    match visit.key.selector {
        BehaviorSelector::ClassAction { class, action } => {
            creatures::worm::root_action(class, action)
        }
        _ => None,
    }
}

/// Unmatched dynamic rows must continue to the generic dynamic carrier;
/// unmatched imported rows still enter the residual callback and its errors.
pub(super) fn handles_multipart(visit: &ResolvedSourceVisit, route: SourceRoute) -> bool {
    root_action(visit).is_some() || matches!(route, SourceRoute::Imported)
}

impl Mc2Simulation {
    pub(super) fn visit_multipart(
        &mut self,
        pass: u8,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
        route: SourceRoute,
    ) -> std::result::Result<(), String> {
        match root_action(visit) {
            Some(creatures::worm::RootAction::Attack) => self.visit_multipart_attack(
                pass,
                source_slot,
                pass_start_class5_model_slots,
                effect_lists,
                route,
            ),
            Some(action) => self.visit_multipart_action(
                pass,
                source_slot,
                action,
                pass_start_class5_model_slots,
                pass_start_class3_slots,
                effect_lists,
                route,
            ),
            None => self.step_imported_multipart(source_slot, pass_start_class5_model_slots),
        }
    }

    pub(super) fn visit_multipart_action(
        &mut self,
        pass: u8,
        source_slot: u16,
        action: creatures::worm::RootAction,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
        route: SourceRoute,
    ) -> std::result::Result<(), String> {
        let cave_clearance = creatures::worm::CaveClearance {
            descriptors: &self.session.definition.presentation.entity_parameters,
            historical_orientation: self.session.replay_policy.legacy_actor_collision_height,
        };
        let live = &mut self.session.state.live;
        let empty_models = std::array::from_fn(|_| Vec::new());
        let (models, players) = if effect_lists.is_current(&live.arena) {
            (pass_start_class5_model_slots, pass_start_class3_slots)
        } else {
            (&empty_models, &[][..])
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
        use creatures::worm::RootAction;
        let feedback = match action {
            RootAction::Action24 => {
                creatures::worm::dynamic::step_action24_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    &models[3],
                    context,
                )?;
                Vec::new()
            }
            RootAction::Action25 => {
                creatures::worm::dynamic::step_action25_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    players,
                    &models[3],
                    context,
                    cave_clearance,
                )?;
                Vec::new()
            }
            RootAction::Action27 => {
                creatures::worm::dynamic::step_action27_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    &models[3],
                    context,
                    cave_clearance,
                )?;
                Vec::new()
            }
            RootAction::Action28 => {
                let (source_id, killer) = creatures::worm::dynamic::step_action28_slot(
                    &mut live.arena,
                    source_slot,
                    context,
                )?;
                if source_target::read(&live.arena, context, killer)?.is_some_and(|row| {
                    row.class == 3 && row.model == 0 && row.source_id != source_id
                }) {
                    live.arena.record_authored_creature_kill(killer);
                }
                Vec::new()
            }
            RootAction::Action29 => {
                creatures::worm::mc2::step_action29_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    &self.session.definition.presentation.particles,
                    context,
                )?;
                Vec::new()
            }
            RootAction::Action31 => creatures::worm::mc2::step_action31_slot(
                &mut live.arena,
                &live.core.runtime,
                &mut live.terrain,
                source_slot,
                models,
                players,
                &self.session.definition.presentation.particles,
                context,
                cave_clearance,
            )?,
            RootAction::Attack => unreachable!("attack is dispatched by visit_multipart"),
        };
        for (owner, family) in feedback {
            award_source_spell_experience(live, owner, family, 1);
        }
        self.append_new_economy_events(pass, source_slot);
        if let SourceRoute::Dynamic(row) = route {
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: row.kind,
            });
        }
        Ok(())
    }

    pub(super) fn visit_multipart_attack(
        &mut self,
        pass: u8,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        effect_lists: &area_damage::EffectLists,
        route: SourceRoute,
    ) -> std::result::Result<(), String> {
        let shot = {
            let cave_clearance = creatures::worm::CaveClearance {
                descriptors: &self.session.definition.presentation.entity_parameters,
                historical_orientation: self.session.replay_policy.legacy_actor_collision_height,
            };
            let live = &mut self.session.state.live;
            let peers = if effect_lists.is_current(&live.arena) {
                pass_start_class5_model_slots[3].as_slice()
            } else {
                &[]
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
            match creatures::worm::dynamic::step_action26_slot(
                &mut live.arena,
                &mut live.terrain,
                source_slot,
                peers,
                context,
                cave_clearance,
            )? {
                Some((shooter, target)) => creatures::worm::projectile::launch(
                    &mut live.arena,
                    &mut live.terrain,
                    shooter,
                    target,
                    context,
                )?
                .map(|_| target),
                None => None,
            }
        };
        if let Some(target) = shot {
            {
                let live = &mut self.session.state.live;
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
                    ..Default::default()
                };
                let mut feedback = source_target::Creature23PlayerFeedback {
                    shared: &mut live.shared_spells,
                    core_players: &mut live.core.players,
                    fire: live.core.context.spell_fire.as_mut(),
                    local_state: &mut live.core.state,
                    domains: Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_collision_shapes(self.session.definition.collision_shapes()),
                    ),
                };
                feedback.apply(&live.arena, targets, target)?;
            }
            let sound = {
                let live = &self.session.state.live;
                source_target::read(
                    &live.arena,
                    source_target::Context {
                        spells: Some(&live.shared_spells),
                        collision_shapes: self.session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    },
                    source_slot,
                )?
                .ok_or_else(|| format!("Worm sound lost current address{source_slot}"))?
            };
            let audio = (sound.control_flags & 0x80 == 0)
                .then(|| {
                    crate::prepare_event_sound_command(
                        self.state.position,
                        self.state.yaw,
                        sound.position,
                        8,
                        0,
                        sound.source_id,
                        0,
                    )
                })
                .flatten();
            mark_source_audio_call(SourceAudioCallTag::MultipartAttackAction26);
            let event = FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::MultipartAttack,
                entity_index: source_slot,
                player_index: -1,
                sound_id: 8,
            };
            self.session.state.live.arena.objects.events.push(
                EconomyEvent::AuthoredClass5Model3Sound {
                    source_entity_index: source_slot,
                    sound_id: 8,
                },
            );
            self.mark_last_economy_sound_published();
            self.flush_shared_effects();
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
            Vec::push(&mut self.session.state.live.shared_spells.events, event);
        }
        self.append_new_economy_events(pass, source_slot);
        if let SourceRoute::Dynamic(row) = route {
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: row.kind,
            });
        }
        Ok(())
    }

    pub(super) fn step_dynamic_authored_dragon_part(&mut self, pass: u8, source_slot: u16) -> bool {
        let live = &mut self.session.state.live;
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
        match crate::native_world::creatures::dragon::step_part_in_arena(
            &mut live.arena,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            context,
        ) {
            Ok(retained) => retained,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                false
            }
        }
    }

    pub(super) fn step_imported_multipart(
        &mut self,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
    ) -> std::result::Result<(), String> {
        let selector = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && source.index == source_slot
                    && source.class == 5
                    && (source.model == 3 || (source.model == 0 && source.action == 232))
            })
            .map(|source| source.action)
            .ok_or_else(|| format!("multipart callback lost source slot {source_slot}"))?;

        match selector {
            29 => {
                let source = self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .get(usize::from(source_slot))
                    .filter(|source| {
                        source.active
                            && source.index == source_slot
                            && source.class == 5
                            && source.model == 3
                            && source.action == 29
                    })
                    .cloned()
                    .ok_or_else(|| format!("Worm kill callback lost source slot {source_slot}"))?;
                if source.phase & 7 == 0 {
                    let source_rng = if source.mana > 0 {
                        campaign_shared_families::next_source_rng16(source.entity_rng)
                    } else {
                        source.entity_rng
                    };
                    self.session.state.live.arena.entities[usize::from(source_slot)]
                        .set_entity_rng(source_rng);
                    if source.mana > 0 {
                        let live = &mut self.session.state.live;
                        live.arena.source_rng.insert(source_slot, source_rng);
                        crate::world::effects::spawn_death_mana_sphere(
                            &mut live.arena,
                            &mut live.terrain,
                            source_slot,
                            source.position,
                            source.yaw,
                            source.mana,
                            source.source_player_entity_index(),
                        )?;
                        if !crate::world::effects::clear_replacement_mana_owner(
                            &mut live.arena,
                            source_slot,
                        )? {
                            live.arena.entities[usize::from(source_slot)]
                                .set_source_player_entity_index(0);
                        }
                        live.arena.source_owner.insert(source_slot, 0);
                    }
                    let newborn = self.spawn_source_death_burst(source_slot)?;
                    if !crate::world::effects::hide_birth_replacement(
                        &mut self.session.state.live.arena,
                        source_slot,
                        newborn,
                    )? {
                        self.session.state.live.arena.entities[usize::from(source_slot)]
                            .disable_drawing();
                    }
                }
            }
            232 => {
                let outcome = campaign_multipart::step_raw_multipart_action232(
                    &mut self.session.state.live.arena.entities,
                    source_slot,
                )
                .map_err(|error| error.to_string())?;
                if let Some(predicted) = outcome.predicted_position {
                    self.session
                        .state
                        .live
                        .terrain
                        .set_source_predicted_position(predicted);
                }
            }
            action => {
                return Err(format!(
                    "multipart handler rejects action {action} at source slot {source_slot}"
                ));
            }
        }

        let source = &self.session.state.live.arena.entities[usize::from(source_slot)];
        self.session
            .state
            .live
            .arena
            .objects
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .map_err(|error| {
                format!("multipart source slot {source_slot} map sync failed: {error}")
            })?;
        Ok(())
    }
}
