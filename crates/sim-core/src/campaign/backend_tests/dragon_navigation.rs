

    fn valid_level_three_castle_sites_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Vec<crate::Position> {
        let compatibility = session.backend().campaign.simulation();
        let terrain = compatibility.canonical_terrain();
        let cast_yaw = compatibility.state.yaw;
        let entity_fov = compatibility.state.entity_fov;
        let direction_bits = compatibility.shared_spells().player_entity().control_flags & 0x0300;
        (16_u8..240)
            .flat_map(|y| (16_u8..240).map(move |x| (x, y)))
            .filter_map(|(x, y)| {
                let mut position = crate::Position {
                    x: (u16::from(x) << 8) + 128,
                    y: (u16::from(y) << 8) + 128,
                    z: 0,
                };
                position.z = terrain.ground_height(position).wrapping_add(256);
                let mut launch_position = position;
                let hand_yaw = if direction_bits & 0x0100 != 0 {
                    Some(cast_yaw.wrapping_sub(512))
                } else if direction_bits & 0x0200 != 0 {
                    Some(cast_yaw.wrapping_add(512))
                } else {
                    None
                };
                if let Some(hand_yaw) = hand_yaw {
                    crate::move_entity(&mut launch_position, hand_yaw, 0, 256);
                    if terrain.ground_height(launch_position) > launch_position.z {
                        launch_position = position;
                    }
                }
                launch_position.z = launch_position.z.wrapping_add(entity_fov);
                compatibility
                    .castle_projectile_site_admitted_for_test(launch_position)
                    .then_some(position)
            })
            .collect()
    }

    fn level_three_guardian_spawn_positions_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Vec<crate::Position> {
        let compatibility = session.backend().campaign.simulation();
        let level = compatibility
            .semantic_level_definition()
            .expect("qualified Level 3 retains its semantic definition");
        let terrain = compatibility.canonical_terrain();
        ["creature.dragon.at_79_143", "creature.dragon.at_141_144"]
            .into_iter()
            .map(|id| {
                let id = sim_definition::adapter::stable_entity_id(id).unwrap();
                let tile = level
                    .entity(&id)
                    .expect("qualified Level 3 retains both guardian roots")
                    .position();
                let mut position = crate::Position {
                    x: (tile.x << 8).wrapping_add(128),
                    y: (tile.y << 8).wrapping_add(128),
                    z: 0,
                };
                position.z = terrain.ground_height(position);
                position
            })
            .collect()
    }

    fn level_three_position_outside_dragon_range_for_test(
        position: crate::Position,
        roots: &[crate::Position],
    ) -> bool {
        level_three_position_outside_dragon_clearance_for_test(
            position,
            roots,
            crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE,
        )
    }

    fn level_three_position_outside_dragon_clearance_for_test(
        position: crate::Position,
        roots: &[crate::Position],
        clearance: u32,
    ) -> bool {
        roots.iter().all(|root| {
            let dx = i32::from(root.x.wrapping_sub(position.x).cast_signed());
            let dy = i32::from(root.y.wrapping_sub(position.y).cast_signed());
            crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            ) > clearance
        })
    }

    fn level_three_castle_healing_footprint_outside_dragon_range_for_test(
        site: crate::Position,
        roots: &[crate::Position],
    ) -> bool {
        let half_x = i32::from(crate::spells::castle::source::CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH);
        let half_y = i32::from(crate::spells::castle::source::CASTLE_STAGE_ONE_PLACEMENT_HALF_Y);
        roots.iter().all(|root| {
            let dx = i32::from(root.x.wrapping_sub(site.x).cast_signed())
                .unsigned_abs()
                .saturating_sub(half_x.cast_unsigned());
            let dy = i32::from(root.y.wrapping_sub(site.y).cast_signed())
                .unsigned_abs()
                .saturating_sub(half_y.cast_unsigned());
            crate::legacy_sqrt(dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)))
                > crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE
        })
    }

    fn level_three_source_route_to_sites_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        origin: crate::Position,
        sites: Vec<crate::Position>,
        dragon_centers: &[crate::Position],
        dragon_clearance: u32,
    ) -> Option<(Vec<crate::Position>, usize, i16)> {
        const MAP_SIDE: usize = 256;
        let compatibility = session.backend().campaign.simulation();
        let terrain = compatibility.canonical_terrain();
        let player = compatibility.state;
        let profile = compatibility.profile();
        let tile_index = |x: u8, y: u8| usize::from(y) * MAP_SIDE + usize::from(x);
        let source_destination = |from: crate::Position, proposed: crate::Position| {
            let mut probe = player;
            probe.position = from;
            match crate::resolve_legacy_movement(&mut probe, from, proposed, profile, terrain) {
                crate::MovementResolution::Accept(position)
                | crate::MovementResolution::Redirect(position) => Some(position),
                crate::MovementResolution::Reject | crate::MovementResolution::RejectAndStop => {
                    None
                }
            }
        };

        let mut destination_sites = vec![None; MAP_SIDE * MAP_SIDE];
        for site in sites {
            let x = site.x.to_be_bytes()[0];
            let y = site.y.to_be_bytes()[0];
            if level_three_position_outside_dragon_clearance_for_test(
                site,
                dragon_centers,
                dragon_clearance,
            ) {
                destination_sites[tile_index(x, y)] = Some(site);
            }
        }

        let start_x = origin.x.to_be_bytes()[0];
        let start_y = origin.y.to_be_bytes()[0];
        let start = tile_index(start_x, start_y);
        let mut predecessor = vec![usize::MAX; MAP_SIDE * MAP_SIDE];
        let mut committed_positions = vec![None; MAP_SIDE * MAP_SIDE];
        predecessor[start] = start;
        committed_positions[start] = Some(origin);
        let mut queue = VecDeque::from([start]);
        let mut destination = None;
        while let Some(current) = queue.pop_front() {
            if destination_sites[current].is_some() {
                destination = Some(current);
                break;
            }
            let from = committed_positions[current].unwrap();
            for heading in [0_i16, 256, 512, 768, 1_024, 1_280, 1_536, 1_792] {
                let mut proposed = from;
                crate::move_entity(&mut proposed, heading, 0, 256);
                let Some(committed) = source_destination(from, proposed) else {
                    continue;
                };
                if !level_three_position_outside_dragon_clearance_for_test(
                    committed,
                    dragon_centers,
                    dragon_clearance,
                ) {
                    continue;
                }
                let next_x = usize::from(committed.x.to_be_bytes()[0]);
                let next_y = usize::from(committed.y.to_be_bytes()[0]);
                // Source coordinates wrap over all 256 tiles. The actual
                // movement resolver above owns terrain admission at the seam.
                let next = next_y * MAP_SIDE + next_x;
                if predecessor[next] != usize::MAX {
                    continue;
                }
                predecessor[next] = current;
                committed_positions[next] = Some(committed);
                queue.push_back(next);
            }
        }
        let destination = destination?;
        let mut path = vec![destination];
        while *path.last().unwrap() != start {
            path.push(predecessor[*path.last().unwrap()]);
        }
        path.reverse();
        let edge_count = path.len().saturating_sub(1);
        let mut waypoints = Vec::new();
        for index in 1..path.len().saturating_sub(1) {
            let previous = committed_positions[path[index - 1]].unwrap();
            let current = committed_positions[path[index]].unwrap();
            let next = committed_positions[path[index + 1]].unwrap();
            if crate::heading_for_positions(previous, current)
                != crate::heading_for_positions(current, next)
            {
                waypoints.push(current);
            }
        }
        waypoints.push(destination_sites[destination].unwrap());
        Some((waypoints, edge_count, player.yaw))
    }

    fn level_three_castle_recovery_route_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        clearance: u32,
    ) -> Option<(Vec<crate::Position>, usize)> {
        let compatibility = session.backend().campaign.simulation();
        let castle = compatibility.world_objects().castle().filter(|castle| {
            castle.active
                && compatibility.world_objects().player_castle_entity_index()
                    == castle.source_entity_index
        })?;
        let roots = level_three_dragon_fireball_targets(session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .map(|target| target.position)
            .collect::<Vec<_>>();
        level_three_source_route_to_sites_for_test(
            session,
            compatibility.state.position,
            vec![castle.position],
            &roots,
            clearance,
        )
        .map(|(waypoints, edges, _)| (waypoints, edges))
    }

    fn level_three_castle_route_in_current_component_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        origin: crate::Position,
    ) -> (Vec<crate::Position>, usize, i16) {
        let guardian_spawns = level_three_guardian_spawn_positions_for_test(session);
        let safe_sites = valid_level_three_castle_sites_for_test(session)
            .into_iter()
            .filter(|site| {
                level_three_castle_healing_footprint_outside_dragon_range_for_test(
                    *site,
                    &guardian_spawns,
                )
            })
            .collect();
        level_three_source_route_to_sites_for_test(
            session,
            origin,
            safe_sites,
            &guardian_spawns,
            crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE,
        )
        .expect(
                "qualified Level 3 terrain contains a source-connected, guardian-safe admitted Castle footprint",
            )
    }

    pub(crate) fn build_real_level_three_carried_castle_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> u16 {
        if let Some(castle) = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .castle()
            .filter(|castle| {
                castle.active
                    && session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .player_castle_entity_index()
                        == castle.source_entity_index
            })
        {
            return castle.source_entity_index;
        }

        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.castle").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let mut reached_admitted_site = false;
        let (waypoints, route_edges, admitted_yaw) = {
            let compatibility = session.backend().campaign.simulation();
            level_three_castle_route_in_current_component_for_test(
                session,
                compatibility.state.position,
            )
        };
        let mut waypoint_index = 0;
        let command_budget = route_edges
            .saturating_mul(24)
            .saturating_add(waypoints.len().saturating_mul(8))
            .saturating_add(256);
        for _ in 0..command_budget {
            let compatibility = session.backend().campaign.simulation();
            let state = compatibility.state;
            let direction_bits =
                compatibility.shared_spells().player_entity().control_flags & 0x0300;
            let hand_yaw = if direction_bits & 0x0100 != 0 {
                Some(state.yaw.wrapping_sub(512))
            } else if direction_bits & 0x0200 != 0 {
                Some(state.yaw.wrapping_add(512))
            } else {
                None
            };
            let mut launch_position = state.position;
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
            let cast_site = waypoints[waypoint_index];
            let dx = i32::from(cast_site.x.wrapping_sub(state.position.x).cast_signed());
            let dy = i32::from(cast_site.y.wrapping_sub(state.position.y).cast_signed());
            let distance = crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            );
            let final_waypoint = waypoint_index + 1 == waypoints.len();
            if !final_waypoint
                && distance <= 384
                && state.target_speed == 0
                && state.actual_speed == 0
            {
                waypoint_index = (waypoint_index + 1).min(waypoints.len() - 1);
                continue;
            }
            if final_waypoint
                && distance <= 384
                && compatibility.castle_projectile_site_admitted_for_test(launch_position)
            {
                reached_admitted_site = true;
                break;
            }
            let desired = if final_waypoint
                && distance <= 96
                && state.target_speed == 0
                && state.actual_speed == 0
            {
                admitted_yaw
            } else {
                i16::try_from(crate::heading_for_positions(state.position, cast_site))
                    .expect("source heading is 11-bit")
            };
            let stop = (final_waypoint && distance <= 96)
                || (!final_waypoint
                    && distance <= 768
                    && (state.target_speed != 0 || state.actual_speed != 0));
            let mut command = level_three_source_safe_flight_command(state, desired, stop);
            command.pitch_axis = -127;
            session.step(guard(session), command).unwrap();
        }
        let final_compatibility = session.backend().campaign.simulation();
        let final_state = final_compatibility.state;
        let final_site = waypoints[waypoint_index];
        let final_dx = i32::from(
            final_site
                .x
                .wrapping_sub(final_state.position.x)
                .cast_signed(),
        );
        let final_dy = i32::from(
            final_site
                .y
                .wrapping_sub(final_state.position.y)
                .cast_signed(),
        );
        assert!(
            reached_admitted_site,
            "ordinary public flight must reach a production-admitted Castle footprint: \
             waypoint={waypoint_index}/{} route_edges={route_edges} position={:?} site={final_site:?} \
             distance={} yaw={} admitted_yaw={} speed=({}, {})",
            waypoints.len(),
            final_state.position,
            crate::legacy_sqrt(
                final_dx
                    .wrapping_mul(final_dx)
                    .wrapping_add(final_dy.wrapping_mul(final_dy))
                    .cast_unsigned(),
            ),
            final_state.yaw,
            admitted_yaw,
            final_state.target_speed,
            final_state.actual_speed,
        );
        session
            .step(
                guard(session),
                GameCommand {
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let mut saw_projectile = false;
        for _ in 0..64 {
            let compatibility = session.backend().campaign.simulation();
            saw_projectile |= compatibility.dispatch_events().iter().any(|event| {
                matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::DynamicArena {
                        kind: crate::native_world::ArenaObjectKind::CastleProjectile,
                        ..
                    }
                )
            });
            if compatibility.world_objects().castle().is_some_and(|castle| {
                castle.level == 1
                    && compatibility.world_objects().player_castle_entity_index()
                        == castle.source_entity_index
            }) {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        assert!(
            saw_projectile,
            "the carried semantic Castle must use its ordinary holder/projectile path"
        );
        let castle = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .castle()
            .expect("the carried Castle projectile constructs a real stage-one root");
        assert_eq!((castle.level, castle.mana_capacity), (1, 8_500));
        castle.source_entity_index
    }

    fn level_three_public_macro_state_is_unmodified(state: crate::FlightState) -> bool {
        state.strafe_speed == 0
            && state.recoil_speed == 0
            && state.impulse_x == 0
            && state.impulse_y == 0
            && state.impulse_z == 0
            && state.speed_modifier == 0
            && state.speed_modifier_counter == 0
            && state.immobilize_counter == 0
            && state.immobilize_subcounter == 0
            && state.tether_target_index == 0
            && state.tether_holder_index == 0
            // This is acquired-holder identity, not an active modifier. The
            // production callback projects it even when Speed is inactive.
            && !state.recovery_latch
            && !state.skip_flight_once
    }

    #[test]
    fn level_three_public_macro_allows_acquired_speed_holder_but_rejects_active_modifiers() {
        let state = crate::FlightState {
            speed_spell_holder_index: 256,
            ..crate::FlightState::default()
        };
        assert!(level_three_public_macro_state_is_unmodified(state));
        for modified in [
            crate::FlightState {
                speed_modifier: 1,
                ..state
            },
            crate::FlightState {
                speed_modifier_counter: 1,
                ..state
            },
            crate::FlightState {
                impulse_z: 1,
                ..state
            },
            crate::FlightState {
                recovery_latch: true,
                ..state
            },
            crate::FlightState {
                skip_flight_once: true,
                ..state
            },
            crate::FlightState {
                tether_holder_index: 1,
                ..state
            },
        ] {
            assert!(!level_three_public_macro_state_is_unmodified(modified));
        }
    }

    fn predict_level_three_public_macro_command_from_state(
        session: &GameSession<Mc2CampaignBackend>,
        mut predicted: crate::FlightState,
        command: &GameCommand,
    ) -> (crate::FlightState, crate::StepEvidence) {
        let compatibility = session.backend().campaign.simulation();
        assert!(
            level_three_public_macro_state_is_unmodified(predicted),
            "public command-macro prediction rejects modifiers, impulses, tether, and redirect-origin state: {predicted:?}"
        );
        let mut context = crate::FlightContext::default();
        if predicted.speed_spell_holder_index != 0 {
            // Preserve the source registry used by movement rejection to stop
            // Speed. An acquired inactive holder still participates in that
            // callback; a default context would discard its cross-entity state.
            let shared = compatibility.shared_spells();
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders().iter())
                .chain(shared.dynamic_pickups().iter())
                .find(|holder| holder.index == predicted.speed_spell_holder_index)
                .expect("the acquired Speed holder remains in the source registry");
            assert_eq!(holder.model, 3);
            assert_eq!(
                holder.active_value, 0,
                "rest-turn prediction requires inactive Speed"
            );
            context.speed_spell_holder = Some(crate::SpellHolder {
                entity_index: holder.index,
                active_value: holder.active_value,
            });
            context.spell_fire = Some(crate::SpellFireContext {
                holders: vec![crate::SpellActivationHolder {
                    entity_index: holder.index,
                    model: holder.model,
                    level_gate: holder.level_gate,
                    active_value: holder.active_value,
                    activation_value: holder.activation_value,
                    mana_cost: holder.mana_cost,
                    action_marker: holder.action_marker,
                }],
                ..crate::SpellFireContext::default()
            });
        }
        let latched = crate::latch_command(&mut predicted, campaign_player_command(command));
        let evidence = crate::step_entity_pass_with_context_and_tuning(
            &mut predicted,
            latched,
            compatibility.profile(),
            compatibility.canonical_terrain(),
            &mut context,
            session.backend().flight_binding.tuning(),
        );
        (predicted, evidence)
    }

    fn step_level_three_public_macro_command(
        session: &mut GameSession<Mc2CampaignBackend>,
        command: GameCommand,
    ) -> crate::StepEvidence {
        let before = session.backend().campaign.simulation().state;
        assert!(level_three_public_macro_state_is_unmodified(before));
        let mut predicted_campaign = session.backend().campaign.clone();
        let evidence = predicted_campaign.step_with_tuning(
            campaign_player_command(&command),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        assert!(
            !predicted_campaign
                .events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
            "public command-macro prediction must remain source-dispatch valid"
        );
        let predicted = predicted_campaign.simulation().state;
        let predicted_hash = predicted_campaign.state_hash();
        let evidence = evidence
            .into_iter()
            .next()
            .expect("one public command advances the local player callback");
        session.step(guard(session), command).unwrap();
        let actual = session.backend().campaign.simulation().state;
        assert_eq!(
            actual, predicted,
            "public GameSession step diverged from its exact command-macro prediction"
        );
        assert_eq!(
            session.backend().campaign.state_hash(),
            predicted_hash,
            "public GameSession state diverged from the exact production campaign clone"
        );
        evidence
    }

    fn level_three_dragon_launch_gap_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        desired_root: Option<u16>,
    ) -> Option<(DragonFireballTarget, u32, u32)> {
        let state = compatibility.state;
        let target = level_three_dragon_fireball_targets_from_economy(compatibility.world_objects())
            .into_iter()
            // Each body retains independent health. The source root only
            // adopts a lower linked-child life; damage across healthier
            // segments is not summed. Aim at the root's current kill carrier.
            .filter(|target| target.source_slot == target.root_slot)
            .filter(|target| desired_root.is_none_or(|root| target.root_slot == root))
            .min_by_key(|target| {
                let dx = i64::from(i32::from(
                    target
                        .position
                        .x
                        .wrapping_sub(state.position.x)
                        .cast_signed(),
                ));
                let dy = i64::from(i32::from(
                    target
                        .position
                        .y
                        .wrapping_sub(state.position.y)
                        .cast_signed(),
                ));
                dx * dx + dy * dy
            })?;
        let dx = i32::from(
            target
                .position
                .x
                .wrapping_sub(state.position.x)
                .cast_signed(),
        );
        let dy = i32::from(
            target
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
        let target_extent = u32::from(
            target
                .half_width
                .unsigned_abs()
                .max(target.half_height.unsigned_abs()),
        );
        let launch_band = crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE
            .saturating_sub(u32::from(state.actual_speed.unsigned_abs()))
            .saturating_sub(target_extent)
            .saturating_sub(256);
        Some((target, distance, distance.saturating_sub(launch_band)))
    }
