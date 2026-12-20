

    fn level_three_source_safe_flight_command(
        state: crate::FlightState,
        desired: i16,
        stop: bool,
    ) -> GameCommand {
        let correction = crate::turn_toward(state.yaw, desired, 127);
        let aligned = correction.unsigned_abs() <= 24;
        let brake = if state.target_speed < 0 {
            LongitudinalControl::Accelerate
        } else if state.target_speed > 0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Coast
        };
        let moving = state.target_speed != 0 || state.actual_speed != 0;
        let (longitudinal, roll_axis) = if stop || !aligned {
            if moving {
                (brake, 0)
            } else {
                (LongitudinalControl::Coast, correction.clamp(-24, 24) as i8)
            }
        } else if state.target_speed < 0 || state.actual_speed < 0 {
            (brake, 0)
        } else {
            (
                LongitudinalControl::Accelerate,
                correction.clamp(-24, 24) as i8,
            )
        };
        GameCommand {
            longitudinal,
            roll_axis,
            ..GameCommand::default()
        }
    }

    fn level_three_dragon_retreat_command(
        session: &GameSession<Mc2CampaignBackend>,
        retreat_heading: i16,
    ) -> GameCommand {
        let state = session.backend().campaign.simulation().state;
        level_three_source_safe_flight_command(state, retreat_heading, false)
    }

    fn level_three_initial_dragon_retreat_heading(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> i16 {
        let state = session.backend().campaign.simulation().state;
        level_three_dragon_fireball_targets(session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .min_by_key(|target| {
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
                dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy))
            })
            .map(|root| {
                i16::try_from(crate::heading_for_positions(root.position, state.position))
                    .expect("source heading is 11-bit")
            })
            .unwrap_or(state.yaw)
    }

    fn level_three_dragon_survival_snapshot_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        phase: &str,
        public_requests: usize,
    ) -> String {
        let compatibility = session.backend().campaign.simulation();
        let economy = compatibility.world_objects();
        let player = compatibility.shared_spells().player_entity();
        let raw_player =
            &compatibility.session.state.live.arena.entities[usize::from(player.index)];
        let raw_record = raw_player.record_bytes();
        let player_mailbox = (
            i32::from_le_bytes(raw_record[98..102].try_into().unwrap()),
            u16::from_le_bytes(raw_record[102..104].try_into().unwrap()),
        );
        let distance = |from: crate::Position, to: crate::Position| {
            let dx = i32::from(to.x.wrapping_sub(from.x).cast_signed());
            let dy = i32::from(to.y.wrapping_sub(from.y).cast_signed());
            crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            )
        };
        let dragon_slots = economy
            .authored_dragons()
            .iter()
            .map(|dragon| dragon.source_entity_index)
            .collect::<BTreeSet<_>>();
        let hostile_owner_slots = dragon_slots
            .iter()
            .copied()
            .chain(level_three_imported_worm_attackers_for_test(compatibility))
            .collect::<BTreeSet<_>>();
        let roots = economy
            .authored_class5()
            .iter()
            .filter(|root| root.active && root.model == 0)
            .map(|root| {
                (
                    root.source_entity_index,
                    economy.slot_generation(root.source_entity_index),
                    root.action,
                    root.life,
                    root.word_0x96_150,
                    distance(player.position, root.position),
                )
            })
            .collect::<Vec<_>>();
        let hostile_projectiles = economy
            .fireball_projectiles()
            .iter()
            .filter(|projectile| {
                projectile.active
                    && projectile.owner_entity_index != player.index
                    && hostile_owner_slots.contains(&projectile.owner_entity_index)
            })
            .map(|projectile| {
                (
                    projectile.source_entity_index,
                    economy.slot_generation(projectile.source_entity_index),
                    projectile.owner_entity_index,
                    projectile.position,
                    projectile.life,
                )
            })
            .collect::<Vec<_>>();
        let hostile_impacts = economy
            .model17_spawned_children()
            .iter()
            .filter(|impact| {
                impact.active
                    && impact.source_class == 10
                    && impact.model == 0
                    && impact.parent_entity_id != player.index
                    && hostile_owner_slots.contains(&impact.parent_entity_id)
            })
            .map(|impact| {
                (
                    impact.source_entity_index,
                    economy.slot_generation(impact.source_entity_index),
                    impact.parent_entity_id,
                    impact.position,
                    impact.life,
                )
            })
            .collect::<Vec<_>>();
        let castle = economy.castle().map(|castle| {
            (
                castle.source_entity_index,
                castle.position,
                distance(player.position, castle.position),
                economy.player_castle_shift_aabb_overlap(player),
            )
        });
        format!(
            "{phase}: requests={public_requests} player=(life={},mailbox={player_mailbox:?},pos={:?},yaw={},roll={},speed=({},{})) castle={castle:?} roots={roots:?} hostile_projectiles={hostile_projectiles:?} hostile_impacts={hostile_impacts:?}",
            player.life,
            player.position,
            compatibility.state.yaw,
            compatibility.state.roll_accumulator,
            compatibility.state.target_speed,
            compatibility.state.actual_speed,
        )
    }

    fn level_three_castle_healing_snapshot_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        turn: usize,
    ) -> String {
        let compatibility = session.backend().campaign.simulation();
        let shared = compatibility.shared_spells();
        let player = shared.player_entity();
        let numeric = &compatibility.entities()[usize::from(player.index)];
        let raw = numeric.record_bytes();
        let mailbox = (
            i32::from_le_bytes(raw[98..102].try_into().unwrap()),
            u16::from_le_bytes(raw[102..104].try_into().unwrap()),
        );
        let castle = compatibility.world_objects().castle().map(|castle| {
            (
                castle.source_entity_index,
                castle.position,
                castle.level,
                castle.action,
                castle.mana,
                castle.mana_capacity,
                castle.active,
            )
        });
        let player_damage_events = compatibility
            .world_objects()
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    crate::native_world::EconomyEvent::DamageApplied {
                        target_entity_index,
                        ..
                    } if *target_entity_index == player.index
                )
            })
            .count();
        format!(
            "turn={turn} life=(shared {},canonical {},numeric {}) regen={} mailbox={mailbox:?} pos={:?} speed=({},{}) overlap={} castle={castle:?} player_damage_events={player_damage_events}",
            player.life,
            compatibility.canonical_player_life_for_test(),
            numeric.life,
            compatibility.player_life_regen_for_test(),
            player.position,
            compatibility.state.target_speed,
            compatibility.state.actual_speed,
            compatibility
                .world_objects()
                .player_castle_shift_aabb_overlap(player),
        )
    }

    fn retreat_beyond_level_three_dragon_fireballs_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        fireball_holder: u16,
        chronology: &mut Vec<String>,
        public_requests: usize,
    ) {
        let initial_root = level_three_dragon_fireball_targets(session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .min_by_key(|root| {
                let player = session.backend().campaign.simulation().state.position;
                let dx = i32::from(root.position.x.wrapping_sub(player.x).cast_signed());
                let dy = i32::from(root.position.y.wrapping_sub(player.y).cast_signed());
                dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy))
            });
        let player_position = session.backend().campaign.simulation().state.position;
        let initial_separation = initial_root
            .map(|root| {
                let dx = i32::from(
                    root.position
                        .x
                        .wrapping_sub(player_position.x)
                        .cast_signed(),
                );
                let dy = i32::from(
                    root.position
                        .y
                        .wrapping_sub(player_position.y)
                        .cast_signed(),
                );
                crate::legacy_sqrt(
                    dx.wrapping_mul(dx)
                        .wrapping_add(dy.wrapping_mul(dy))
                        .cast_unsigned(),
                )
            })
            .unwrap_or(crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE);
        let retreat_bound = level_three_dragon_retreat_bound(initial_separation);
        chronology.push(level_three_dragon_survival_snapshot_for_test(
            session,
            "retreat.begin",
            public_requests,
        ));
        let mut prior_signature = None;
        for turn in 0..=retreat_bound {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.state.entity_index;
            let player_entity = compatibility.shared_spells().player_entity();
            let signature = (
                player_entity.life,
                compatibility
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .filter(|projectile| {
                        projectile.active && projectile.owner_entity_index != player
                    })
                    .count(),
                compatibility
                    .world_objects()
                    .model17_spawned_children()
                    .iter()
                    .filter(|impact| impact.active && impact.parent_entity_id != player)
                    .count(),
            );
            if prior_signature != Some(signature) {
                chronology.push(level_three_dragon_survival_snapshot_for_test(
                    session,
                    &format!("retreat.turn.{turn}"),
                    public_requests,
                ));
                prior_signature = Some(signature);
            }
            assert!(
                player_entity.life >= 0,
                "Dragon retreat must keep the player alive: chronology={chronology:#?}"
            );
            assert_eq!(
                compatibility
                    .shared_spells()
                    .local_player()
                    .enabled_spell_holders[0],
                fireball_holder,
                "Dragon retreat must retain the carried Fireball holder"
            );
            let roots = level_three_dragon_fireball_targets(session)
                .into_iter()
                .filter(|target| target.source_slot == target.root_slot)
                .collect::<Vec<_>>();
            let outside_source_range = roots.iter().all(|root| {
                let dx = i32::from(
                    root.position
                        .x
                        .wrapping_sub(compatibility.state.position.x)
                        .cast_signed(),
                );
                let dy = i32::from(
                    root.position
                        .y
                        .wrapping_sub(compatibility.state.position.y)
                        .cast_signed(),
                );
                crate::legacy_sqrt(
                    dx.wrapping_mul(dx)
                        .wrapping_add(dy.wrapping_mul(dy))
                        .cast_unsigned(),
                ) > crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE + 512
            });
            let dragon_slots = compatibility
                .world_objects()
                .authored_dragons()
                .iter()
                .map(|dragon| dragon.source_entity_index)
                .collect::<BTreeSet<_>>();
            let hostile_owner_slots = dragon_slots
                .iter()
                .copied()
                .chain(level_three_imported_worm_attackers_for_test(compatibility))
                .collect::<BTreeSet<_>>();
            let hostile_projectile =
                compatibility
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .any(|projectile| {
                        projectile.active
                            && projectile.owner_entity_index != player
                            && hostile_owner_slots.contains(&projectile.owner_entity_index)
                    });
            let hostile_impact = compatibility
                .world_objects()
                .model17_spawned_children()
                .iter()
                .any(|impact| {
                    impact.active
                        && impact.source_class == 10
                        && impact.model == 0
                        && impact.parent_entity_id != player
                        && hostile_owner_slots.contains(&impact.parent_entity_id)
                });
            let dragon_still_targets_player =
                compatibility
                    .world_objects()
                    .authored_class5()
                    .iter()
                    .any(|root| {
                        root.active
                            && root.model == 0
                            && root.action == 2
                            // A lethal hit can precede the next source death
                            // visit. Its retained target word is no live aggro.
                            && root.life >= 0
                            && root.word_0x96_150 == player
                    });
            if outside_source_range
                && !dragon_still_targets_player
                && !hostile_projectile
                && !hostile_impact
            {
                chronology.push(level_three_dragon_survival_snapshot_for_test(
                    session,
                    "retreat.clear",
                    public_requests,
                ));
                return;
            }
            let (_, command) = level_three_public_high_speed_retreat_command_for_test(session, None)
                .unwrap_or_else(|| {
                    let compatibility = session.backend().campaign.simulation();
                    panic!(
                        "exact public retreat stencil exposes no safe progressing command: state={:#?} mailbox={:?} at_rest_lookahead={} candidates={:#?} chronology={chronology:#?}",
                        compatibility.state,
                        level_three_player_raw_mailbox_for_test(compatibility),
                        level_three_public_at_rest_retreat_turn_for_test(session, None).is_some(),
                        level_three_public_retreat_candidate_census_for_test(session),
                    )
                });
            step_level_three_public_macro_command(session, command);
        }
        let compatibility = session.backend().campaign.simulation();
        panic!(
            "ordinary retreat did not clear the authored Dragon aggro/transient state: player={:?} life={} yaw={} roll={} roots={:?} projectiles={:?} impacts={:?}",
            compatibility.state.position,
            compatibility.shared_spells().player_entity().life,
            compatibility.state.yaw,
            compatibility.state.roll_accumulator,
            level_three_dragon_fireball_targets(session)
                .into_iter()
                .filter(|target| target.source_slot == target.root_slot)
                .map(|target| (target.source_slot, target.position))
                .collect::<Vec<_>>(),
            compatibility
                .world_objects()
                .fireball_projectiles()
                .iter()
                .map(|projectile| (
                    projectile.source_entity_index,
                    projectile.owner_entity_index,
                    projectile.position,
                    projectile.life,
                ))
                .collect::<Vec<_>>(),
            compatibility
                .world_objects()
                .model17_spawned_children()
                .iter()
                .filter(|impact| impact.source_class == 10 && impact.model == 0)
                .map(|impact| (
                    impact.source_entity_index,
                    impact.parent_entity_id,
                    impact.position,
                    impact.active,
                ))
                .collect::<Vec<_>>(),
        );
    }

    fn level_three_dragon_retreat_bound(initial_separation: u32) -> usize {
        const DRAGON_PURSUIT_SPEED: u32 = 30;
        const PLAYER_OUTWARD_SPEED: u32 = crate::SPEED_LIMIT as u32;
        const PLAYER_ACCELERATION: u32 = crate::SPEED_STEP as u32;
        const REVERSE_BRAKE_TURNS: u32 = PLAYER_OUTWARD_SPEED / PLAYER_ACCELERATION;

        // Five zero-axis braking commands reduce every public-reachable roll
        // accumulator to at most 61 in magnitude.  In the worst opposing case
        // the fixed-heading turn spends three callbacks unwinding it (five
        // angle units backward), then advances 12, 21, 27, 32: 1+2+3+4 angle
        // units.  It is thereafter at least 32, yielding at least four angle
        // units per pass through the `/ 8` yaw update.
        const TURN_RAMP_TURNS: u32 = 7;
        const TURN_RAMP_BACKTRACK: u32 = 5;
        const TURN_RAMP_ANGLE: u32 = 10;
        const MIN_TURN_AFTER_RAMP: u32 = 4;
        const HALF_TURN: u32 = 1_024;
        const TURN_TURNS: u32 = TURN_RAMP_TURNS
            + (HALF_TURN + TURN_RAMP_BACKTRACK - TURN_RAMP_ANGLE).div_ceil(MIN_TURN_AFTER_RAMP);

        // Once aligned, the player reaches 16/32/48/64/80 while the Dragon
        // remains at its authored 30.  Charge the exact acceleration deficit
        // against the later steady 50-unit relative gain.
        const ACCELERATION_DEFICIT: u32 = (PLAYER_OUTWARD_SPEED - PLAYER_ACCELERATION)
            + (PLAYER_OUTWARD_SPEED - 2 * PLAYER_ACCELERATION)
            + (PLAYER_OUTWARD_SPEED - 3 * PLAYER_ACCELERATION)
            + (PLAYER_OUTWARD_SPEED - 4 * PLAYER_ACCELERATION);
        const REVERSE_BRAKING_TRAVEL: u32 = (PLAYER_OUTWARD_SPEED - PLAYER_ACCELERATION)
            + (PLAYER_OUTWARD_SPEED - 2 * PLAYER_ACCELERATION)
            + (PLAYER_OUTWARD_SPEED - 3 * PLAYER_ACCELERATION)
            + (PLAYER_OUTWARD_SPEED - 4 * PLAYER_ACCELERATION);
        const RELATIVE_OUTWARD_SPEED: u32 = PLAYER_OUTWARD_SPEED - DRAGON_PURSUIT_SPEED;
        const HOSTILE_TRANSIENT_TAIL: u32 = 22 + 10 + 1;

        // Recovery routes retain a further two source tiles of clearance.
        // Retreat must reach that same boundary before the BFS may expand.
        let source_range = u32::from(crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE) + 512 + 1;
        let missing_separation = source_range.saturating_sub(initial_separation);
        let turn_loss = DRAGON_PURSUIT_SPEED * (REVERSE_BRAKE_TURNS + TURN_TURNS);
        let closure_turns =
            (missing_separation + turn_loss + REVERSE_BRAKING_TRAVEL + ACCELERATION_DEFICIT)
                .div_ceil(RELATIVE_OUTWARD_SPEED);
        usize::try_from(REVERSE_BRAKE_TURNS + TURN_TURNS + closure_turns + HOSTILE_TRANSIENT_TAIL)
            .expect("source-derived Dragon retreat bound fits usize")
    }

    fn level_three_castle_return_turn_is_safe_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        waypoints: &[crate::Position],
        mut waypoint_index: usize,
        clearance: u32,
    ) -> bool {
        // Preview the selected controller through its braking/turning trap,
        // using the same real callbacks and binding as public flight. One clone,
        // one trajectory: this does not search hypothetical movement states.
        const TURN_AND_ACCELERATION_BOUND: usize = 5 + 7 + (1_024_usize + 5 - 10).div_ceil(4) + 5;
        let mut predicted = session.backend().campaign.clone();
        let holders = predicted
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[0];
        for _ in 0..TURN_AND_ACCELERATION_BOUND {
            let waypoint = waypoints[waypoint_index];
            let final_waypoint = waypoint_index + 1 == waypoints.len();
            let compatibility = predicted.simulation();
            let state = compatibility.state;
            let dx = i32::from(waypoint.x.wrapping_sub(state.position.x).cast_signed());
            let dy = i32::from(waypoint.y.wrapping_sub(state.position.y).cast_signed());
            let distance = crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            );
            let stop = compatibility
                .world_objects()
                .player_castle_shift_aabb_overlap(compatibility.shared_spells().player_entity())
                || (!final_waypoint && distance <= 384);
            let desired = i16::try_from(crate::heading_for_positions(state.position, waypoint))
                .expect("source heading is 11-bit");
            let command = level_three_source_safe_flight_command(state, desired, stop);
            predicted.step_with_tuning(
                campaign_player_command(&command),
                CAMPAIGN_SPEED_INDEX,
                session.backend().flight_binding.tuning(),
            );
            if predicted
                .events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
            {
                return false;
            }
            let after = predicted.simulation();
            let roots = level_three_dragon_fireball_targets_from_economy(after.world_objects())
                .into_iter()
                .filter(|target| target.source_slot == target.root_slot)
                .map(|target| target.position)
                .collect::<Vec<_>>();
            if after.shared_spells().player_entity().life < 0
                || after.shared_spells().local_player().enabled_spell_holders[0] != holders
                || !level_three_position_outside_dragon_clearance_for_test(
                    after.state.position,
                    &roots,
                    clearance,
                )
                || !after.world_objects().castle().is_some_and(|castle| {
                    castle.active
                        && after.world_objects().player_castle_entity_index()
                            == castle.source_entity_index
                        && level_three_castle_healing_footprint_outside_dragon_range_for_test(
                            castle.position,
                            &roots,
                        )
                })
                || after.world_objects().authored_class5().iter().any(|root| {
                    root.active
                        && root.model == 0
                        && root.action == 2
                        && root.word_0x96_150 == after.state.entity_index
                })
            {
                return false;
            }
            if stop && after.state.target_speed == 0 && after.state.actual_speed == 0 {
                if after
                    .world_objects()
                    .player_castle_shift_aabb_overlap(after.shared_spells().player_entity())
                {
                    return true;
                }
                // An intermediate stop is useful only if the next selected
                // leg can depart safely; do not strand the real controller.
                if !final_waypoint {
                    waypoint_index += 1;
                    continue;
                }
                return false;
            }
            if !stop
                && after.state.target_speed == crate::SPEED_LIMIT
                && after.state.actual_speed == crate::SPEED_LIMIT
                && crate::turn_toward(after.state.yaw, desired, 127).unsigned_abs() <= 24
            {
                return true;
            }
        }
        false
    }

    fn level_three_castle_retreat_carrier_census_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        clearance: u32,
    ) -> Vec<String> {
        let before = session.backend().campaign.simulation();
        let center = level_three_source_retreat_roll_for_test(session).unwrap_or(0);
        let stencil = level_three_source_pursuit_roll_stencil_for_test(center);
        let signed_brake = if before.state.target_speed < 0 {
            LongitudinalControl::Accelerate
        } else if before.state.target_speed > 0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Coast
        };
        let actor = |compatibility: &crate::native_world::Mc2Simulation, slot: u16| {
            compatibility
                .entities()
                .get(usize::from(slot))
                .map(|source| {
                    (
                        source.index,
                        source.source_id,
                        compatibility.world_objects().slot_generation(slot),
                        source.active,
                        compatibility.world_objects().map_chains().is_linked(slot),
                        source.drawing_disabled(),
                        (source.class, source.model, source.action),
                        source.life,
                        source.position,
                        source.source_word_96(),
                    )
                })
        };
        [LongitudinalControl::Accelerate, LongitudinalControl::Coast, signed_brake]
            .into_iter()
            .flat_map(|longitudinal| {
                stencil.iter().copied().map(move |roll_axis| (longitudinal, roll_axis))
            })
            .map(|(longitudinal, roll_axis)| {
                let mut predicted = session.backend().campaign.clone();
                let command = GameCommand {
                    longitudinal,
                    roll_axis,
                    ..GameCommand::default()
                };
                let evidence = predicted.step_with_tuning(
                    campaign_player_command(&command),
                    CAMPAIGN_SPEED_INDEX,
                    session.backend().flight_binding.tuning(),
                );
                let after = predicted.simulation();
                let player = before.shared_spells().player_entity().index;
                let before_mailbox = level_three_player_raw_mailbox_for_test(before);
                let after_mailbox = level_three_player_raw_mailbox_for_test(after);
                let event_start = before.world_objects().events().len();
                let damage = after.world_objects().events().get(event_start..).unwrap_or_default()
                    .iter().filter(|event| matches!(event,
                        crate::native_world::EconomyEvent::DamageApplied {
                            target_entity_index, ..
                        } if *target_entity_index == player
                    )).collect::<Vec<_>>();
                let mut attackers = BTreeSet::from([before_mailbox.1, after_mailbox.1]);
                for event in &damage {
                    if let crate::native_world::EconomyEvent::DamageApplied {
                        attacker_entity_index, ..
                    } = event {
                        attackers.insert(*attacker_entity_index);
                    }
                }
                let effects = level_three_effect_records_after_for_test(before.effect_journal(), after.effect_journal());
                let actors = attackers.iter().copied().filter(|slot| *slot != 0)
                    .map(|slot| {
                        let projectiles = [before, after].into_iter().flat_map(|state| {
                            state.world_objects().fireball_projectiles().iter()
                                .filter(move |flyer| flyer.source_entity_index == slot
                                    || flyer.owner_entity_index == slot)
                                .map(move |flyer| (state.world_objects().slot_generation(flyer.source_entity_index), flyer))
                        }).collect::<Vec<_>>();
                        let impacts = [before, after].into_iter().flat_map(|state| {
                            state.world_objects().model17_spawned_children().iter()
                                .filter(move |impact| impact.source_entity_index == slot
                                    || impact.parent_entity_index == slot
                                    || impact.parent_entity_id == slot)
                                .map(move |impact| (state.world_objects().slot_generation(impact.source_entity_index), impact))
                        }).collect::<Vec<_>>();
                        format!("attacker={slot} before={:?} after={:?} terminal_mailbox={} imported_worm={} projectiles={projectiles:?} impacts={impacts:?}",
                            actor(before, slot), actor(after, slot),
                            level_three_terminal_authored_dragon_mailbox_for_test(before, after, slot),
                            level_three_imported_worm_attacker_for_test(before, slot, player))
                    }).collect::<Vec<_>>();
                format!("{longitudinal:?}/{roll_axis}: clearance_before={} clearance_after={} player_raw={:?}->{:?} mailbox={before_mailbox:?}->{after_mailbox:?} authoritative_pos={:?}->{:?} flight_pos={:?}->{:?} damage={damage:?} actors={actors:?} evidence={evidence:?} dispatch={:?} effects={effects:?} pending={:?}->{:?}",
                    level_three_public_retreat_preserves_recovery_clearance_for_test(before, Some(clearance)),
                    level_three_public_retreat_preserves_recovery_clearance_for_test(after, Some(clearance)),
                    actor(before, player), actor(after, player),
                    before.shared_spells().player_entity().position,
                    after.shared_spells().player_entity().position,
                    before.state.position, after.state.position, after.dispatch_events(),
                    (before.session.state.live.player_pending_damage, before.session.state.live.player_pending_attacker),
                    (after.session.state.live.player_pending_damage, after.session.state.live.player_pending_attacker))
            }).collect()
    }

    fn recover_at_real_level_three_castle_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        fireball_holder: u16,
        chronology: &mut Vec<String>,
        public_requests: usize,
    ) {
        retreat_beyond_level_three_dragon_fireballs_for_test(
            session,
            fireball_holder,
            chronology,
            public_requests,
        );
        {
            let compatibility = session.backend().campaign.simulation();
            let castle = compatibility
                .world_objects()
                .castle()
                .expect("public Level 3 Castle remains live before recovery");
            let roots = level_three_dragon_fireball_targets(session)
                .into_iter()
                .filter(|target| target.source_slot == target.root_slot)
                .map(|target| target.position)
                .collect::<Vec<_>>();
            assert!(
                level_three_castle_healing_footprint_outside_dragon_range_for_test(
                    castle.position,
                    &roots,
                ),
                "Dragon recovery requires the pre-cast paired escape to leave the Castle safe"
            );
        }
        let max_life = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .max_life;
        if session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .life
            == max_life
        {
            chronology.push(level_three_dragon_survival_snapshot_for_test(
                session,
                "recovery.already_full",
                public_requests,
            ));
            return;
        }

        chronology.push(level_three_dragon_survival_snapshot_for_test(
            session,
            "recovery.begin",
            public_requests,
        ));
        const ROUTE_CLEARANCE: u32 = crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE + 512;
        if let Some(path) = std::env::var_os("MC_LEVEL3_CASTLE_RECOVERY_CHECKPOINT") {
            let save = Mc2CampaignReplaySave::new(
                false,
                session.definition().as_ref().clone(),
                session.backend().initial_semantic_spell_carry().unwrap(),
                Vec::new(),
                session.backend().replay_operations.clone(),
                &session.backend().snapshot(),
            );
            let bytes = serde_json::to_vec(&save).unwrap();
            // Keep the evidence even if validation reveals an unjournaled
            // prerequisite. This file is usable only after load_replay passes.
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            std::io::Write::write_all(&mut file, &bytes).unwrap();
            let resolver = Mc2RuntimePackageResolver::load([
                Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
                Mc2CampaignInputs::new(descriptor_fixture_path()),
                Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
            ])
            .unwrap();
            let mut restored = crate::game_runtime::GameRuntime::title(66).unwrap();
            let guard = restored.identity().guard();
            resolver
                .load_replay(&mut restored, guard, 66, &bytes)
                .unwrap();
            assert_eq!(
                restored.session().unwrap().backend().snapshot(),
                session.backend().snapshot(),
                "Castle recovery checkpoint must restore exact authoritative receipts",
            );
            eprintln!(
                "verified Castle recovery checkpoint: {}",
                PathBuf::from(path).display()
            );
        }
        let (mut recovery_waypoints, recovery_edges) = level_three_castle_recovery_route_for_test(
            session,
            ROUTE_CLEARANCE,
        )
        .unwrap_or_else(|| {
            let compatibility = session.backend().campaign.simulation();
            panic!(
                "source-resolved Level 3 terrain has no Dragon-safe Castle route: player={:?} castle={:?} roots={:?} clearance={ROUTE_CLEARANCE} chronology={chronology:#?}",
                compatibility.state.position,
                compatibility.world_objects().castle().map(|castle| castle.position),
                level_three_dragon_fireball_targets(session)
                    .into_iter()
                    .filter(|target| target.source_slot == target.root_slot)
                    .map(|target| target.position)
                    .collect::<Vec<_>>(),
            );
        });
        let root_count = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|root| root.active && root.model == 0)
            .count()
            .max(1);
        let recovery_budget = recovery_edges
            .saturating_mul(24)
            .saturating_add(recovery_waypoints.len().saturating_mul(8))
            .saturating_add(256)
            .saturating_add(
                root_count
                    .saturating_mul(level_three_dragon_retreat_bound(0))
                    .saturating_mul(2),
            );
        let mut waypoint_index = 0_usize;
        let mut reached_castle = false;
        let mut prior_life = None;
        for turn in 0..recovery_budget {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            if prior_life != Some(player.life) {
                chronology.push(level_three_dragon_survival_snapshot_for_test(
                    session,
                    &format!("recovery.turn.{turn}"),
                    public_requests,
                ));
                prior_life = Some(player.life);
            }
            assert!(
                player.life >= 0,
                "Castle recovery must keep the player alive: chronology={chronology:#?}"
            );
            assert_eq!(
                compatibility
                    .shared_spells()
                    .local_player()
                    .enabled_spell_holders[0],
                fireball_holder
            );
            assert!(
                compatibility.world_objects().castle().is_some_and(|castle| {
                    castle.active
                        && compatibility.world_objects().player_castle_entity_index()
                            == castle.source_entity_index
                }),
                "public Level 3 Castle remains live for player recovery"
            );
            let castle_overlap = compatibility
                .world_objects()
                .player_castle_shift_aabb_overlap(player);
            let state = compatibility.state;
            if castle_overlap && state.target_speed == 0 && state.actual_speed == 0 {
                reached_castle = true;
                break;
            }

            let roots = level_three_dragon_fireball_targets(session)
                .into_iter()
                .filter(|target| target.source_slot == target.root_slot)
                .map(|target| target.position)
                .collect::<Vec<_>>();
            let castle_position = compatibility
                .world_objects()
                .castle()
                .expect("live Castle was validated above")
                .position;
            let castle_safe = level_three_castle_healing_footprint_outside_dragon_range_for_test(
                castle_position,
                &roots,
            );
            let player_clear = level_three_position_outside_dragon_clearance_for_test(
                state.position,
                &roots,
                ROUTE_CLEARANCE,
            );
            let latched = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .any(|root| {
                    root.active
                        && root.model == 0
                        && root.action == 2
                        && root.word_0x96_150 == state.entity_index
                });
            let route_stays_clear = recovery_waypoints[waypoint_index..].iter().all(|waypoint| {
                level_three_position_outside_dragon_clearance_for_test(
                    *waypoint,
                    &roots,
                    ROUTE_CLEARANCE,
                )
            });
            if !castle_safe || !player_clear || latched {
                panic!(
                    "paired Dragon escape lost its Castle-safe recovery invariant: chronology={chronology:#?}"
                );
            }
            if !route_stays_clear {
                let (waypoints, _) =
                    level_three_castle_recovery_route_for_test(session, ROUTE_CLEARANCE)
                        .expect("moving guardians leave a replanned safe route back to the Castle");
                recovery_waypoints = waypoints;
                waypoint_index = 0;
                continue;
            }
            let waypoint = recovery_waypoints[waypoint_index];
            let dx = i32::from(waypoint.x.wrapping_sub(state.position.x).cast_signed());
            let dy = i32::from(waypoint.y.wrapping_sub(state.position.y).cast_signed());
            let distance = crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            );
            let final_waypoint = waypoint_index + 1 == recovery_waypoints.len();
            if !final_waypoint
                && distance <= 384
                && state.target_speed == 0
                && state.actual_speed == 0
            {
                waypoint_index += 1;
                continue;
            }
            let desired = i16::try_from(crate::heading_for_positions(state.position, waypoint))
                .expect("source heading is 11-bit");
            if !level_three_castle_return_turn_is_safe_for_test(
                session,
                &recovery_waypoints,
                waypoint_index,
                ROUTE_CLEARANCE,
            ) {
                // Spatial clearance alone does not keep an old route safe as
                // guardians move. Try the same current-state planning used by
                // recovery entry, admitting it only through the unchanged full
                // source-executed braking/turning safety preview.
                if let Some((waypoints, _)) =
                    level_three_castle_recovery_route_for_test(session, ROUTE_CLEARANCE)
                    && level_three_castle_return_turn_is_safe_for_test(
                        session,
                        &waypoints,
                        0,
                        ROUTE_CLEARANCE,
                    )
                {
                    let decision = format!(
                        "recovery.temporal_replan: tick={} prior_waypoint_index={waypoint_index} prior_waypoint={waypoint:?} new_waypoint={:?}",
                        session.identity().tick,
                        waypoints.first(),
                    );
                    eprintln!("{decision}");
                    chronology.push(decision);
                    recovery_waypoints = waypoints;
                    waypoint_index = 0;
                    continue;
                }
                // If current-state replanning is also unsafe, retain the
                // existing source-qualified public retreat fallback.
                let (_, command) = level_three_public_high_speed_retreat_command_for_test(
                    session,
                    Some(ROUTE_CLEARANCE),
                )
                .unwrap_or_else(|| {
                    panic!(
                        "unsafe Castle return turn retains a real public retreat command: identity={:?} flow={:?} waypoint_index={waypoint_index} waypoint={waypoint:?} clearance={ROUTE_CLEARANCE} context={} candidates={:#?} carriers={:#?}",
                        session.identity(), session.definition().runtime_flow(),
                        level_three_dragon_survival_snapshot_for_test(session, "recovery.refused", public_requests),
                        level_three_public_retreat_candidate_census_for_test(session),
                        level_three_castle_retreat_carrier_census_for_test(session, ROUTE_CLEARANCE),
                    )
                });
                step_level_three_public_macro_command(session, command);
                let (waypoints, _) =
                    level_three_castle_recovery_route_for_test(session, ROUTE_CLEARANCE)
                        .expect("public retreat leaves a safe replanned Castle return route");
                recovery_waypoints = waypoints;
                waypoint_index = 0;
                continue;
            }
            session
                .step(
                    guard(session),
                    level_three_source_safe_flight_command(
                        state,
                        desired,
                        castle_overlap || (!final_waypoint && distance <= 384),
                    ),
                )
                .unwrap();
        }
        assert!(
            reached_castle,
            "ordinary public flight must return to the live Castle"
        );

        session
            .step(guard(session), GameCommand::default())
            .unwrap();
        let seeded_life = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .life;
        session
            .step(guard(session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let regen = max_life / 250;
        assert_eq!(
            compatibility.shared_spells().player_entity().life,
            seeded_life.wrapping_add(regen).min(max_life),
            "Castle overlap must seed exact max_life/250 upkeep"
        );

        let healing_bound = usize::try_from(max_life / regen).unwrap_or_default() + 2;
        let mut healing_trace = Vec::with_capacity(healing_bound + 1);
        for turn in 0..healing_bound {
            healing_trace.push(level_three_castle_healing_snapshot_for_test(session, turn));
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            if player.life == max_life {
                assert_eq!(
                    compatibility
                        .shared_spells()
                        .local_player()
                        .enabled_spell_holders[0],
                    fireball_holder
                );
                assert_ne!(
                    compatibility
                        .shared_spells()
                        .local_player()
                        .enabled_spell_holders[2],
                    0
                );
                return;
            }
            assert!(
                compatibility
                    .world_objects()
                    .player_castle_shift_aabb_overlap(player),
                "ordinary Castle healing must retain the source shift-AABB overlap"
            );
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        healing_trace.push(level_three_castle_healing_snapshot_for_test(
            session,
            healing_bound,
        ));
        panic!(
            "ordinary Castle upkeep did not restore the player to exact max life: {healing_trace:#?}"
        );
    }
