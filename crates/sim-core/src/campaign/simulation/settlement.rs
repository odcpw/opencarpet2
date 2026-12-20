use super::award_source_spell_experience;
use crate::FlightEvent;
use crate::native_world::{
    HouseStepEvent, ArenaObjectKind, Mc2DispatchEvent, Mc2Simulation, NativeWorldError,
    Result, VillagerStepEffect, area_damage, economy, source_target,
};
use std::collections::BTreeSet;

impl Mc2Simulation {
    pub(super) fn visit_house_resident(
        &mut self,
        pass: u8,
        source_slot: u16,
        pass_start_settlement_building_slots: &[u16],
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        if let Some(step) = live.ordinary.step_settlement_source(
            &mut live.arena,
            &mut live.terrain,
            source_slot,
            pass_start_settlement_building_slots,
            &mut live.core.runtime,
            pass_start_class5_model_slots,
            pass_start_class3_slots,
            &self.session.definition.presentation.particles,
        )? {
            for (owner, family) in step.spell_awards {
                award_source_spell_experience(live, owner, family, 1);
            }
            if let Some(entity) = step.feedback_entity {
                if live.lockstep_tick.is_some()
                    && (entity == live.core.state.entity_index
                        || live.core.participant_flights.iter().any(|row| {
                            row.as_ref()
                                .is_some_and(|row| row.state.entity_index == entity)
                        }))
                {
                    crate::native_world::creatures::archer::mc2::set_player_alert_ticks(
                        &mut live.arena,
                        entity,
                    );
                }
                if let Some(dispatcher) = live.rival_wizards.get_mut_in_arena(&live.arena, entity)
                {
                    let _ = dispatcher.apply_class5_player_feedback(entity);
                }
            }
            self.append_new_economy_events(pass, source_slot);
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: ArenaObjectKind::HouseResident,
            });
        }
        Ok(())
    }

    pub(super) fn visit_house(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        // AddHouse0A_2D_38330 samples the live building position
        // before snapping its Z to terrain, after surviving damage.
        let ambient_house = self
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .find(|house| {
                house.entity_index == source_slot
                    && house.active
                    && house.action == crate::house::HOUSE_LIVE_ACTION
                    && house.parameter.produces_villagers()
            })
            .map(|house| house.position);
        let clears_protection = self
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .any(|house| {
                house.entity_index == source_slot
                    && house.active
                    && house.action == crate::house::HOUSE_REMOVE_ACTION
                    && house.parameter.destruction_successor == 0
                    && house.building_index == 68
            });
        let demolition_group = self
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .find(|house| {
                house.entity_index == source_slot
                    && house.active
                    && house.action == crate::house::HOUSE_REMOVE_ACTION
                    && house.parameter.destruction_successor == 0
            })
            .map(|house| house.xtype)
            .filter(|group| *group != 0);
        match self.step_house_sink_with_rollback(source_slot) {
            Ok(events) => {
                if !self.session.replay_policy.legacy_building_audio
                    && let Some(position) = ambient_house
                    && self
                        .session
                        .state
                        .live
                        .ordinary
                        .houses()
                        .iter()
                        .any(|house| {
                            house.entity_index == source_slot
                                && house.active
                                && house.action == crate::house::HOUSE_LIVE_ACTION
                        })
                {
                    let state = &mut self.session.state.live.core.state;
                    let distance = crate::distance_3d_wrapped(position, state.position) as i32;
                    state.ambient_loop_31_distance = state.ambient_loop_31_distance.min(distance);
                }
                if let Some(group) = demolition_group {
                    // RemoveCastleStage publishes xtype BEFORE hiding
                    // its own row. Keep that row live across the group
                    // allocator rebuild; otherwise its reward can reuse
                    // the currently executing slot before the epilogue.
                    let live = &mut self.session.state.live;
                    let house = live
                        .ordinary
                        .houses
                        .house_mut(source_slot)
                        .expect("demolition retains its House carrier");
                    house.active = true;
                    house.control_flags &= !crate::campaign::source_record::SOURCE_DISABLED_FLAG;
                    live.ordinary
                        .publish_house_source(&mut live.arena, source_slot);
                    let result = self.consume_authored_group(pass, source_slot, u16::from(group));
                    let live = &mut self.session.state.live;
                    let house = live
                        .ordinary
                        .houses
                        .house_mut(source_slot)
                        .expect("group publication cannot reclaim its live producer");
                    house.active = false;
                    house.control_flags |= crate::campaign::source_record::SOURCE_DISABLED_FLAG;
                    live.ordinary
                        .publish_house_source(&mut live.arena, source_slot);
                    result?;
                }
                if clears_protection {
                    assert!(
                        self.session
                            .state
                            .live
                            .core
                            .runtime
                            .set_registered_protection_slot(0),
                        "validated runtime retains source word3654A"
                    );
                }
                for event in &events {
                    if self.session.replay_policy.legacy_economy_audio
                        && !self.session.replay_policy.legacy_possession_audio
                        && let HouseStepEvent::Possessed {
                            owner_entity_index, ..
                        } = *event
                    {
                        self.push_flight_effect(FlightEvent::PrepareSound {
                            #[cfg(test)]
                            audio_site: crate::MissionAudioSite::PossessionResolution,
                            entity_index: owner_entity_index,
                            player_index: -1,
                            sound_id: crate::spells::possession::POSSESSION_SOUND,
                        });
                    }
                    if let HouseStepEvent::RemoveFootprint { entity_index, .. } = *event
                        && let Some(entity) = self
                            .session
                            .state
                            .live
                            .arena
                            .entities
                            .get_mut(usize::from(entity_index))
                    {
                        // Source action 53 calls DisableEntityDrawing;
                        // class-zero/map unlink belongs to the next
                        // UpdateEntities prologue.
                        entity.disable_drawing();
                    }
                }
                self.append_new_economy_events(pass, source_slot);
                self.push_dispatch_effect(Mc2DispatchEvent::House {
                    pass,
                    source_slot,
                    events: events.into_boxed_slice(),
                });
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    pub(super) fn visit_villager(
        &mut self,
        pass: u8,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        pass_start_settlement_building_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let step = live.ordinary.step_villager_source(
            &mut live.arena,
            &mut live.terrain,
            source_slot,
            pass_start_settlement_building_slots,
            &mut live.core.runtime,
            pass_start_class5_model_slots,
            pass_start_class3_slots,
            &self.session.definition.presentation.particles,
        )?;
        for (owner, family) in step.spell_awards {
            award_source_spell_experience(live, owner, family, 1);
        }
        let effects = step.effects;
        self.session
            .state
            .live
            .ordinary
            .apply_villager_effects(&effects);
        // The ordinary family sink has already completed ordered
        // mana/burst/hide effects; retain only player feedback here.
        for effect in &effects {
            if let VillagerStepEffect::TargetPlayer {
                player_source_entity_index,
            } = effect
            {
                if self.lockstep_tick.is_some()
                    && self
                        .human_slot_for_entity(*player_source_entity_index)
                        .is_some()
                {
                    crate::native_world::creatures::archer::mc2::set_player_alert_ticks(
                        &mut self.session.state.live.arena,
                        *player_source_entity_index,
                    );
                }
                if let Some(handle) = self
                    .session
                    .state
                    .live
                    .arena
                    .handle(*player_source_entity_index)
                    && let Some(dispatcher) =
                        self.session.state.live.rival_wizards.get_mut(handle)
                {
                    let _ = dispatcher.apply_class5_player_feedback(*player_source_entity_index);
                }
            }
        }
        self.append_new_economy_events(pass, source_slot);
        self.push_dispatch_effect(Mc2DispatchEvent::Villager {
            pass,
            source_slot,
            effects: effects.into_boxed_slice(),
        });
        Ok(())
    }

    pub(super) fn visit_dolmen(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let contacts = {
            let live = &self.session.state.live;
            let player_slots = live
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
                .map(|(_, player)| player.entity_index)
                .collect::<Vec<_>>();
            live.ordinary.dolmen_source_contacts(
                &live.arena,
                source_target::Context {
                    spells: Some(&live.shared_spells),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                },
                source_slot,
                &player_slots,
            )?
        };
        for parent in contacts {
            self.commit_source_parent_control(&parent, parent.control_flags | 0x1000)
                .map_err(|error| error.to_string())?;
        }
        let live = &mut self.session.state.live;
        let original = live.arena.handle(source_slot);
        let step = live
            .ordinary
            .step_dolmen_source_pose(source_slot, &live.terrain)?;
        // 65080 tests contact first, then writes Z at this same source
        // address. Publish only that field for later target/sprite reads.
        if original.is_some()
            && live.arena.handle(source_slot) == original
            && let Some(current) = live
                .arena
                .entities
                .get_mut(usize::from(source_slot))
                .filter(|row| row.active && (row.class, row.model, row.action) == (2, 2, 6))
        {
            current.position.z = step.position.z;
            current.record[84..86].copy_from_slice(&step.position.z.to_le_bytes());
        }
        self.push_dispatch_effect(Mc2DispatchEvent::Dolmen { pass, step });
        Ok(())
    }

    pub(super) fn visit_castle_root(
        &mut self,
        pass: u8,
        source_slot: u16,
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
        pass_start_castle_root_slots: &BTreeSet<u16>,
    ) -> std::result::Result<(), String> {
        {
            let live = &mut self.session.state.live;
            let model45_slots = effect_lists.model45_slots(&live.arena).to_vec();
            economy::castle_construction::begin_construction(
                &mut live.ordinary.houses,
                &mut live.arena,
                source_slot,
                &model45_slots,
            )?;
        }
        let holder_update = self
            .session
            .state
            .live
            .arena
            .castle_holder_source_visit(source_slot);
        let reset_free_slots = self
            .session
            .baseline
            .arena
            .objects
            .slots
            .free_slots
            .clone();
        let remove_rival_castle_spell =
            self.session.definition.source_terrain_graphics_flags() & 4 != 0;
        // Construction states 3/5 call sub_5F890 before NewEvent,
        // including when that allocation fails or replaces a row.
        // State 2 releases before resetting word2e; 6D880 acts on
        // this root's word2c only if its actual holder resolves.
        if let Some((owner, busy)) = holder_update {
            let holder = self.commit_castle_holder_source_update(owner, busy)?;
            if !busy && holder.is_some() {
                self.session
                    .state
                    .live
                    .arena
                    .clear_castle_release_cooldown(source_slot);
            }
        }
        let site_class3_slots = if effect_lists.is_current(&self.session.state.live.arena) {
            pass_start_class3_slots
        } else {
            &[]
        };
        let castle_sound_source = self
            .session
            .state
            .live
            .arena
            .castle_entry(source_slot)
            .copied();
        let advanced = self
            .session
            .state
            .live
            .step_castle_action_with_player_state(
                source_slot,
                &reset_free_slots,
                remove_rival_castle_spell,
                Some(site_class3_slots),
                effect_lists.mana_chain(),
            );
        self.session.state.live.sync_castle_player_relations();
        // Publish the source handler's economy sidecars before
        // the coarse Castle wrapper, matching the handler-first
        // ApplyEvents cursor order used by dynamic rows.
        self.append_new_economy_events_with_castle_source(
            pass,
            source_slot,
            castle_sound_source,
            None,
        );
        if pass_start_castle_root_slots.contains(&source_slot) {
            self.push_dispatch_effect(Mc2DispatchEvent::Castle {
                pass,
                source_slot,
                advanced,
            });
        } else {
            // Preserve the established public observation for a
            // root born into a higher numeric slot during this
            // pass. The handler still runs immediately; only its
            // compatibility receipt remains the dynamic family-1
            // projection used before the scheduler cutover.
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: ArenaObjectKind::CastleRoot,
            });
        }
        Ok(())
    }

    pub(super) fn step_dynamic_castle_defender(&mut self, pass: u8, source_slot: u16) -> bool {
        let live = &mut self.session.state.live;
        let collector_source = live
            .arena
            .castle_children()
            .iter()
            .find(|row| row.active && row.source_entity_index == source_slot)
            .copied();
        let target_slot = collector_source.map_or(0, |row| row.target_sphere_slot);
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            collision_shapes: self.session.definition.collision_shapes(),
            map_type: Some(live.terrain.map_type()),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let target = match source_target::collector_target(&live.arena, context, target_slot) {
            Ok(target) => target,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
        };
        let mut consumer = source_target::CastleCollectorConsumer {
            target,
            entities: &mut live.arena.entities,
            shared: &mut live.shared_spells,
        };
        let result = live
            .arena
            .objects
            .step_castle_defender_slot_with_consumer(source_slot, &live.terrain, &mut consumer);
        source_target::publish_collector_player_resources(
            &live.arena,
            &mut live.shared_spells,
            &mut live.rival_wizards,
            target_slot,
        );
        self.append_new_economy_events_with_castle_source(
            pass,
            source_slot,
            None,
            collector_source,
        );
        result
    }

    pub(super) fn step_dynamic_castle_auxiliary(
        &mut self,
        pass: u8,
        source_slot: u16,
        auxiliary_membership: Option<&economy::castle_children::CastleAuxiliaryMembership>,
    ) -> bool {
        let live = &mut self.session.state.live;
        let current_membership;
        let membership = match auxiliary_membership {
            Some(membership) => membership,
            None => {
                current_membership = live
                    .arena
                    .objects
                    .castle_auxiliary_membership(&live.arena.entities);
                &current_membership
            }
        };
        match crate::native_world::creatures::creature_15::mc2::step_source_runtime(
            &mut live.arena,
            &mut live.core.runtime,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            membership,
        ) {
            Ok(step) => {
                if step.effects.target_music == Some(live.core.state.entity_index) {
                    live.core.state.music_countdown = 100;
                }
                if let Some((owner, family)) = step.effects.feedback {
                    award_source_spell_experience(live, owner, family, 1);
                }
                step.map_synced
            }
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

    pub(super) fn step_house_sink_with_rollback(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<Vec<HouseStepEvent>, String> {
        let historical_demolition = self.session.replay_policy.legacy_house_demolition_source_order;
        let before = self
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .find(|house| house.entity_index == source_slot && house.active)
            .copied();
        if let Some(house) = before.filter(|house| {
            house.action == crate::house::HOUSE_REMOVE_ACTION
                && house.parameter.destruction_successor != 0
        }) {
            // RemoveCastleStage's successor branch constructs the replacement
            // without demolishing the old BUILD footprint or firing xtype yet.
            let authored = self
                .session
                .state
                .live
                .arena
                .authored_house_record(source_slot)
                .unwrap_or(0);
            let raw = &self.session.state.live.arena.entities[usize::from(source_slot)];
            let base_z = i16::from_le_bytes(raw.record[162..164].try_into().unwrap());
            let footprint = self
                .session
                .state
                .live
                .ordinary
                .house_build_footprints
                .get(&house.building_index)
                .cloned()
                .ok_or("successor lost its source BUILD footprint")?;
            let events = {
                let live = &mut self.session.state.live;
                live.ordinary
                    .step_house_action_52(source_slot, &live.terrain)
            };
            let replacement = self.allocate_authored_house_construction(
                authored,
                house.parameter.destruction_successor,
                house.xtype,
                house.position,
                Some(base_z),
            );
            let live = &mut self.session.state.live;
            if let Some(slot) = replacement {
                let next = live
                    .ordinary
                    .houses
                    .house_mut(slot)
                    .expect("new House carrier");
                next.owner_entity_index = house.owner_entity_index;
                if house.owner_entity_index != 0 {
                    next.control_flags |= 1;
                }
                live.ordinary.publish_house_source(&mut live.arena, slot);
                live.core
                    .runtime
                    .replace_open_type2_target(source_slot, slot);
                live.terrain.clear_replaced_house_protection(
                    house.position, &footprint, historical_demolition,
                );
            } else if let Some(old) = live.ordinary.houses.house_mut(source_slot) {
                old.parameter.destruction_successor = 0;
            }
            live.ordinary
                .publish_house_source(&mut live.arena, source_slot);
            return Ok(events);
        }
        let live = &mut self.session.state.live;
        // Keep the cheap callback snapshot; actor burial begins only in the
        // nonempty terrain sink below.
        let houses_before = live.ordinary.houses.clone();
        let events = live
            .ordinary
            .step_house_action_52(source_slot, &live.terrain);
        // An empty event list cannot mutate or fail in the terrain/economy
        // sink. Keep every ordinary callback write, including phase and Z,
        // without copying the world-sized rollback carriers on that path.
        if events.is_empty() {
            live.ordinary
                .publish_house_source(&mut live.arena, source_slot);
            return Ok(events);
        }
        // The callback above owns only ordinary House state; these domains
        // are still exactly their pre-callback values when first needed.
        let economy_before = live.arena.clone();
        let terrain_before = live.terrain.clone();
        let villagers_before = live.ordinary.villagers.clone();
        let goats_before = live.goats.clone();
        match live.ordinary.apply_house_terrain_events(
            &mut live.arena,
            &mut live.goats,
            &events,
            &mut live.terrain,
            historical_demolition,
        ) {
            Ok(()) => {
                if events
                    .iter()
                    .any(|event| matches!(event, HouseStepEvent::ConstructionCompleted { .. }))
                    && let Some(previous) = before
                {
                    live.arena.entities[usize::from(source_slot)].record[162..164]
                        .copy_from_slice(&previous.position.z.to_le_bytes());
                }
                live.ordinary
                    .publish_house_source(&mut live.arena, source_slot);
                Ok(events)
            }
            Err(error) => {
                live.ordinary.houses = houses_before;
                live.ordinary.villagers = villagers_before;
                live.goats = goats_before;
                live.arena = economy_before;
                live.terrain = terrain_before;
                Err(format!("Level 2 House sink failed: {error}"))
            }
        }
    }

    pub(super) fn step_mana_sphere_source_slot(&mut self, source_slot: u16) -> Result<bool> {
        use crate::world::mana::{MANA_SPHERE_NEUTRAL_RENDER_BASE, owned_mana_sphere_render_base};
        let live = &mut self.session.state.live;
        // Reject malformed source colors before mutating the sphere. The
        // callback resolves its final raw owner after mailbox/merge handling.
        if live.core.players.iter().any(|player| {
            player.entity_index != 0
                && owned_mana_sphere_render_base(usize::from(player.player_color_index())).is_none()
        }) {
            return Err(NativeWorldError::new(
                "campaign owner color is out of bounds",
            ));
        }
        live.route_shared_treasury_sphere(source_slot);
        let players = &live.core.players;
        let attraction_slot = live
            .arena
            .objects
            .spheres()
            .iter()
            .find(|sphere| {
                sphere.active
                    && sphere.source_entity_index == source_slot
                    && sphere.control_flags & 0x800 == 0
            })
            .map_or(0, |sphere| sphere.attraction_source_entity_index);
        let attraction_target = if attraction_slot == 0 {
            None
        } else {
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                collision_shapes: self.session.definition.collision_shapes(),
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            source_target::read(&live.arena, context, attraction_slot)
                .map_err(NativeWorldError::new)?
                .map(|target| target.position)
                .or_else(|| {
                    live.arena
                        .entities
                        .first()
                        .map(|sentinel| sentinel.position)
                })
        };
        Ok(live
            .arena
            .objects
            .step_mana_sphere_slot_with_owner_resources(
                source_slot,
                &live.terrain,
                &mut live.arena.entities,
                |relation| {
                    players
                        .iter()
                        .find(|player| relation != 0 && player.entity_index == relation)
                        .and_then(|player| owned_mana_sphere_render_base(usize::from(player.player_color_index())))
                        .unwrap_or(MANA_SPHERE_NEUTRAL_RENDER_BASE)
                },
                |economy, rows, slot| economy.current_owner_resources(rows, slot),
                attraction_target,
            ))
    }
}
