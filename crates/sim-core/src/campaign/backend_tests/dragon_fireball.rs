

    fn step_dragon_public_command_with_impact_trace_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        command: GameCommand,
        target: u16,
        callbacks: &mut Vec<crate::native_world::area_damage::EffectDamageReceipt>,
        launches: &mut BTreeSet<(u16, u32, u16)>,
        impact_births: &mut BTreeSet<(u16, u32, u16, u32, u16)>,
    ) {
        let targets = level_three_dragon_fireball_targets(session).iter()
            .map(|row| row.source_slot).chain([target]).collect::<BTreeSet<_>>();
        crate::native_world::area_damage::start_effect_damage_trace_for_targets(
            &targets.into_iter().collect::<Vec<_>>(),
        );
        crate::native_world::area_damage::start_fireball_launch_trace();
        let outcome = session.step(guard(session), command);
        callbacks.extend(crate::native_world::area_damage::take_effect_damage_trace());
        launches.extend(crate::native_world::area_damage::take_fireball_launch_trace());
        impact_births.extend(crate::native_world::area_damage::take_fireball_impact_birth_trace());
        outcome.unwrap();
    }

    fn actual_dragon_player_impact_for_test(
        impact_slot: u16,
        impact_generation: u32,
        parent_slot: u16,
        owner: u16,
        launches: &BTreeSet<(u16, u32, u16)>,
        births: &BTreeSet<(u16, u32, u16, u32, u16)>,
    ) -> bool {
        births.iter().any(|&(slot, generation, parent, parent_generation, parent_owner)| {
            (slot, generation, parent, parent_owner)
                == (impact_slot, impact_generation, parent_slot, owner)
                && launches.contains(&(parent, parent_generation, owner))
        })
    }

    fn fire_real_player_fireball_at_level_three_dragon_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
        observed_player_dodges: &mut BTreeSet<u16>,
        aim_at_body: bool,
    ) -> DragonFireballCastOutcome {
        fire_real_player_fireball_at_level_three_dragon_with_boundary_for_test(
            session, desired_root, observed_player_dodges, aim_at_body, false,
        )
    }

    fn fire_real_player_fireball_at_level_three_dragon_with_boundary_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
        observed_player_dodges: &mut BTreeSet<u16>,
        aim_at_body: bool,
        stop_at_damage: bool,
    ) -> DragonFireballCastOutcome {
        let mut public_requests = 0_usize;
        let mut chronology = vec![level_three_dragon_survival_snapshot_for_test(
            session,
            "exchange.start",
            public_requests,
        )];
        let (holder_index, holder_cadence) = {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().local_player();
            let holder_index = player.enabled_spell_holders[0];
            let holder = compatibility
                .shared_spells()
                .pickups()
                .iter()
                .chain(compatibility.shared_spells().holders())
                .chain(compatibility.shared_spells().dynamic_pickups())
                .find(|holder| holder.index == holder_index)
                .expect("carried family-0 holder remains addressable");
            (
                holder_index,
                usize::from(holder.activation_value).saturating_add(2),
            )
        };
        let ready_bound = 24_usize.max(holder_cadence);
        let mut holder_ready = false;
        for _ in 0..=ready_bound {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.state.entity_index;
            let has_projectile = compatibility
                .world_objects()
                .fireball_projectiles()
                .iter()
                .any(|projectile| projectile.active && projectile.owner_entity_index == player);
            let has_impact = compatibility
                .world_objects()
                .model17_spawned_children()
                .iter()
                .any(|impact| {
                    impact.active
                        && impact.source_class == 10
                        && impact.model == 0
                        && impact.parent_entity_id == player
                });
            let holder = compatibility
                .shared_spells()
                .pickups()
                .iter()
                .chain(compatibility.shared_spells().holders())
                .chain(compatibility.shared_spells().dynamic_pickups())
                .find(|holder| holder.index == holder_index)
                .expect("carried family-0 holder remains present through its cadence");
            let ready = holder.active
                && holder.class == 15
                && holder.model == 0
                && holder.action == 0
                && holder.source_spell_parent_entity_index() == compatibility.state.entity_index
                && holder.active_value == 0
                && (0..=2).contains(&holder.level_gate)
                && compatibility.shared_spells().player_mana() >= holder.mana_cost;
            if !has_projectile && !has_impact && ready {
                holder_ready = true;
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        if !holder_ready {
            let compatibility = session.backend().campaign.simulation();
            let shared = compatibility.shared_spells();
            let player = shared.local_player();
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|holder| holder.index == holder_index)
                .expect("carried family-0 holder remains present after cadence failure");
            let player_entity = shared.player_entity();
            let castle_mana = compatibility
                .world_objects()
                .castle()
                .filter(|castle| {
                    castle.active
                        && compatibility.world_objects().player_castle_entity_index()
                            == castle.source_entity_index
                })
                .map(|castle| castle.mana);
            let player_projectiles = compatibility
                .world_objects()
                .fireball_projectiles()
                .iter()
                .filter(|projectile| {
                    projectile.active && projectile.owner_entity_index == player_entity.index
                })
                .map(|projectile| {
                    (
                        projectile.source_entity_index,
                        compatibility
                            .world_objects()
                            .slot_generation(projectile.source_entity_index),
                        projectile.life,
                        projectile.position,
                        projectile.target_source_entity_index,
                        projectile.acquisition_attempted,
                    )
                })
                .collect::<Vec<_>>();
            let projectile_slots = player_projectiles
                .iter()
                .map(|projectile| projectile.0)
                .collect::<BTreeSet<_>>();
            let current_kinds = compatibility
                .world_objects()
                .live_arena_slots()
                .into_iter()
                .filter(|(slot, _)| projectile_slots.contains(slot))
                .collect::<Vec<_>>();
            let dragon_roots = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .filter(|root| projectile_slots.contains(&root.source_entity_index))
                .map(|root| {
                    (
                        root.source_entity_index,
                        root.active,
                        root.drawing_enabled,
                        root.action,
                        root.life,
                    )
                })
                .collect::<Vec<_>>();
            let dragon_parts = compatibility
                .world_objects()
                .authored_dragon_parts()
                .iter()
                .filter(|part| projectile_slots.contains(&part.source_entity_index))
                .map(|part| {
                    (
                        part.source_entity_index,
                        part.entity_id,
                        part.active,
                        part.drawing_enabled,
                        part.action,
                        part.life,
                    )
                })
                .collect::<Vec<_>>();
            panic!(
                "carried Fireball holder did not reach its source-ready cadence: \
                 holder=(slot {}, active {}, class {}, model {}, action {}, active_value {}, \
                 activation_value {}, parent {}, gate {}, cost {}), player=(entity {}, life {}, \
                 mana {}, mana_regen {}, enabled {:?}), castle_mana={castle_mana:?}, \
                 free_slots={}, replaceable_slots={:?}, player_projectiles={player_projectiles:?}, \
                 current_kinds={current_kinds:?}, dragon_roots={dragon_roots:?}, \
                 dragon_parts={dragon_parts:?}, player_impacts={}",
                holder.index,
                holder.active,
                holder.class,
                holder.model,
                holder.action,
                holder.active_value,
                holder.activation_value,
                holder.source_spell_parent_entity_index(),
                holder.level_gate,
                holder.mana_cost,
                player_entity.index,
                player_entity.life,
                player_entity.mana,
                player_entity.mana_regen,
                player.enabled_spell_holders,
                compatibility.world_objects().free_slot_count(),
                real_level_two_new_event_replaceable_slots_for_test(compatibility.world_objects()),
                compatibility
                    .world_objects()
                    .model17_spawned_children()
                    .iter()
                    .filter(|impact| {
                        impact.active
                            && impact.source_class == 10
                            && impact.model == 0
                            && impact.parent_entity_id == player_entity.index
                    })
                    .count(),
            );
        }
        settle_level_three_dragon_damage_for_test(session);
        let mut aimed = None;
        for _ in 0..640 {
            let Some((target, _, gap)) = level_three_dragon_launch_gap_for_test(
                session.backend().campaign.simulation(),
                desired_root,
            ) else {
                if desired_root.is_some() {
                    return DragonFireballCastOutcome::Miss;
                }
                panic!("current Dragon chain exposes no map-linked body row");
            };
            if gap == 0 {
                // Auxiliary public look aims independently of body heading.
                // Cast at this live range boundary; braking and a long turn
                // before launch let the moving root leave acquisition range.
                // The existing source-safe retreat runs after construction.
                aimed = Some(target);
                break;
            }
            let (_, command) = level_three_public_high_speed_pursuit_command_for_test(
                session,
                desired_root,
            )
            .unwrap_or_else(|| {
                let state = session.backend().campaign.simulation().state;
                panic!(
                    "exact public high-speed controller exposes no safe progressing command to Dragon target {:?} from {:?}",
                    (target.source_slot, target.generation, target.position),
                    state.position,
                )
            });
            step_level_three_public_macro_command(session, command);
        }
        let aimed = aimed.unwrap_or_else(|| {
            let compatibility = session.backend().campaign.simulation();
            panic!(
                "ordinary player flight reaches one real Dragon body row: desired_root={desired_root:?} player=(position {:?}, life {}, speed ({},{})) roots={:?}",
                compatibility.state.position,
                compatibility.shared_spells().player_entity().life,
                compatibility.state.target_speed,
                compatibility.state.actual_speed,
                level_three_dragon_fireball_targets(session)
                    .into_iter()
                    .filter(|target| target.source_slot == target.root_slot)
                    .map(|target| (target.source_slot, target.position, target.life))
                    .collect::<Vec<_>>(),
            )
        });
        // Retain the current body heading/motion for the public launch.
        // Look deltas supply spell guidance; ordinary retreat follows the cast.
        let aimed = level_three_dragon_fireball_targets(session)
            .into_iter()
            .find(|current| {
                current.source_slot == aimed.source_slot && current.generation == aimed.generation
            })
            .or_else(|| nearest_level_three_dragon_target_for_test(session, desired_root))
            .expect("the requested Dragon root remains at the public cast boundary");
        let (
            player,
            player_state,
            mut before,
            projectile_occurrences_before,
            impact_occurrences_before,
        ) = {
            let compatibility = session.backend().campaign.simulation();
            let shared = compatibility.shared_spells();
            let player = shared.local_player();
            let holder_slot = player.enabled_spell_holders[0];
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|holder| holder.index == holder_slot)
                .expect("incoming campaign state retains the carried Fireball holder");
            assert!(holder.active);
            assert_eq!((holder.class, holder.model, holder.action), (15, 0, 0));
            assert_eq!(
                holder.source_spell_parent_entity_index(),
                player.entity_index
            );
            (
                compatibility.state.entity_index,
                compatibility.state,
                level_three_dragon_fireball_targets(session),
                compatibility
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .map(|projectile| {
                        (
                            projectile.source_entity_index,
                            compatibility
                                .world_objects()
                                .slot_generation(projectile.source_entity_index),
                        )
                    })
                    .collect::<BTreeSet<_>>(),
                compatibility
                    .world_objects()
                    .model17_spawned_children()
                    .iter()
                    .map(|impact| {
                        (
                            impact.source_entity_index,
                            compatibility
                                .world_objects()
                                .slot_generation(impact.source_entity_index),
                        )
                    })
                    .collect::<BTreeSet<_>>(),
            )
        };
        let aimed = if aim_at_body {
            before
                .iter()
                .filter(|target| target.root_slot == aimed.root_slot)
                .find(|target| target.source_slot != target.root_slot)
                .copied()
                .expect("public body aim requires a real current linked Dragon part")
        } else {
            before
                .iter()
                .find(|target| target.source_slot == aimed.source_slot)
                .copied()
                .expect("aimed Dragon occurrence remains current at the cast boundary")
        };
        // The public selected cast always uses the left hand. Forecast the
        // same public Coast body turn first, preserving actual motion:
        // look deltas offset auxiliary spell
        // angles, while the constructor displaces the parent's BODY yaw-512.
        let forecast_command = GameCommand {
            select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
            ..GameCommand::default()
        };
        let mut cast_forecast = session.backend().campaign.clone();
        cast_forecast.step_with_tuning(
            session
                .backend()
                .campaign_player_command(&forecast_command)
                .unwrap(),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let cast_state = cast_forecast.simulation().state;
        let scheduled_target =
            level_three_dragon_fireball_targets_from_economy(cast_forecast.simulation().world_objects())
                .into_iter()
                .find(|target| {
                    target.source_slot == aimed.source_slot && target.generation == aimed.generation
                })
                .unwrap_or(aimed);
        let target_position = crate::Position {
            z: scheduled_target
                .position
                .z
                .wrapping_add(scheduled_target.vertical_offset),
            ..scheduled_target.position
        };
        let mut launch_position = cast_state.position;
        crate::move_entity(
            &mut launch_position,
            cast_state.yaw.wrapping_sub(512),
            0,
            256,
        );
        if crate::FlightWorld::ground_height(
            session.backend().campaign.simulation().canonical_terrain(),
            launch_position,
        ) > launch_position.z
        {
            launch_position = cast_state.position;
        }
        launch_position.z = launch_position.z.wrapping_add(cast_state.entity_fov);
        let (aim_yaw, aim_pitch) =
            crate::combat::projectile::projectile_guidance_angles(launch_position, target_position);
        let cast_tick = session.identity().tick;
        let activation_cursor = session.snapshot().value.effect_head;
        let mut actual_impact_callbacks = Vec::new();
        let mut impact_callback_diagnostics = Vec::new();
        let mut callback_confirmed_recipients = BTreeSet::new();
        let mut actual_projectile_launches = BTreeSet::new();
        let mut actual_impact_births = BTreeSet::new();
        step_dragon_public_command_with_impact_trace_for_test(
            session,
            GameCommand {
                select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                cast_selected: true,
                look_yaw: aim_yaw.wrapping_sub(cast_state.yaw),
                look_pitch: aim_pitch.wrapping_sub(cast_state.display_pitch),
                ..GameCommand::default()
            },
            aimed.source_slot,
            &mut actual_impact_callbacks,
            &mut actual_projectile_launches,
            &mut actual_impact_births,
        );
        public_requests += 1;
        chronology.push(level_three_dragon_survival_snapshot_for_test(
            session,
            "cast.requested",
            public_requests,
        ));
        let activation_events = session
            .events_after(guard(session), activation_cursor, usize::MAX)
            .unwrap();
        assert!(
            activation_events
                .value
                .events
                .iter()
                .any(|event| { event.event_id.as_str() == "spell.activation_requested" })
        );

        let mut launched_projectile_slots = BTreeSet::new();
        let mut saw_projectile = false;
        let mut saw_impact = false;
        let mut impact_position = None;
        let mut impact_overlap_recipients = BTreeSet::new();
        let mut impact_mailbox_recipients = BTreeSet::new();
        let retreat_heading = level_three_initial_dragon_retreat_heading(session);
        let mut miss_trace = Vec::with_capacity(25);
        for flight_turn in 0..=24 {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            launched_projectile_slots.extend(
                actual_projectile_launches.iter().filter_map(|&(slot, generation, owner)| {
                    (owner == player && generation != 0).then_some(slot)
                }),
            );
            // A source impact can execute and reclaim within this outer turn.
            // The existing callback trace captures its current typed lineage
            // and generation before reuse; a later empty impact list does not
            // erase that actual class-10 execution.
            for callback in actual_impact_callbacks.drain(..) {
                impact_callback_diagnostics.push(format!("source={:?}/{:?} target={}/{} actor={:?} mailbox={:?}->{:?} pulse={:?}",
                    callback.source_slot, callback.source_impact, callback.target_slot,
                    callback.target_generation, callback.target, callback.mailbox_before,
                    callback.mailbox_after, callback.pulse));
                let current_impact = callback.source_impact.map(|(generation, impact)| (
                    impact.source_entity_index, generation, impact.parent_entity_index,
                    impact.parent_entity_id, impact.subspell_index, impact.position,
                )).or_else(|| callback.source_raw_impact.as_ref().and_then(|(generation, impact)| {
                    actual_impact_births.iter()
                        .find(|&&(slot, born_generation, _, _, owner)|
                            slot == impact.index && born_generation == *generation && owner == impact.source_id)
                        .map(|&(_, _, parent, _, _)| (impact.index, *generation, parent,
                            impact.source_id, impact.subspell_index, impact.position))
                }));
                let Some((impact_slot, generation, parent_slot, owner, payload, position)) = current_impact else { continue; };
                if callback.source_slot != Some(impact_slot)
                    || owner != player
                    || !actual_dragon_player_impact_for_test(
                        impact_slot, generation, parent_slot,
                        player, &actual_projectile_launches, &actual_impact_births,
                    )
                    || payload != crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    || impact_occurrences_before.contains(&(impact_slot, generation))
                    || callback.pulse.owner != player
                    || callback.pulse.selector != (u8::MAX, u8::MAX)
                    || callback.pulse.payload != crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    || callback.pulse.position != position
                {
                    continue;
                }
                saw_projectile = true;
                saw_impact = true;
                impact_position = Some(callback.pulse.position);
                if callback.target.is_some_and(|target| {
                        crate::combat::collision::source_entities_overlap(
                            callback.pulse.position,
                            callback.pulse.half_width,
                            callback.pulse.vertical_offset,
                            callback.pulse.half_height,
                            target.position,
                            target.shape.half_width,
                            target.shape.vertical_offset,
                            target.shape.half_height,
                        )
                    })
                    && callback.mailbox_before.zip(callback.mailbox_after).is_some_and(
                        |(before, after)| {
                            let expected = if before.1 == 0 {
                                crate::spells::fireball::FIREBALL_PAYLOAD
                            } else {
                                before.0.wrapping_add(crate::spells::fireball::FIREBALL_PAYLOAD)
                            };
                            after.0 == expected
                                && after.1 == player
                        },
                    )
                {
                    callback_confirmed_recipients.insert((
                        callback.target_slot,
                        callback.target_generation,
                    ));
                }
            }
            // Observe the ordinary targeting/reaction join independently of
            // damage: an evaded public shot can legitimately miss.  The root
            // must retain this actual player projectile as its current threat,
            // and at least one of the five lateral steps must have run.
            for projectile in economy
                .fireball_projectiles()
                .iter()
                .filter(|projectile| {
                    projectile.active
                        && actual_projectile_launches.contains(&(
                            projectile.source_entity_index,
                            economy.slot_generation(projectile.source_entity_index),
                            player,
                        ))
                        && projectile.owner_entity_index == player
                })
            {
                let Some(root) = economy.authored_class5().iter().find(|root| {
                    root.active
                        && root.model == 0
                        && root.source_entity_index == projectile.target_source_entity_index
                        && root.byte_0x46_70 != 0
                        && root.word_0x24 == projectile.source_entity_index
                }) else {
                    continue;
                };
                if economy.authored_dragons().iter().any(|state| {
                    state.source_entity_index == root.source_entity_index
                        && (1..32).contains(&state.font_type_index)
                        && (0..5).contains(&state.dodge_remaining)
                }) {
                    observed_player_dodges.insert(root.source_entity_index);
                }
            }
            let flyers = economy
                .fireball_projectiles()
                .iter()
                .filter(|flyer| {
                    launched_projectile_slots.contains(&flyer.source_entity_index)
                        && flyer.owner_entity_index == player
                })
                .map(|flyer| {
                    (
                        flyer.source_entity_index,
                        economy.slot_generation(flyer.source_entity_index),
                        flyer.active,
                        flyer.action,
                        flyer.life,
                        flyer.position,
                        flyer.axis_position,
                        (flyer.yaw, flyer.pitch, flyer.roll, flyer.fov),
                        flyer.actual_speed,
                        flyer.target_source_entity_index,
                        flyer.acquisition_attempted,
                        crate::FlightWorld::ground_height(
                            compatibility.canonical_terrain(),
                            flyer.position,
                        ),
                    )
                })
                .collect::<Vec<_>>();
            let impacts = economy
                .model17_spawned_children()
                .iter()
                .filter(|impact| {
                    launched_projectile_slots.contains(&impact.parent_entity_index)
                        && impact.parent_entity_id == player
                })
                .map(|impact| {
                    (
                        impact.source_entity_index,
                        economy.slot_generation(impact.source_entity_index),
                        impact.parent_entity_index,
                        impact.parent_entity_id,
                        impact.position,
                        impact.active,
                        impact.life,
                    )
                })
                .collect::<Vec<_>>();
            let typed_target = level_three_dragon_fireball_targets_from_economy(economy)
                .into_iter()
                .find(|target| {
                    target.source_slot == aimed.source_slot && target.generation == aimed.generation
                });
            let raw_target = compatibility
                .entities()
                .get(usize::from(aimed.source_slot))
                .map(|row| {
                    (
                        row.index,
                        row.source_id,
                        economy.slot_generation(row.index),
                        row.active,
                        (row.class, row.model, row.action),
                        row.life,
                        row.position,
                        row.drawing_disabled(),
                        economy.map_chains().is_linked(row.index),
                    )
                });
            miss_trace.push(format!("turn={flight_turn} tick={} typed_target={typed_target:?} raw_target={raw_target:?} flyers={flyers:?} impacts={impacts:?}",
                session.identity().tick));
            saw_projectile |= economy.fireball_projectiles().iter().any(|projectile| {
                projectile.owner_entity_index == player
                    && projectile.source_subspell_index
                        == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && launched_projectile_slots.contains(&projectile.source_entity_index)
                    && !projectile_occurrences_before.contains(&(
                        projectile.source_entity_index,
                        economy.slot_generation(projectile.source_entity_index),
                    ))
            });
            if let Some(impact) = economy.model17_spawned_children().iter().find(|impact| {
                impact.source_class == 10
                    && impact.model == 0
                    && launched_projectile_slots.contains(&impact.parent_entity_index)
                    && impact.parent_entity_id == player
                    && impact.subspell_index == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && !impact_occurrences_before.contains(&(
                        impact.source_entity_index,
                        economy.slot_generation(impact.source_entity_index),
                    ))
            }) {
                saw_projectile = true;
                saw_impact = true;
                impact_position = Some(impact.position);
                let boundary_targets = level_three_dragon_fireball_targets(session);
                impact_overlap_recipients.extend(
                    level_three_dragon_targets_at_impact(&boundary_targets, impact.position)
                        .into_iter()
                        .map(|target| (target.source_slot, target.generation)),
                );
                impact_mailbox_recipients.extend(
                    economy
                        .authored_class5()
                        .iter()
                        .filter(|root| {
                            root.active
                                && root.model == 0
                                && root.pending_word_0x62 == player
                                && economy.authored_class5_runtime().iter().any(|runtime| {
                                    runtime.source_entity_index == root.source_entity_index
                                        && runtime.pending_damage
                                            == crate::spells::fireball::FIREBALL_PAYLOAD
                                })
                        })
                        .map(|root| {
                            (
                                root.source_entity_index,
                                economy.slot_generation(root.source_entity_index),
                            )
                        }),
                );
                impact_mailbox_recipients.extend(
                    economy
                        .authored_dragon_parts()
                        .iter()
                        .filter(|part| {
                            part.active
                                && part.pending_word_0x62 == player
                                && part.pending_damage == crate::spells::fireball::FIREBALL_PAYLOAD
                        })
                        .map(|part| {
                            (
                                part.source_entity_index,
                                economy.slot_generation(part.source_entity_index),
                            )
                        }),
                );
            }
            let after = level_three_dragon_fireball_targets(session);
            let changed = before
                .iter()
                .filter_map(|prior| {
                    let current = after.iter().find(|current| {
                        current.source_slot == prior.source_slot
                            && current.generation == prior.generation
                    })?;
                    (current.life != prior.life).then_some((*prior, *current))
                })
                .collect::<Vec<_>>();
            if !changed.is_empty() {
                // A later overlap or pending mailbox is useful diagnostics,
                // but only the actual callback's paired geometry/mailbox
                // receipt proves this player's current impact caused damage.
                let corroborated_recipients = callback_confirmed_recipients.clone();
                let attributed = changed
                    .iter()
                    .filter_map(|(prior, current)| {
                        level_three_direct_dragon_damage_attribution_for_test(
                            *prior,
                            *current,
                            &after,
                            player,
                            &corroborated_recipients,
                        )
                        .map(|attribution| (*prior, *current, attribution))
                    })
                    .collect::<Vec<_>>();
                let direct_occurrences = attributed
                    .iter()
                    .map(|(_, current, _)| (current.source_slot, current.generation))
                    .collect::<BTreeSet<_>>();
                let directly_hit_part_roots = attributed
                    .iter()
                    .filter(|(_, current, _)| current.source_slot != current.root_slot)
                    .map(|(_, current, attribution)| (current.root_slot, *attribution))
                    .collect::<BTreeSet<_>>();
                for (_, current) in &changed {
                    if direct_occurrences.contains(&(current.source_slot, current.generation)) {
                        continue;
                    }
                    assert_eq!(
                        current.source_slot, current.root_slot,
                        "only a linked root adoption may accompany exact attributed Dragon damage: changed={changed:?} attributed={attributed:?} launches={actual_projectile_launches:?} births={actual_impact_births:?} callbacks={impact_callback_diagnostics:#?}"
                    );
                    let minimum_child = after
                        .iter()
                        .filter(|child| {
                            child.source_slot != child.root_slot
                                && child.root_slot == current.root_slot
                        })
                        .min_by_key(|child| child.life)
                        .expect("a propagated Dragon root retains current body rows");
                    let root_attribution = if minimum_child.attacker == player {
                        DragonDamageAttribution::Player
                    } else {
                        DragonDamageAttribution::Dragon(minimum_child.attacker)
                    };
                    assert!(
                        directly_hit_part_roots.contains(&(current.root_slot, root_attribution)),
                        "root adoption must derive from one exactly attributed current body row: changed={changed:?} attributed={attributed:?}"
                    );
                    assert_eq!(
                        (current.life, current.attacker),
                        (minimum_child.life, minimum_child.attacker)
                    );
                }
                let directly_changed = attributed
                    .into_iter()
                    .filter_map(|(prior, current, attribution)| {
                        (attribution == DragonDamageAttribution::Player).then_some((prior, current))
                    })
                    .collect::<Vec<_>>();
                if directly_changed.is_empty() {
                    before = after;
                    let command = level_three_dragon_retreat_command(session, retreat_heading);
                    step_dragon_public_command_with_impact_trace_for_test(
                        session,
                        command,
                        aimed.source_slot,
                        &mut actual_impact_callbacks,
                        &mut actual_projectile_launches,
                        &mut actual_impact_births,
                    );
                    continue;
                }
                impact_position.unwrap_or_else(|| {
                    panic!(
                        "player Dragon delta preceded observed player class-10: launches={launched_projectile_slots:?} changed={changed:?} impacts={:?}",
                        economy
                            .model17_spawned_children()
                            .iter()
                            .map(|impact| (
                                impact.source_entity_index,
                                impact.parent_entity_index,
                                impact.parent_entity_id,
                                impact.position,
                                impact.active,
                            ))
                            .collect::<Vec<_>>()
                    )
                });
                assert!(saw_projectile);
                assert!(saw_impact);
                let outcome = DragonFireballCastOutcome::Damage(
                    directly_changed
                        .into_iter()
                        .map(|(prior, current)| SkeletonFireballDamageReceipt {
                            source_slot: current.source_slot,
                            life_before: prior.life,
                            life_after: current.life,
                        })
                        .collect(),
                );
                chronology.push(level_three_dragon_survival_snapshot_for_test(
                    session,
                    "impact.damage_receipt",
                    public_requests,
                ));
                if stop_at_damage {
                    return outcome;
                }
                retreat_beyond_level_three_dragon_fireballs_for_test(
                    session,
                    holder_index,
                    &mut chronology,
                    public_requests,
                );
                return outcome;
            }
            let command = level_three_dragon_retreat_command(session, retreat_heading);
            step_dragon_public_command_with_impact_trace_for_test(
                session,
                command,
                aimed.source_slot,
                &mut actual_impact_callbacks,
                &mut actual_projectile_launches,
                &mut actual_impact_births,
            );
        }
        if !saw_projectile {
            assert!(!saw_impact);
            retreat_beyond_level_three_dragon_fireballs_for_test(
                session,
                holder_index,
                &mut chronology,
                public_requests,
            );
            return DragonFireballCastOutcome::AllocationRace;
        }
        eprintln!(
            "guardian terminal Miss: cast_tick={cast_tick} terminal_tick={} requested_root={desired_root:?} aimed={aimed:?} scheduled_target={scheduled_target:?} incoming_state={player_state:?} cast_state={cast_state:?} launch={launch_position:?} aim=({aim_yaw},{aim_pitch}) saw_projectile={saw_projectile} saw_impact={saw_impact} impact_position={impact_position:?} trace={miss_trace:#?}",
            session.identity().tick,
        );
        retreat_beyond_level_three_dragon_fireballs_for_test(
            session,
            holder_index,
            &mut chronology,
            public_requests,
        );
        DragonFireballCastOutcome::Miss
    }
