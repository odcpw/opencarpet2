

    #[test]
    fn campaign_backend_staged_final_level_three_bees_receive_public_flight_fireball_exchange() {
        // Qualified component start only: carried inventory and the authored
        // group2 close producer, followed by its real terrain lifecycle, then
        // group3. This does not prove earned Castle-charge/revealed-way progress.
        // Combat uses live package carriers and ordinary commands.
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .apply_carried_spell_families(&[0, 2], Some(0))
            .unwrap();
        build_real_level_three_carried_castle_for_test(&mut session);
        close_real_level_three_strip_for_staged_bees_for_test(&mut session);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(3)
            .unwrap();
        let mut classified = *session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(149))
            .unwrap();
        classified.action = 18;
        assert!(bee_is_public_target_for_test(&classified));
        classified.action = 23;
        assert!(bee_is_public_target_for_test(&classified));
        classified.action = 20;
        assert!(!bee_is_public_target_for_test(&classified));
        classified.action = 21;
        assert!(!bee_is_public_target_for_test(&classified));
        classified.action = 18;
        classified.life = -1;
        assert!(!bee_is_public_target_for_test(&classified));
        classified.life = 3_000;
        classified.drawing_enabled = false;
        assert!(!bee_is_public_target_for_test(&classified));
        let bee_event_start = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .events()
            .len();
        let player_index = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .index;
        let mut terminal = BTreeSet::new();
        let mut hit = None;
        for _ in 0..16 {
            let receipts = fire_public_bee_exchange_for_test(&mut session, 149, &mut terminal);
            if !receipts.is_empty() {
                hit = Some(receipts);
                break;
            }
        }
        let receipts = hit.expect("a real final Bee consumes a real public Fireball");
        // Cast admission deliberately stops outside contact range. Qualify
        // the separate live200 producer by ordinary approach and its following
        // player consumption, rather than requiring the shot to cause contact.
        for _ in 0..24 {
            let compatibility = session.backend().campaign.simulation();
            if compatibility.world_objects().events()[bee_event_start..]
                .iter()
                .any(|event| {
                    matches!(event,
                        crate::native_world::EconomyEvent::DamageApplied {
                            target_entity_index, damage: 200, lethal: false, ..
                        } if *target_entity_index == player_index
                    )
                })
            {
                break;
            }
            let bee = compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .filter(|row| bee_is_public_target_for_test(row))
                .min_by_key(|row| {
                    crate::distance_3d_wrapped(compatibility.state.position, row.position)
                })
                .expect("the component retains real living source Bees for contact");
            let (pending_damage, pending_attacker) =
                level_three_player_raw_mailbox_for_test(compatibility);
            let contact_pending = pending_damage == 200 && pending_attacker != 0;
            let command = if contact_pending {
                GameCommand::default()
            } else {
                public_bee_navigation_command_for_test(&session, bee.position, false)
            };
            // This unchanged consumer previews the entire source pass,
            // qualifies the current attacker occurrence and exact mailbox,
            // then verifies the independent predicted hash after the real step.
            step_public_bee_command_for_test(&mut session, command, &mut terminal);
        }
        assert!(
            session.backend().campaign.simulation().world_objects().events()[bee_event_start..]
                .iter()
                .any(|event| matches!(
                    event,
                    crate::native_world::EconomyEvent::DamageApplied {
                        target_entity_index, damage: 200, lethal: false, ..
                    } if *target_entity_index == player_index
                )),
            "the real public pursuit also consumes a source Bee contact mailbox"
        );
        assert!(
            receipts
                .iter()
                .all(|receipt| receipt.life_after == receipt.life_before.wrapping_sub(250))
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .life
                >= 0
        );
    }

    #[test]
    fn campaign_backend_level_three_public_guardian_exchange_reaches_reveal_objective() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let player = session.backend().campaign.simulation().state.entity_index;
        {
            let simulation = session.backend_mut().campaign.simulation_mut();
            simulation.apply_carried_spell_families(&[0], Some(0)).unwrap();
            // Declared earlier-objective and player-resource controls. Group 1,
            // the guardian callbacks, paid casts and objective consumer below
            // still run through their normal source scheduler.
            simulation.stage_level_three_guardian_prerequisites_for_test(50_000).unwrap();
        }
        session.step(guard(&session), GameCommand::default()).unwrap();
        assert!(session.backend().campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
            crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                group: 1, authored_indices, ..
            } if authored_indices.as_ref() == [141, 142])));
        let simulation = session.backend().campaign.simulation();
        let roots = simulation.world_objects().authored_class5().iter()
            .filter(|row| row.active && row.model == 0 && [141, 142].contains(&row.authored_index))
            .map(|row| row.source_entity_index).collect::<Vec<_>>();
        assert_eq!(roots.len(), 2);
        let targets = level_three_dragon_fireball_targets(&session);
        let handles = targets.iter().map(|row| (row.source_slot,
            simulation.source_arena().handle(row.source_slot).unwrap())).collect::<BTreeMap<_, _>>();
        assert_eq!(handles.len(), 34);
        let body_slots = targets.iter().filter(|row| row.source_slot != row.root_slot)
            .map(|row| row.source_slot).collect::<BTreeSet<_>>();
        let expected_mana = simulation.world_objects().authored_class5().iter()
            .filter(|row| roots.contains(&row.source_entity_index))
            .map(|row| (row.source_entity_index, row.mana))
            .chain(simulation.world_objects().authored_dragon_parts().iter()
                .filter(|row| roots.contains(&row.entity_id))
                .map(|row| (row.source_entity_index, row.mana)))
            .collect::<BTreeMap<_, _>>();
        let events_start = simulation.world_objects().events().len();
        let kills_before = simulation.world_objects().authored_bee_kill_census(player);
        let holder = simulation.shared_spells().local_player().enabled_spell_holders[0];
        let initial_holder = simulation.shared_spells().pickups().iter()
            .chain(simulation.shared_spells().holders())
            .chain(simulation.shared_spells().dynamic_pickups())
            .find(|row| row.index == holder)
            .expect("carried Fireball holder remains addressable");
        let production_bound = 64_usize.max(usize::from(initial_holder.activation_value).saturating_add(8));
        let mut paid_casts = 0;
        let mut public_requests = 0;
        let mut production_trace = Vec::new();
        let mut attributed_body = BTreeSet::new();
        let mut actions = BTreeMap::<u16, BTreeSet<u8>>::new();
        let mut dodges = BTreeSet::new();
        let mut hidden = BTreeSet::new();
        let mut reclaimed = BTreeSet::new();
        let mut launches = BTreeSet::new();
        let mut impact_births = BTreeSet::new();
        let mut pending_receipts = BTreeSet::new();
        let mut reaction_receipts = BTreeSet::new();
        for turn in 0..2400 {
            let before = level_three_dragon_fireball_targets(&session);
            // The type-7 objective reads the pass-start class-5 model list,
            // whose membership also excludes specific source actions.
            let before_living_roots = {
                let simulation = session.backend().campaign.simulation();
                let models = simulation.source_arena().rebuilt_class5_model_slots();
                roots.iter().copied().filter(|root| models[0].contains(root)
                    && simulation.source_arena().handle(*root) == handles.get(root).copied())
                    .collect::<BTreeSet<_>>()
            };
            // A declared longer-range reaction shot gives the selected root
            // time to consume the source threat while the real flyer exists.
            // Later shots retain the close body-damage encounter control.
            let reaction_target = before.iter().copied()
                .filter(|row| row.source_slot == row.root_slot && roots.contains(&row.root_slot)
                    && !dodges.contains(&row.root_slot))
                .min_by_key(|row| row.source_slot);
            let target = reaction_target.or_else(|| before.iter().copied()
                .filter(|row| roots.contains(&row.root_slot))
                .min_by_key(|row| (row.life, row.source_slot == row.root_slot, row.source_slot)));
            let shared = session.backend().campaign.simulation().shared_spells();
            let holder_row = shared.pickups().iter().chain(shared.holders()).chain(shared.dynamic_pickups())
                .find(|row| row.index == holder);
            let holder_diagnostic = holder_row.map(|row| (row.active, row.class, row.model, row.action,
                row.source_spell_parent_entity_index(), row.active_value, row.activation_value,
                row.level_gate, row.mana_cost));
            let ready = holder_row.is_some_and(|row| row.active && row.class == 15 && row.model == 0
                && row.action == 0 && row.source_spell_parent_entity_index() == player
                && row.active_value == 0 && (0..=2).contains(&row.level_gate)
                && shared.player_mana() >= row.mana_cost);
            let mut command = GameCommand::default();
            let mut aim = None;
            if let Some(target) = target {
                let simulation = session.backend_mut().campaign.simulation_mut();
                let mut position = target.position;
                if ready {
                    // Declared player aim/position control, including the real
                    // left-hand displacement; no Dragon state is assigned.
                    let yaw = 1024_i16;
                    let distance = if reaction_target.is_some() { 1_536 } else { 384 };
                    crate::move_entity(&mut position, yaw.wrapping_add(1024), 0, distance);
                    let mut launch = position;
                    let parent = simulation.shared_spells().player_entity();
                    let parent_yaw = yaw.wrapping_sub(simulation.shared_spells().beyond_sight_auxiliary().next_entity) & 0x07ff;
                    let hand_yaw = parent_yaw.wrapping_sub(512);
                    crate::move_entity(&mut position, hand_yaw.wrapping_add(1024), 0, 256);
                    let center_z = target.position.z.wrapping_add(target.vertical_offset);
                    position.z = center_z.wrapping_sub(parent.array_fov())
                        .max(simulation.canonical_terrain().ground_height(position).wrapping_add(256))
                        .max(simulation.canonical_terrain().ground_height(launch).wrapping_add(256));
                    launch.z = position.z.wrapping_add(parent.array_fov());
                    let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(launch,
                        crate::Position { z: center_z, ..target.position });
                    aim = Some((yaw, pitch, launch, center_z));
                    simulation.set_entity_position(player, position).unwrap();
                    simulation.set_level2_player_aim_for_test(yaw, pitch);
                    command.select_spell = Some(SemanticId::parse("spell.fireball").unwrap());
                    command.cast_selected = true;
                    public_requests += 1;
                } else {
                    // Retreat while the real holder cools down; do not change
                    // actor health, target, phase, RNG, or lifetime.
                    crate::move_entity(&mut position, 0, 0, 4096);
                    position.z = position.z.max(simulation.canonical_terrain().ground_height(position).wrapping_add(256));
                    simulation.set_entity_position(player, position).unwrap();
                }
            }
            let mana_before = session.backend().campaign.simulation().shared_spells().player_entity().mana;
            let player_position = session.backend().campaign.simulation().shared_spells().player_entity().position;
            let launches_before = launches.clone();
            let mut callbacks = Vec::new();
            crate::native_world::start_dragon_reaction_trace();
            step_dragon_public_command_with_impact_trace_for_test(&mut session, command,
                target.map_or(roots[0], |row| row.source_slot), &mut callbacks,
                &mut launches, &mut impact_births);
            reaction_receipts.extend(crate::native_world::take_dragon_reaction_trace());
            let simulation = session.backend().campaign.simulation();
            assert!(simulation.dispatch_events().iter().all(|event| !matches!(event,
                crate::native_world::Mc2DispatchEvent::Error { .. })), "guardian dispatch at turn {turn}: {:?}", simulation.dispatch_events());
            if mana_before > simulation.shared_spells().player_entity().mana { paid_casts += 1; }
            let new_launches = launches.difference(&launches_before).copied().collect::<Vec<_>>();
            if production_trace.len() < 16 && (turn < 4 || ready || !new_launches.is_empty()) {
                production_trace.push(format!("turn={turn} ready={ready} holder={holder_diagnostic:?} target={target:?} player_position={player_position:?} aim={aim:?} mana={mana_before}->{} new_launches={new_launches:?} impacts={} callbacks={}",
                    simulation.shared_spells().player_entity().mana, impact_births.len(), callbacks.len()));
            }
            if turn == production_bound {
                assert!(public_requests > 0 && paid_casts > 0 && launches.iter().any(|&(_, _, owner)| owner == player),
                    "guardian public Fireball production absent by turn {turn}: requests={public_requests} paid={paid_casts} launches={launches:?} trace={production_trace:#?}");
            }
            for callback in callbacks {
                let impact = callback.source_impact.map(|(generation, row)|
                    (row.source_entity_index, generation, row.parent_entity_index, row.parent_entity_id, row.subspell_index, row.position))
                    .or_else(|| callback.source_raw_impact.as_ref().and_then(|(generation, row)| {
                        impact_births.iter().find(|&&(slot, born, _, _, owner)|
                            slot == row.index && born == *generation && owner == row.source_id)
                            .map(|&(_, _, parent, _, _)| (row.index, *generation, parent, row.source_id, row.subspell_index, row.position))
                    }));
                let Some((slot, generation, parent, owner, payload, position)) = impact else { continue; };
                let mailbox = callback.mailbox_before.zip(callback.mailbox_after).is_some_and(|(before, after)| {
                    let expected = if before.1 == 0 { crate::spells::fireball::FIREBALL_PAYLOAD }
                        else { before.0.wrapping_add(crate::spells::fireball::FIREBALL_PAYLOAD) };
                    after == (expected, player)
                });
                if callback.source_slot == Some(slot) && owner == player
                    && actual_dragon_player_impact_for_test(slot, generation, parent, player, &launches, &impact_births)
                    && payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && callback.pulse.owner == player && callback.pulse.selector == (u8::MAX, u8::MAX)
                    && callback.pulse.payload == payload && callback.pulse.position == position
                    && mailbox && callback.target.is_some_and(|row| crate::combat::collision::source_entities_overlap(
                        position, callback.pulse.half_width, callback.pulse.vertical_offset,
                        callback.pulse.half_height, row.position, row.shape.half_width,
                        row.shape.vertical_offset, row.shape.half_height))
                { pending_receipts.insert((callback.target_slot, callback.target_generation)); }
            }
            for current in level_three_dragon_fireball_targets(&session) {
                if body_slots.contains(&current.source_slot)
                    && pending_receipts.contains(&(current.source_slot, current.generation))
                    && before.iter().any(|prior| prior.source_slot == current.source_slot
                        && prior.generation == current.generation
                        && current.life == prior.life - crate::spells::fireball::FIREBALL_PAYLOAD)
                    && current.attacker == player
                {
                    attributed_body.insert(current.source_slot);
                    pending_receipts.remove(&(current.source_slot, current.generation));
                }
            }
            for root in simulation.world_objects().authored_class5().iter().filter(|row| roots.contains(&row.source_entity_index)) {
                actions.entry(root.source_entity_index).or_default().insert(root.action);
                if root.byte_0x46_70 != 0 && simulation.world_objects().fireball_projectiles().iter().any(|projectile|
                    projectile.active && projectile.owner_entity_index == player
                        && projectile.target_source_entity_index == root.source_entity_index
                        && root.word_0x24 == projectile.source_entity_index
                        && launches.contains(&(projectile.source_entity_index,
                            simulation.world_objects().slot_generation(projectile.source_entity_index), player))
                        && handles.get(&root.source_entity_index).is_some_and(|handle|
                            reaction_receipts.contains(&(projectile.source_entity_index,
                                simulation.world_objects().slot_generation(projectile.source_entity_index), player,
                                root.source_entity_index, handle.generation))))
                    && simulation.world_objects().authored_dragons().iter().any(|state|
                        state.source_entity_index == root.source_entity_index
                            && (1..32).contains(&state.font_type_index)
                            && (0..5).contains(&state.dodge_remaining))
                { dodges.insert(root.source_entity_index); }
            }
            for (&slot, &handle) in &handles {
                if simulation.source_arena().handle(slot) != Some(handle) {
                    reclaimed.insert(slot);
                } else if simulation.world_objects().authored_class5().iter().any(|row| row.source_entity_index == slot && !row.drawing_enabled)
                    || simulation.world_objects().authored_dragon_parts().iter().any(|row| row.source_entity_index == slot && !row.drawing_enabled)
                { hidden.insert(slot); }
            }
            if roots.iter().filter(|root| reclaimed.contains(root)).count() == 1
                && roots.iter().any(|root| !reclaimed.contains(root) && before_living_roots.contains(root)
                    && simulation.source_arena().handle(*root) == handles.get(root).copied()
                    && simulation.world_objects().authored_class5().iter().any(|row|
                        row.source_entity_index == *root && row.active && row.drawing_enabled
                            && row.life >= 0 && !matches!(row.action, 180 | 232 | 234)))
            {
                assert_eq!(simulation.runtime().objectives[0].stage_selectors[1], 1,
                    "objective advanced with a surviving original root in the source list: turn={turn} before_living_roots={before_living_roots:?} reclaimed={reclaimed:?} roots={:?}",
                    simulation.world_objects().authored_class5().iter().filter(|row| roots.contains(&row.source_entity_index))
                        .map(|row| (row.source_entity_index, row.active, row.drawing_enabled, row.life, row.action,
                            simulation.source_arena().handle(row.source_entity_index))).collect::<Vec<_>>());
            }
            if reclaimed.len() == handles.len() && simulation.runtime().objectives[0].stage_selectors[1] == 2 { break; }
            assert!(simulation.shared_spells().player_entity().life >= 0, "player died during controlled guardian exchange at turn {turn}");
        }
        let simulation = session.backend().campaign.simulation();
        assert!(paid_casts > 0 && !attributed_body.is_empty(),
            "guardian casts failed to produce attributed body damage: requests={public_requests} paid={paid_casts} launches={launches:?} impacts={impact_births:?} pending={pending_receipts:?} trace={production_trace:#?}");
        assert_eq!(dodges, roots.iter().copied().collect(),
            "each actual player projectile must trigger the root's lateral reaction; current-launch reaction receipts={:?}; all receipts={reaction_receipts:?}; trace={production_trace:#?}",
            reaction_receipts.iter().filter(|&&(slot, generation, owner, target, target_generation)|
                owner == player && launches.contains(&(slot, generation, owner))
                    && handles.get(&target).is_some_and(|handle| handle.generation == target_generation))
                .collect::<Vec<_>>());
        assert!(roots.iter().all(|root| actions.get(root).is_some_and(|a| a.contains(&4) && a.contains(&5))), "root death actions: {actions:?}");
        assert_eq!(hidden.len(), handles.len(), "all 34 source rows must hide before reclaim");
        assert_eq!(reclaimed.len(), handles.len(), "all 34 source generations must reclaim");
        assert!(simulation.world_objects().authored_bee_kill_census(player) >= kills_before + 2);
        let outputs = &simulation.world_objects().events()[events_start..];
        let sphere_rows = outputs.iter().filter_map(|event| match event {
            crate::native_world::EconomyEvent::ManaSphereSpawned { source_entity_index, mana, .. } => Some((*source_entity_index, *mana)), _ => None,
        }).filter(|(slot, _)| handles.contains_key(slot)).collect::<Vec<_>>();
        assert_eq!(sphere_rows.len(), handles.len());
        assert!(sphere_rows.iter().all(|(slot, mana)| expected_mana.get(slot) == Some(mana)));
        let spheres = sphere_rows.into_iter().map(|(slot, _)| slot).collect::<BTreeSet<_>>();
        let bursts = outputs.iter().filter_map(|event| match event {
            crate::native_world::EconomyEvent::DeathBurstSpawned { parent_entity_index, .. } => Some(*parent_entity_index), _ => None,
        }).filter(|slot| handles.contains_key(slot)).collect::<BTreeSet<_>>();
        assert_eq!(spheres.len(), handles.len());
        assert_eq!(bursts, spheres);
        assert_eq!(&simulation.runtime().objectives[0].stage_selectors[..5], &[2, 2, 1, 1, 1]);
        assert_eq!(simulation.runtime().objectives[0].text_selector, 2);
        let progress = session.snapshot().value.objective_progress;
        assert_eq!(progress.completed_count, 2);
        assert_eq!(progress.current_objective.as_ref().map(SemanticId::as_str), Some("objective.charge.reveal_entrance"));
    }

    #[test]
    fn campaign_backend_level_three_guardian_helper_accepts_carried_base_holders() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            63,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .apply_carried_spell_families(&[0, 1, 2, 3], Some(2))
            .unwrap();

        drive_real_level_three_carried_castle_to_revealed_way_for_test(&mut session);
    }
