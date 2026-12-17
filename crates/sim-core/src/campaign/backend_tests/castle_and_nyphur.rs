

    fn real_level_two_castle_launch_snapshot_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        boundary: &str,
    ) -> String {
        let compatibility = session.backend().campaign.simulation();
        let shared = compatibility.shared_spells();
        let player = shared.player_entity();
        let local = shared.local_player();
        let holder = shared
            .pickups()
            .iter()
            .chain(shared.holders())
            .chain(shared.dynamic_pickups())
            .find(|holder| holder.index == local.enabled_spell_holders[2]);
        let numeric_player = &compatibility.entities()[usize::from(player.index)];
        let state = compatibility.state;
        let auxiliary = shared.beyond_sight_auxiliary();
        // Forecast only the source constructor fields for discrimination;
        // the actual public request and flyer callback remain authoritative.
        let mut left_launch = state.position;
        crate::move_entity(&mut left_launch, state.yaw.wrapping_sub(512), 0, 256);
        let ground = compatibility.canonical_terrain().ground_height(left_launch);
        let rollback = ground > left_launch.z;
        if rollback {
            left_launch = state.position;
        }
        left_launch.z = left_launch.z.wrapping_add(numeric_player.array_fov());
        let mut axis = state.position;
        crate::move_entity(
            &mut axis,
            state.yaw.wrapping_add(auxiliary.next_entity),
            0,
            4_096,
        );
        axis.z = compatibility.canonical_terrain().ground_height(axis);
        let holder_state = holder.map(|holder| {
            (
                (
                    holder.index,
                    holder.active,
                    holder.class,
                    holder.model,
                    holder.action,
                    holder.life,
                ),
                (
                    holder.active_value,
                    holder.activation_value,
                    holder.level_gate,
                    holder.subspell_index,
                ),
                (
                    holder.mana,
                    holder.max_mana,
                    holder.mana_regen,
                    holder.source_spell_parent_entity_index(),
                ),
            )
        });
        let castle = compatibility.world_objects().castle().map(|castle| {
            (
                castle.source_entity_index,
                castle.active,
                castle.action,
                castle.build_state,
                castle.level,
                castle.mana,
                castle.owner_entity_index,
                castle.position,
            )
        });
        let seeds = compatibility
            .entities()
            .iter()
            .filter(|row| row.active && row.class == 3 && row.model == 2)
            .map(|row| {
                (
                    row.index,
                    row.action,
                    row.life,
                    row.position,
                    row.control_flags,
                )
            })
            .collect::<Vec<_>>();
        format!(
            "boundary={boundary}; tick={}; selected={:?}; hands=({},{},{},{}) selected_ui={}; player=(slot {},action {},life {},mana {},max {},regen {},flags {:#x}); numeric_player=(action {},life {},mana {},regen {},flags {:#x}); holder={holder_state:?}; flight=(pos {:?},yaw {},pitch {},speed {},fov {}); a4=({},{},{}); left_launch={left_launch:?},ground={ground},rollback={rollback},admitted={}; axis={axis:?}; footprint1={}; active_numeric={}; rng={}; flyers={:?}; owned_castle={}; castle={castle:?}; seeds={seeds:?}",
            session.identity().tick,
            session.backend().semantic_spell_state_for_test().unwrap().1,
            local.left_spell_slot_raw,
            local.left_subspell_index,
            local.right_spell_slot_raw,
            local.right_subspell_index,
            local.selected_spell_ui_index,
            player.index,
            player.action,
            player.life,
            player.mana,
            player.max_mana,
            player.mana_regen,
            player.control_flags,
            numeric_player.action,
            numeric_player.life,
            numeric_player.mana,
            numeric_player.mana_regen,
            numeric_player.control_flags,
            state.position,
            state.yaw,
            state.display_pitch,
            state.actual_speed,
            state.entity_fov,
            auxiliary.next_entity,
            auxiliary.entity_index2,
            local
                .type_str_164_auxiliary()
                .map_or(0, |carrier| carrier.byte_0x154_340),
            compatibility.castle_projectile_site_admitted_for_test(left_launch),
            compatibility.world_objects().has_castle_stage_footprint(1),
            compatibility
                .entities()
                .iter()
                .filter(|row| row.active)
                .count(),
            compatibility.source_global_rng(),
            compatibility.world_objects().castle_projectiles(),
            compatibility.world_objects().player_castle_entity_index(),
        )
    }

    fn castle_launch_height_for_test(sim: &crate::native_world::Mc2Simulation) -> i16 {
        if sim.session.replay_policy.legacy_actor_collision_height {
            sim.state.entity_fov
        } else {
            sim.entities()[usize::from(sim.state.entity_index)].array_fov()
        }
    }

    fn build_real_level_two_castle_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> (u16, crate::Position) {
        build_real_level_two_castle_from_hand_for_test(session, false)
    }

    fn build_real_level_two_castle_from_hand_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        right_hand: bool,
    ) -> (u16, crate::Position) {
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};
        let hand_yaw = if right_hand { 512_i16 } else { -512_i16 };
        let acquired = session.backend().semantic_spell_state_for_test().unwrap().0;
        assert!(acquired.contains(&SpellKind::Castle));
        assert!(acquired.contains(&SpellKind::Possession));
        let player_slot = session.backend().campaign.simulation().state.entity_index;
        for _ in 0..64 {
            let state = session.backend().campaign.simulation().state;
            if state.target_speed == 0 && state.actual_speed == 0 {
                break;
            }
            session
                .step(
                    guard(session),
                    GameCommand {
                        longitudinal: if state.target_speed > 0 {
                            LongitudinalControl::Decelerate
                        } else if state.target_speed < 0 {
                            LongitudinalControl::Accelerate
                        } else {
                            LongitudinalControl::Coast
                        },
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        }
        let state = session.backend().campaign.simulation().state;
        assert_eq!((state.target_speed, state.actual_speed), (0, 0));

        // The imported row-11 overlap is the ordinary producer for the
        // group-1 authored model-39/512-mana spheres. No allocator is called.
        let switch_position = {
            let compatibility = session.backend().campaign.simulation();
            let mut position = compatibility
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == 11)
                .expect("the real Level 2 row-11 mana producer remains in the package")
                .world_position(0);
            position.z = compatibility
                .canonical_terrain()
                .ground_height(position)
                .wrapping_add(256);
            position
        };
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.castle").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        if right_hand {
            session.step(guard(session), GameCommand {
                assign_spell: Some(SpellAssignment {
                    spell_id: SemanticId::parse("spell.castle").unwrap(),
                    hand: SpellAssignmentHand::Right,
                    tier: 0,
                    holder_actor: None,
                }),
                ..GameCommand::default()
            }).unwrap();
        }
        // The source map and footprint scan wrap at the tile seam. Search
        // every real tile rather than excluding the nearby seam component.
        let cast_site = {
            let compatibility = session.backend().campaign.simulation();
            (0_u8..=255)
                .flat_map(|y| (0_u8..=255).map(move |x| (x, y)))
                .filter_map(|(x, y)| {
                    let mut origin = crate::Position {
                        x: (u16::from(x) << 8) + 128,
                        y: (u16::from(y) << 8) + 128,
                        z: 0,
                    };
                    origin.z = compatibility
                        .canonical_terrain()
                        .ground_height(origin)
                        .wrapping_add(256);
                    let launch = crate::Position {
                        z: origin.z.wrapping_add(castle_launch_height_for_test(compatibility)),
                        ..origin
                    };
                    compatibility
                        .castle_projectile_site_admitted_for_test(launch)
                        .then_some(origin)
                })
                .min_by_key(|origin| {
                    // Rank the destination the ordinary build flight will
                    // actually reach: inverse raw-yaw-zero hand shift.
                    let mut parent = *origin;
                    crate::move_entity(&mut parent, hand_yaw.wrapping_neg(), 0, 256);
                    crate::distance_3d_wrapped(parent, compatibility.state.position)
                })
                .expect("the real Level 2 terrain admits a Castle near the player")
        };
        fly_real_castle_build_leg_for_test(session, cast_site, hand_yaw);
        let mut forecast = session.backend().campaign.clone();
        forecast.step_with_tuning(
            campaign_player_command(&GameCommand::default()),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let compatibility = forecast.simulation();
        let state = compatibility.state;
        let mut launch = state.position;
        // Source hand selection controls the raw-yaw shift and floor rollback.
        crate::move_entity(&mut launch, state.yaw.wrapping_add(hand_yaw), 0, 256);
        if compatibility.canonical_terrain().ground_height(launch) > launch.z {
            launch = state.position;
        }
        launch.z = launch.z.wrapping_add(castle_launch_height_for_test(compatibility));
        assert!(
            compatibility.castle_projectile_site_admitted_for_test(launch),
            "ordinary flight must admit the actual source hand Castle launch: state={state:?}, launch={launch:?}, site={cast_site:?}"
        );
        assert_real_level_two_spell_cost_ready_for_test(session, 2);
        let mut castle_trace = vec![real_level_two_castle_launch_snapshot_for_test(
            session,
            "before_request",
        )];
        session
            .step(
                guard(session),
                GameCommand {
                    cast_selected: !right_hand,
                    cast_right: right_hand,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        castle_trace.push(real_level_two_castle_launch_snapshot_for_test(
            session,
            "after_request",
        ));
        let mut saw_castle_projectile = false;
        for turn in 0..64 {
            let compatibility = session.backend().campaign.simulation();
            saw_castle_projectile |= compatibility.dispatch_events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::DynamicArena {
                        kind: crate::native_world::ArenaObjectKind::CastleProjectile,
                        ..
                    }
                )
            });
            if compatibility.world_objects().castle().is_some_and(|castle| {
                castle.active
                    && castle.level == 1
                    && compatibility.world_objects().player_castle_entity_index()
                        == castle.source_entity_index
            }) {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            if matches!(turn, 0 | 1 | 3 | 15 | 63) {
                castle_trace.push(real_level_two_castle_launch_snapshot_for_test(
                    session,
                    &format!("after_wait_{}", turn + 1),
                ));
            }
        }
        assert!(
            saw_castle_projectile,
            "semantic Castle must use its real source flyer: {castle_trace:#?}"
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .castle()
                .is_some_and(|castle| castle.active && castle.level == 1)
        );
        // The reset budget admits Castle first (1000), then its real owned
        // shift overlap recharges the player for Possession (100). Source
        // AddPlayer03_00 selects this rate even before the first deposit.
        recharge_real_level_two_owned_castle_mana_for_test(session);
        (player_slot, switch_position)
    }

    fn assert_real_level_two_spell_cost_ready_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        family: usize,
    ) {
        let compatibility = session.backend().campaign.simulation();
        let shared = compatibility.shared_spells();
        let holder_slot = shared.local_player().enabled_spell_holders[family];
        let holder = shared
            .pickups()
            .iter()
            .chain(shared.holders())
            .chain(shared.dynamic_pickups())
            .find(|holder| holder.index == holder_slot)
            .expect("the selected real starting holder remains addressable");
        let player = shared.player_entity();
        assert!(holder.active && holder.class == 15 && usize::from(holder.model) == family);
        assert_eq!(holder.source_spell_parent_entity_index(), player.index);
        assert!(player.life >= 0);
        assert!(
            player.mana >= holder.max_mana,
            "the public request must satisfy its actual fresh source cost: family={family}, mana={}, cost={}, max={}, regen={}",
            player.mana,
            holder.max_mana,
            player.max_mana,
            player.mana_regen,
        );
    }

    fn recharge_real_level_two_castle_mana_for_test(session: &mut GameSession<Mc2CampaignBackend>) {
        let compatibility = session.backend().campaign.simulation();
        let economy = compatibility.world_objects();
        let castle = economy.castle();
        let ready = castle.is_some_and(|castle| castle.active && castle.mana > 0);
        if !ready || std::env::var_os("MC_ROUTE_CASTLE_TRACE").is_some() {
            let castle_slot = economy.player_castle_entity_index();
            let events = economy
                .events()
                .iter()
                .enumerate()
                .filter(|(_, event)| match event {
                    crate::native_world::EconomyEvent::CastleBuilt { .. }
                    | crate::native_world::EconomyEvent::CastleDestroyed { .. }
                    | crate::native_world::EconomyEvent::CastleStageDestroyed { .. }
                    | crate::native_world::EconomyEvent::ManaSphereSpawned { .. }
                    | crate::native_world::EconomyEvent::ManaSphereClaimed { .. }
                    | crate::native_world::EconomyEvent::ManaSphereCollected { .. }
                    | crate::native_world::EconomyEvent::ManaSpheresMerged { .. }
                    | crate::native_world::EconomyEvent::ManaCarrierArrived { .. }
                    | crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                        ..
                    }
                    | crate::native_world::EconomyEvent::CastleDefenderArrived { .. } => true,
                    crate::native_world::EconomyEvent::DamageApplied {
                        target_entity_index,
                        ..
                    } => *target_entity_index == castle_slot,
                    _ => false,
                })
                .rev()
                .take(32)
                .collect::<Vec<_>>();
            let player = compatibility.shared_spells().player_entity();
            eprintln!(
                "L2_CASTLE_RECHARGE tick={} ready={ready} root_generation={} castle={castle:?} player=(life={},mana={},max={},regen={}) flight={:?} selectors={:?} recent_economy_events_newest_first={events:?}",
                session.identity().tick,
                economy.slot_generation(castle_slot),
                player.life,
                player.mana,
                player.max_mana,
                player.mana_regen,
                compatibility.state,
                &compatibility.runtime().objectives[0].stage_selectors[..5],
            );
        }
        assert!(
            ready,
            "combat recharge requires the real sphere deposit in the owned Castle"
        );
        recharge_real_level_two_owned_castle_mana_for_test(session);
    }

    fn recharge_real_level_two_owned_castle_mana_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        let castle_position = {
            let compatibility = session.backend().campaign.simulation();
            let castle = compatibility
                .world_objects()
                .castle()
                .expect("the real recharge Castle remains live");
            assert!(castle.active);
            assert_eq!(
                compatibility.world_objects().player_castle_entity_index(),
                castle.source_entity_index
            );
            castle.position
        };
        fly_real_castle_charge_leg_for_test(session, castle_position, true);
        let mut saw_castle_rate = false;
        for _ in 0..64 {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            assert!(
                player.life >= 0,
                "ordinary Castle recharge must keep the player alive"
            );
            assert!(
                compatibility
                    .world_objects()
                    .player_castle_shift_aabb_overlap(player),
                "ordinary recharge must remain in the real owned Castle shift overlap"
            );
            saw_castle_rate |= player.mana_regen == (player.max_mana / 200).max(1_000);
            if player.mana == player.max_mana && saw_castle_rate {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        assert!(
            saw_castle_rate,
            "only observed Castle-rate upkeep completes recharge"
        );
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.shared_spells().player_entity();
        assert!(
            compatibility
                .world_objects()
                .player_castle_shift_aabb_overlap(player),
            "only the real Castle shift overlap admits this recharge boundary"
        );
        assert_eq!(
            player.mana, player.max_mana,
            "ordinary Castle upkeep must replenish mana before the next public combat cast"
        );
    }

    fn fly_real_level_two_until_stage_complete_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        stage_index: usize,
    ) {
        let stage_position = |session: &GameSession<Mc2CampaignBackend>, stage_index: usize| {
            let compatibility = session.backend().campaign.simulation();
            let stage = &compatibility.runtime().stages[stage_index];
            crate::Position {
                x: stage.axis_x.cast_unsigned(),
                y: stage.axis_y.cast_unsigned(),
                z: compatibility.state.position.z,
            }
        };
        let target = stage_position(session, stage_index);
        for _ in 0..640 {
            if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                [stage_index]
                == 2
            {
                return;
            }
            let state = session.backend().campaign.simulation().state;
            let desired = i16::try_from(crate::heading_for_positions(state.position, target))
                .expect("source heading is 11-bit");
            let correction = crate::turn_toward(state.yaw, desired, 127);
            session
                .step(
                    guard(session),
                    GameCommand {
                        longitudinal: LongitudinalControl::Accelerate,
                        roll_axis: correction.clamp(-24, 24) as i8,
                        pitch_axis: -127,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        panic!(
            "ordinary flight did not complete Level 2 stage {stage_index}: state={:?}, target={target:?}, selectors={:?}",
            compatibility.state,
            &compatibility.runtime().objectives[0].stage_selectors[..5]
        );
    }

    fn nyphur_public_fireball_cost_for_test(session: &GameSession<Mc2CampaignBackend>) -> i32 {
        let shared = session.backend().campaign.simulation().shared_spells();
        let holder_slot = shared.local_player().enabled_spell_holders[0];
        shared
            .pickups()
            .iter()
            .chain(shared.holders())
            .chain(shared.dynamic_pickups())
            .find(|holder| holder.active && holder.index == holder_slot)
            .expect("the acquired source Fireball holder owns its actual cost")
            .max_mana
    }

    fn nyphur_paid_fireball_for_test(
        session: &GameSession<Mc2CampaignBackend>, holder: u16, cost: i32,
    ) -> bool {
        use crate::campaign::schedule::{CurrentOccupant, ScheduleReceipt};
        session.backend().campaign.simulation().cf10_production_schedule_receipts()
            .into_iter().any(|receipt| match receipt {
                ScheduleReceipt::EpilogueCompleted { slot, original, current: CurrentOccupant::Known { selector, .. }, .. } if slot == holder => {
                    original.observed_player_resources().zip(selector.observed_player_resources()).is_some_and(|(before, after)|
                        before.1 >= cost && cost > 0 && after.2 == if before.2 >= 0 { -cost } else { before.2.wrapping_sub(cost) })
                }
                _ => false,
            })
    }

    fn forecast_public_player_aim_at_real_nyphur_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Option<(i16, i16)> {
        forecast_public_mobile_aim_at_real_nyphur_for_test(session, &GameCommand::default())
            .map(|cast| (cast.look_yaw, cast.look_pitch))
    }

    fn source_public_creature_pursuit_command_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        target: crate::Position,
    ) -> GameCommand {
        let compatibility = session.backend().campaign.simulation();
        let state = compatibility.state;
        let desired = crate::heading_for_positions(state.position, target) as i16;
        let turn = i32::from(crate::turn_toward(state.yaw, desired, 24));
        // Invert the ordinary roll accumulator; heading changes remain
        // available while moving. No stop/settle prerequisite owns a cast.
        let roll_axis =
            ((32 * turn - 3 * i32::from(state.roll_accumulator)) / 2).clamp(-127, 127) as i8;
        let reversing = crate::turn_toward(state.yaw, desired, 1_024).unsigned_abs() > 256;
        let longitudinal = if reversing && state.target_speed > 0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Accelerate
        };
        let mut command = GameCommand {
            longitudinal,
            roll_axis,
            ..GameCommand::default()
        };
        // Choose an ordinary pitch input through the real flight callback,
        // including terrain admission and the source's carried pitch state.
        let mut best = None;
        for axis in -127_i16..=127 {
            let candidate = GameCommand {
                pitch_axis: axis as i8,
                ..command.clone()
            };
            let mut motion = state;
            let mut context = crate::FlightContext::default();
            // FlightWorld uses interior source-motion scratch even through
            // `&self`; a speculative candidate must own that scratch.
            let terrain = compatibility.canonical_terrain().clone();
            let evidence = crate::step_outer_turn_with_context_and_tuning(
                &mut motion,
                campaign_player_command(&candidate),
                CAMPAIGN_SPEED_INDEX,
                compatibility.profile(),
                &terrain,
                &mut context,
                session.backend().flight_binding.tuning(),
            );
            if evidence.iter().any(|step| {
                matches!(
                    step.movement_resolution,
                    "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                )
            }) {
                continue;
            }
            let score = (
                i32::from(motion.position.z).abs_diff(i32::from(target.z)),
                motion.pitch_accumulator.unsigned_abs(),
                axis.unsigned_abs(),
            );
            if best.as_ref().is_none_or(|(previous, _)| score < *previous) {
                best = Some((score, axis as i8));
            }
        }
        command.pitch_axis = best
            .expect("ordinary source flight admits a next creature pursuit height")
            .1;
        command
    }

    fn nyphur_public_consumed_fireball_life_for_test(
        source: &crate::native_world::EntitySnapshot,
        before: &crate::native_world::RivalWizardCommonUpkeepSnapshot,
        after: &crate::native_world::RivalWizardCommonUpkeepSnapshot,
        player: u16,
    ) -> Option<i32> {
        if !source.active || source.class != 3 || source.model != 1 || before.life < 0 {
            return None;
        }
        let raw = source.record_bytes();
        let damage = i32::from_le_bytes(raw[98..102].try_into().unwrap());
        let pending = u16::from_le_bytes(raw[102..104].try_into().unwrap());
        let consumed = u16::from_le_bytes(raw[42..44].try_into().unwrap());
        let killer = u16::from_le_bytes(raw[40..42].try_into().unwrap());
        let expected = nyphur_fireball_damage_life_for_test(before);
        if damage != 250
            || consumed != player
            || source.control_flags & (0x0000_4000 | 0x0040_0000) != 0
            || after.life >= before.life
            || after.life != expected
        {
            return None;
        }
        // sub_5EFA0 clears word62 only on nonlethal consumption. A lethal
        // hit retains it, publishes the player killer in word40, and returns
        // before life regeneration. Retained damage alone is never a receipt.
        let source_owner_matches = if expected < 0 {
            pending == player && killer == player
        } else {
            pending == 0
        };
        source_owner_matches.then_some(expected)
    }

    fn nyphur_fireball_damage_life_for_test(
        upkeep: &crate::native_world::RivalWizardCommonUpkeepSnapshot,
    ) -> i32 {
        let damaged = upkeep.life.wrapping_sub(250);
        if damaged < 0 {
            damaged
        } else {
            damaged
                .wrapping_add(i32::from(upkeep.life_regen))
                .clamp(-1, upkeep.max_life)
        }
    }

    pub(crate) fn drive_real_level_two_to_final_vault_objective_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        drive_real_level_two_to_nyphur_arrival_for_test(session);
        continue_real_level_two_from_nyphur_arrival_for_test(session);
    }

    pub(crate) fn drive_real_level_two_to_nyphur_arrival_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        let mut session = session;

        let progress_id = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .map(|id| id.as_str().to_owned())
        };

        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[1, 1, 1, 1, 1]
        );
        assert_eq!(compatibility.selected_objective_stage_state(), 1);
        assert_eq!(
            (
                compatibility.runtime().stages[3].axis_x,
                compatibility.runtime().stages[3].axis_y,
            ),
            (-26_112, -6_912),
            "stage 3 is the package waypoint at tile 154,229"
        );
        assert_eq!(
            progress_id(&session).as_deref(),
            Some("objective.reach.payahandra_ruins")
        );

        fly_real_level_two_until_stage_complete_for_test(&mut session, 3);
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[1, 1, 1, 2, 1]
        );
        assert_eq!(
            (
                compatibility.runtime().stages[0].axis_x,
                compatibility.runtime().stages[0].axis_y,
            ),
            (512, -26_624),
            "stage 0 is the package waypoint at tile 2,152"
        );
        assert_eq!(
            progress_id(&session).as_deref(),
            Some("objective.reach.sight_beacon")
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            1
        );

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.dispatch_events().iter().any(|event| matches!(
            event,
            crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: 32,
                group: 8,
                authored_indices,
                ..
            } if authored_indices.as_ref() == [153, 154]
        )));
        for record in [153, 154] {
            let slot = compatibility.world_objects().authored_house_source_slot(record)
                .expect("group-8 vault has an ordinary House source");
            assert!(compatibility.ordinary().houses().iter().any(|house|
                house.entity_index == slot && house.active && house.building_index == 21
            ), "group-8 record {record} constructs its BUILD21 vault");
        }

        fly_real_level_two_until_stage_complete_for_test(&mut session, 0);
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[2, 1, 1, 2, 1]
        );
        assert_eq!(
            progress_id(&session).as_deref(),
            Some("objective.defeat.nyphur")
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            2
        );
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated { group: 8, .. }
                ))
        );

        prepare_real_level_two_castle_recharge_for_test(&mut session);
        if std::env::var_os("MC_ROUTE_NYPHUR_TRACE").is_some() {
            let simulation = session.backend().campaign.simulation();
            eprintln!("NYPHUR_ARRIVAL tick={} player={:?} rival={:?} mana={}",
                session.identity().tick, simulation.state,
                simulation.entities()[112].position,
                simulation.shared_spells().player_mana());
        }
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[2, 1, 1, 2, 1],
            "real mana collection and Castle recharge do not satisfy the rival objective"
        );
    }

    pub(crate) fn continue_real_level_two_from_nyphur_arrival_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        let mut session = session;
        let progress_id = |session: &GameSession<Mc2CampaignBackend>| {
            session.snapshot().value.objective_progress.current_objective
                .map(|id| id.as_str().to_owned())
        };
        const NYPHUR_SLOT: u16 = 112;
        let nyphur_player_state = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .backend()
                .campaign
                .simulation()
                .players()
                .iter()
                .find(|player| player.entity_index == NYPHUR_SLOT)
                .and_then(|player| player.banishment_state_0x006)
        };
        let nyphur_action = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .backend()
                .campaign
                .simulation()
                .entities()
                .iter()
                .find(|entity| {
                    entity.active
                        && entity.index == NYPHUR_SLOT
                        && entity.class == 3
                        && entity.model == 1
                })
                .map(|entity| entity.action)
        };

        assert_eq!(nyphur_player_state(&session), Some(1));
        assert_eq!(nyphur_action(&session), Some(1));
        for cast_index in 0..32 {
            if nyphur_action(&session) == Some(2) {
                break;
            }
            let cost = nyphur_public_fireball_cost_for_test(session);
            if session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_mana()
                < cost
            {
                recharge_real_level_two_castle_mana_for_test(&mut session);
            }
            let approach_tick = session.identity().tick;
            let cast = mobile_public_fireball_at_real_nyphur_for_test(session);
            let cast_tick = session.identity().tick;
            let life_before = session
                .backend()
                .campaign
                .simulation()
                .nyphur_common_upkeep()
                .expect("qualified Nyphur common carrier")
                .life;
            let nyphur_generation = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .slot_generation(112);
            let player_attacker = session.backend().campaign.simulation().state.entity_index;
            let mut saw_player_mailbox = false;
            let mut expected_damage_life = None;
            let mut last_upkeep_before_step = session
                .backend()
                .campaign
                .simulation()
                .nyphur_common_upkeep()
                .unwrap();
            let projectile_slots_before = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .fireball_projectiles()
                .iter()
                .map(|projectile| {
                    (
                        projectile.source_entity_index,
                        session
                            .backend()
                            .campaign
                            .simulation()
                            .world_objects()
                            .slot_generation(projectile.source_entity_index),
                    )
                })
                .collect::<BTreeSet<_>>();
            let impact_slots_before = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .model17_spawned_children()
                .iter()
                .map(|impact| {
                    (
                        impact.source_entity_index,
                        session
                            .backend()
                            .campaign
                            .simulation()
                            .world_objects()
                            .slot_generation(impact.source_entity_index),
                    )
                })
                .collect::<BTreeSet<_>>();
            let holder = session.backend().campaign.simulation().shared_spells()
                .local_player().enabled_spell_holders[0];
            crate::native_world::start_fireball_terminal_trace();
            crate::native_world::area_damage::start_fireball_launch_trace();
            session.step(guard(&session), cast).unwrap();
            let mut paid = false;
            let mut impact_life = None;
            let mut projectile_slot = None;
            let mut saw_class10_impact = false;
            for _ in 0..12 {
                let terminal = crate::native_world::take_fireball_terminal_trace();
                let births = crate::native_world::area_damage::take_fireball_impact_birth_trace();
                let _ = crate::native_world::area_damage::take_fireball_launch_trace();
                paid |= nyphur_paid_fireball_for_test(session, holder, cost);
                let compatibility = session.backend().campaign.simulation();
                projectile_slot = projectile_slot.or_else(|| {
                    compatibility
                        .world_objects()
                        .fireball_projectiles()
                        .iter()
                        .find(|projectile| {
                            !projectile_slots_before.contains(&(
                                projectile.source_entity_index,
                                compatibility
                                    .world_objects()
                                    .slot_generation(projectile.source_entity_index),
                            )) && projectile.owner_entity_index == compatibility.state.entity_index
                                && projectile.source_subspell_index
                                    == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                        })
                        .map(|projectile| {
                            (
                                projectile.source_entity_index,
                                session
                                    .backend()
                                    .campaign
                                    .simulation()
                                    .world_objects()
                                    .slot_generation(projectile.source_entity_index),
                            )
                        })
                });
                saw_class10_impact |= projectile_slot.is_some_and(|projectile_slot| terminal.iter().any(|receipt| {
                    (receipt.projectile.source_slot, receipt.projectile.generation) == projectile_slot
                        && receipt.owner == player_attacker && receipt.collision_target == Some(112)
                        && receipt.target_handle.is_some_and(|target| target.source_slot == 112 && target.generation == nyphur_generation)
                        && receipt.impact.is_some_and(|impact|
                            !impact_slots_before.contains(&(impact.source_slot, impact.generation))
                                && births.contains(&(impact.source_slot, impact.generation, projectile_slot.0, projectile_slot.1, player_attacker)))
                }));
                let source = &compatibility.entities()[112];
                let raw = source.record_bytes();
                saw_player_mailbox |= compatibility.world_objects().slot_generation(112)
                    == nyphur_generation
                    && i32::from_le_bytes(raw[98..102].try_into().unwrap()) == 250
                    && u16::from_le_bytes(raw[102..104].try_into().unwrap()) == player_attacker;
                let life = compatibility
                    .nyphur_common_upkeep()
                    .expect("Nyphur common carrier survives until lethal impact")
                    .life;
                if life < life_before {
                    // A flyer with a lower source slot can queue the hit and
                    // Nyphur can consume it within the same entity pass. Bind
                    // that receipt to the prior upkeep and this new impact.
                    if expected_damage_life.is_none()
                        && saw_class10_impact
                        && compatibility.world_objects().slot_generation(112) == nyphur_generation
                    {
                        expected_damage_life = nyphur_public_consumed_fireball_life_for_test(
                            source,
                            &last_upkeep_before_step,
                            &compatibility.nyphur_common_upkeep().unwrap(),
                            player_attacker,
                        );
                    }
                    impact_life = Some(life);
                    break;
                }
                // sub_12A70 consumes this source mailbox before its life upkeep.
                // Lethal consumption returns before regeneration; otherwise the
                // CURRENT carried rate is added and capped, then the rate is refreshed.
                if compatibility.world_objects().slot_generation(112) == nyphur_generation
                    && i32::from_le_bytes(raw[98..102].try_into().unwrap()) == 250
                    && u16::from_le_bytes(raw[102..104].try_into().unwrap()) == player_attacker
                {
                    assert_eq!(
                        source.control_flags & (0x0000_4000 | 0x0040_0000),
                        0,
                        "this receipt requires the ordinary full250 source damage branch"
                    );
                    let upkeep = compatibility.nyphur_common_upkeep().unwrap();
                    expected_damage_life = Some(nyphur_fireball_damage_life_for_test(&upkeep));
                }
                last_upkeep_before_step = compatibility.nyphur_common_upkeep().unwrap();
                crate::native_world::start_fireball_terminal_trace();
                crate::native_world::area_damage::start_fireball_launch_trace();
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
            }
            assert!(paid, "the ordinary Nyphur shot must charge the real Fireball holder");
            let player_after_cast = session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity();
            assert!(
                impact_life.is_some(),
                "ordinary semantic Fireball cast {cast_index} did not reach Nyphur's source mailbox; life_before={life_before}, player_mana={}/{}, regen={}, projectile_slot={projectile_slot:?}, saw_class10_impact={saw_class10_impact}",
                player_after_cast.mana,
                player_after_cast.max_mana,
                player_after_cast.mana_regen,
            );
            assert!(
                saw_class10_impact,
                "ordinary semantic Fireball cast {cast_index} did not emit the source class-10/model-0 impact"
            );
            let consumed_attacker = u16::from_le_bytes(
                session.backend().campaign.simulation().entities()[112].record_bytes()[42..44]
                    .try_into()
                    .unwrap(),
            );
            assert!(
                saw_player_mailbox || consumed_attacker == player_attacker,
                "current Nyphur must receive or consume the real player's payload"
            );
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .slot_generation(112),
                nyphur_generation
            );
            assert!(
                expected_damage_life.is_some(),
                "exact250 player consumption must bind to the preceding source upkeep"
            );
            assert_eq!(
                impact_life, expected_damage_life,
                "real250 source consumption precedes carried regeneration and max-life cap"
            );
            if cast_index == 0 && std::env::var_os("MC_ROUTE_NYPHUR_TRACE").is_some() {
                eprintln!("NYPHUR_FIRST_HIT cast_tick={cast_tick} consumed_tick={} holder={holder} cost={cost} projectile={projectile_slot:?} life_before={life_before} life_after={impact_life:?}", session.identity().tick);
            }
            if std::env::var_os("MC_ROUTE_NYPHUR_TRACE").is_some() {
                let compatibility = session.backend().campaign.simulation();
                let upkeep = compatibility.nyphur_common_upkeep().unwrap();
                eprintln!(
                    "Nyphur public cast={cast_index} approach_tick={approach_tick} cast_tick={cast_tick} consumed_tick={} life_before={life_before} life_after={impact_life:?} regen_after={} max_life={} player={:?} rival={:?} flyer={projectile_slot:?}",
                    session.identity().tick,
                    upkeep.life_regen,
                    upkeep.max_life,
                    compatibility.state,
                    compatibility.entities()[112].position,
                );
            }
            if impact_life.is_some_and(|life| life < 0) {
                break;
            }
        }
        assert_eq!(nyphur_action(&session), Some(2));
        assert_eq!(
            nyphur_player_state(&session),
            Some(1),
            "lethal entity state alone must not satisfy the rival objective"
        );
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[2, 1, 1, 2, 1]
        );

        // sub_5E310 keeps action 2 while falling; on the ground its marker
        // constructor immediately switches the same rival to action 3.
        for _ in 0..512 {
            if nyphur_action(&session) == Some(3) { break; }
            assert_eq!(nyphur_action(&session), Some(2));
            session.step(guard(&session), GameCommand::default()).unwrap();
        }
        assert_eq!(nyphur_action(&session), Some(3));
        assert!(session.backend().campaign.simulation().world_objects().player_death_markers()
            .iter().any(|marker| marker.active && marker.trigger_player_entity_index == NYPHUR_SLOT),
            "grounded rival action 3 must own its real source death marker");
        assert_eq!(nyphur_player_state(&session), Some(1));

        for _ in 0..512 {
            if nyphur_player_state(&session) == Some(0) {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(nyphur_player_state(&session), Some(0));
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 1, 2, 1]
        );
        assert_eq!(
            progress_id(&session).as_deref(),
            Some("objective.clear.plague_bees")
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            3
        );

        continue_real_level_two_pre_plague_castle_through_vault_for_test(session);
    }

    fn capture_real_level_two_pre_plague_checkpoint_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) {
        let Some(directory) = std::env::var_os("MC_ROUTE_EVIDENCE_DIR") else {
            return;
        };
        let result = (|| -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
            use std::io::Write;
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory)?;
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos();
            let path = directory.join(format!(
                "level-two-pre-plague-castle-tick-{}-{nonce}.replay.json",
                session.identity().tick,
            ));
            let save = Mc2CampaignReplaySave::new(
                false,
                session.definition().as_ref().clone(),
                session.backend().initial_semantic_spell_carry()?,
                Vec::new(),
                session.backend().replay_operations.clone(),
                &session.backend().snapshot(),
            );
            let bytes = serde_json::to_vec(&save)?;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            Ok(path)
        })();
        match result {
            Ok(path) => eprintln!(
                "current L2 pre-plague replay captured (production load verification pending): {}",
                path.display()
            ),
            Err(error) => eprintln!("current L2 pre-plague capture failed: {error}"),
        }
    }

    const LEVEL_TWO_PLAGUE_BEE_ROWS_FOR_TEST: [u16; 6] = [229, 230, 231, 236, 237, 257];

    struct LevelTwoBeeOccurrenceForTest {
        born: crate::native_world::BeeCreatureRuntime,
        generation: u32,
        life: i32,
        player_hits: usize,
        lethal: bool,
        mana_sequence: Option<u64>,
        burst_sequence: Option<u64>,
        reclaimed: bool,
    }

    #[derive(Default)]
    pub(crate) struct LevelTwoBeeReplayObservationsForTest {
        occurrences: BTreeMap<u16, LevelTwoBeeOccurrenceForTest>,
        groups: BTreeSet<u16>,
        next_sequence: u64,
        previous_occurrences: BTreeSet<(u16, u32)>,
        player_flyers: BTreeSet<(u16, u32)>,
        player_impacts: BTreeSet<(u16, u32)>,
    }

    pub(crate) struct VerifiedLevelTwoBeeReplayHistoryForTest {
        pub(super) frontier: CampaignSnapshot,
        pub(super) observations: LevelTwoBeeReplayObservationsForTest,
    }

    impl LevelTwoBeeReplayObservationsForTest {
        pub(super) fn observe(&mut self, session: &GameSession<Mc2CampaignBackend>) {
            use crate::native_world::{EconomyEvent, Mc2DispatchEvent};
            // The resolver calls this once before replay and after every
            // recorded operation. Capture real source births from the just
            // completed operation before arming the next one.
            let launches = crate::native_world::area_damage::take_fireball_launch_trace();
            let births = crate::native_world::area_damage::take_fireball_impact_birth_trace();
            if session.backend().campaign.definition().identity != CampaignSelection::LEVEL2 {
                crate::native_world::area_damage::start_fireball_launch_trace();
                return;
            }
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            let player = compatibility.state.entity_index;
            self.player_flyers.extend(launches.into_iter().filter_map(|(slot, generation, owner)|
                (owner == player).then_some((slot, generation))));
            self.player_impacts.extend(births.into_iter().filter_map(|(slot, generation, parent, parent_generation, owner)|
                (owner == player && self.player_flyers.contains(&(parent, parent_generation)))
                    .then_some((slot, generation))));
            for bee in economy.bee_creatures() {
                let Some(row) = bee
                    .authored_index()
                    .filter(|row| LEVEL_TWO_PLAGUE_BEE_ROWS_FOR_TEST.contains(row))
                else {
                    continue;
                };
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    self.occurrences.entry(row)
                {
                    assert!(bee.active && bee.drawing_enabled && bee.life == bee.max_life);
                    assert_eq!((bee.source_class, bee.model), (5, 2));
                    assert_eq!(bee.entity_id, bee.source_entity_index);
                    entry.insert(LevelTwoBeeOccurrenceForTest {
                        born: *bee,
                        generation: economy.slot_generation(bee.source_entity_index),
                        life: bee.life,
                        player_hits: 0,
                        lethal: false,
                        mana_sequence: None,
                        burst_sequence: None,
                        reclaimed: false,
                    });
                }
            }
            self.player_flyers.extend(
                economy
                    .fireball_projectiles()
                    .iter()
                    .filter(|flyer| {
                        flyer.owner_entity_index == player && flyer.source_subspell_index == 250
                    })
                    .map(|flyer| {
                        (
                            flyer.source_entity_index,
                            economy.slot_generation(flyer.source_entity_index),
                        )
                    }),
            );
            let records = compatibility.effect_journal().records();
            if let Some(first) = records.first() {
                assert!(
                    first.sequence <= self.next_sequence,
                    "ordinary replay observation cannot lose retained source receipts"
                );
            }
            for record in
                &records[records.partition_point(|record| record.sequence < self.next_sequence)..]
            {
                match &record.effect {
                    CampaignEffect::Dispatch(Mc2DispatchEvent::AuthoredGroupActivated {
                        group,
                        authored_indices,
                        ..
                    }) => {
                        if (*group == 17 && authored_indices.as_ref() == [208, 236, 237, 257])
                            || (*group == 21 && authored_indices.as_ref() == [229, 230, 231])
                        {
                            self.groups.insert(*group);
                        }
                    }
                    CampaignEffect::Dispatch(Mc2DispatchEvent::Economy { event, .. }) => {
                        match event {
                            EconomyEvent::DamageApplied {
                                target_entity_index,
                                attacker_entity_index,
                                damage,
                                lethal,
                            } => {
                                for proof in self.occurrences.values_mut().filter(|proof| {
                                    !proof.reclaimed && proof.born.entity_id == *target_entity_index
                                }) {
                                    let slot = proof.born.source_entity_index;
                                    assert!(
                                        economy.slot_generation(slot) == proof.generation
                                            || self
                                                .previous_occurrences
                                                .contains(&(slot, proof.generation))
                                    );
                                    assert!(
                                        !proof.lethal,
                                        "one original Bee consumes no damage after its lethal source visit"
                                    );
                                    assert_eq!((*attacker_entity_index, *damage), (player, 250));
                                    assert!(
                                        !self.player_flyers.is_empty()
                                            && !self.player_impacts.is_empty(),
                                        "retained player damage requires actual source Fireball products"
                                    );
                                    proof.life = proof.life.wrapping_sub(250);
                                    proof.player_hits += 1;
                                    assert_eq!(*lethal, proof.life < 0);
                                    proof.lethal = *lethal;
                                }
                            }
                            EconomyEvent::ManaSphereSpawned {
                                source_entity_index,
                                mana,
                                ..
                            } => {
                                for proof in self.occurrences.values_mut().filter(|proof| {
                                    !proof.reclaimed
                                        && proof.born.source_entity_index == *source_entity_index
                                }) {
                                    assert!(proof.lethal);
                                    assert_eq!(*mana, proof.born.mana);
                                    assert!(proof.mana_sequence.replace(record.sequence).is_none());
                                }
                            }
                            EconomyEvent::DeathBurstSpawned {
                                parent_entity_index,
                                id_entity_index,
                                ..
                            } => {
                                for proof in self.occurrences.values_mut().filter(|proof| {
                                    !proof.reclaimed
                                        && proof.born.source_entity_index == *parent_entity_index
                                }) {
                                    assert!(proof.lethal);
                                    assert_eq!(*id_entity_index, proof.born.entity_id);
                                    assert!(
                                        proof
                                            .mana_sequence
                                            .is_some_and(|sequence| sequence < record.sequence)
                                    );
                                    assert!(
                                        proof.burst_sequence.replace(record.sequence).is_none()
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                self.next_sequence = record.sequence + 1;
            }
            for proof in self.occurrences.values_mut() {
                let current = economy.bee_creatures().iter().find(|bee| {
                    bee.source_entity_index == proof.born.source_entity_index
                        && economy.slot_generation(bee.source_entity_index) == proof.generation
                });
                if let Some(bee) = current {
                    if bee.life >= 0 {
                        assert_eq!(bee.life, proof.life);
                    }
                    if proof.lethal {
                        assert!(bee.life < 0 && matches!(bee.action, 20 | 21));
                    }
                } else if !proof.reclaimed {
                    assert!(proof.lethal && proof.player_hits > 0);
                    assert!(proof.mana_sequence.is_some() && proof.burst_sequence.is_some());
                    proof.reclaimed = true;
                }
            }
            self.previous_occurrences = economy
                .bee_creatures()
                .iter()
                .map(|bee| {
                    (
                        bee.source_entity_index,
                        economy.slot_generation(bee.source_entity_index),
                    )
                })
                .collect();
            crate::native_world::area_damage::start_fireball_launch_trace();
        }
    }

    pub(crate) fn resume_verified_level_two_plague_through_vault_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        history: VerifiedLevelTwoBeeReplayHistoryForTest,
    ) {
        assert_eq!(
            session.backend().snapshot(),
            history.frontier,
            "historical Bee proof belongs only to its verified replay frontier"
        );
        continue_real_level_two_plague_with_history_for_test(session, Some(history.observations));
    }

    /// Continue only an actual pre-plague boundary. Fresh play reaches this
    /// through the full preceding route; a checkpoint consumer must first
    /// reproduce the complete current production replay receipts.
    pub(crate) fn continue_real_level_two_pre_plague_castle_through_vault_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        continue_real_level_two_plague_with_history_for_test(session, None);
    }

    #[test]
    fn published_wizard_classes_drive_source_capacity_and_saved_castle_revival() {
        use crate::campaign::state_save::StoredCampaign;
        use crate::game_runtime::world_save::{decode_world, encode_world};
        use sim_definition::{ChangeSetBuilder, DefinitionOperation, PublicationFault, RequestedTiming, WorkspaceStore};
        use sim_definition::level_definition::{PlayerKind, WizardClassProperties};

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let workspace = temporary_workspace_path("wizard-classes");
        let store = WorkspaceStore::create(&workspace, "wizard-classes", base.clone()).unwrap();
        let request = ChangeSetBuilder::new("wizard-classes", &base, "publish-wizards", RequestedTiming::SessionReset)
            .operation(DefinitionOperation::SetWizardClass { kind: PlayerKind::Human, properties: WizardClassProperties {
                max_life: Some(13_333), base_mana_capacity: Some(5_000), initial_mana: Some(4_000), revival_wait_visits: Some(4),
            } })
            .operation(DefinitionOperation::SetWizardClass { kind: PlayerKind::Rival, properties: WizardClassProperties {
                max_life: Some(8_765), base_mana_capacity: Some(2_800), initial_mana: Some(711), revival_wait_visits: None,
            } })
            .build().unwrap();
        let receipt = store.validate(&catalog, request.clone()).unwrap();
        assert!(receipt.accepted, "{:?}", receipt.diagnostics);
        store.apply(&catalog, request, &receipt.receipt_hash, PublicationFault::None).unwrap();
        let definition = Arc::new(store.active_definition().unwrap());
        let open = |id| GameSession::open(&Mc2CampaignAdapter, Arc::clone(&definition), id, Mc2CampaignInputs::new(&root)).unwrap();
        let mut game = open(8170);
        let sim = game.backend().campaign.simulation();
        let player = sim.state.entity_index;
        let actor = &sim.entities()[usize::from(player)];
        assert_eq!((actor.life, actor.max_life, actor.mana, actor.max_mana), (13_333, 13_333, 4_000, 5_000));
        let rival = sim.entities().iter().find(|row| row.active && row.class == 3 && row.model == 1).unwrap();
        assert_eq!((rival.max_life, rival.mana), (8_765, 711));
        assert_eq!(rival.max_mana, sim.world_objects().owner_max_mana_capacity(rival.index));
        build_real_level_two_castle_for_test(&mut game);
        game.step(guard(&game), GameCommand { surrender_player: true, ..Default::default() }).unwrap();
        for _ in 0..512 {
            if game.backend().campaign.simulation().entities()[usize::from(player)].action == 3 { break; }
            game.step(guard(&game), GameCommand::default()).unwrap();
        }
        let actor = &game.backend().campaign.simulation().entities()[usize::from(player)];
        assert!(actor.life < 0 && actor.action == 3 && actor.source_dword_10() > 0);
        let bytes = encode_world(&StoredCampaign::capture(&game.backend().campaign)).unwrap();
        let mut cold = open(8171);
        let stored: StoredCampaign = decode_world(&bytes).unwrap();
        stored.install(&mut cold.backend_mut().campaign, 1).unwrap();
        let recover = GameCommand { recover_player: true, ..Default::default() };
        game.step(guard(&game), recover.clone()).unwrap();
        cold.step(guard(&cold), recover.clone()).unwrap();
        assert_eq!(game.backend().campaign.simulation().entities()[usize::from(player)].action, 3);
        for _ in 0..8 {
            if game.backend().campaign.simulation().entities()[usize::from(player)].action == 0 { break; }
            game.step(guard(&game), recover.clone()).unwrap();
            cold.step(guard(&cold), recover.clone()).unwrap();
        }
        let actor = &game.backend().campaign.simulation().entities()[usize::from(player)];
        let restored = &cold.backend().campaign.simulation().entities()[usize::from(player)];
        assert_eq!((actor.action, actor.life, actor.max_life, actor.mana, actor.max_mana), (0, 13_333, 13_333, 5_000, 5_000));
        assert_eq!(actor, restored);
        game.reset(guard(&game)).unwrap();
        assert_eq!(game.backend().campaign.simulation().entities()[usize::from(player)].mana, 4_000);
        std::fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn campaign_backend_real_level_two_starting_castle_builds_and_survives_reset() {
        let root = descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            74,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        for attempt in 0..2 {
            let compatibility = session.backend().campaign.simulation();
            for stage in 1..=3 {
                assert!(compatibility.world_objects().has_castle_stage_footprint(stage));
            }
            assert!(compatibility.world_objects().castle().is_none());
            let player = compatibility.shared_spells().player_entity();
            assert_eq!((player.mana, player.max_mana), (1_000, 1_000));
            build_real_level_two_castle_for_test(&mut session);
            let compatibility = session.backend().campaign.simulation();
            let castle = compatibility.world_objects().castle().unwrap();
            assert!(castle.active && castle.level == 1);
            assert_eq!(castle.mana, 0);
            assert_eq!(
                compatibility.world_objects().player_castle_entity_index(),
                castle.source_entity_index
            );
            let player = compatibility.shared_spells().player_entity();
            assert_eq!((player.mana, player.max_mana), (1_000, 1_000));
            if attempt == 0 {
                session.reset(guard(&session)).unwrap();
            }
        }
    }

    #[test]
    fn campaign_backend_real_level_two_right_castle_builds_through_public_input() {
        let root = descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            3406,
            Mc2CampaignInputs::new(&root),
        ).unwrap();
        let (player, _) = build_real_level_two_castle_from_hand_for_test(&mut session, true);
        let sim = session.backend().campaign.simulation();
        let castle = sim.world_objects().castle_for_owner(player).unwrap();
        assert_eq!((castle.level, castle.action), (1, 4));
    }

    #[test]
    fn historical_castle_input_replay_reopens_at_the_live_collision_boundary() {
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime};

        let inputs = || [
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ];
        let resolver = Mc2RuntimePackageResolver::load(inputs()).unwrap();
        let entry = resolver.flow().entry_level_id();
        let selected = resolver.flow().entries()[1].level_id();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(4070).unwrap();
        let title = runtime.identity();
        // Set only the prior earned frontier. All flight and Castle input
        // below is executed by the ordinary source scheduler.
        let map = runtime.restore_campaign_resolved(title.guard(), CampaignSaveState {
            definition: resolver.package(entry).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(selected.clone()),
            completed_levels: vec![entry.clone()],
            level_statistics: Vec::new(),
        }, Default::default(), false, |definition, selected| {
            resolver.exact_package_for_definition(definition)?;
            Ok(Arc::clone(&resolver.package(selected).unwrap().definition))
        }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(),
            CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 4070).unwrap();
        let session = runtime.session_mut().unwrap();
        session.backend_mut().campaign.simulation_mut().set_replay_legacy_actor_collision_height(true);
        build_real_level_two_castle_for_test(session);
        let original = session.backend().snapshot();
        let save = resolver.save_replay(&runtime).unwrap();
        let mut historical: Mc2CampaignReplaySave = serde_json::from_slice(&save).unwrap();
        historical.actor_collision_height_start_operation = None;
        historical.receipt_sha256 = historical.compute_receipt_sha256();

        let cold_resolver = Mc2RuntimePackageResolver::load(inputs()).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(4071).unwrap();
        let title = cold.identity();
        cold_resolver.load_replay(&mut cold, title.guard(), 4071,
            &serde_json::to_vec(&historical).unwrap()).unwrap();
        assert_eq!(cold.session().unwrap().backend().snapshot(), original);
        let session = cold.session_mut().unwrap();
        assert!(!session.backend().campaign.simulation().session.replay_policy.legacy_actor_collision_height);
        session.step(guard(session), GameCommand::default()).unwrap();
        let resumed = cold_resolver.save_replay(&cold).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&resumed).unwrap();
        assert_eq!(packet.actor_collision_height_start_operation, Some(historical.operations.len()));
        assert_eq!(&packet.operations[..historical.operations.len()], historical.operations.as_slice());

        let mut reopened = GameRuntime::<Mc2CampaignBackend>::title(4072).unwrap();
        let title = reopened.identity();
        Mc2RuntimePackageResolver::load(inputs()).unwrap()
            .load_replay(&mut reopened, title.guard(), 4072, &resumed).unwrap();
        assert_eq!(reopened.session().unwrap().backend().snapshot(), cold.session().unwrap().backend().snapshot());
    }

    #[test]
    fn campaign_backend_real_level_two_public_castle_possession_deposit_recharges_mana() {
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = load_mc2_campaign(&root, &catalog).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            74,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        for stage in 1..=3 {
            assert!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .has_castle_stage_footprint(stage)
            );
        }
        let baseline = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity();
        assert_eq!((baseline.mana, baseline.max_mana), (1_000, 1_000));
        // Row 11 is enabled by the same ordinary entry waypoint route as
        // the full combat driver; opening the package alone does not arm it.
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[1, 1, 1, 1, 1]
        );
        fly_real_level_two_until_stage_complete_for_test(&mut session, 3);
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[1, 1, 1, 2, 1]
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .dispatch_events()
                .iter()
                .any(|event| matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: 32,
                        group: 8,
                        authored_indices,
                        ..
                    } if authored_indices.as_ref() == [153, 154]
                ))
        );
        fly_real_level_two_until_stage_complete_for_test(&mut session, 0);
        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[2, 1, 1, 2, 1]
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            2
        );
        prepare_real_level_two_castle_recharge_for_test(&mut session);
        let compatibility = session.backend().campaign.simulation();
        let castle = compatibility
            .world_objects()
            .castle()
            .expect("real Castle construction completed");
        assert!(castle.active && castle.level == 1 && castle.mana > 0);
        assert_eq!(
            compatibility.world_objects().player_castle_entity_index(),
            castle.source_entity_index
        );
        let player = compatibility.shared_spells().player_entity();
        assert!(player.max_mana > 1_000);
        assert_eq!(player.mana, player.max_mana);
        assert!(
            compatibility
                .world_objects()
                .player_castle_shift_aabb_overlap(player)
        );
        assert_eq!(
            session.backend().semantic_spell_state_for_test().unwrap().1,
            Some(SpellKind::Fireball)
        );
        session.reset(guard(&session)).unwrap();
        let reset = session.backend().campaign.simulation();
        for stage in 1..=3 {
            assert!(reset.world_objects().has_castle_stage_footprint(stage));
        }
        assert!(reset.world_objects().castle().is_none());
        assert_eq!(reset.world_objects().player_castle_entity_index(), 0);
        let player = reset.shared_spells().player_entity();
        assert_eq!((player.mana, player.max_mana), (1_000, 1_000));
    }

    #[test]
    fn campaign_backend_staged_carried_fireball_reaches_real_nyphur_through_public_flight_and_look()
    {
        assert_public_carried_fireball_reaches_real_nyphur_for_test(false);
    }

    #[test]
    fn campaign_backend_carried_fireball_hits_real_nyphur_during_ordinary_public_motion() {
        assert_public_carried_fireball_reaches_real_nyphur_for_test(true);
    }

    fn open_carried_fireball_real_nyphur_for_test() -> GameSession<Mc2CampaignBackend> {
        // Staged inventory only. Nyphur and the player retain package entry
        // poses and all combat movement, aim, cast and callbacks are public.
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            74,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .apply_carried_spell_families(&[0], Some(0))
            .unwrap();
        session
    }

    fn assert_public_carried_fireball_reaches_real_nyphur_for_test(mobile: bool) {
        let mut session = open_carried_fireball_real_nyphur_for_test();
        let cast = if mobile {
            mobile_public_fireball_at_real_nyphur_for_test(&mut session)
        } else {
            let (look_yaw, look_pitch) = aim_public_player_at_real_nyphur_for_test(&mut session);
            GameCommand {
                select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                cast_selected: true,
                look_yaw,
                look_pitch,
                ..GameCommand::default()
            }
        };
        assert_public_nyphur_fireball_receipt_for_test(&mut session, cast, mobile);
    }

    fn assert_public_nyphur_fireball_receipt_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        cast: GameCommand,
        require_motion: bool,
    ) -> (i32, crate::native_world::RivalWizardCommonUpkeepSnapshot) {
        let position_before_cast = session.backend().campaign.simulation().state.position;
        let cast_index = 0;
        let life_before = session
            .backend()
            .campaign
            .simulation()
            .nyphur_common_upkeep()
            .expect("qualified Nyphur common carrier")
            .life;
        let nyphur_generation = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .slot_generation(112);
        let player_attacker = session.backend().campaign.simulation().state.entity_index;
        let mut saw_player_mailbox = false;
        let mut expected_damage_life = None;
        let mut last_upkeep_before_step = session
            .backend()
            .campaign
            .simulation()
            .nyphur_common_upkeep()
            .unwrap();
        let projectile_slots_before = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .fireball_projectiles()
            .iter()
            .map(|projectile| {
                (
                    projectile.source_entity_index,
                    session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .slot_generation(projectile.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let impact_slots_before = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .model17_spawned_children()
            .iter()
            .map(|impact| {
                (
                    impact.source_entity_index,
                    session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .slot_generation(impact.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let holder = session.backend().campaign.simulation().shared_spells()
            .local_player().enabled_spell_holders[0];
        let cost = nyphur_public_fireball_cost_for_test(session);
        crate::native_world::start_fireball_terminal_trace();
        crate::native_world::area_damage::start_fireball_launch_trace();
        session.step(guard(&session), cast).unwrap();
        if require_motion {
            let state = session.backend().campaign.simulation().state;
            assert_ne!(
                state.actual_speed, 0,
                "the admitted public cast occurs in source motion"
            );
            assert_ne!(state.position, position_before_cast);
        }
        let mut impact_life = None;
        let mut projectile_slot = None;
        let mut saw_class10_impact = false;
        let mut paid = false;
        for _ in 0..12 {
            let terminal = crate::native_world::take_fireball_terminal_trace();
            let births = crate::native_world::area_damage::take_fireball_impact_birth_trace();
            let _ = crate::native_world::area_damage::take_fireball_launch_trace();
            paid |= nyphur_paid_fireball_for_test(session, holder, cost);
            let compatibility = session.backend().campaign.simulation();
            projectile_slot = projectile_slot.or_else(|| {
                compatibility
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .find(|projectile| {
                        !projectile_slots_before.contains(&(
                            projectile.source_entity_index,
                            compatibility
                                .world_objects()
                                .slot_generation(projectile.source_entity_index),
                        )) && projectile.owner_entity_index == compatibility.state.entity_index
                            && projectile.source_subspell_index
                                == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    })
                    .map(|projectile| {
                        (
                            projectile.source_entity_index,
                            session
                                .backend()
                                .campaign
                                .simulation()
                                .world_objects()
                                .slot_generation(projectile.source_entity_index),
                        )
                    })
            });
            saw_class10_impact |= projectile_slot.is_some_and(|projectile_slot| terminal.iter().any(|receipt| {
                (receipt.projectile.source_slot, receipt.projectile.generation) == projectile_slot
                    && receipt.owner == player_attacker && receipt.collision_target == Some(112)
                    && receipt.target_handle.is_some_and(|target| target.source_slot == 112 && target.generation == nyphur_generation)
                    && receipt.impact.is_some_and(|impact|
                        !impact_slots_before.contains(&(impact.source_slot, impact.generation))
                            && births.contains(&(impact.source_slot, impact.generation, projectile_slot.0, projectile_slot.1, player_attacker)))
            }));
            let source = &compatibility.entities()[112];
            let raw = source.record_bytes();
            saw_player_mailbox |= compatibility.world_objects().slot_generation(112) == nyphur_generation
                && i32::from_le_bytes(raw[98..102].try_into().unwrap()) == 250
                && u16::from_le_bytes(raw[102..104].try_into().unwrap()) == player_attacker;
            let life = compatibility
                .nyphur_common_upkeep()
                .expect("Nyphur common carrier survives until lethal impact")
                .life;
            if life < life_before {
                if expected_damage_life.is_none()
                    && saw_class10_impact
                    && compatibility.world_objects().slot_generation(112) == nyphur_generation
                {
                    expected_damage_life = nyphur_public_consumed_fireball_life_for_test(
                        source,
                        &last_upkeep_before_step,
                        &compatibility.nyphur_common_upkeep().unwrap(),
                        player_attacker,
                    );
                }
                impact_life = Some(life);
                break;
            }
            // sub_12A70 consumes this source mailbox before its life upkeep.
            // Lethal consumption returns before regeneration; otherwise the
            // CURRENT carried rate is added and capped, then the rate is refreshed.
            if compatibility.world_objects().slot_generation(112) == nyphur_generation
                && i32::from_le_bytes(raw[98..102].try_into().unwrap()) == 250
                && u16::from_le_bytes(raw[102..104].try_into().unwrap()) == player_attacker
            {
                assert_eq!(
                    source.control_flags & (0x0000_4000 | 0x0040_0000),
                    0,
                    "this receipt requires the ordinary full250 source damage branch"
                );
                let upkeep = compatibility.nyphur_common_upkeep().unwrap();
                expected_damage_life = Some(nyphur_fireball_damage_life_for_test(&upkeep));
            }
            last_upkeep_before_step = compatibility.nyphur_common_upkeep().unwrap();
            crate::native_world::start_fireball_terminal_trace();
            crate::native_world::area_damage::start_fireball_launch_trace();
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(paid, "the ordinary Nyphur shot must charge the real Fireball holder");
        let player_after_cast = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity();
        assert!(
            impact_life.is_some(),
            "ordinary semantic Fireball cast {cast_index} did not reach Nyphur's source mailbox; life_before={life_before}, player_mana={}/{}, regen={}, projectile_slot={projectile_slot:?}, saw_class10_impact={saw_class10_impact}",
            player_after_cast.mana,
            player_after_cast.max_mana,
            player_after_cast.mana_regen,
        );
        assert!(
            saw_class10_impact,
            "ordinary semantic Fireball cast {cast_index} did not emit the source class-10/model-0 impact"
        );
        let consumed_attacker = u16::from_le_bytes(
            session.backend().campaign.simulation().entities()[112].record_bytes()[42..44]
                .try_into()
                .unwrap(),
        );
        assert!(
            saw_player_mailbox || consumed_attacker == player_attacker,
            "current Nyphur must receive or consume the real player's payload"
        );
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .slot_generation(112),
            nyphur_generation
        );
        assert!(
            expected_damage_life.is_some(),
            "exact250 player consumption must bind to the preceding source upkeep"
        );
        assert_eq!(
            impact_life, expected_damage_life,
            "real250 source consumption precedes carried regeneration and max-life cap"
        );
        assert!(player_after_cast.life >= 0);
        if std::env::var_os("MC_ROUTE_NYPHUR_TRACE").is_some() {
            eprintln!("NYPHUR_COMMITTED_HIT tick={} holder={holder} cost={cost} projectile={projectile_slot:?} target=112/{nyphur_generation} life_before={life_before} life_after={impact_life:?}", session.identity().tick);
        }
        (impact_life.unwrap(), last_upkeep_before_step)
    }

    #[test]
    fn campaign_backend_public_mobile_fireballs_accept_real_lethal_nyphur_receipt() {
        let mut session = open_carried_fireball_real_nyphur_for_test();
        for _ in 0..32 {
            let cast = mobile_public_fireball_at_real_nyphur_for_test(&mut session);
            let (life, before) =
                assert_public_nyphur_fireball_receipt_for_test(&mut session, cast, false);
            if life < 0 {
                let compatibility = session.backend().campaign.simulation();
                let source = &compatibility.entities()[112];
                let after = compatibility.nyphur_common_upkeep().unwrap();
                let player = compatibility.state.entity_index;
                assert_eq!(
                    nyphur_public_consumed_fireball_life_for_test(source, &before, &after, player),
                    Some(before.life.wrapping_sub(250)),
                    "a real lethal hit retains its source owner and player killer before regeneration"
                );
                assert_eq!(
                    nyphur_public_consumed_fireball_life_for_test(
                        source,
                        &before,
                        &after,
                        player.wrapping_add(1),
                    ),
                    None,
                    "another player cannot claim the actual lethal source receipt"
                );
                assert_eq!(
                    nyphur_public_consumed_fireball_life_for_test(source, &after, &after, player),
                    None,
                    "retained damage on an already-dead carrier is not another consumption"
                );
                assert_eq!(source.action, 2, "lethal source consumption enters the falling action");
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
                assert_eq!(
                    session
                        .backend()
                        .campaign
                        .simulation()
                        .entities()
                        .get(112)
                        .filter(|entity| {
                            entity.active
                                && entity.index == 112
                                && entity.class == 3
                                && entity.model == 1
                        })
                        .map(|entity| entity.action),
                    Some(3),
                    "the grounded source visit creates the death marker and enters action 3"
                );
                assert!(session.backend().campaign.simulation().world_objects().player_death_markers()
                    .iter().any(|marker| marker.active && marker.trigger_player_entity_index == 112));
                return;
            }
        }
        panic!("ordinary public Fireballs must reach a real lethal Nyphur receipt within32 casts");
    }

    #[test]
    fn campaign_backend_real_level_two_entry_waypoints_and_fireballs_defeat_nyphur() {
        let root = crate::campaign::test_fixtures::installed_level_two_package();
        let catalog = default_catalog().unwrap();
        let definition = load_mc2_campaign(&root, &catalog).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            74,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        drive_real_level_two_to_final_vault_objective_for_test(&mut session);
    }

    #[test]
    fn payahandra_objective_then_no_castle_retry_banks_earned_scroll_experience() {
        use crate::game_runtime::GameRuntime;
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let level_two = std::env::var_os("MC_DAY_EXIT_PACKAGE").map_or_else(
            || generated.join("mc-level2-vault-successor-closure-20261025"), PathBuf::from);
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(generated.join("mc-bhq8-level1-collision-v5-night")),
            Mc2CampaignInputs::new(level_two),
            Mc2CampaignInputs::new(generated.join("level3-day-block32-campaign-recipe-v2")),
        ]).unwrap();
        let level = resolver.flow().entries()[1].level_id().clone();
        let package = resolver.package(&level).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::clone(&package.definition), 8871, package.inputs.clone(),
        ).unwrap();
        session.backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[0], Some(0)).unwrap();

        // Five actual switch visits publish the authored scroll; only player
        // position is controlled. The source pickup awards the runtime XP.
        activate_original_level_two_scroll_group(&mut session);
        let (player, scroll, before) = {
            let sim = session.backend().campaign.simulation();
            let scroll = *sim.world_objects().authored_class14().iter()
                .find(|row| row.authored_index == 248 && row.active).unwrap();
            assert_eq!(scroll.experience_award, Some(4));
            (sim.state.entity_index, scroll, *sim.shared_spells().spell_experience())
        };
        session.backend_mut().campaign.simulation_mut()
            .set_entity_position(player, scroll.position).unwrap();
        session.step(guard(&session), GameCommand::default()).unwrap();
        let sim = session.backend().campaign.simulation();
        assert!(sim.shared_spells().pickup_events().iter().any(|event| matches!(event,
            SpellEvent::ExperienceScrollCollected { source_slot, player_entity_index }
                if *source_slot == scroll.source_entity_index && *player_entity_index == player)));
        assert_eq!(sim.shared_spells().spell_experience()[0], before[0] + 4);
        // The approach can collect another real spell near switch11. Select
        // Fireball for the left hand using the ordinary assignment command;
        // the UI selection alone does not change either physical hand.
        session.step(guard(&session), GameCommand {
            assign_spell: Some(SpellAssignment {
                spell_id: SemanticId::parse("spell.fireball").unwrap(), tier: 0,
                hand: SpellAssignmentHand::Left, holder_actor: None,
            }), ..GameCommand::default()
        }).unwrap();
        assert_eq!(session.backend().campaign.simulation().shared_spells().local_player().left_spell_slot_raw, 0);

        // Prior objectives, mana and pose are controlled in the existing
        // helper. Paid Fireballs destroy the authored vaults, and the
        // scheduled absence objective opens the exit.
        complete_controlled_payahandra_vault_boundary_for_test(&mut session);
        let sim = session.backend().campaign.simulation();
        assert_eq!(sim.source_exit_result_byte() & 0x02, 0x02);
        assert_eq!(sim.world_objects().player_castle_entity_index(), 0);
        let source_player = sim.shared_spells().local_player();
        let earned = source_player.runtime_spell_experience[0];
        let expected_bank = sim.bank_carried_spell_experience(0, source_player.persistent_spell_experience[0], earned);
        assert!(earned > 0 && expected_bank > source_player.persistent_spell_experience[0]);
        let attacker = sim.entities().iter().find(|row| row.active && row.class == 5 && row.model == 9)
            .expect("authored Skeleton supplies the controlled lethal contact").index;
        session.backend_mut().campaign.simulation_mut().stage_lethal_player_contact_for_test(attacker);
        session.step(guard(&session), GameCommand::default()).unwrap();
        assert_eq!(session.backend().campaign.simulation().entities()[usize::from(player)].action, 2);
        for _ in 0..512 {
            if session.backend().campaign.simulation().entities()[usize::from(player)].action == 3 { break; }
            session.step(guard(&session), GameCommand::default()).unwrap();
        }
        assert_eq!(session.backend().campaign.simulation().entities()[usize::from(player)].action, 3);
        session.step(guard(&session), GameCommand { recover_player: true, ..GameCommand::default() }).unwrap();
        assert_eq!(session.backend().campaign.simulation().source_exit_result_byte() & 0x0e, 0x0e);

        let runtime = GameRuntime::check_retry_after_lethal_encounter(session);
        let restarted = runtime.session().unwrap().backend().campaign.simulation().shared_spells().local_player();
        assert_eq!(restarted.persistent_spell_experience[0], expected_bank);
        assert_eq!(restarted.runtime_spell_experience[0], 0);
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8872).unwrap();
        let cold_guard = cold.identity().guard();
        resolver.load_replay(&mut cold, cold_guard, 8873, &saved).unwrap();
        let cold_sim = cold.session().unwrap().backend().campaign.simulation();
        assert_eq!(cold_sim.source_exit_result_byte(), 4);
        assert_eq!(cold_sim.shared_spells().local_player().persistent_spell_experience[0], expected_bank);
        assert_eq!(cold_sim.shared_spells().local_player().runtime_spell_experience[0], 0);
    }

    #[test]
    fn payahandra_admitted_exit_drives_day_indexed_history_and_reset() {
        use crate::day_indexed_frame::{DayIndexedFrameAssets, DayIndexedFrameState};

        // Installed package/owner roles are the same as the managed client.
        // Prior objective/carry/mana/pose are controlled by the existing
        // helper; paid vault callbacks and group31 remain ordinary producers.
        let generated = std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"))
            .join("generated");
        let package = std::env::var_os("MC_DAY_EXIT_PACKAGE").map_or_else(
            || generated.join("mc-level2-vault-successor-closure-20261025"), PathBuf::from);
        let cache = std::env::var_os("MC_DAY_EXIT_OWNER_CACHE").map_or_else(
            || if std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT").is_some() {
                generated.join("mc-b9s2-cursor-level2-vault-20261029")
            } else {
                crate::campaign::test_fixtures::installed_owner_cache(1)
            }, PathBuf::from);
        let definition = load_mc2_campaign(&package, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::new(definition), 74,
            Mc2CampaignInputs::with_owner_cache(&package, &cache),
        ).unwrap();
        session.backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[0], Some(0)).unwrap();
        complete_controlled_payahandra_vault_boundary_for_test(&mut session);

        let (player, trigger, trigger_position, portal) = {
            let sim = session.backend().campaign.simulation();
            let trigger = sim.world_objects().authored_switch_producers().iter()
                .find(|row| row.authored_index == 209 && row.active)
                .expect("group31 publishes the actual Level2 exit trigger");
            let portal = sim.world_objects().authored_class14().iter()
                .find(|row| row.authored_index == 244 && row.active)
                .expect("group31 publishes the actual Level2 portal");
            (sim.state.entity_index, trigger.source_entity_index, trigger.position,
                portal.source_entity_index)
        };
        // Declared arrived contact, not a fabricated exit phase or result.
        session.backend_mut().campaign.simulation_mut()
            .set_entity_position(player, trigger_position).unwrap();
        let assets = DayIndexedFrameAssets::load(&cache).unwrap();
        let gtd2 = std::fs::read(cache.join("palette/day-exit-gtd2.dat")).unwrap();
        assert_eq!(gtd2.len(), 65536);
        let generation = session.backend().campaign.generation();
        let mut frames = DayIndexedFrameState::new(generation);
        let render = |owner: &GameSession<Mc2CampaignBackend>, frames: &mut DayIndexedFrameState| {
            let campaign = &owner.backend().campaign;
            frames.render_current(campaign.inspection(), campaign.simulation(), &assets,
                campaign.generation()).unwrap()
        };
        let initial = render(&session, &mut frames);
        assert_eq!((initial.scene_blur_mode, initial.scene_use_exit_tables), (0, false));

        let mut saw_start = false;
        let mut phase5 = None;
        let mut selected = None;
        let mut blurred = None;
        let mut completed = None;
        for _ in 0..700 {
            session.advance(guard(&session), GameCommand::default()).unwrap();
            let sim = session.backend().campaign.simulation();
            saw_start |= sim.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::LevelExitSequenceStarted { trigger_entity_index, portal_entity_index, .. }
                    if *trigger_entity_index == trigger && *portal_entity_index == portal));
            let exit = sim.level_exit_sequence();
            if exit.phase == 5 && phase5.is_none() {
                let frame = render(&session, &mut frames);
                assert_eq!((frame.scene_blur_mode, frame.scene_use_exit_tables), (0, false));
                phase5 = Some(frame);
            }
            if exit.phase >= 6 && selected.is_none() {
                let frame = render(&session, &mut frames);
                assert!(frame.scene_use_exit_tables, "phase5 expiry selects owner GTD2");
                selected = Some(frame);
            }
            if exit.blur_mode == 2 && blurred.is_none() {
                let prior = frames.current_frame().unwrap().clone();
                let frame = render(&session, &mut frames);
                assert_eq!((frame.scene_blur_mode, frame.scene_use_exit_tables), (2, true));
                assert!(frame.scene_revision > prior.scene_revision);
                let mut changed = 0;
                // Source minimap occupies x<64; compare the untouched scene.
                for y in 0..200 {
                    for x in 80..320 {
                        let i = y * 320 + x;
                        let expected = gtd2[(usize::from(frame.scene_indices[i]) << 8)
                            | usize::from(prior.indices[i])];
                        assert_eq!(frame.indices[i], expected, "GTD2 current-high/prior-low pixel {x},{y}");
                        changed += usize::from(expected != frame.scene_indices[i]);
                    }
                }
                assert!(changed > 0, "actual GTD2 history changes source scene pixels");
                assert_eq!(render(&session, &mut frames), frame,
                    "same-view reads do not advance indexed history");
                blurred = Some(frame);
            }
            if exit.complete {
                assert_eq!((exit.phase, exit.result_code, exit.blur_mode), (12, 10, 0));
                let frame = render(&session, &mut frames);
                assert_eq!(frame.scene_blur_mode, 0);
                for y in 0..200 {
                    for x in 80..320 {
                        let i = y * 320 + x;
                        assert_eq!(frame.indices[i], frame.scene_indices[i],
                            "phase12 no longer blends previous-frame history");
                    }
                }
                completed = Some(frame);
                break;
            }
        }
        assert!(saw_start && phase5.is_some() && selected.is_some() && blurred.is_some()
            && completed.is_some(), "actual Day exit must traverse trigger, GTD2, blur and phase12");

        session.reset(guard(&session)).unwrap();
        let next_generation = session.backend().campaign.generation();
        assert_ne!(next_generation, generation);
        frames.reset(next_generation);
        let reset = render(&session, &mut frames);
        assert_eq!(reset.scene_revision, 1);
        assert_eq!((reset.scene_blur_mode, reset.scene_use_exit_tables), (0, false));
        for y in 0..200 {
            for x in 80..320 {
                let i = y * 320 + x;
                assert_eq!(reset.indices[i], reset.scene_indices[i],
                    "reset generation starts without previous exit history");
            }
        }
        // Component boundary only: C ABI, Unity and a next-mission owner are
        // separately qualified; this declares the arrived contact above.
    }

    #[test]
    fn historical_pending_retry_banks_completed_objective_without_another_turn() {
        use crate::game_runtime::GameRuntime;

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let level_two = std::env::var_os("MC_DAY_EXIT_PACKAGE").map_or_else(
            || generated.join("mc-level2-vault-successor-closure-20261025"), PathBuf::from);
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(generated.join("mc-bhq8-level1-collision-v5-night")),
            Mc2CampaignInputs::new(level_two),
            Mc2CampaignInputs::new(generated.join("level3-day-block32-campaign-recipe-v2")),
        ]).unwrap();
        let level = resolver.flow().entries()[1].level_id().clone();
        let package = resolver.package(&level).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::clone(&package.definition), 8874, package.inputs.clone(),
        ).unwrap();
        session.backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[0], Some(0)).unwrap();
        activate_original_level_two_scroll_group(&mut session);
        let (player, scroll, before) = {
            let sim = session.backend().campaign.simulation();
            let scroll = *sim.world_objects().authored_class14().iter()
                .find(|row| row.active && row.authored_index == 248).unwrap();
            (sim.state.entity_index, scroll, sim.shared_spells().spell_experience()[0])
        };
        session.backend_mut().campaign.simulation_mut()
            .set_entity_position(player, scroll.position).unwrap();
        session.step(guard(&session), GameCommand::default()).unwrap();
        let sim = session.backend().campaign.simulation();
        assert!(sim.shared_spells().pickup_events().iter().any(|event| matches!(event,
            SpellEvent::ExperienceScrollCollected { source_slot, player_entity_index }
                if *source_slot == scroll.source_entity_index && *player_entity_index == player)));
        assert_eq!(sim.shared_spells().spell_experience()[0], before + 4);
        let owner = sim.shared_spells().local_player();
        let expected_bank = sim.bank_carried_spell_experience(0,
            owner.persistent_spell_experience[0], owner.runtime_spell_experience[0]);
        assert!(expected_bank > owner.persistent_spell_experience[0]);

        // Explicitly stage the state admitted by the old replay loader. This
        // is a compatibility boundary control, not an invented old save.
        let backend = session.backend_mut();
        assert!(!backend.replay_operations.is_empty());
        backend.objective_result_start_operation = backend.replay_operations.len();
        let sim = backend.campaign.simulation_mut();
        let slot = usize::from(sim.session.state.live.source_player_result.source_player_slot());
        sim.session.state.live.core.runtime.objectives[slot].is_level_end = 1;
        sim.stage_no_castle_retry_for_test();
        assert_eq!(sim.source_exit_result_byte(), 0x0c);
        let tick = session.identity().tick;
        let runtime = GameRuntime::check_retry_after_lethal_encounter(session);
        assert!(tick > 0);
        let restarted = runtime.session().unwrap().backend().campaign.simulation();
        assert_eq!(restarted.shared_spells().local_player().persistent_spell_experience[0], expected_bank);
        assert_eq!(restarted.shared_spells().local_player().runtime_spell_experience[0], 0);
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8875).unwrap();
        let guard = cold.identity().guard();
        resolver.load_replay(&mut cold, guard, 8876, &bytes).unwrap();
        let restored = cold.session().unwrap().backend().campaign.simulation();
        assert_eq!(restored.source_exit_result_byte(), 4);
        assert_eq!(restored.shared_spells().local_player().persistent_spell_experience[0], expected_bank);
    }

    /// Stage the prior objective only; the group-8 producer, both paid
    /// demolition chains, rewards and group-31 gate execute normally.
    pub(crate) fn complete_controlled_payahandra_vault_boundary_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        assert!(session.backend().semantic_spell_state_for_test().unwrap().0.contains(&SpellKind::Fireball));
        session.advance(guard(session), GameCommand {
            select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
            ..GameCommand::default()
        }).unwrap();
        session.backend_mut().campaign.simulation_mut()
            .set_selected_objective_stage_state(2).unwrap();
        session.advance(guard(&session), GameCommand::default()).unwrap();
        let sim = session.backend().campaign.simulation();
        assert!(sim.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 32, group: 8, authored_indices, .. }
                if authored_indices.as_ref() == [153, 154]
        )));
        let vaults = [153, 154].map(|record| sim.world_objects().authored_house_source_slot(record).unwrap());
        for _ in 0..32 {
            session.advance(guard(&session), GameCommand::default()).unwrap();
        }
        {
            let sim = session.backend_mut().campaign.simulation_mut();
            for slot in vaults {
                assert!(sim.ordinary().houses().iter().any(|house| house.entity_index == slot
                    && house.active && house.action == 52 && house.building_index == 21 && house.life == 6000));
            }
            let live = &mut sim.session.state.live;
            let objective = &mut live.core.runtime.objectives[0];
            objective.stage_selectors.fill(2);
            objective.stage_selectors[4] = 1;
            objective.text_selector = 4;
            objective.done = 0;
            objective.is_level_end = 0;
            live.objective_pause = 0;
            live.objective_done = false;
        }

        demolish_real_level_two_vaults_with_public_fireballs_for_test(session);
        let mut opened = false;
        for _ in 0..64 {
            let sim = session.backend().campaign.simulation();
            assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
            opened |= sim.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 37, group: 31, .. }));
            if opened { break; }
            session.advance(guard(&session), GameCommand::default()).unwrap();
        }
        let sim = session.backend().campaign.simulation();
        assert!(sim.campaign_building_objective_targets(4).is_empty());
        assert_eq!(sim.runtime().objectives[0].stage_selectors[4], 2);
        for record in [155, 156] {
            assert!(sim.world_objects().spell_pickups().iter().any(|row| row.authored_index == record),
                "vault demolition publishes reward row {record}");
        }
        assert!(opened, "the final absence objective opens source group 31");
        assert!(sim.world_objects().authored_switch_producers().iter().any(|row| row.authored_index == 209));
        assert!(sim.world_objects().authored_class14().iter().any(|row| row.authored_index == 244));
    }
