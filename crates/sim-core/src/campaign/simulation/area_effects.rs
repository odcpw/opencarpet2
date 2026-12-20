use super::award_source_spell_experience;
#[cfg(test)]
use super::test_trace::{
    ARCHER_CHILD_DAMAGE_RECEIPTS, ArcherChildDamageReceipt, CURRENT_ARCHER_CHILD_DAMAGE_SOURCE,
};
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    ENTITY_DRAW_DISABLED_BIT, EntitySnapshot, EntitySpecialRelation, GoatFamily,
    LEVEL2_FIREBALL_COLLISION_HALF_HEIGHT,
    LEVEL2_FIREBALL_COLLISION_HALF_WIDTH, LEVEL2_FIREBALL_COLLISION_VERTICAL_OFFSET,
    ArenaObjectKind, EconomyEvent, Mc2DispatchEvent, Mc2Simulation, area_damage,
    creatures, compare_axis_with_shift, economy,
    model76_map_search_slots, model76_model45_occupancy,
    model76_sub106c0_matches, source_map_search_slots, source_target,
};
use crate::{FlightEvent, FlightProfile};

impl Mc2Simulation {
    pub(super) fn visit_spider_web(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let targets = source_target::Context {
            spells: Some(&live.shared_spells),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            collision_shapes: self.session.definition.collision_shapes(),
            map_type: Some(live.terrain.map_type()),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let outcome = creatures::spider::web::step(
            &mut live.arena,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            targets,
        )?;
        if let Some((owner, family, count)) = outcome.experience {
            award_source_spell_experience(live, owner, family, i32::from(count));
        }
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn step_dynamic_death_burst(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: ArenaObjectKind,
        effect_lists: Option<&area_damage::EffectLists>,
    ) -> bool {
        let captured;
        let lists = match effect_lists {
            Some(lists) => lists,
            None => {
                let live = &mut self.session.state.live;
                captured = area_damage::capture_effect_lists(
                    &mut live.arena,
                    Some(area_damage::ActorDomains::new(
                        &mut live.goats,
                        &mut live.ordinary,
                    )),
                );
                &captured
            }
        };
        match self.step_shared_effect_source(
            source_slot,
            Some(kind),
            lists,
            self.session.state.live.core.state.entity_index,
            self.session.state.live.core.state.position,
        ) {
            Ok(()) => true,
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

    pub(super) fn step_dynamic_authored_model22(
        &mut self,
        pass: u8,
        source_slot: u16,
        effect_lists: Option<&area_damage::EffectLists>,
    ) -> bool {
        let expiring = self
            .session
            .state
            .live
            .arena
            .authored_model22()
            .iter()
            .any(|source| {
                source.active
                    && source.source_entity_index == source_slot
                    && source.life.wrapping_sub(1) < 0
                    && source.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
            });
        if expiring && !self.session.replay_policy.legacy_wind_audio {
            // sub_33110 ends the sound before sub_338D0 hides the root
            // and its children and clears the affected targets.
            self.push_flight_effect(FlightEvent::EndLoop {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::WhirlwindField,
                entity_index: source_slot,
                player_index: -1,
                sound_id: 49,
            });
        }
        let live = {
            let state = &mut self.session.state.live;
            let links = crate::world::fields::capture_wind_links(&state.arena, source_slot);
            let ran = state
                .arena
                .step_authored_model22_slot(source_slot, &state.terrain);
            crate::world::fields::publish_wind_links(&mut state.arena, &mut state.terrain, links);
            ran
        };
        let visible = self
            .session
            .state
            .live
            .arena
            .authored_model22()
            .iter()
            .any(|source| {
                source.active
                    && source.source_entity_index == source_slot
                    && source.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
            });
        if live {
            if let Err(message) =
                self.step_authored_model22_sub33340_eligible_targets(source_slot)
            {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
            if visible {
                if let Err(message) =
                    self.step_authored_model22_wind_pulse(source_slot, effect_lists)
                {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    return false;
                }
                if !self.session.replay_policy.legacy_wind_audio {
                    self.push_flight_effect(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::WhirlwindField,
                        entity_index: source_slot,
                        player_index: -1,
                        sound_id: 49,
                    });
                }
            }
        }
        live
    }

    pub(super) fn step_dynamic_authored_model76(&mut self, source_slot: u16) -> bool {
        // `sub_339B0` calls `sub_33C00` only on its state 0/1 route;
        // state 2 runs the terminal countdown and returns before the
        // collision/effect callback. Capture the pre-callback state
        // because a state-1 row may become state 2 after life--.
        let probe_collision = self
            .session
            .state
            .live
            .arena
            .authored_model76()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .is_some_and(|source| source.state != 2);
        let terrain = &self.session.state.live.terrain;
        let live = self
            .session
            .state
            .live
            .arena
            .step_authored_model76_slot(source_slot, terrain);
        if live && probe_collision {
            self.step_authored_model76_collision_effect(source_slot);
        }
        live
    }

    pub(super) fn step_dynamic_authored_model53(&mut self, source_slot: u16) -> bool {
        let source = self
            .world_objects()
            .authored_model53()
            .iter()
            .find(|row| row.active && row.source_entity_index == source_slot)
            .copied();
        if let Some(source) = source.filter(|row| row.life >= 0) {
            if source.control_flags & 2 == 0 {
                self.session
                    .state
                    .live
                    .arena
                    .prepare_sound(source_slot, source_slot, -1, 30);
            }
            let shift = 768_i32 * source.dword_0x10;
            let pulse = economy::damage::Class10Model0Step {
                live: true,
                first_impact: source.control_flags & 2 == 0,
                damage_pulse: true,
                owner_entity_index: source.entity_id,
                payload: (i32::from(source.subspell_index) / i32::from(source.max_life)) as u16,
                position: source.position,
            };
            let shape = ((shift / 4) as i16, 0, 512);
            self.apply_damage_pulse(pulse, shape, (u8::MAX, u8::MAX));
        }
        self.session
            .state
            .live
            .arena
            .step_authored_model53_slot(source_slot)
    }

    pub(in crate::native_world) fn sync_model76_targets_from_entities(&mut self) {
        let live = &mut self.session.state.live;
        sync_model76_targets_from_entities(&mut live.arena)
    }

    /// Apply the cadence-gated target mailbox half of remc2 `sub_33710`.
    /// The wind parent movement is already committed by the economy callback;
    /// this seam owns only the source collision-box test and the two target
    /// mailbox branches. `sub_33340` remains a separate movement/effect pass.
    pub(in crate::native_world) fn step_authored_model22_wind_pulse(
        &mut self,
        source_slot: u16,
        lists: Option<&area_damage::EffectLists>,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let teams = live.core.coop_teams();
        let actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
            .with_coop_teams(teams);
        if let Some((owner, experience)) =
            crate::world::fields::wind::apply_pulse(&mut live.arena, actors, source_slot, lists)?
        {
            award_source_spell_experience(live, owner, 21, i32::from(experience));
        }
        Ok(())
    }

    /// Apply the shared `sub_10C80(a2 = 0)` damage pulse emitted by a
    /// class-10/model-0 impact. Imported rows retain their lossless mailbox;
    /// typed Castle, Goat, Bee, Firefly, and Dragon rows receive the same
    /// additive owner/payload write through their authoritative carriers.
    pub(super) fn class10_model0_goat_overlap_slots(
        &self,
        step: economy::damage::Class10Model0Step,
    ) -> Vec<u16> {
        self.damage_pulse_goat_overlap_slots(
            step,
            (
                LEVEL2_FIREBALL_COLLISION_HALF_WIDTH,
                LEVEL2_FIREBALL_COLLISION_VERTICAL_OFFSET,
                LEVEL2_FIREBALL_COLLISION_HALF_HEIGHT,
            ),
        )
    }

    pub(super) fn damage_pulse_goat_overlap_slots(
        &self,
        step: economy::damage::Class10Model0Step,
        shape: (i16, i16, i16),
    ) -> Vec<u16> {
        let live = &self.session.state.live;
        damage_pulse_goat_overlap_slots(&live.goats, step, shape)
    }

    pub(super) fn apply_class10_model0_damage(
        &mut self,
        step: economy::damage::Class10Model0Step,
    ) {
        self.apply_damage_pulse(
            step,
            (
                LEVEL2_FIREBALL_COLLISION_HALF_WIDTH,
                LEVEL2_FIREBALL_COLLISION_VERTICAL_OFFSET,
                LEVEL2_FIREBALL_COLLISION_HALF_HEIGHT,
            ),
            (u8::MAX, u8::MAX),
        );
    }

    /// Shared sub_10C80 mailbox consumer; the source projectile supplies its
    /// collision dimensions (an arrow is not a Fireball-sized explosion).
    pub(super) fn apply_damage_pulse(
        &mut self,
        step: economy::damage::Class10Model0Step,
        shape: (i16, i16, i16),
        selector: (u8, u8),
    ) {
        let teams = self.core.coop_teams();
        let damage_to = |arena: &SourceArena, target| {
            area_damage::team_damage(teams, arena, step.owner_entity_index, target, i32::from(step.payload))
        };
        let accepts = |class, model| {
            selector.0 == u8::MAX
                || (selector.0 == class && (selector.1 == u8::MAX || selector.1 == model))
        };
        let radius = (i32::from(shape.0) + 255) / 256;
        let offsets = (-radius..=radius)
            .flat_map(|y| (-radius..=radius).map(move |x| (x as i8, y as i8)))
            .collect::<Vec<_>>();
        let generic_slots = source_map_search_slots(
            &self.session.state.live.arena.map_chains,
            step.position,
            &offsets,
        );
        let in_scope = |slot| shape.0 != 0 || generic_slots.contains(&slot);
        let overlaps_raw = |target: &EntitySnapshot| {
            let target_position = if target.index == self.session.state.live.core.state.entity_index
            {
                self.session.state.live.core.state.position
            } else {
                target.position
            };
            crate::combat::collision::source_entities_overlap(
                step.position,
                shape.0,
                shape.1,
                shape.2,
                target_position,
                target.array_pitch(),
                target.array_yaw(),
                target.array_fov(),
            )
        };

        let class3_model2 = self
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .filter(|target| {
                target.active
                    && target.life >= 0
                    && target.class == 3
                    && target.model == 2
                    && self
                        .session
                        .state
                        .live
                        .arena
                        .castle_at(target.index)
                        .is_none()
                    && target.source_id != step.owner_entity_index
                    && overlaps_raw(target)
            })
            .map(|target| target.index)
            .collect::<Vec<_>>();
        for target_slot in class3_model2 {
            if let Some(target) = self
                .session
                .state
                .live
                .arena
                .entities
                .get_mut(usize::from(target_slot))
            {
                target.apply_model76_mailbox(step.owner_entity_index, step.payload);
            }
        }

        let castle_targets = self
            .session
            .state
            .live
            .arena
            .live_castles()
            .filter(|castle| {
                castle.life >= 0
                    && castle.source_id_entity_index != step.owner_entity_index
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        castle.position,
                        castle.shift_pitch,
                        castle.shift_yaw,
                        castle.shift_fov,
                    )
            })
            .map(|castle| castle.source_entity_index)
            .collect::<Vec<_>>();
        for castle_slot in castle_targets {
            let arena = &mut self.session.state.live.arena;
            if let Some(damage) = damage_to(arena, castle_slot) {
                let _ = arena.submit_damage(castle_slot, damage, step.owner_entity_index);
            }
        }

        // sub_10C80 visits the model45 list independently of map cells.
        // Deliver to the House owner, not a raw projection overwritten at
        // its next ordinary callback.
        let houses = self
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .filter(|house| house.source_retained() && house.source_id != step.owner_entity_index)
            .filter(|house| {
                compare_axis_with_shift(
                    step.position,
                    shape.0,
                    shape.0,
                    house.position,
                    house.collision_half_width,
                    house.collision_half_depth,
                ) && self
                    .session
                    .definition
                    .collision_masks
                    .as_ref()
                    .is_some_and(|bank| {
                        crate::native_world::house_damage_occupancy(
                            bank,
                            &self.session.state.live.ordinary.house_build_footprints,
                            house,
                        )
                    })
            })
            .map(|house| house.entity_index)
            .collect::<Vec<_>>();
        for slot in houses {
            self.session
                .state
                .live
                .ordinary
                .houses
                .submit_source_damage(slot, step.payload, step.owner_entity_index);
        }

        let settlement_slots = self
            .session
            .state
            .live
            .arena
            .house_residents()
            .iter()
            .filter(|row| {
                row.active
                    && row.drawing_enabled
                    && row.life >= 0
                    && row.source_id != step.owner_entity_index
                    && accepts(5, row.model)
                    && in_scope(row.source_entity_index)
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        row.position,
                        row.collision_half_width,
                        row.collision_vertical_offset,
                        row.collision_half_height,
                    )
            })
            .map(|row| row.source_entity_index)
            .collect::<Vec<_>>();
        for slot in settlement_slots {
            let _ = self.session.state.live.arena.submit_settlement_damage(
                slot,
                i32::from(step.payload),
                step.owner_entity_index,
                crate::combat::actors::DamageWriter::Ordinary,
            );
        }

        let bee_slots = self
            .session
            .state
            .live
            .arena
            .bee_creatures()
            .iter()
            .filter(|bee| {
                bee.active
                    && accepts(bee.source_class, bee.model)
                    && in_scope(bee.source_entity_index)
                    && bee.drawing_enabled
                    && bee.life >= 0
                    && bee.entity_id != step.owner_entity_index
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        bee.position,
                        bee.shift_rot_x as i16,
                        bee.collision_vertical_offset,
                        bee.shift_rot_y as i16,
                    )
            })
            .map(|bee| bee.source_entity_index)
            .collect::<Vec<_>>();
        for target_slot in bee_slots {
            let _ = self.session.state.live.arena.submit_authored_bee_damage(
                target_slot,
                i32::from(step.payload),
                step.owner_entity_index,
            );
        }

        let firefly_slots = self
            .session
            .state
            .live
            .arena
            .authored_class5()
            .iter()
            .filter(|target| {
                target.active
                    && target.drawing_enabled
                    && target.life >= 0
                    && target.model == crate::native_world::creatures::firefly::FIREFLY_MODEL
                    && accepts(5, target.model)
                    && in_scope(target.source_entity_index)
                    && target.source_entity_index != step.owner_entity_index
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        target.position,
                        target.shift_rot_x,
                        0,
                        target.shift_rot_y,
                    )
            })
            .map(|target| target.source_entity_index)
            .collect::<Vec<_>>();
        for target_slot in firefly_slots {
            let _ = self
                .session
                .state
                .live
                .arena
                .submit_authored_firefly_damage(
                    target_slot,
                    i32::from(step.payload),
                    step.owner_entity_index,
                );
        }

        let archer_slots = self
            .session
            .state
            .live
            .arena
            .authored_class5()
            .iter()
            .filter(|target| {
                target.active
                    && target.drawing_enabled
                    && target.life >= 0
                    && target.model == crate::native_world::creatures::archer::mc2::ARCHER_MODEL
                    && accepts(5, target.model)
                    && in_scope(target.source_entity_index)
                    && target.source_entity_index != step.owner_entity_index
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        target.position,
                        target.shift_rot_x,
                        crate::native_world::creatures::archer::collision_vertical_offset(target.particle_index),
                        target.shift_rot_y,
                    )
            })
            .map(|target| target.source_entity_index)
            .collect::<Vec<_>>();
        for target_slot in archer_slots {
            let _ = self
                .session
                .state
                .live
                .arena
                .submit_authored_archer_damage(
                    target_slot,
                    step.owner_entity_index,
                    i32::from(step.payload),
                );
        }

        let defender_slots = self
            .session
            .state
            .live
            .arena
            .castle_defenders()
            .iter()
            .filter(|target| {
                target.active
                    && target.drawing_enabled()
                    && target.life >= 0
                    && accepts(5, 15)
                    && in_scope(target.source_entity_index)
                    && target.id_entity_index != step.owner_entity_index
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        target.position,
                        target.shift_rot_x,
                        target.collision_vertical_offset,
                        target.fov,
                    )
            })
            .map(|target| target.source_entity_index)
            .collect::<Vec<_>>();
        for target_slot in defender_slots {
            let _ = self.session.state.live.arena.submit_damage(
                target_slot,
                i32::from(step.payload),
                step.owner_entity_index,
            );
        }

        let goat_slots = self.damage_pulse_goat_overlap_slots(step, shape);
        for target_slot in goat_slots.into_iter().filter(|slot| {
            accepts(crate::goat::GOAT_CLASS, crate::goat::GOAT_MODEL) && in_scope(*slot)
        }) {
            let _ = self.session.state.live.goats.submit_source_damage(
                target_slot,
                step.payload,
                step.owner_entity_index,
            );
        }

        let dragon_root_slots = self
            .session
            .state
            .live
            .arena
            .authored_class5()
            .iter()
            .filter(|target| {
                target.active
                    && target.drawing_enabled
                    && target.life >= 0
                    && target.model == crate::native_world::creatures::dragon::DRAGON_MODEL
                    && accepts(5, target.model)
                    && in_scope(target.source_entity_index)
                    && target.source_entity_index != step.owner_entity_index
            })
            .filter_map(|target| {
                let render = self
                    .session
                    .state
                    .live
                    .arena
                    .objects
                    .authored_dragons()
                    .iter()
                    .find(|state| state.source_entity_index == target.source_entity_index)?;
                crate::combat::collision::source_entities_overlap(
                    step.position,
                    shape.0,
                    shape.1,
                    shape.2,
                    target.position,
                    render.render_pitch,
                    render.render_yaw,
                    render.render_fov,
                )
                .then_some(target.source_entity_index)
            })
            .collect::<Vec<_>>();
        let dragon_part_slots = self
            .session
            .state
            .live
            .arena
            .objects
            .authored_dragon_parts()
            .iter()
            .filter(|part| {
                part.active
                    && accepts(5, part.model)
                    && in_scope(part.source_entity_index)
                    && part.drawing_enabled
                    && part.life >= 0
                    && part.source_entity_index != step.owner_entity_index
                    && crate::combat::collision::source_entities_overlap(
                        step.position,
                        shape.0,
                        shape.1,
                        shape.2,
                        part.position,
                        part.render_pitch,
                        part.render_yaw,
                        part.render_fov,
                    )
            })
            .map(|part| part.source_entity_index)
            .collect::<Vec<_>>();
        for target_slot in dragon_root_slots.into_iter().chain(dragon_part_slots) {
            let _ = self
                .session
                .state
                .live
                .arena
                .objects
                .submit_authored_dragon_damage(
                    target_slot,
                    i32::from(step.payload),
                    step.owner_entity_index,
                );
        }

        for target_slot in generic_slots {
            let hit = self
                .session
                .state
                .live
                .arena
                .entities
                .get(usize::from(target_slot))
                .is_some_and(|target| {
                    target.active
                        && target.life >= 0
                        && target.source_id != step.owner_entity_index
                        && accepts(target.class, target.model)
                        && target.source_byte_38() & 1 != 0
                        && target.control_flags & 8 != 0
                        && (target.class != 3 || target.model != 2)
                        && (target.class != 10 || target.model != 45)
                        && (target.class != crate::goat::GOAT_CLASS
                            || target.model != crate::goat::GOAT_MODEL)
                        && overlaps_raw(target)
                });
            #[cfg(test)]
            let archer_damage_source = {
                let live = &self.session.state.live;
                (hit && target_slot == live.core.state.entity_index)
                    .then(|| CURRENT_ARCHER_CHILD_DAMAGE_SOURCE.with(|source| source.get()))
                    .flatten()
                    .map(|source| {
                        (
                            source,
                            live.arena
                                .handle(target_slot)
                                .expect("accepted player damage target"),
                            live.player_life,
                        )
                    })
            };
            if hit
                && let Some(damage) = damage_to(&self.session.state.live.arena, target_slot)
                && let Some(target) = self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .get_mut(usize::from(target_slot))
            {
                #[cfg(test)]
                let mailbox_before = (
                    target.source_wind_spell_payload(),
                    target.source_wind_spell_owner(),
                );
                target.apply_model76_mailbox(step.owner_entity_index, damage as u16);
                #[cfg(test)]
                if let Some((source, target_handle, player_life)) = archer_damage_source {
                    let mailbox_after = (
                        target.source_wind_spell_payload(),
                        target.source_wind_spell_owner(),
                    );
                    let event_cursor = self.session.state.live.arena.events().len();
                    ARCHER_CHILD_DAMAGE_RECEIPTS.with(|receipts| {
                        receipts.borrow_mut().push(ArcherChildDamageReceipt {
                            child: source.child,
                            parent: source.parent,
                            target: target_handle,
                            payload: step.payload,
                            attacker: step.owner_entity_index,
                            mailbox_before,
                            mailbox_after,
                            // This is the accepted mailbox write. The player
                            // consumes it and changes life on its later visit.
                            player_life_before: player_life,
                            player_life_after: self.session.state.live.player_life,
                            event_cursor,
                        });
                    });
                }
                #[cfg(test)]
                area_damage::trace_player_mailbox_write(
                    &self.session.state.live.arena,
                    target_slot,
                    Some(area_damage::PlayerMailboxSource::Other),
                );
            }
        }
    }

    /// Complete `sub_33C00`/`sub_10C80(a2 = 0)` owner path for authored
    /// Fire-Spheres. Each column-zero child scans the model-2 list, the
    /// source-exact MSPRD-backed model-45 list, then the generic map chains.
    /// One sound-3 event follows that child's scans iff any target was hit.
    pub(in crate::native_world) fn step_authored_model76_collision_effect(
        &mut self,
        source_slot: u16,
    ) {
        let Some(parent) = self
            .session
            .state
            .live
            .arena
            .authored_model76()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .copied()
        else {
            return;
        };
        let source_children = self
            .session
            .state
            .live
            .arena
            .model76_children()
            .iter()
            .filter(|child| {
                child.active && child.parent_entity_index == source_slot && child.column_index == 0
            })
            .copied()
            .collect::<Vec<_>>();
        if source_children.is_empty() {
            return;
        }
        let local_player_index = self.session.state.live.core.state.entity_index;
        let local_player_position = self.session.state.live.core.state.position;
        let teams = self.core.coop_teams();
        for child in source_children {
            let damage_to = |arena: &SourceArena, target| {
                area_damage::team_damage(
                    teams, arena, child.entity_id, target, i32::from(parent.subspell_index),
                )
            };
            let mut hit_count = 0_u16;
            let model2_slots = self
                .session
                .state
                .live
                .arena
                .entities
                .iter()
                .filter(|entity| {
                    entity.active
                        && entity.class == 3
                        && entity.model == 2
                        && entity.source_id != child.entity_id
                })
                .map(|entity| entity.index)
                .collect::<Vec<_>>();
            for target_index in model2_slots {
                let hit = self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .get(usize::from(target_index))
                    .is_some_and(|target| {
                        let target_position = if target.index == local_player_index {
                            local_player_position
                        } else {
                            target.position
                        };
                        model76_sub106c0_matches(
                            child.position,
                            child.collision_yaw,
                            child.collision_pitch,
                            child.collision_roll,
                            child.collision_fov,
                            target_position,
                            target.array_yaw(),
                            target.array_pitch(),
                            target.array_roll(),
                            target.array_fov(),
                        )
                    });
                if hit
                    && let Some(damage) = damage_to(&self.session.state.live.arena, target_index)
                {
                    if let Some(target) = self
                        .session
                        .state
                        .live
                        .arena
                        .entities
                        .get_mut(usize::from(target_index))
                    {
                        target.apply_model76_mailbox(child.entity_id, damage as u16);
                        #[cfg(test)]
                        area_damage::trace_player_mailbox_write(
                            &self.session.state.live.arena,
                            target_index,
                            Some(area_damage::PlayerMailboxSource::Other),
                        );
                        hit_count = hit_count.wrapping_add(1);
                    }
                }
            }

            let model45_slots = self
                .session
                .state
                .live
                .arena
                .entities
                .iter()
                .filter(|entity| entity.active && entity.class == 10 && entity.model == 45)
                .map(|entity| entity.index)
                .collect::<Vec<_>>();
            for target_index in model45_slots {
                let hit = self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .get(usize::from(target_index))
                    .is_some_and(|target| {
                        let selector = u16::from(target.level_gate.cast_unsigned());
                        compare_axis_with_shift(
                            child.position,
                            child.collision_pitch,
                            child.collision_roll,
                            target.position,
                            target.array_pitch(),
                            target.array_roll(),
                        ) && self
                            .session
                            .definition
                            .collision_masks
                            .as_ref()
                            .is_some_and(|bank| model76_model45_occupancy(bank, selector))
                    });
                if hit
                    && let Some(damage) = damage_to(&self.session.state.live.arena, target_index)
                {
                    if let Some(target) = self
                        .session
                        .state
                        .live
                        .arena
                        .entities
                        .get_mut(usize::from(target_index))
                    {
                        target.apply_model76_mailbox(child.entity_id, damage as u16);
                        #[cfg(test)]
                        area_damage::trace_player_mailbox_write(
                            &self.session.state.live.arena,
                            target_index,
                            Some(area_damage::PlayerMailboxSource::Other),
                        );
                        hit_count = hit_count.wrapping_add(1);
                    }
                }
            }

            let generic_slots =
                model76_map_search_slots(&self.session.state.live.arena.map_chains, child);
            for target_index in generic_slots {
                let hit = self
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .get(usize::from(target_index))
                    .is_some_and(|target| {
                        let target_position = if target.index == local_player_index {
                            local_player_position
                        } else {
                            target.position
                        };
                        target.active
                            && target.source_id != child.entity_id
                            && (target.class != 3 || target.model != 2)
                            && target.source_byte_38() & 1 != 0
                            && target.control_flags & 8 != 0
                            && (target.class != 10 || target.model != 45)
                            && model76_sub106c0_matches(
                                child.position,
                                child.collision_yaw,
                                child.collision_pitch,
                                child.collision_roll,
                                child.collision_fov,
                                target_position,
                                target.array_yaw(),
                                target.array_pitch(),
                                target.array_roll(),
                                target.array_fov(),
                            )
                    });
                if hit
                    && let Some(damage) = damage_to(&self.session.state.live.arena, target_index)
                {
                    if let Some(target) = self
                        .session
                        .state
                        .live
                        .arena
                        .entities
                        .get_mut(usize::from(target_index))
                    {
                        target.apply_model76_mailbox(child.entity_id, damage as u16);
                        #[cfg(test)]
                        area_damage::trace_player_mailbox_write(
                            &self.session.state.live.arena,
                            target_index,
                            Some(area_damage::PlayerMailboxSource::Other),
                        );
                        hit_count = hit_count.wrapping_add(1);
                    }
                }
            }

            if hit_count != 0 {
                self.session.state.live.arena.events.push(
                    EconomyEvent::FireSphereCollisionSound {
                        source_entity_index: parent.source_entity_index,
                        sound_id: 3,
                    },
                );
            }
        }
    }

    /// Bounded eligible-target branch of remc2 `sub_33340`.
    ///
    /// The source scans map-cell candidates, applies `sub_33810`, then runs a
    /// distance-banded movement/hit callback for the admitted class-2,
    /// class-3, class-5, and class-10 targets. Model 0 retains its
    /// linked-player roll/speed feedback; all other models use the source's
    /// wider turn/RNG bands.
    pub(in crate::native_world) fn step_authored_model22_sub33340_eligible_targets(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        use crate::world::fields::wind;
        let live = &mut self.session.state.live;
        let Some(parent) = live
            .arena
            .authored_model22()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .copied()
        else {
            return Ok(());
        };
        let candidates = wind::target_slots(&live.arena.map_chains, parent.position);
        let mut experience = 0_u16;
        for slot in candidates {
            let Some(source) = live.arena.entities.get(usize::from(slot)).cloned() else {
                continue;
            };
            let target = area_damage::source_actor(
                &mut live.arena,
                Some(
                    area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                        .with_collision_shapes(self.session.definition.collision_shapes()),
                ),
                slot,
            );
            if parent.control_flags & ENTITY_DRAW_DISABLED_BIT != 0 {
                live.arena.clear_wind_flags(slot);
                live.ordinary.villagers.clear_wind_flags(slot);
                live.ordinary.houses.clear_wind_flags(slot);
                live.goats
                    .clear_external_wind_flags(&mut live.arena, slot);
                let flags = target
                    .as_ref()
                    .map_or(source.control_flags, |target| target.control_flags);
                live.arena.entities[usize::from(slot)]
                    .set_control_flags(wind::clear_flags(flags));
                if slot == live.core.state.entity_index {
                    live.shared_spells
                        .player_entity
                        .set_control_flags(wind::clear_flags(flags));
                    live.shared_spells
                        .sync_typed_spell_parent_caches_from_player_entity();
                }
                continue;
            }
            let Some(target) = target else {
                continue;
            };
            let action = if let Some(current) = live.arena.live_arena_cursor_row(slot) {
                live.arena
                    .live_arena_class_action(slot, current.kind)
                    .map(|(_, action)| action)
                    .ok_or_else(|| {
                        format!("Wind target {slot} lost current {:?} action", current.kind)
                    })?
            } else {
                source.action
            };
            if !wind::accepts(
                parent.entity_id,
                target.source_id,
                target.class,
                target.model,
                action,
            ) {
                continue;
            }
            let parameters = source.parameter_relation.and_then(|index| {
                self.session
                    .definition
                    .presentation
                    .entity_parameters
                    .get(usize::from(index))
            });
            let mut actor = wind::Actor::from_source(&source, parameters.map(|p| p.as_slice()));
            actor.position = target.position;
            actor.class = target.class;
            actor.model = target.model;
            actor.flags = target.control_flags;
            actor.half_height = target.shape.half_height;
            actor = live.arena.wind_actor(slot, actor).unwrap_or(actor);
            actor = live.ordinary.villagers.wind_actor(slot).unwrap_or(actor);
            if let Some(goat) = live
                .goats
                .goats()
                .iter()
                .find(|g| g.active && g.entity_index == slot)
            {
                actor.position = goat.position;
                actor.yaw = goat.yaw;
                actor.rng = goat.rng;
                actor.flags = goat.control_flags;
                actor.move_heading = goat.initial_lifetime;
            }
            let local_player = slot == live.core.state.entity_index;
            if local_player {
                actor.position = live.core.state.position;
                actor.yaw = live.core.state.yaw;
            }
            let motion = wind::force_actor(
                parent,
                actor,
                &live.terrain,
                self.session.definition.profile == FlightProfile::CAVE,
            );
            // Publish the old and new terrain heads before a family writer
            // (notably Goat) updates its shared map-chain projection.
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                slot,
                motion.actor.position,
                true,
                false,
            )?;
            live.arena.apply_wind_motion(slot, motion);
            live.ordinary.villagers.apply_wind_motion(slot, motion);
            live.goats
                .apply_external_motion(&mut live.arena, slot, motion)?;
            motion.write_source(&mut live.arena.entities[usize::from(slot)]);
            if local_player {
                motion.write_source(&mut live.shared_spells.player_entity);
                live.shared_spells
                    .sync_typed_spell_parent_caches_from_player_entity();
                live.core.state.position = motion.actor.position;
                live.core.state.yaw = motion.actor.yaw;
                if let Some(speed) = motion.actual_speed {
                    live.core.state.actual_speed = speed;
                }
                if live.core.state.roll_accumulator < 256 {
                    live.core.state.roll_accumulator = live
                        .core
                        .state
                        .roll_accumulator
                        .wrapping_add(motion.player_roll_delta);
                }
            }
            if let EntitySpecialRelation::PlayerState(player_slot) = source.special_relation {
                if let Some(player) = live.core.players.iter_mut().find(|p| p.slot == player_slot) {
                    let roll = player.roll_0x155();
                    if roll < 256 {
                        player.set_roll_0x155(roll.wrapping_add(motion.player_roll_delta));
                    }
                }
            }
            if motion.contact
                && let Some(damage) = area_damage::team_damage(
                    live.core.coop_teams(), &live.arena, parent.entity_id, slot,
                    i32::from(parent.subspell_index),
                )
            {
                experience = experience.wrapping_add(1);
                if local_player {
                    // The player callback consumes this same lossless source mailbox.
                    live.arena.entities[usize::from(slot)]
                        .apply_wind_model45_mailbox(parent.entity_id, damage as u16);
                } else {
                    area_damage::contact(
                        &mut live.arena,
                        Some(area_damage::ActorDomains::new(
                            &mut live.goats,
                            &mut live.ordinary,
                        )),
                        slot,
                        damage as u16,
                        parent.entity_id,
                    )?;
                }
            }
        }
        if experience != 0 {
            award_source_spell_experience(live, parent.entity_id, 21, i32::from(experience));
        }
        Ok(())
    }
}

fn sync_model76_targets_from_entities(arena: &mut SourceArena) {
    let source_arena = &mut *arena;
    for source in &mut source_arena.objects.authored_model76 {
        let Some(target) = source_arena
            .entities
            .get(usize::from(source.target_entity_index))
            .filter(|target| target.active)
        else {
            source.target_control_flags = ENTITY_DRAW_DISABLED_BIT;
            source.target_life = -1;
            continue;
        };
        source.target_position = target.position;
        source.target_pitch = target.array_pitch();
        source.target_height_offset = target.array_yaw();
        source.target_control_flags = target.control_flags;
        source.target_life = target.life;
    }
}

fn damage_pulse_goat_overlap_slots(
    goats: &GoatFamily,
    step: economy::damage::Class10Model0Step,
    shape: (i16, i16, i16),
) -> Vec<u16> {
    goats
        .goats()
        .iter()
        .filter(|goat| {
            goat.active
                && goat.life >= 0
                && goat.control_flags & 8 != 0
                && goat.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
                && goat.source_id != step.owner_entity_index
                && crate::combat::collision::source_entities_overlap(
                    step.position,
                    shape.0,
                    shape.1,
                    shape.2,
                    goat.position,
                    goat.collision_half_width,
                    goat.collision_vertical_offset,
                    goat.collision_half_height,
                )
        })
        .map(|goat| goat.entity_index)
        .collect()
}
