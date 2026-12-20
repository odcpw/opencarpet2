#[cfg(test)]
use crate::FlightWorld;
use crate::{FlightEvent, Position};

#[cfg(test)]
use super::test_trace::{
    CREATURE17_TRACE, Creature17SlowingReceipt, DolmenTerrainBoundaryReceipt,
    TRANSPORT_AUDIO_TRACE, TransportAudioBoundaryReceipt,
};
use super::{ResolvedSourceVisit, publish_family_spell_progression};
use crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS;
use crate::native_world::{EntitySnapshot, Mc2Simulation, area_damage, creatures};

impl Mc2Simulation {
    pub(super) fn visit_imported_field(
        &mut self,
        pass: u8,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
        player_entity_index: u16,
        player_position: &mut Position,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        use crate::world::fields::{self, Callback};
        let source = &self.session.state.live.arena.entities[usize::from(source_slot)];
        let callback = fields::callback(source.model, source.action);
        match callback {
            Callback::SkeletonSummon => self.visit_field36(
                pass,
                source_slot,
                pass_start_class5_model_slots,
                effect_lists,
            ),
            Callback::MagicMine => self.visit_field78(
                pass,
                source_slot,
                visit,
                pass_start_class3_slots,
                effect_lists,
            ),
            Callback::Model74 => self.visit_field74(pass, source_slot),
            Callback::Gravity => self.visit_field67(pass, source_slot, player_position),
            _ => self.visit_field(
                pass,
                source_slot,
                player_entity_index,
                player_position,
                callback,
            ),
        }
    }

    pub(super) fn visit_field36(
        &mut self,
        pass: u8,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        let properties = if let Some(properties) = crate::world::fields::skeleton_summon::definition(
            &self.session.state.live.arena,
            source_slot,
        ) {
            properties
        } else {
            let configured = (self.session.state.live.arena.slot_generation(source_slot) == 0)
                .then(|| {
                    self.session
                        .definition
                        .mechanic_entity_for_initial_source_slot(source_slot)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .field()
                        })
                })
                .flatten();
            let properties = configured.unwrap_or_else(|| {
                sim_definition::adapter::mc2_field_definition(
                    crate::level_definition::FieldKind::SkeletonSummon,
                    crate::level_definition::TilePosition { x: 0, y: 0 },
                )
            });
            crate::world::fields::skeleton_summon::bind_definition(
                &mut self.session.state.live.arena,
                source_slot,
                properties,
            )?;
            properties
        };
        let descriptor = self
            .session
            .definition
            .presentation
            .entity_parameters
            .get(usize::from(MC2_SKELETON_ASSETS.descriptor))
            .ok_or_else(|| {
                format!(
                    "Skeleton constructor needs descriptor{}",
                    MC2_SKELETON_ASSETS.descriptor,
                )
            })?;
        let particles = &self.session.definition.presentation.particles;
        let live = &mut self.session.state.live;
        let owner = live.arena.entities[usize::from(source_slot)].source_id;
        let mut owned_count = 0;
        if effect_lists.is_current(&live.arena) {
            for &slot in &pass_start_class5_model_slots[9] {
                if creatures::skeleton::current_source_player_entity_index(&live.arena, slot)?
                    == Some(owner)
                {
                    owned_count += 1;
                }
            }
        }
        crate::world::fields::skeleton_summon::step(
            &mut live.arena,
            &mut live.terrain,
            source_slot,
            properties,
            owned_count,
            |arena, terrain, birth| {
                creatures::skeleton::allocate_from_controller(
                    arena, terrain, particles, descriptor, birth,
                )
            },
        )?;
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_field78(
        &mut self,
        pass: u8,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let position = live.arena.entities[usize::from(source_slot)].position;
        let captured = crate::native_world::magic_mine_discharge::captured_profile(
            &live.arena.entities[usize::from(source_slot)],
            live.shared_spells.published_spell_powers(),
        )?;
        let targets = if effect_lists.is_current(&live.arena) {
            pass_start_class3_slots
        } else {
            &[]
        };
        let visit = crate::native_world::magic_mine_spell::step_field(
            &live.shared_spells,
            &mut live.arena,
            source_slot,
            targets,
            captured,
            &live.terrain,
        )?;
        let current_position = live.arena.entities[usize::from(source_slot)].position;
        if current_position != position {
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                source_slot,
                current_position,
                true,
                false,
            )?;
        }
        crate::native_world::magic_mine_discharge::consume_visit(
            &mut live.shared_spells,
            &mut live.core.players,
            live.core.context.spell_fire.as_mut(),
            &mut live.arena,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            captured,
            &visit,
        )?;
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_field74(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let effect = &live.arena.entities[usize::from(source_slot)];
        let target_slot = u16::from_le_bytes([effect.record[154], effect.record[155]]);
        let radius = effect.record[74];
        let mut map_order = Vec::new();
        let center = crate::native_world::alliance_spell::impact_center(&live.arena, target_slot);
        // sub_3A650 dereferences the fixed source address, including
        // retained fields after reclaim or a new occupant of the slot.
        if let Some(target) = center
            && target_slot != 0
        {
            let start_x = (target.position.x.wrapping_add(128) >> 8) as u8;
            let start_y = (target.position.y.wrapping_add(128) >> 8) as u8;
            let start_x = start_x.wrapping_sub(radius);
            let start_y = start_y.wrapping_sub(radius);
            for dy in 0..u16::from(radius) * 2 {
                for dx in 0..u16::from(radius) * 2 {
                    map_order.extend(live.arena.objects.map_chains.entity_chain(
                        start_x.wrapping_add(dx as u8),
                        start_y.wrapping_add(dy as u8),
                    ));
                }
            }
        }
        let impact = crate::native_world::alliance_spell::step_impact(
            &mut live.arena,
            source_slot,
            &map_order,
        )?;
        for slot in impact.affected_entities {
            if let Some(target) = live.arena.entities.get(usize::from(slot)) {
                live.goats.sync_alliance_target(target);
            }
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_field67(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_position: &mut Position,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        crate::native_world::gravity_field::step(
            &mut crate::native_world::gravity_field::Context {
                arena: &mut live.arena,
                terrain: &mut live.terrain,
                goats: &mut live.goats,
                ordinary: &mut live.ordinary,
                player: &mut live.core.state,
                players: &mut live.core.players,
                progression: &mut live.shared_spells,
                fire: live.core.context.spell_fire.as_mut(),
                parameters: &self.session.definition.presentation.entity_parameters,
            },
            source_slot,
        )?;
        *player_position = live.core.state.position;
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_field(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        callback: crate::world::fields::Callback,
    ) -> std::result::Result<(), String> {
        if callback == crate::world::fields::Callback::Transport {
            self.flush_shared_effects();
        }
        #[cfg(test)]
        let _source_trace = area_damage::trace_effect_source(source_slot);
        use crate::level_definition::{FieldKind, TilePosition};
        use crate::world::fields::{Callback, status, transport};
        struct TransportSound {
            event: FlightEvent,
            audio: Option<crate::PreparedEventSoundCommand>,
            #[cfg(test)]
            boundary: Option<TransportAudioBoundaryReceipt>,
        }
        let live = &mut self.session.state.live;
        let mut source = live.arena.entities[usize::from(source_slot)].clone();
        let local_color = live.core.state.player_color_index;
        let _source_handle = live.arena.handle(source_slot);
        let _listener_handle = live.arena.handle(player_entity_index);
        let mut transport_sounds = Vec::new();
        let mut freeze_transport_sound =
            |emitter: &EntitySnapshot, sound_id, listener_position, listener_yaw, _target| {
                // Sample the actual source callback boundary, before
                // preparation or player-body copy. Later participants
                // may have a different current local listener position.
                #[cfg(test)]
                let boundary = _source_handle
                    .zip(_listener_handle)
                    .map(|(source, listener)| TransportAudioBoundaryReceipt {
                        source,
                        target: _target,
                        sound_id,
                        source_position: emitter.position,
                        source_id: emitter.source_id,
                        source_flags: emitter.control_flags,
                        source_action: emitter.action,
                        listener,
                        listener_position,
                        listener_yaw,
                        journal_sequence: 0,
                    });
                let audio = (emitter.control_flags & 0x80 == 0)
                    .then(|| {
                        crate::prepare_event_sound_command(
                            listener_position,
                            listener_yaw,
                            emitter.position,
                            sound_id,
                            0,
                            emitter.source_id,
                            emitter.action,
                        )
                    })
                    .flatten();
                transport_sounds.push(TransportSound {
                    event: FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: match sound_id {
                            21 => crate::MissionAudioSite::TransportStart,
                            22 => crate::MissionAudioSite::TransportArrive,
                            20 => crate::MissionAudioSite::TransportExpire,
                            _ => unreachable!("transport only prepares source sounds20..22"),
                        },
                        entity_index: emitter.index,
                        player_index: -1,
                        sound_id,
                    },
                    audio,
                    #[cfg(test)]
                    boundary,
                });
            };
        let outcome = match callback {
            Callback::Timed => {
                crate::world::fields::timed::step(&mut source);
                crate::world::fields::Outcome::default()
            }
            Callback::Transport => {
                let clearance = source
                    .parameter_relation
                    .and_then(|index| {
                        self.session
                            .definition
                            .presentation
                            .entity_parameters
                            .get(usize::from(index))
                    })
                    .map_or(0, |row| i16::from_le_bytes([row[12], row[13]]));
                let listener_position = live.core.state.position;
                let listener_yaw = live.core.state.yaw;
                let (mut outcome, visit_players) =
                    transport::begin(&mut source, &mut |emitter, sound| {
                        freeze_transport_sound(
                            emitter,
                            sound,
                            listener_position,
                            listener_yaw,
                            None,
                        )
                    });
                if visit_players {
                    let transport_players: Vec<(usize, u16, u8)> = live
                        .core
                        .players
                        .iter()
                        .enumerate()
                        .filter(|&(index, player)| {
                            (index < usize::from(live.core.runtime.player_count)
                                && player.slot < live.core.runtime.player_count)
                                || (player.entity_index != 0
                                    && usize::from(player.slot) == index
                                    && live.core.participant_flight(index).is_some())
                        })
                        .map(|(index, player)| (index, player.entity_index, player.player_color_index()))
                        .collect();
                    for (player_index, slot, color) in transport_players {
                        let _target_handle = live.arena.handle(slot);
                        let listener_position = live.core.state.position;
                        let listener_yaw = live.core.state.yaw;
                        let body = live
                            .arena
                            .entities
                            .get_mut(usize::from(slot))
                            .ok_or_else(|| {
                                format!("transport player source slot {slot} is out of bounds")
                            })?;
                        let (position, yaw) = if slot == player_entity_index {
                            (live.core.state.position, live.core.state.yaw)
                        } else {
                            (body.position, body.yaw)
                        };
                        if let Some(position) = transport::visit_player(
                            &mut source,
                            body,
                            position,
                            yaw,
                            &live.terrain,
                            clearance,
                            color == local_color,
                            &mut outcome,
                            &mut |emitter, sound| {
                                freeze_transport_sound(
                                    emitter,
                                    sound,
                                    listener_position,
                                    listener_yaw,
                                    _target_handle,
                                )
                            },
                        ) {
                            if slot == player_entity_index {
                                live.core.state.position = position;
                            } else if let Some(flight) =
                                live.core.participant_flights[player_index].as_deref_mut()
                            {
                                flight.state.position = position;
                            }
                            crate::world::effects::sync_position(
                                &mut live.arena,
                                &mut live.terrain,
                                slot,
                                position,
                                true,
                                false,
                            )?;
                            live.shared_spells.sync_player_entity_from_authority(
                                &live.arena.entities[usize::from(slot)],
                            );
                        }
                    }
                    transport::finish(&mut source, &live.terrain);
                }
                outcome
            }
            Callback::Follower => {
                let parent_slot = u16::from_le_bytes([source.record[44], source.record[45]]);
                transport::step_follower(
                    &mut source,
                    live.arena.entities.get(usize::from(parent_slot)),
                    &live.terrain,
                );
                crate::world::fields::Outcome::default()
            }
            Callback::Slowing | Callback::Web => {
                let kind = if callback == Callback::Slowing {
                    FieldKind::Slowing
                } else {
                    FieldKind::Web
                };
                let definition = sim_definition::adapter::mc2_field_definition(
                    kind,
                    TilePosition { x: 0, y: 0 },
                );
                #[cfg(test)]
                let trace_before = (source.model == 65)
                    .then(|| {
                        CREATURE17_TRACE.with(|trace| {
                            trace.borrow().as_ref().and_then(|_| {
                                Some((
                                    live.arena.handle(source_slot)?,
                                    live.arena.handle(source.source_word_96())?,
                                    (
                                        live.core.state.speed_modifier,
                                        live.core.state.speed_modifier_counter,
                                        live.core.state.recoil_speed,
                                    ),
                                ))
                            })
                        })
                    })
                    .flatten();
                let target = source.source_word_96();
                let player = live.arena.entities.get(usize::from(target)).and_then(|body| {
                    let crate::native_world::EntitySpecialRelation::PlayerState(slot) = body.special_relation else {
                        return None;
                    };
                    let state = if slot == live.core.runtime.local_player_slot {
                        &mut live.core.state
                    } else {
                        &mut live.core.participant_flights.get_mut(usize::from(slot))?
                            .as_deref_mut()?.state
                    };
                    Some((body, state))
                });
                let outcome = status::impact(&mut source, definition, player, local_color)?;
                #[cfg(test)]
                if let Some((source_handle, target, before)) = trace_before
                    && live.core.state.speed_modifier > before.0
                {
                    let after = (
                        live.core.state.speed_modifier,
                        live.core.state.speed_modifier_counter,
                        live.core.state.recoil_speed,
                    );
                    CREATURE17_TRACE.with(|trace| {
                        if let Some(trace) = trace.borrow_mut().as_mut()
                            && trace.slowing.len() < 64
                        {
                            trace.slowing.push(Creature17SlowingReceipt {
                                source: source_handle,
                                target,
                                before,
                                after,
                                palette: outcome.palette,
                                source_hidden: source.drawing_disabled(),
                            });
                        }
                    });
                }
                outcome
            }
            _ => {
                return Err(format!(
                    "field slot {source_slot} has unsupported selector {}/{}",
                    source.model, source.action
                ));
            }
        };
        live.arena.entities[usize::from(source_slot)] = source;
        if outcome.transported {
            *player_position = live.core.state.position;
        }
        if let Some(palette) = outcome.palette {
            live.arena.fields.palette.request(palette);
            if let Some(effects) = live.core.context.effects.as_mut() {
                effects.palette_submode = palette.mode;
            }
        }
        let transport_events_start = live.arena.events().len();
        for &(entity_index, sound_id) in &outcome.sounds {
            live.arena
                .prepare_sound(entity_index, entity_index, -1, sound_id);
        }
        self.mark_economy_sounds_published_from(transport_events_start);
        // Commands were prepared at the literal source call sites,
        // before teleport/height changes. Publishing never reads the
        // emitter or listener again and retains the call order.
        for sound in transport_sounds {
            let turn = self.session.state.live.core.runtime.global_turn;
            self.effect_journal_mut()
                .append_prepared_flight(turn, sound.event, sound.audio);
            Vec::push(
                &mut self.session.state.live.shared_spells.events,
                sound.event,
            );
            #[cfg(test)]
            if let Some(mut receipt) = sound.boundary {
                receipt.journal_sequence = self
                    .effect_journal()
                    .records()
                    .last()
                    .expect("transport preparation was just appended")
                    .sequence;
                TRANSPORT_AUDIO_TRACE.with(|trace| {
                    if let Some(trace) = trace.borrow_mut().as_mut()
                        && trace.len() < 256
                    {
                        trace.push(receipt);
                    }
                });
            }
        }
        // Source38E70/38F70 prepare the current player's first-hit
        // sound before contact damage. Economy receipts alone do not
        // produce the positional commands consumed by the client.
        if matches!(
            self.session.state.live.arena.entities[usize::from(source_slot)].model,
            65 | 66
        ) {
            for (entity_index, sound_id) in outcome.sounds {
                self.push_flight_effect(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: match self.session.state.live.arena.entities
                        [usize::from(source_slot)]
                    .model
                    {
                        65 => crate::MissionAudioSite::SlowingFirstHit,
                        66 => crate::MissionAudioSite::WebFirstHit,
                        _ => unreachable!("status sound selector was checked"),
                    },
                    entity_index,
                    player_index: -1,
                    sound_id,
                });
                #[cfg(test)]
                if self.session.state.live.arena.entities[usize::from(source_slot)].model == 66
                    && let Some(source) = self.session.state.live.arena.handle(source_slot)
                    && let Some(target) = self.session.state.live.arena.handle(entity_index)
                {
                    let sequence = self
                        .effect_journal()
                        .records()
                        .last()
                        .expect("the prepared first-hit sound was just appended")
                        .sequence;
                    CREATURE17_TRACE.with(|trace| {
                        if let Some(trace) = trace.borrow_mut().as_mut()
                            && trace.web_first_hit_sounds.len() < 64
                        {
                            trace.web_first_hit_sounds.push((source, target, sequence));
                        }
                    });
                }
            }
        }
        for contact in outcome.contacts {
            if contact.target == player_entity_index {
                self.queue_player_contact_damage(i32::from(contact.payload), contact.owner);
            } else {
                let live = &mut self.session.state.live;
                let teams = live.core.coop_teams();
                area_damage::contact(
                    &mut live.arena,
                    Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_coop_teams(teams),
                    ),
                    contact.target,
                    contact.payload,
                    contact.owner,
                )?;
            }
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn visit_terrain_disaster(
        &mut self,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        use crate::world::terrain::disasters::mc2;
        #[cfg(test)]
        let dolmen_ground_before = CREATURE17_TRACE.with(|trace| {
            let watch = trace.borrow().as_ref()?.dolmen_terrain_watch?;
            let live = &self.session.state.live;
            let ring = live.arena.handle(source_slot)?;
            let ring_row = live.arena.entities.get(usize::from(source_slot))?;
            if (ring_row.class, ring_row.action) != (10, 11)
                || live.arena.handle(watch.source_slot) != Some(watch)
            {
                return None;
            }
            let row = live.arena.entities.get(usize::from(watch.source_slot))?;
            if (row.class, row.model, row.action) != (2, 2, 6) {
                return None;
            }
            Some((
                ring,
                watch,
                row.position,
                live.terrain.ground_height(row.position),
            ))
        });
        let particles = &self.session.definition.presentation.particles;
        let masks = self.session.definition.collision_masks.as_ref();
        let outcome = {
            let live = &mut self.session.state.live;
            let alternate_volcano = live.core.runtime.alternate_volcano();
            let teams = live.core.coop_teams();
            let actors = &mut live.goats;
            let ordinary = &mut live.ordinary;
            let progression = &mut live.shared_spells;
            let players = &mut live.core.players;
            let fire = &mut live.core.context.spell_fire;
            let experience_enabled = progression.mission_rewards().allows_experience();
            mc2::runtime::step(
                &mut live.arena,
                &mut live.terrain,
                particles,
                source_slot,
                alternate_volcano,
                |arena, request| {
                    let result = mc2::damage::apply_request(
                        arena,
                        mc2::damage::Context {
                            actors: Some(area_damage::ActorDomains::new(
                                &mut *actors,
                                &mut *ordinary,
                            ).with_coop_teams(teams)),
                            player: Some((player_entity_index, *player_position)),
                            progression: Some(&mut *progression),
                            experience_enabled,
                            masks,
                            lists: effect_lists,
                        },
                        request,
                    )?;
                    if let Some((owner, family)) = result.experience {
                        publish_family_spell_progression(
                            progression,
                            players,
                            fire.as_mut(),
                            owner,
                            family,
                        );
                    }
                    Ok(result.hits)
                },
            )?
        };
        #[cfg(test)]
        if let Some((ring, dolmen, position, ground_before)) = dolmen_ground_before {
            let ground_after = self.session.state.live.terrain.ground_height(position);
            CREATURE17_TRACE.with(|trace| {
                if let Some(trace) = trace.borrow_mut().as_mut() {
                    trace.dolmen_terrain.push(DolmenTerrainBoundaryReceipt {
                        ring,
                        dolmen,
                        position,
                        ground_before,
                        ground_after,
                    });
                }
            });
        }
        for effect in outcome.effects(source_slot) {
            self.push_flight_effect(effect);
        }
        Ok(())
    }
}
