

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct SkeletonFireballDamageReceipt {
        source_slot: u16,
        life_before: i32,
        life_after: i32,
    }

    fn level_three_skeleton(
        session: &GameSession<Mc2CampaignBackend>,
        source_slot: u16,
    ) -> Option<crate::native_world::EntitySnapshot> {
        session
            .backend()
            .campaign
            .simulation()
            .entities()
            .get(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && !source.drawing_disabled()
                    && source.index == source_slot
                    && source.class == 5
                    && source.model == 9
            })
            .cloned()
    }

    #[derive(Clone, Copy, Debug)]
    struct SkeletonDeathOutput {
        sphere_event: usize,
        sphere_id: u32,
        mana: i32,
        burst_event: usize,
        burst_slot: u16,
    }

    struct SkeletonLifecycleObservation {
        generation: u32,
        actions: BTreeSet<u8>,
        death_output: Option<SkeletonDeathOutput>,
    }

    impl SkeletonLifecycleObservation {
        fn new(session: &GameSession<Mc2CampaignBackend>, slot: u16) -> Self {
            let compatibility = session.backend().campaign.simulation();
            Self {
                generation: compatibility.world_objects().slot_generation(slot),
                actions: BTreeSet::from([level_three_skeleton(session, slot).unwrap().action]),
                death_output: None,
            }
        }
    }

    fn observed_level_three_skeleton(
        session: &GameSession<Mc2CampaignBackend>,
        slot: u16,
        observations: &BTreeMap<u16, SkeletonLifecycleObservation>,
    ) -> Option<crate::native_world::EntitySnapshot> {
        let original = observations.get(&slot)?;
        if session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .slot_generation(slot)
            != original.generation
        {
            return None;
        }
        level_three_skeleton(session, slot)
    }

    fn observe_real_level_three_skeleton_actions_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        observed_actions: &mut BTreeMap<u16, SkeletonLifecycleObservation>,
    ) {
        for (source_slot, observation) in observed_actions {
            if let Some(source) = session
                .backend()
                .campaign
                .simulation()
                .entities()
                .get(usize::from(*source_slot))
                .filter(|source| {
                    source.active
                        && source.index == *source_slot
                        && source.class == 5
                        && source.model == 9
                })
            {
                if session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .slot_generation(*source_slot)
                    == observation.generation
                {
                    observation.actions.insert(source.action);
                }
            }
        }
    }

    fn step_real_level_three_skeleton_route_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        command: GameCommand,
        observed_actions: &mut BTreeMap<u16, SkeletonLifecycleObservation>,
    ) {
        observe_real_level_three_skeleton_actions_for_test(session, observed_actions);
        let compatibility = session.backend().campaign.simulation();
        let event_start = compatibility.world_objects().events().len();
        let original_slots = observed_actions
            .iter()
            .filter(|(slot, observation)| {
                observation.death_output.is_none()
                    && compatibility.world_objects().slot_generation(**slot) == observation.generation
                    && compatibility
                        .entities()
                        .get(usize::from(**slot))
                        .is_some_and(|source| {
                            source.active && source.class == 5 && source.model == 9
                        })
            })
            .map(|(slot, _)| *slot)
            .collect::<Vec<_>>();
        session.step(guard(session), command).unwrap();
        let events = session.backend().campaign.simulation().world_objects().events();
        for slot in original_slots {
            let fresh = &events[event_start..];
            let Some((birth_offset, sphere_id, mana)) =
                fresh
                    .iter()
                    .enumerate()
                    .find_map(|(offset, event)| match event {
                        crate::native_world::EconomyEvent::ManaSphereSpawned {
                            sphere_id,
                            source_entity_index,
                            mana,
                        } if *source_entity_index == slot => Some((offset, *sphere_id, *mana)),
                        _ => None,
                    })
            else {
                continue;
            };
            assert_eq!(
                mana, 500,
                "original Skeleton occurrence {slot} emits its exact mana payload"
            );
            let (burst_offset, burst_slot) = fresh
                .iter()
                .enumerate()
                .skip(birth_offset + 1)
                .find_map(|(offset, event)| match event {
                    crate::native_world::EconomyEvent::DeathBurstSpawned {
                        source_entity_index,
                        parent_entity_index,
                        id_entity_index,
                    } if *parent_entity_index == slot && *id_entity_index == slot => {
                        Some((offset, *source_entity_index))
                    }
                    _ => None,
                })
                .expect("original Skeleton mana birth is followed by its ordinary death burst");
            assert_eq!(
                fresh[birth_offset..burst_offset].iter().filter(|event| matches!(event,
                    crate::native_world::EconomyEvent::ManaSphereSpawned { source_entity_index, .. }
                        if *source_entity_index == slot
                )).count(),
                1,
                "one original Skeleton kill callback emits exactly one mana sphere"
            );
            observed_actions.get_mut(&slot).unwrap().death_output = Some(SkeletonDeathOutput {
                sphere_event: event_start + birth_offset,
                sphere_id,
                mana,
                burst_event: event_start + burst_offset,
                burst_slot,
            });
        }
        observe_real_level_three_skeleton_actions_for_test(session, observed_actions);
    }

    fn drive_real_level_three_skeleton_to_fireball_range_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        source_slot: u16,
        observed_actions: &mut BTreeMap<u16, SkeletonLifecycleObservation>,
    ) -> Option<crate::native_world::EntitySnapshot> {
        for _ in 0..24 {
            if let Some(source) =
                observed_level_three_skeleton(session, source_slot, observed_actions)
                && source.life >= 0
                && matches!(source.action, 74 | 79)
            {
                break;
            }
            step_real_level_three_skeleton_route_for_test(
                session,
                GameCommand::default(),
                observed_actions,
            );
        }

        for _ in 0..640 {
            let Some(source) =
                observed_level_three_skeleton(session, source_slot, observed_actions)
            else {
                let observation = &observed_actions[&source_slot];
                assert!(
                    observation.actions.contains(&76) && observation.actions.contains(&77),
                    "selected Skeleton occurrence {source_slot} disappeared without its observed pre-kill/kill: {:?}",
                    observation.actions,
                );
                return None;
            };
            if source.life < 0 {
                assert!(
                    matches!(source.action, 76 | 77),
                    "selected negative-life Skeleton must enter ordinary pre-kill/kill: {source:?}",
                );
                return None;
            }
            if !matches!(source.action, 74 | 79) {
                assert!(
                    matches!(source.action, 72 | 73),
                    "selected live Skeleton entered an unsupported source action: {source:?}",
                );
                // Ordinary movement/countdown may be revisited while prior
                // impacts drain or the player approaches. Keep the original
                // occurrence and let its real callback resume damage handling.
                step_real_level_three_skeleton_route_for_test(
                    session,
                    GameCommand::default(),
                    observed_actions,
                );
                continue;
            }
            let state = session.backend().campaign.simulation().state;
            let dx = i32::from(
                source
                    .position
                    .x
                    .wrapping_sub(state.position.x)
                    .cast_signed(),
            );
            let dy = i32::from(
                source
                    .position
                    .y
                    .wrapping_sub(state.position.y)
                    .cast_signed(),
            );
            let distance = crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            );
            // Fireball collision is sampled after each 384-unit move. Closing
            // further prevents this particular moving target from falling
            // between successive samples; source collision itself is discrete.
            if distance <= 3_300 {
                return Some(source);
            }
            // Decode steering through the ordinary source roll accumulator
            // and choose an admitted pitch toward the live target height. A
            // constant climb while stopping to turn can stall this pursuit.
            let command = source_public_creature_pursuit_command_for_test(session, source.position);
            step_real_level_three_skeleton_route_for_test(session, command, observed_actions);
        }
        panic!(
            "ordinary player flight did not reach Skeleton source slot {source_slot}: player={:?} source={:?} actions={:?}",
            session.backend().campaign.simulation().state,
            observed_level_three_skeleton(session, source_slot, observed_actions),
            observed_actions[&source_slot].actions
        );
    }

    fn fire_real_player_fireball_at_level_three_skeleton_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        source_slot: u16,
        exact_skeleton_slots: &[u16],
        observed_actions: &mut BTreeMap<u16, SkeletonLifecycleObservation>,
    ) -> Vec<SkeletonFireballDamageReceipt> {
        for _ in 0..=24 {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            let player_slot = compatibility.state.entity_index;
            let has_player_projectile = economy
                .fireball_projectiles()
                .iter()
                .any(|projectile| projectile.owner_entity_index == player_slot);
            let has_player_impact = economy.model17_spawned_children().iter().any(|impact| {
                impact.source_class == 10
                    && impact.model == 0
                    && impact.parent_entity_id == player_slot
            });
            if !has_player_projectile && !has_player_impact {
                break;
            }
            step_real_level_three_skeleton_route_for_test(
                session,
                GameCommand::default(),
                observed_actions,
            );
        }

        let mut aimed = None;
        for _ in 0..64 {
            let Some(source) = drive_real_level_three_skeleton_to_fireball_range_for_test(
                session, source_slot, observed_actions,
            ) else {
                // An earlier impact finished this occurrence while the source
                // scheduler drained. The caller will recensus survivors.
                return Vec::new();
            };
            let sim = session.backend().campaign.simulation();
            let pending = exact_skeleton_slots.iter().any(|slot| {
                observed_level_three_skeleton(session, *slot, observed_actions)
                    .filter(|row| row.life >= 0)
                    .is_some_and(|_| {
                        let (_, attacker) = crate::native_world::area_damage::source_bounty(
                            sim.source_arena(), None, *slot,
                        ).expect("the live Skeleton owns its source damage mailbox");
                        attacker != 0
                    })
            });
            if !pending {
                aimed = Some(source);
                break;
            }
            // A previous impact can be reclaimed before a later Skeleton
            // visit consumes its mailbox. Do not attribute that earlier hit
            // to the next paid projectile; let the actual callback consume it.
            step_real_level_three_skeleton_route_for_test(
                session, GameCommand::default(), observed_actions,
            );
        }
        let aimed = aimed.expect("prior Skeleton damage must settle before another paid Fireball");
        let (attacker, before, projectile_occurrences_before, impact_occurrences_before) = {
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
            assert!((0..=2).contains(&holder.level_gate));
            assert!(shared.player_mana() >= holder.max_mana);
            // Draining the previous cast and flying to this target run the
            // real source scheduler. Peers in the caller's earlier census may
            // finish ordinary pre-kill, kill, hide and reclaim during that gap.
            let before = exact_skeleton_slots
                .iter()
                .filter_map(|slot| match observed_level_three_skeleton(session, *slot, observed_actions) {
                    Some(source) if source.life >= 0 => Some((*slot, source.life)),
                    Some(source) => {
                        assert!(
                            matches!(source.action, 76 | 77),
                            "negative-life Skeleton slot {slot} must be in ordinary pre-kill/kill"
                        );
                        None
                    }
                    None => {
                        let actions = &observed_actions
                            .get(slot)
                            .expect("every package Skeleton retains its lifecycle observations")
                            .actions;
                        assert!(
                            actions.contains(&76) && actions.contains(&77),
                            "absent Skeleton slot {slot} must have completed ordinary pre-kill/kill: {actions:?}"
                        );
                        None
                    }
                })
                .collect::<Vec<_>>();
            (
                compatibility.state.entity_index,
                before,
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
        assert_eq!(
            aimed.life,
            before
                .iter()
                .find(|(slot, _)| *slot == source_slot)
                .unwrap()
                .1
        );

        // Public selected casting installs the left-hand bit regardless of
        // incoming flags. Forecast the actual Coast body callback: its BODY
        // yaw owns the256 launch displacement, independently of spell look.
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
        let forecast = cast_forecast.simulation();
        let cast_state = forecast.state;
        let Some(scheduled_target) =
            forecast
                .entities()
                .get(usize::from(source_slot))
                .filter(|source| {
                    source.active
                        && source.index == source_slot
                        && source.class == 5
                        && source.model == 9
                        && source.life >= 0
                        && forecast.world_objects().slot_generation(source_slot)
                            == observed_actions[&source_slot].generation
                })
        else {
            return Vec::new();
        };
        let collision = scheduled_target.collision_target();
        let predicted_target = crate::Position {
            z: scheduled_target
                .position
                .z
                .wrapping_add(collision.collision_vertical_offset)
                .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET),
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
            crate::combat::projectile::projectile_guidance_angles(launch_position, predicted_target);
        crate::native_world::area_damage::start_fireball_launch_trace();
        crate::native_world::area_damage::start_effect_damage_trace_for_targets(
            &before.iter().map(|(slot, _)| *slot).collect::<Vec<_>>(),
        );
        step_real_level_three_skeleton_route_for_test(
            session,
            GameCommand {
                select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                cast_selected: true,
                look_yaw: aim_yaw.wrapping_sub(cast_state.yaw),
                look_pitch: aim_pitch.wrapping_sub(cast_state.display_pitch),
                ..GameCommand::default()
            },
            observed_actions,
        );

        let mut launches = crate::native_world::area_damage::take_fireball_launch_trace();
        let mut births = crate::native_world::area_damage::take_fireball_impact_birth_trace();
        let mut saw_projectile = launches.iter().any(|row| row.2 == attacker);
        let mut saw_impact = births.iter().any(|&(_, _, parent, generation, owner)| {
            owner == attacker && launches.contains(&(parent, generation, attacker))
        });
        let mut projectile_slot = None;
        let mut impact_slot = None;
        for _ in 0..=24 {
            {
                let compatibility = session.backend().campaign.simulation();
                let economy = compatibility.world_objects();
                if let Some(projectile) = economy.fireball_projectiles().iter().find(|projectile| {
                    projectile.owner_entity_index == attacker
                        && projectile.source_subspell_index
                            == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                        && !projectile_occurrences_before.contains(&(
                            projectile.source_entity_index,
                            economy.slot_generation(projectile.source_entity_index),
                        ))
                }) {
                    projectile_slot = Some(projectile.source_entity_index);
                    saw_projectile = true;
                }
                if let Some(impact) = economy.model17_spawned_children().iter().find(|impact| {
                    impact.source_class == 10
                        && impact.model == 0
                        && impact.parent_entity_id == attacker
                        && impact.subspell_index == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                        && !impact_occurrences_before.contains(&(
                            impact.source_entity_index,
                            economy.slot_generation(impact.source_entity_index),
                        ))
                }) {
                    projectile_slot = Some(impact.parent_entity_index);
                    impact_slot = Some(impact.source_entity_index);
                    saw_projectile = true;
                    saw_impact = true;
                }
            }
            for event in session.backend().campaign.events() {
                if let Mc2DispatchEvent::DynamicArena {
                    source_slot, kind, ..
                } = event
                {
                    saw_projectile |= projectile_slot == Some(*source_slot)
                        && matches!(
                            kind,
                            crate::native_world::ArenaObjectKind::FireballProjectile
                        );
                    saw_impact |= impact_slot == Some(*source_slot)
                        && matches!(
                            kind,
                            crate::native_world::ArenaObjectKind::Model17SpawnedChild
                        );
                }
            }
            let receipts = before
                .iter()
                .filter_map(|(slot, life_before)| {
                    let current = observed_level_three_skeleton(session, *slot, observed_actions)?;
                    (current.life
                        == life_before.wrapping_sub(crate::spells::fireball::FIREBALL_PAYLOAD)
                        && current.word_26() == attacker)
                        .then_some(SkeletonFireballDamageReceipt {
                            source_slot: *slot,
                            life_before: *life_before,
                            life_after: current.life,
                        })
                })
                .collect::<Vec<_>>();
            if !receipts.is_empty() {
                let damage = crate::native_world::area_damage::take_effect_damage_trace();
                assert!(receipts.iter().all(|receipt| damage.iter().any(|hit| {
                    hit.target_slot == receipt.source_slot
                        && hit.pulse.owner == attacker
                        && hit.pulse.payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                        && hit.mailbox_after == Some((crate::spells::fireball::FIREBALL_PAYLOAD, attacker))
                        && hit.source_handle.is_some_and(|impact| births.iter().any(|&(slot, generation, parent, parent_generation, owner)| {
                            impact.source_slot == slot && impact.generation == generation && owner == attacker
                                && launches.contains(&(parent, parent_generation, attacker))
                        }))
                })), "damage must come from this paid Fireball's actual impact: {damage:?} births={births:?} launches={launches:?}");
                for (slot, life_before) in &before {
                    let current = observed_level_three_skeleton(session, *slot, observed_actions)
                        .expect("public Fireball keeps every nonterminal Skeleton addressable");
                    let received = receipts.iter().any(|receipt| receipt.source_slot == *slot);
                    assert!(
                        received || current.life == *life_before,
                        "public Fireball changed unrelated Skeleton slot {slot}: {life_before} -> {}",
                        current.life
                    );
                }
                assert!(
                    saw_projectile,
                    "semantic cast did not dispatch its class-9 Fireball"
                );
                assert!(
                    saw_impact,
                    "semantic cast did not dispatch its class-10 impact"
                );
                return receipts;
            }
            crate::native_world::area_damage::start_fireball_launch_trace();
            step_real_level_three_skeleton_route_for_test(
                session,
                GameCommand::default(),
                observed_actions,
            );
            launches.extend(crate::native_world::area_damage::take_fireball_launch_trace());
            births.extend(crate::native_world::area_damage::take_fireball_impact_birth_trace());
            saw_projectile |= launches.iter().any(|row| row.2 == attacker);
            saw_impact |= births.iter().any(|&(_, _, parent, generation, owner)| {
                owner == attacker && launches.contains(&(parent, generation, attacker))
            });
        }
        crate::native_world::area_damage::take_effect_damage_trace();
        Vec::new()
    }

    #[test]
    fn campaign_backend_carried_fireball_hits_real_level_three_skeleton_through_public_command() {
        const NEAREST_SKELETON_SLOT: u16 = 248;

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            64,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .apply_carried_spell_families(&[0], Some(0))
            .unwrap();
        let skeleton_slots = session
            .backend()
            .campaign
            .simulation()
            .entities()
            .iter()
            .filter(|source| source.active && source.class == 5 && source.model == 9)
            .map(|source| source.index)
            .collect::<Vec<_>>();
        assert_eq!(skeleton_slots.len(), 11);
        assert!(skeleton_slots.contains(&NEAREST_SKELETON_SLOT));
        let mut observed_actions = skeleton_slots
            .iter()
            .map(|source_slot| {
                (
                    *source_slot,
                    SkeletonLifecycleObservation::new(&session, *source_slot),
                )
            })
            .collect::<BTreeMap<_, _>>();

        let receipts = fire_real_player_fireball_at_level_three_skeleton_for_test(
            &mut session,
            NEAREST_SKELETON_SLOT,
            &skeleton_slots,
            &mut observed_actions,
        );
        assert_eq!(
            receipts,
            vec![SkeletonFireballDamageReceipt {
                source_slot: NEAREST_SKELETON_SLOT,
                life_before: 1_000,
                life_after: 750,
            }]
        );
        let player = session.backend().campaign.simulation().state.entity_index;
        let damaged = level_three_skeleton(&session, NEAREST_SKELETON_SLOT).unwrap();
        assert_eq!(
            (damaged.life, damaged.action, damaged.word_26()),
            (750, 74, player)
        );
        assert_eq!(&damaged.record_bytes()[102..104], &[0, 0]);

        let repeated = fire_real_player_fireball_at_level_three_skeleton_for_test(
            &mut session,
            NEAREST_SKELETON_SLOT,
            &skeleton_slots,
            &mut observed_actions,
        );
        assert_eq!(
            repeated,
            vec![SkeletonFireballDamageReceipt {
                source_slot: NEAREST_SKELETON_SLOT,
                life_before: 750,
                life_after: 500,
            }]
        );
        let damaged_again = level_three_skeleton(&session, NEAREST_SKELETON_SLOT).unwrap();
        assert_eq!(
            (
                damaged_again.life,
                damaged_again.action,
                damaged_again.word_26()
            ),
            (500, 74, player)
        );
    }

    pub(crate) fn drive_real_level_three_skeleton_horde_to_guardian_dragons_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        let compatibility = session.backend().campaign.simulation();
        let original_generations = compatibility
            .entities()
            .iter()
            .filter(|source| source.active && source.class == 5 && source.model == 9)
            .map(|source| {
                (
                    source.index,
                    compatibility.world_objects().slot_generation(source.index),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let skeleton = |session: &GameSession<Mc2CampaignBackend>, source_slot: u16| {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .slot_generation(source_slot)
                != *original_generations.get(&source_slot)?
            {
                return None;
            }
            session
                .backend()
                .campaign
                .simulation()
                .entities()
                .get(usize::from(source_slot))
                .filter(|source| {
                    source.active
                        && source.index == source_slot
                        && source.class == 5
                        && source.model == 9
                })
                .cloned()
        };
        let skeleton_slots = session
            .backend()
            .campaign
            .simulation()
            .entities()
            .iter()
            .filter(|source| source.active && source.class == 5 && source.model == 9)
            .map(|source| source.index)
            .collect::<Vec<_>>();
        assert_eq!(skeleton_slots.len(), 11);
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[1, 1, 1, 1, 1]
        );
        assert_eq!(
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .as_ref()
                .map(SemanticId::as_str),
            Some("objective.clear.undead_horde")
        );

        let mut observed_actions = skeleton_slots
            .iter()
            .map(|source_slot| {
                (
                    *source_slot,
                    SkeletonLifecycleObservation::new(session, *source_slot),
                )
            })
            .collect::<BTreeMap<_, _>>();

        for _ in 0..24 {
            if skeleton_slots.iter().all(|source_slot| {
                skeleton(session, *source_slot).is_some_and(|row| row.action == 79)
            }) {
                break;
            }
            step_real_level_three_skeleton_route_for_test(
                session,
                GameCommand::default(),
                &mut observed_actions,
            );
        }
        assert!(skeleton_slots.iter().all(|source_slot| {
            skeleton(session, *source_slot).is_some_and(|row| row.action == 79)
        }));

        let package_fireball_pickups = session
            .backend()
            .campaign
            .simulation()
            .mission()
            .authored_features()
            .iter()
            .filter(|feature| feature.kind == 15 && feature.subtype == 0)
            .map(|feature| feature.index)
            .collect::<Vec<_>>();
        assert!(
            package_fireball_pickups.is_empty(),
            "the qualified Level 3 package unexpectedly contains Fireball pickup rows {package_fireball_pickups:?}"
        );
        // The qualified Level 3 package supplies no Fireball pickup, so this
        // public route consumes the acquired family-0 holder carried across
        // the real campaign transition.

        let (sphere_mana_before, economy_event_start) = {
            let economy = session.backend().campaign.simulation().world_objects();
            (
                economy
                    .spheres()
                    .iter()
                    .map(|sphere| sphere.mana)
                    .sum::<i32>(),
                economy.events().len(),
            )
        };
        let mut hit_count = 0_usize;
        let mut miss_count = 0_usize;
        for _ in 0..skeleton_slots.len() * 16 {
            let current_slots = skeleton_slots
                .iter()
                .copied()
                .filter(|source_slot| {
                    skeleton(session, *source_slot).is_some_and(|source| source.life >= 0)
                })
                .collect::<Vec<_>>();
            let Some(source_slot) = current_slots.iter().copied().min_by_key(|source_slot| {
                let source = skeleton(session, *source_slot).unwrap();
                let player = session.backend().campaign.simulation().state.position;
                let dx = i64::from(i32::from(
                    source.position.x.wrapping_sub(player.x).cast_signed(),
                ));
                let dy = i64::from(i32::from(
                    source.position.y.wrapping_sub(player.y).cast_signed(),
                ));
                dx * dx + dy * dy
            }) else {
                break;
            };
            let receipts = fire_real_player_fireball_at_level_three_skeleton_for_test(
                session,
                source_slot,
                &current_slots,
                &mut observed_actions,
            );
            if receipts.is_empty() {
                miss_count += 1;
            } else {
                hit_count += receipts.len();
            }
            assert!(receipts.iter().all(|receipt| {
                skeleton_slots.contains(&receipt.source_slot)
                    && receipt.life_after
                        == receipt
                            .life_before
                            .wrapping_sub(crate::spells::fireball::FIREBALL_PAYLOAD)
            }));
            observe_real_level_three_skeleton_actions_for_test(session, &mut observed_actions);
        }
        assert!(
            skeleton_slots.iter().all(|source_slot| {
                skeleton(session, *source_slot).is_none_or(|source| source.life < 0)
            }),
            "public Fireballs exhausted the existing per-target cast budget: hits={hit_count}, misses={miss_count}"
        );

        for _ in 0..16 {
            if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[0]
                == 2
                && skeleton_slots
                    .iter()
                    .all(|source_slot| skeleton(session, *source_slot).is_none())
            {
                break;
            }
            step_real_level_three_skeleton_route_for_test(
                session,
                GameCommand::default(),
                &mut observed_actions,
            );
        }
        assert!(
            skeleton_slots
                .iter()
                .all(|source_slot| skeleton(session, *source_slot).is_none())
        );
        for observation in observed_actions.values() {
            assert!(BTreeSet::from([72, 74, 76, 77, 79]).is_subset(&observation.actions));
        }

        // The last Skeleton can be reclaimed before its class-10/1 child
        // has had the three source callbacks needed to hide. Allow the child
        // its own lifetime and the following reclaim pass.
        for _ in 0..4 {
            let events = session.backend().campaign.simulation().world_objects().events();
            if observed_actions.values().all(|observation| observation.death_output.is_some_and(|output| {
                events[output.burst_event + 1..].iter().any(|event| matches!(event,
                    crate::native_world::EconomyEvent::DeathBurstExpired { source_entity_index, .. }
                        if *source_entity_index == output.burst_slot
                ))
            })) {
                break;
            }
            step_real_level_three_skeleton_route_for_test(session, GameCommand::default(), &mut observed_actions);
        }
        let economy = session.backend().campaign.simulation().world_objects();
        let death_outputs = observed_actions
            .values()
            .map(|observation| {
                observation
                    .death_output
                    .expect("each original Skeleton occurrence emitted its ordinary death products")
            })
            .collect::<Vec<_>>();
        assert_eq!(death_outputs.len(), skeleton_slots.len());
        assert_eq!(
            death_outputs.iter().map(|output| output.mana).sum::<i32>(),
            500 * i32::try_from(skeleton_slots.len()).unwrap(),
            "all eleven original Skeleton occurrences emit exactly 5,500 mana"
        );
        assert_eq!(
            death_outputs
                .iter()
                .map(|output| output.sphere_event)
                .collect::<BTreeSet<_>>()
                .len(),
            skeleton_slots.len(),
            "each original Skeleton has a distinct production sphere birth"
        );
        let sphere_births = economy.events()[economy_event_start..]
            .iter()
            .filter_map(|event| match event {
                crate::native_world::EconomyEvent::ManaSphereSpawned {
                    source_entity_index,
                    sphere_id,
                    mana,
                } => Some((*source_entity_index, *sphere_id, *mana)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(economy.events()[economy_event_start..].iter().all(|event| !matches!(event,
            crate::native_world::EconomyEvent::ManaSphereCollected { .. }
                | crate::native_world::EconomyEvent::CastleDefenderCollectedSphere { .. }
        )), "the pre-Castle neutral sphere ledger has no collection sink");
        assert_eq!(
            economy
                .spheres()
                .iter()
                .map(|sphere| sphere.mana)
                .sum::<i32>(),
            sphere_mana_before + sphere_births.iter().map(|(_, _, mana)| *mana).sum::<i32>(),
            "source-authored sphere merges conserve every recorded birth, including original Skeleton outputs: births={sphere_births:?}"
        );
        for output in death_outputs {
            assert!(matches!(economy.events()[output.sphere_event],
                crate::native_world::EconomyEvent::ManaSphereSpawned { sphere_id, mana: 500, .. }
                    if sphere_id == output.sphere_id
            ));
            assert!(economy.events()[output.burst_event + 1..].iter().any(|event| matches!(event,
                crate::native_world::EconomyEvent::DeathBurstExpired { source_entity_index, .. }
                    if *source_entity_index == output.burst_slot
            )), "each original Skeleton burst reaches its source hide callback");
        }

        let compatibility = session.backend().campaign.simulation();
        assert_eq!(compatibility.runtime().objectives[0].stage_selectors[0], 2);
        assert_eq!(compatibility.runtime().objectives[0].text_selector, 1);
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                ))
        );
        assert_eq!(
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .as_ref()
                .map(SemanticId::as_str),
            Some("objective.clear.guardian_dragons")
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            1
        );
    }
