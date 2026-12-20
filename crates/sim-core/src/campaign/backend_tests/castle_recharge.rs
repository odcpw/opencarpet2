

    fn activate_and_retire_real_level_three_group_five_archers_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        const GROUP_FIVE_ROWS: &[u16] = &[
            166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182,
            183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194,
        ];
        session
            .step(guard(session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.dispatch_events().iter().any(|event| matches!(
            event,
            crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: 218,
                group: 5,
                authored_indices,
                ..
            } if authored_indices.as_ref() == GROUP_FIVE_ROWS
        )));
        let archers = compatibility
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|source| (177..=194).contains(&source.authored_index))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(archers.len(), 18);
        super::l3_public_combat::retire_public_combat_for_test(
            session,
            super::l3_public_combat::CombatFamily::Archer,
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .all(|source| !(177..=194).contains(&source.authored_index)),
            "all eighteen real group-5 Archers must finish ordinary death/reclaim"
        );
    }

    /// Traverse the source-admitted component using ordinary guarded flight.
    /// Shared by package-bound Castle economy chains on Levels 2 and 3.
    fn fly_real_castle_charge_leg_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        target: crate::Position,
        castle_overlap_required: bool,
    ) {
        fly_real_castle_leg_for_test(session, target, castle_overlap_required, None);
    }

    fn fly_real_castle_build_leg_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        launch_site: crate::Position,
        hand_yaw: i16,
    ) {
        // Reach the raw parent position for the selected source hand at yaw zero.
        let mut target = launch_site;
        crate::move_entity(&mut target, hand_yaw.wrapping_neg(), 0, 256);
        fly_real_castle_leg_for_test(session, target, false, Some(hand_yaw));
    }

    fn fly_real_castle_leg_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        target: crate::Position,
        castle_overlap_required: bool,
        castle_launch_hand: Option<i16>,
    ) {
        let castle_launch_required = castle_launch_hand.is_some();
        let compatibility = session.backend().campaign.simulation();
        let (waypoints, edges, _) = level_three_source_route_to_sites_for_test(
            session,
            compatibility.state.position,
            vec![target],
            &[],
            0,
        )
        .expect("the real Castle-charge destination is source-connected");
        let bound = edges
            .saturating_mul(24)
            .saturating_add(waypoints.len().saturating_mul(8))
            .saturating_add(256);
        let mut waypoint_index = 0;
        for _ in 0..bound {
            let compatibility = session.backend().campaign.simulation();
            let state = compatibility.state;
            let player = compatibility.shared_spells().player_entity();
            assert!(
                player.life >= 0,
                "public Castle-charge flight keeps the player alive: tick={} life={} position={:?} target={target:?} waypoint={waypoint_index}/{} mailbox={:?}",
                session.identity().tick,
                player.life,
                state.position,
                waypoints.len(),
                level_three_player_raw_mailbox_for_test(compatibility)
            );
            let waypoint = waypoints[waypoint_index];
            let dx = i32::from(waypoint.x.wrapping_sub(state.position.x).cast_signed());
            let dy = i32::from(waypoint.y.wrapping_sub(state.position.y).cast_signed());
            let distance = crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            );
            let final_waypoint = waypoint_index + 1 == waypoints.len();
            let moving = state.target_speed != 0 || state.actual_speed != 0;
            let admitted_launch =
                if let Some(hand_yaw) = castle_launch_hand.filter(|_| final_waypoint && distance <= 384 && !moving) {
                    let mut forecast = session.backend().campaign.clone();
                    forecast.step_with_tuning(
                        campaign_player_command(&GameCommand::default()),
                        CAMPAIGN_SPEED_INDEX,
                        session.backend().flight_binding.tuning(),
                    );
                    let next = forecast.simulation();
                    let state = next.state;
                    let mut launch = state.position;
                    crate::move_entity(&mut launch, state.yaw.wrapping_add(hand_yaw), 0, 256);
                    if next.canonical_terrain().ground_height(launch) > launch.z {
                        launch = state.position;
                    }
                    launch.z = launch.z.wrapping_add(castle_launch_height_for_test(next));
                    next.castle_projectile_site_admitted_for_test(launch)
                } else {
                    false
                };
            let arrived = if final_waypoint && castle_launch_required {
                admitted_launch
            } else if final_waypoint && castle_overlap_required {
                compatibility
                    .world_objects()
                    .player_castle_shift_aabb_overlap(player)
            } else {
                distance <= 384
            };
            if arrived && state.target_speed == 0 && state.actual_speed == 0 {
                if final_waypoint {
                    return;
                }
                waypoint_index += 1;
                continue;
            }
            let close_build_parent = final_waypoint && castle_launch_required && distance <= 96;
            let desired = if close_build_parent {
                0
            } else {
                i16::try_from(crate::heading_for_positions(state.position, waypoint))
                    .expect("source heading is 11-bit")
            };
            // Brake inside the existing384 approach radius. If the stopped
            // parent is still outside the precise launch neighborhood, an
            // ordinary short accelerate/brake pulse advances it; at the
            // final parent point public roll aligns the raw launch yaw.
            let stop = if final_waypoint && castle_launch_required {
                close_build_parent || (distance <= 384 && moving)
            } else {
                arrived
            };
            let mut command = level_three_source_safe_flight_command(state, desired, stop);
            // A heading error is not the source roll input: the accumulator
            // integrates it before yaw. Reach the next route heading without
            // leaving the player stopped through hundreds of hostile visits.
            command.roll_axis = public_bee_source_roll_for_test(state, desired);
            command.pitch_axis = -127;
            let life_before = player.life;
            let mailbox_before = level_three_player_raw_mailbox_for_test(compatibility);
            let event_start = compatibility.world_objects().events().len();
            let observed_command = command.clone();
            session.step(guard(session), command).unwrap();
            let after = session.backend().campaign.simulation();
            let player_after = after.shared_spells().player_entity();
            if std::env::var_os("MC_CASTLE_FLIGHT_TRACE").is_some()
                && player_after.life < life_before
            {
                eprintln!(
                    "CASTLE_FLIGHT_DAMAGE tick={} command={observed_command:?} life={life_before}->{} before={state:?} after={:?} mailbox_before={mailbox_before:?} mailbox_after={:?} events={:?} bees={:?}",
                    session.identity().tick,
                    player_after.life,
                    after.state,
                    level_three_player_raw_mailbox_for_test(after),
                    &after.world_objects().events()[event_start..],
                    after
                        .world_objects()
                        .bee_creatures()
                        .iter()
                        .map(|bee| (
                            bee.authored_index(),
                            bee.source_entity_index,
                            after.world_objects().slot_generation(bee.source_entity_index),
                            bee.action,
                            bee.life,
                            bee.position,
                            bee.target_entity_index,
                            bee.subspell_index,
                        ))
                        .collect::<Vec<_>>(),
                );
            }
        }
        panic!(
            "public Castle-charge flight exhausted its source-route bound: target={target:?}              waypoint={waypoint_index}/{} edges={edges} state={:?} castle_overlap_required={castle_overlap_required} castle_launch_required={castle_launch_required}",
            waypoints.len(),
            session.backend().campaign.simulation().state,
        );
    }

    fn claim_real_neutral_mana_sphere_for_castle_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> (u16, i32, usize) {
        let player_entity = session.backend().campaign.simulation().state.entity_index;
        let compatibility = session.backend().campaign.simulation();
        let local_player = &compatibility.shared_spells().players()[0];
        let fireball_holder = local_player.enabled_spell_holders[0];
        let carried_fireball = compatibility
            .shared_spells()
            .dynamic_pickups()
            .iter()
            .find(|holder| holder.index == fireball_holder);
        assert!(
            carried_fireball.is_some_and(|holder| {
                holder.active
                    && holder.class == 15
                    && holder.model == 0
                    && holder.source_spell_parent_entity_index() == player_entity
            }),
            "carried Fireball relation failed before mana claim: player_action_life={:?}, holder_slot={fireball_holder}, dynamic={carried_fireball:?}, raw={:?}",
            compatibility
                .entities()
                .get(usize::from(player_entity))
                .map(|player| (player.action, player.life, player.control_flags)),
            compatibility.entities().get(usize::from(fireball_holder))
        );
        let spell_state = session.backend().semantic_spell_state_for_test().unwrap();
        assert!(
            spell_state.0.contains(&SpellKind::Possession),
            "Possession carry disappeared before the first mana claim: semantic={spell_state:?}, player={:?}, dynamic={:?}",
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .players()[0],
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .dynamic_pickups()
        );
        let sphere_slot = (0..256)
            .find_map(|_| {
                let settled = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .spheres()
                    .iter()
                    .find(|sphere| {
                        sphere.active
                            && !sphere.pending_delete
                            && sphere.owner_entity_index == 0
                            && sphere.player_entity_index == 0
                    })
                    .map(|sphere| sphere.source_entity_index);
                if settled.is_none() {
                    session
                        .step(guard(session), GameCommand::default())
                        .unwrap();
                }
                settled
            })
            .expect("one real death sphere must settle while still neutral");
        let (sphere_position, sphere_generation, mana) = {
            let compatibility = session.backend().campaign.simulation();
            let sphere = compatibility
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.source_entity_index == sphere_slot)
                .expect("the selected neutral sphere remains live");
            (
                sphere.position,
                compatibility.world_objects().slot_generation(sphere_slot),
                sphere.mana,
            )
        };
        fly_real_castle_charge_leg_for_test(session, sphere_position, false);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .slot_generation(sphere_slot),
            sphere_generation,
            "ordinary approach retains the selected sphere occurrence",
        );
        let event_count_before = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .events()
            .len();
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.possession").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        // Forecast the ordinary next callback only to aim from its actual
        // holder launch origin. The live session executes the public command.
        let mut forecast = session.backend().campaign.clone();
        forecast.step_with_tuning(
            campaign_player_command(&GameCommand::default()),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let compatibility = forecast.simulation();
        assert_eq!(
            compatibility.world_objects().slot_generation(sphere_slot),
            sphere_generation
        );
        let target_top = compatibility
            .possession_guidance_target_top_for_test(sphere_slot)
            .expect("the same real sphere exposes its current source guidance top");
        let state = compatibility.state;
        let direction_bits = compatibility.shared_spells().player_entity().control_flags & 0x0300;
        let mut launch_position = state.position;
        let hand_yaw = if direction_bits & 0x0100 != 0 {
            Some(state.yaw.wrapping_sub(512))
        } else if direction_bits & 0x0200 != 0 {
            Some(state.yaw.wrapping_add(512))
        } else {
            None
        };
        if let Some(hand_yaw) = hand_yaw {
            crate::move_entity(&mut launch_position, hand_yaw, 0, 256);
            if compatibility
                .canonical_terrain()
                .ground_height(launch_position)
                > launch_position.z
            {
                launch_position = state.position;
            }
        }
        launch_position.z = launch_position.z.wrapping_add(state.entity_fov);
        let (launch_yaw, launch_pitch) =
            crate::combat::projectile::projectile_guidance_angles(launch_position, target_top);
        session
            .step(
                guard(session),
                GameCommand {
                    cast_selected: true,
                    look_yaw: launch_yaw.wrapping_sub(state.yaw),
                    look_pitch: launch_pitch.wrapping_sub(state.display_pitch),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        for _ in 0..32 {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .any(|sphere| {
                    sphere.source_entity_index == sphere_slot
                        && sphere.active
                        && !sphere.pending_delete
                        && sphere.owner_entity_index == player_entity
                })
            {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.source_entity_index == sphere_slot)
                .map(|sphere| sphere.owner_entity_index),
            Some(player_entity),
            "ordinary Possession must claim the selected real death sphere"
        );
        (sphere_slot, mana, event_count_before)
    }

    fn real_owned_castle_collected_sphere_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        sphere_slot: u16,
        event_start: usize,
    ) -> bool {
        let economy = session.backend().campaign.simulation().world_objects();
        let castle = economy
            .castle()
            .expect("the real owned Castle remains live");
        economy.events()[event_start..]
            .iter()
            .any(|event| match event {
                crate::native_world::EconomyEvent::ManaSphereCollected {
                    sphere_id,
                    carrier_id,
                    ..
                } => {
                    *sphere_id == u32::from(sphere_slot)
                        && *carrier_id == u32::from(castle.source_entity_index)
                }
                crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                    sphere_id,
                    defender_slot,
                    ..
                } => {
                    *sphere_id == u32::from(sphere_slot)
                        && economy.castle_children().iter().any(|child| {
                            child.active
                                && child.source_entity_index == *defender_slot
                                && child.source_class == 3
                                && child.model == 3
                                && child.action == 9
                                && child.id_entity_index == castle.source_id_entity_index
                                && child.owner_entity_index == castle.owner_entity_index
                        })
                }
                _ => false,
            })
    }

    fn reclaim_real_castle_sphere_through_public_possession_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        sphere_slot: u16,
        generation: u32,
        event_start: usize,
    ) {
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.possession").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        if real_owned_castle_collected_sphere_for_test(session, sphere_slot, event_start) {
            return;
        }
        let compatibility = session.backend().campaign.simulation();
        let economy = compatibility.world_objects();
        assert_eq!(economy.slot_generation(sphere_slot), generation);
        let sphere = economy
            .spheres()
            .iter()
            .find(|sphere| {
                sphere.source_entity_index == sphere_slot && sphere.active && !sphere.pending_delete
            })
            .expect("public reclaim retains the selected live sphere occurrence");
        assert!(
            crate::distance_3d_wrapped(compatibility.state.position, sphere.position) <= 2_048,
            "reclaim uses the real sphere position within public Possession reach: player={:?}, sphere={sphere:?}",
            compatibility.state
        );
        assert_real_level_two_spell_cost_ready_for_test(session, 1);
        let projectiles_before = economy
            .possession_projectiles()
            .iter()
            .map(|row| {
                (
                    row.source_entity_index,
                    economy.slot_generation(row.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let effects_before = economy
            .possession_effects()
            .iter()
            .map(|row| {
                (
                    row.source_entity_index,
                    economy.slot_generation(row.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let claim_start = economy.events().len();
        let player = compatibility.state.entity_index;
        let mut forecast = session.backend().campaign.clone();
        forecast.step_with_tuning(
            campaign_player_command(&GameCommand::default()),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let next = forecast.simulation();
        assert_eq!(next.world_objects().slot_generation(sphere_slot), generation);
        let target = next
            .possession_guidance_target_top_for_test(sphere_slot)
            .expect("the exact contended sphere exposes its current source guidance top");
        let state = next.state;
        let mut launch = state.position;
        // cast_selected chooses the left hand; the next source parent pose
        // and strict floor rollback own the constructor's real launch.
        crate::move_entity(&mut launch, state.yaw.wrapping_sub(512), 0, 256);
        if next.canonical_terrain().ground_height(launch) > launch.z {
            launch = state.position;
        }
        launch.z = launch.z.wrapping_add(state.entity_fov);
        let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(launch, target);
        session
            .step(
                guard(session),
                GameCommand {
                    cast_selected: true,
                    look_yaw: yaw.wrapping_sub(state.yaw),
                    look_pitch: pitch.wrapping_sub(state.display_pitch),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let mut flyer = None;
        let mut saw_effect = false;
        for visit in 0..32 {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            assert!(compatibility.shared_spells().player_entity().life >= 0);
            flyer = flyer.or_else(|| {
                economy
                    .possession_projectiles()
                    .iter()
                    .find(|row| {
                        row.source_id_entity_index == player
                            && !projectiles_before.contains(&(
                                row.source_entity_index,
                                economy.slot_generation(row.source_entity_index),
                            ))
                    })
                    .map(|row| row.source_entity_index)
            });
            saw_effect |= flyer.is_some_and(|flyer| {
                economy.possession_effects().iter().any(|row| {
                    row.source_id_entity_index == player
                        && row.projectile_entity_index == flyer
                        && !effects_before.contains(&(
                            row.source_entity_index,
                            economy.slot_generation(row.source_entity_index),
                        ))
                })
            });
            if real_owned_castle_collected_sphere_for_test(session, sphere_slot, event_start) {
                return;
            }
            assert_eq!(economy.slot_generation(sphere_slot), generation);
            let sphere = economy
                .spheres()
                .iter()
                .find(|sphere| {
                    sphere.source_entity_index == sphere_slot
                        && sphere.active
                        && !sphere.pending_delete
                })
                .expect("public reclaim may not substitute a reused or missing sphere");
            let claimed = economy.events()[claim_start..].iter().any(|event| matches!(event,
                crate::native_world::EconomyEvent::ManaSphereClaimed { sphere_id, owner_entity_index }
                    if *sphere_id == u32::from(sphere_slot) && *owner_entity_index == player));
            if flyer.is_some()
                && saw_effect
                && claimed
                && sphere.owner_entity_index == player
                && sphere.player_entity_index == player
            {
                return;
            }
            if visit != 31 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
        }
        panic!(
            "a new public Possession flyer/effect must restore the same sphere's raw relation within32 observations"
        );
    }

    fn upgrade_real_castle_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        expected_level: u8,
    ) {
        let castle_position = {
            let compatibility = session.backend().campaign.simulation();
            compatibility
                .world_objects()
                .castle()
                .expect("the Castle remains live before its upgrade")
                .position
        };
        fly_real_castle_charge_leg_for_test(session, castle_position, true);
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.castle").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        session
            .step(
                guard(session),
                GameCommand {
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        for _ in 0..128 {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .castle()
                .is_some_and(|castle| castle.level == expected_level)
            {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let castle = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .castle()
            .expect("the upgraded Castle remains live");
        assert_eq!(castle.level, expected_level);
        assert_eq!(
            castle.mana_capacity,
            match expected_level {
                2 => 18_000,
                3 => 38_800,
                _ => unreachable!("the focused route upgrades only through stage three"),
            }
        );
    }

    pub(crate) fn drive_real_level_three_carried_castle_to_revealed_way_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        drive_real_level_three_carried_castle_to_guardian_completion_for_test(session);
        drive_real_level_three_owned_castle_charge_to_revealed_way_for_test(session);
    }

    pub(crate) fn drive_real_level_three_carried_castle_to_guardian_completion_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        drive_real_level_three_skeleton_horde_to_guardian_dragons_for_test(session);
        build_real_level_three_carried_castle_for_test(session);
        drive_real_level_three_guardian_dragons_to_reveal_entrance_for_test(session);
    }

    /// Continue from the authoritative post-Guardian boundary. Unlike the
    /// full prefix, this helper never repeats the Skeleton or Guardian fight.
    pub(crate) fn drive_real_level_three_owned_castle_charge_to_revealed_way_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 1, 1, 1],
        );
        activate_and_retire_real_level_three_group_five_archers_for_test(session);
        for expected_level in 1..=2 {
            for _ in 0..40 {
                let castle = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .castle()
                    .expect("the carried Castle remains live");
                if castle.mana >= castle.mana_capacity {
                    break;
                }
                let mana_before = castle.mana;
                let (sphere_slot, sphere_mana, event_count_before) =
                    claim_real_neutral_mana_sphere_for_castle_for_test(session);
                await_real_castle_sphere_deposit_for_test(
                    session,
                    sphere_slot,
                    mana_before,
                    sphere_mana,
                    event_count_before,
                );
            }
            upgrade_real_castle_for_test(session, expected_level + 1);
        }
        for _ in 0..40 {
            if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[2]
                == 2
            {
                break;
            }
            let mana_before = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .castle()
                .expect("the carried Castle remains live")
                .mana;
            let (sphere_slot, sphere_mana, event_count_before) =
                claim_real_neutral_mana_sphere_for_castle_for_test(session);
            await_real_castle_sphere_deposit_for_test(
                session,
                sphere_slot,
                mana_before,
                sphere_mana,
                event_count_before,
            );
        }
        for _ in 0..4 {
            if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[2]
                == 2
            {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        let economy = compatibility.world_objects();
        let castle = economy.castle().expect("the carried Castle remains live");
        assert_eq!(castle.level, 3);
        assert!(castle.mana < castle.mana_capacity);
        assert_eq!(
            compatibility.runtime().objectives[0].stage_selectors[2],
            2,
            "the production Castle route must satisfy the exact 30% objective"
        );
    }
