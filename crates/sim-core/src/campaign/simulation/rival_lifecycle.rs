use crate::native_world::{
    Mc2DispatchEvent, Mc2Simulation, NativeWorldError, RenderableMapSeed, Result, area_damage,
    creatures, source_target,
};
use std::collections::{BTreeMap, BTreeSet};

impl Mc2Simulation {
    pub(super) fn visit_rival_flight(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
    ) -> std::result::Result<(), String> {
        let target_handle = self
            .session
            .state
            .live
            .arena
            .handle(source_slot)
            .ok_or_else(|| format!("Nyphur source slot {source_slot} lost its generation"))?;
        if self
            .session
            .state
            .live
            .rival_wizards
            .get(target_handle)
            .is_none()
        {
            return Err(format!(
                "rival source slot {source_slot} has no owner-bound player dispatcher"
            ));
        }
        let action = self.session.state.live.arena.entities[usize::from(source_slot)].action;
        if action == 2 {
            self.step_rival_wizard_dying_action(source_slot, effect_lists.mana_chain())?;
            return Ok(());
        }
        if action == 3 {
            self.step_rival_wizard_banished_action(source_slot)?;
            return Ok(());
        }
        let prelude = {
            let live = &mut self.session.state.live;
            let player = live
                .core
                .players
                .iter()
                .find(|player| player.entity_index == source_slot && player.is_ai)
                .ok_or_else(|| format!("rival source slot {source_slot} has no player"))?;
            if !live
                .rival_wizards
                .sync_owner_inventory(target_handle, player, &live.arena)
            {
                return Err(format!(
                    "rival source slot {source_slot} has no owner-bound player dispatcher"
                ));
            }
            let castles = live
                .arena
                .live_castles()
                .filter(|root| {
                    live.arena
                        .castle_for_owner(root.owner_entity_index)
                        .is_some_and(|bound| bound.source_entity_index == root.source_entity_index)
                })
                .copied()
                .collect::<Vec<_>>();
            let occupied_typed_slots = live
                .arena
                .objects
                .live_arena_slots()
                .into_iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>();
            live.rival_wizards
                .with_owner_mut(target_handle, |dispatcher| {
                    dispatcher.prepare_directional_upkeep(
                        source_slot,
                        &mut live.arena.entities,
                        &castles,
                        &live.core.players,
                        &occupied_typed_slots,
                    )
                })
                .ok_or_else(|| format!("Nyphur source slot {source_slot} lost its dispatcher"))?
                .map_err(|error| error.to_string())?
        };
        if prelude.admitted() {
            let outcome = self.consume_directional_actor_mailbox(pass, source_slot)?;
            let live = &mut self.session.state.live;
            if live.arena.handle(source_slot) != Some(target_handle) {
                // Effect allocation may replace the current fixed
                // address. Its new occupant still owns the epilogue.
                return Ok(());
            }
            live.rival_wizards
                .with_owner_mut(target_handle, |dispatcher| {
                    dispatcher.apply_directional_feedback(
                        &mut live.arena.entities[usize::from(source_slot)],
                        outcome.duel_consumed,
                        outcome.steal_consumed,
                        outcome.steal_attacker_resolved,
                    );
                });
        }
        let move_speed_flag = self
            .session
            .state
            .live
            .core
            .context
            .effects
            .as_ref()
            .map_or(0, |effects| effects.move_speed_flag);
        let active_level_color_index = self
            .session
            .state
            .live
            .shared_spells
            .local_player
            .player_color_index();
        let castle_holder = {
            let live = &self.session.state.live;
            live.core
                .players
                .iter()
                .find(|player| player.entity_index == source_slot)
                .and_then(|player| live.arena.handle(player.enabled_spell_holders[2]))
        };
        // Read current occupants reached from the actual pass-start
        // heads. NewEvent can replace an address and cut its next link
        // before this wizard's visit; direct word96 remains a pointer.
        let class5_buckets = effect_lists.class5_current_slots(&self.session.state.live.arena);
        let mana_slots = effect_lists.mana_chain().current_slots(
            &self.session.state.live.arena,
            &self.session.state.live.arena.entities,
        );
        let current_targets = {
            let live = &self.session.state.live;
            let mut slots = class5_buckets
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>();
            slots.extend(mana_slots.iter().copied());
            if live.lockstep_tick.is_some() {
                slots.extend(self.human_targets().map(|(_, entity, _)| entity));
            }
            let direct = live.arena.entities[usize::from(source_slot)].source_word_96();
            if direct != 0 {
                slots.insert(direct);
            }
            let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
            context.spells = Some(&live.shared_spells);
            context.collision_shapes = self.session.definition.collision_shapes();
            slots
                .into_iter()
                .map(|slot| source_target::rival_target_record(&live.arena, context, slot))
                .collect::<std::result::Result<Vec<_>, _>>()?
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        let target_handles = current_targets
            .iter()
            .filter_map(|row| {
                self.session
                    .state
                    .live
                    .arena
                    .handle(row.index)
                    .map(|handle| (row.index, handle))
            })
            .collect::<BTreeMap<_, _>>();
        let mut target_relation_writes = Vec::new();
        let dispatch = {
            let live = &mut self.session.state.live;
            let castle_profile = |tier| {
                live.source_spell_profile(2, tier, source_slot)
                    .ok_or_else(|| {
                        format!("rival {source_slot} has no Castle profile for tier {tier}")
                    })
            };
            let castle_profiles = [castle_profile(0)?, castle_profile(1)?, castle_profile(2)?];
            #[cfg(test)]
            let damage_event_cursor = live.arena.events().len();
            let terrain = &mut live.terrain;
            let players = live.core.players.clone();
            let source_arena = &mut live.arena;
            // A recyclable NewEvent reset clears source list heads;
            // EffectLists retains frozen membership and that epoch cut.
            let site_class3_slots = if effect_lists.is_current(source_arena) {
                pass_start_class3_slots
            } else {
                &[]
            };
            // The dispatcher owns a callback-local read view. Keep
            // the actual arena available to NewEvent during mode 3.
            let mut entities = source_arena.entities.clone();
            let generations = entities
                .iter()
                .map(|row| source_arena.objects.slot_generation(row.index))
                .collect::<Vec<_>>();
            let source_id = entities[usize::from(source_slot)].source_id;
            let castle_handle = source_arena.castle_for_owner(source_slot).map(|root| {
                (
                    root.source_entity_index,
                    source_arena.slot_generation(root.source_entity_index),
                )
            });
            let castle_site_clear = castle_handle.map_or([false; 2], |(slot, _)| {
                source_arena.castle_upgrade_site_checks(slot, terrain, site_class3_slots, &entities)
            });
            let mut castle_site_called = false;
            let castles = source_arena
                .live_castles()
                .filter(|root| {
                    source_arena
                        .castle_for_owner(root.owner_entity_index)
                        .is_some_and(|bound| bound.source_entity_index == root.source_entity_index)
                })
                .copied()
                .collect::<Vec<_>>();
            let castle_children = source_arena.castle_children().to_vec();
            // The direct AI constructor needs the arena during the
            // mode callback. Keep only a view of spheres, and merge
            // its one mutable relation after the callback completes.
            let mut spheres = source_arena.spheres().to_vec();
            let sphere_relations = spheres
                .iter()
                .map(|sphere| {
                    (
                        sphere.source_entity_index,
                        (
                            source_arena.slot_generation(sphere.source_entity_index),
                            sphere.player_entity_index,
                        ),
                    )
                })
                .collect::<BTreeMap<_, _>>();
            let result = live
                .rival_wizards
                .with_owner_mut(target_handle, |dispatcher| {
                    #[cfg(test)]
                    dispatcher.set_damage_trace_context(Some((target_handle, damage_event_cursor)));
                    let result = dispatcher.step_dispatch_with_castle_seed(
                        pass,
                        source_slot,
                        &mut entities,
                        &mut spheres,
                        &castles,
                        &castle_children,
                        &players,
                        terrain,
                        &self.session.definition.presentation,
                        move_speed_flag,
                        active_level_color_index,
                        Some(prelude),
                        castle_site_clear,
                        &mut castle_site_called,
                        &castle_profiles,
                        &mut |owner, position, _callback_entities, seed_terrain| {
                            let root = source_arena.allocate_ai_castle_root_seed(
                                position,
                                owner,
                                source_id,
                                seed_terrain,
                            );
                            // sub_14E10 publishes A4 before the wizard's
                            // remaining movement and decision tail.
                            if let Some(root) = root {
                                for player in live
                                    .core
                                    .players
                                    .iter_mut()
                                    .chain(live.shared_spells.players.iter_mut())
                                    .chain(std::iter::once(&mut live.shared_spells.local_player))
                                    .filter(|player| player.entity_index == owner)
                                {
                                    player.record[42..44]
                                        .copy_from_slice(&root.source_entity_index.to_le_bytes());
                                }
                            }
                            creatures::rival_wizards::NyphurCastleSeed {
                                castle: root,
                                class5_buckets: Some(
                                    effect_lists.class5_current_slots(source_arena),
                                ),
                                mana_slots: Some(
                                    effect_lists
                                        .mana_chain()
                                        .current_slots(source_arena, &source_arena.entities),
                                ),
                            }
                        },
                        Some(creatures::rival_wizards::NyphurTargetFrame {
                            rows: &current_targets,
                            class5_buckets: &class5_buckets,
                            mana_slots: &mana_slots,
                        }),
                        &mut target_relation_writes,
                    );
                    #[cfg(test)]
                    dispatcher.set_damage_trace_context(None);
                    result
                })
                .ok_or_else(|| {
                    format!("rival source slot {source_slot} lost its player dispatcher")
                })?;
            source_arena.commit_rival_callback_rows(&entities, &generations);
            if castle_site_called
                && let Some((slot, generation)) = castle_handle
                && source_arena.slot_generation(slot) == generation
                && source_arena
                    .castle_for_owner(source_slot)
                    .is_some_and(|root| root.source_entity_index == slot)
            {
                source_arena.restore_castle_site_shifts(slot);
            }
            for sphere in spheres {
                let Some(&(generation, prior_owner)) =
                    sphere_relations.get(&sphere.source_entity_index)
                else {
                    continue;
                };
                if sphere.player_entity_index != prior_owner
                    && source_arena.slot_generation(sphere.source_entity_index) == generation
                    && let Some(current) = source_arena.spheres_mut().iter_mut().find(|current| {
                        current.active && current.source_entity_index == sphere.source_entity_index
                    })
                {
                    current.player_entity_index = sphere.player_entity_index;
                    current.owner_entity_index = sphere.owner_entity_index;
                }
            }
            result
        };
        if dispatch.is_ok() {
            let live = &mut self.session.state.live;
            for (slot, relation) in target_relation_writes {
                if let Some(&handle) = target_handles.get(&slot) {
                    source_target::commit_rival_target_relation(
                        &mut live.arena,
                        &mut live.ordinary,
                        handle,
                        relation,
                    )?;
                }
            }
        }
        // Mode-3 SetSpell writes the physical row, including a
        // queued tier. The later Castle-holder callback consumes
        // the shared view of that same current arena generation.
        if let Some(holder_handle) = castle_holder {
            let live = &mut self.session.state.live;
            if live.arena.handle(holder_handle.source_slot) == Some(holder_handle)
                && live.core.players.iter().any(|player| {
                    player.entity_index == source_slot
                        && player.enabled_spell_holders[2] == holder_handle.source_slot
                })
                && let Some(holder) = live
                    .arena
                    .entities
                    .get(usize::from(holder_handle.source_slot))
                    .filter(|holder| {
                        holder.active
                            && holder.class == 15
                            && holder.model == 2
                            && holder.source_spell_parent_entity_index() == source_slot
                    })
                    .cloned()
            {
                live.shared_spells.sync_pickup_from_authority(&holder);
            }
        }
        match dispatch {
            Ok((_snapshot, trace)) => {
                let source = &self.session.state.live.arena.entities[usize::from(source_slot)];
                let position = source.position;
                let active = source.active;
                self.session
                    .state
                    .live
                    .arena
                    .map_chains
                    .sync_entity(RenderableMapSeed {
                        entity_index: source_slot,
                        active,
                        x: position.x,
                        y: position.y,
                    })
                    .map_err(|error| {
                        format!("Nyphur source slot {source_slot} map sync failed: {error}")
                    })?;
                self.session
                    .state
                    .scratch
                    .nyphur_dispatch_traces
                    .push(trace);
            }
            Err(error) => self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            }),
        }
        // The scheduler epilogue advances the current occupant.
        Ok(())
    }

    /// Family action2 owns its flight/fall/allocation/grounded transition.
    /// The shared adapter retains the journal and world-reclaim barriers.
    pub(super) fn step_rival_wizard_dying_action(
        &mut self,
        source_slot: u16,
        mana_chain: &crate::campaign::source_arena::SourceManaChain,
    ) -> std::result::Result<(), String> {
        use creatures::rival_wizards::lifecycle;
        let mut flight = {
            let live = &mut self.session.state.live;
            lifecycle::begin_dying(
                lifecycle::FlightDomains {
                    arena: &mut live.arena,
                    terrain: &live.terrain,
                    shared: &mut live.shared_spells,
                    players: &mut live.core.players,
                    roster: &mut live.rival_wizards,
                    local_life: &mut live.player_life,
                    local_owner: live.core.state.entity_index,
                    context: &mut live.core.context,
                },
                source_slot,
                self.session.definition.profile,
                &self.session.definition.presentation,
            )?
        };
        self.append_context_effects(std::mem::take(&mut flight.events));
        let rules = self.wizard_lifecycle(crate::level_definition::PlayerKind::Rival);
        let grounded = {
            let live = &mut self.session.state.live;
            lifecycle::fall_and_burst(
                &mut live.arena,
                &mut live.terrain,
                &mut live.shared_spells,
                &self.session.definition.presentation.particles,
                flight,
                rules,
            )?
        };
        let Some(grounded) = grounded else {
            return Ok(());
        };
        let reset_free_slots = self
            .session
            .baseline
            .arena
            .objects
            .slots
            .free_slots
            .clone();
        let live = &mut self.session.state.live;
        live.ordinary
            .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)?;
        live.arena
            .rebuild_source_arena_with_terrain(&mut live.terrain, &reset_free_slots)?;
        lifecycle::finish_grounded(
            lifecycle::GroundedDomains {
                arena: &mut live.arena,
                terrain: &mut live.terrain,
                shared: &mut live.shared_spells,
                players: &mut live.core.players,
                roster: &mut live.rival_wizards,
                houses: &mut live.ordinary.houses,
                notices: &mut live.player_lifecycle_notifications,
            },
            mana_chain,
            grounded,
            rules,
        )
    }

    pub(super) fn step_rival_wizard_banished_action(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        use creatures::rival_wizards::lifecycle;
        let outcome = {
            let live = &mut self.session.state.live;
            lifecycle::step_banished(
                lifecycle::BanishDomains {
                    arena: &mut live.arena,
                    shared: &mut live.shared_spells,
                    players: &mut live.core.players,
                    roster: &mut live.rival_wizards,
                    notices: &mut live.player_lifecycle_notifications,
                },
                source_slot,
            )?
        };
        if let lifecycle::Banishment::Revive { castle_slot } = outcome {
            self.revive_rival_at_castle(source_slot, castle_slot)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub(super) fn revive_rival_at_castle(
        &mut self,
        owner: u16,
        castle_slot: u16,
    ) -> Result<()> {
        use creatures::rival_wizards::lifecycle;
        let rules = self.wizard_lifecycle(crate::level_definition::PlayerKind::Rival);
        let live = &mut self.session.state.live;
        let targets = source_target::Context {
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
        lifecycle::revive(
            lifecycle::RevivalDomains {
                arena: &mut live.arena,
                terrain: &mut live.terrain,
                shared: &mut live.shared_spells,
                players: &mut live.core.players,
                roster: &mut live.rival_wizards,
            },
            targets,
            owner,
            castle_slot,
            rules,
        )
        .map_err(NativeWorldError::new)?;
        self.refresh_source_spell_census();
        Ok(())
    }
}
