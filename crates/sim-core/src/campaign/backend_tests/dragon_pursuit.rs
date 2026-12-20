

    type LevelThreePublicPursuitScore = (u32, u32, u32, u32, u32, u32);
    type LevelThreePublicRetreatScore = (std::cmp::Reverse<u32>, u32, u32, u32, u32, u32, u32);

    fn level_three_source_pursuit_roll_from_compatibility_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        desired_root: Option<u16>,
    ) -> Option<i8> {
        let (target, _, _) = level_three_dragon_launch_gap_for_test(compatibility, desired_root)?;
        let desired_heading =
            crate::heading_for_positions(compatibility.state.position, target.position) as i16;
        Some(crate::turn_toward(compatibility.state.yaw, desired_heading, 127) as i8)
    }

    fn level_three_source_pursuit_roll_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
    ) -> Option<i8> {
        level_three_source_pursuit_roll_from_compatibility_for_test(
            session.backend().campaign.simulation(),
            desired_root,
        )
    }

    fn level_three_source_pursuit_roll_stencil_for_test(center: i8) -> Vec<i8> {
        let mut stencil = BTreeSet::new();
        for offset in [0_i16, -16, 16, -32, 32, -64, 64] {
            stencil.insert((i16::from(center) + offset).clamp(-127, 127) as i8);
        }
        stencil.insert(0);
        stencil.insert(-127);
        stencil.insert(127);
        stencil.into_iter().collect()
    }

    fn trace_level_three_public_pursuit_candidate_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
        command: &GameCommand,
        predicted: &crate::campaign::CampaignSession,
        evidence: &[crate::StepEvidence],
    ) {
        if std::env::var_os("MC_DRAGON_PURSUIT_DIAGNOSTIC").is_none() {
            return;
        }
        let before = session.backend().campaign.simulation();
        let after = predicted.simulation();
        eprintln!(
            "Dragon pursuit candidate: tick={} command={command:?} state={:?}->{:?} life={}->{} holders={:?}->{:?} mailbox={:?}->{:?} speed_holder_before={:?} context_event_count={} damage_receipts={:?} attributed_damage={:?} movement={evidence:?} scores={:?}->{:?} unmodified={} errors={:?}",
            session.identity().tick,
            before.state,
            after.state,
            before.shared_spells().player_entity().life,
            after.shared_spells().player_entity().life,
            before.shared_spells().local_player().enabled_spell_holders,
            after.shared_spells().local_player().enabled_spell_holders,
            level_three_player_raw_mailbox_for_test(before),
            level_three_player_raw_mailbox_for_test(after),
            before.context.speed_spell_holder,
            before.context.events.len(),
            after
                .world_objects()
                .events()
                .iter()
                .skip(before.world_objects().events().len())
                .filter(|event| matches!(
                    event,
                    crate::native_world::EconomyEvent::DamageApplied { .. }
                ))
                .take(4)
                .collect::<Vec<_>>(),
            level_three_source_attributed_retreat_damage_for_test(before, after),
            level_three_public_pursuit_score_for_test(before, desired_root, command.roll_axis),
            level_three_public_pursuit_score_for_test(after, desired_root, command.roll_axis),
            level_three_public_macro_state_is_unmodified(after.state),
            predicted
                .events()
                .iter()
                .filter(|event| matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::Error { .. }
                ))
                .collect::<Vec<_>>(),
        );
    }

    fn level_three_public_high_speed_pursuit_candidate_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
        roll_axis: i8,
    ) -> Option<(LevelThreePublicPursuitScore, GameCommand)> {
        let before = session.backend().campaign.simulation();
        let command = GameCommand {
            longitudinal: LongitudinalControl::Accelerate,
            roll_axis,
            ..GameCommand::default()
        };
        let mut predicted = session.backend().campaign.clone();
        let evidence = predicted.step_with_tuning(
            campaign_player_command(&command),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        trace_level_three_public_pursuit_candidate_for_test(
            session,
            desired_root,
            &command,
            &predicted,
            &evidence,
        );
        if predicted
            .events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
        {
            return None;
        }
        let evidence = evidence.into_iter().next()?;
        if matches!(
            evidence.movement_resolution,
            "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
        ) || (evidence.committed.x, evidence.committed.y)
            == (evidence.before.x, evidence.before.y)
        {
            return None;
        }
        let compatibility = predicted.simulation();
        if !level_three_public_macro_state_is_unmodified(compatibility.state)
            || level_three_source_attributed_retreat_damage_for_test(before, compatibility)
                .is_none()
        {
            return None;
        }
        let score =
            level_three_public_pursuit_score_for_test(compatibility, desired_root, roll_axis)?;
        Some((score, command))
    }

    fn level_three_public_pursuit_score_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        desired_root: Option<u16>,
        roll_axis: i8,
    ) -> Option<LevelThreePublicPursuitScore> {
        let (target, distance, gap) =
            level_three_dragon_launch_gap_for_test(compatibility, desired_root)?;
        let speed_deficit = u32::try_from(
            i32::from(crate::SPEED_LIMIT)
                .saturating_sub(i32::from(compatibility.state.actual_speed.max(0))),
        )
        .expect("nonnegative source speed deficit fits u32");
        let desired_heading = i32::from(crate::heading_for_positions(
            compatibility.state.position,
            target.position,
        ));
        let heading_error = u32::from(
            crate::angle_distance(i32::from(compatibility.state.yaw), desired_heading)
                .unsigned_abs(),
        );
        Some((
            gap,
            speed_deficit,
            distance,
            heading_error,
            u32::from(compatibility.state.roll_accumulator.unsigned_abs()),
            u32::from(roll_axis.unsigned_abs()),
        ))
    }

    fn level_three_public_pursuit_fallback_candidate_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
        longitudinal: LongitudinalControl,
        roll_axis: i8,
    ) -> Option<(LevelThreePublicPursuitScore, GameCommand)> {
        let before = session.backend().campaign.simulation();
        let before_state = before.state;
        let before_holders = before.shared_spells().local_player().enabled_spell_holders;
        let before_distance = level_three_dragon_launch_gap_for_test(before, desired_root)?.1;
        let command = GameCommand {
            longitudinal,
            roll_axis,
            ..GameCommand::default()
        };
        let mut predicted = session.backend().campaign.clone();
        let evidence = predicted.step_with_tuning(
            campaign_player_command(&command),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        trace_level_three_public_pursuit_candidate_for_test(
            session,
            desired_root,
            &command,
            &predicted,
            &evidence,
        );
        if predicted
            .events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
        {
            return None;
        }
        let evidence = evidence.into_iter().next()?;
        if matches!(
            evidence.movement_resolution,
            "skipped" | "recovered-after-reject"
        ) {
            return None;
        }
        let after = predicted.simulation();
        if !level_three_public_macro_state_is_unmodified(after.state)
            || level_three_source_attributed_retreat_damage_for_test(before, after).is_none()
            || after.shared_spells().local_player().enabled_spell_holders != before_holders
        {
            return None;
        }
        let progressed_xy =
            (evidence.committed.x, evidence.committed.y) != (evidence.before.x, evidence.before.y);
        let did_not_cross_target = (before_state.target_speed >= 0
            && after.state.target_speed >= 0)
            || (before_state.target_speed <= 0 && after.state.target_speed <= 0);
        let did_not_cross_actual = (before_state.actual_speed >= 0
            && after.state.actual_speed >= 0)
            || (before_state.actual_speed <= 0 && after.state.actual_speed <= 0);
        let reduced_speed_toward_zero = did_not_cross_target
            && did_not_cross_actual
            && after.state.target_speed.unsigned_abs() <= before_state.target_speed.unsigned_abs()
            && after.state.actual_speed.unsigned_abs() <= before_state.actual_speed.unsigned_abs()
            && (after.state.target_speed.unsigned_abs() < before_state.target_speed.unsigned_abs()
                || after.state.actual_speed.unsigned_abs()
                    < before_state.actual_speed.unsigned_abs());
        let score = level_three_public_pursuit_score_for_test(after, desired_root, roll_axis)?;
        if progressed_xy {
            if score.2 >= before_distance
                || matches!(
                    evidence.movement_resolution,
                    "rejected" | "rejected-and-stopped"
                )
            {
                return None;
            }
        } else if !reduced_speed_toward_zero {
            return None;
        }
        Some((score, command))
    }

    fn level_three_public_at_rest_pursuit_turn_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
    ) -> Option<(LevelThreePublicPursuitScore, GameCommand)> {
        const SOURCE_HALF_TURN_BOUND: usize = 7 + (1_024_usize + 5 - 10).div_ceil(4);

        let before = session.backend().campaign.simulation();
        if (before.state.target_speed, before.state.actual_speed) != (0, 0) {
            return None;
        }
        let initial_distance = level_three_dragon_launch_gap_for_test(before, desired_root)?.1;
        let initial_life = before.shared_spells().player_entity().life;
        let initial_holders = before.shared_spells().local_player().enabled_spell_holders;
        let center =
            level_three_source_pursuit_roll_from_compatibility_for_test(before, desired_root)?;
        let mut sequences = level_three_source_pursuit_roll_stencil_for_test(center)
            .into_iter()
            .flat_map(|initial_roll| {
                [false, true].into_iter().map(move |feedback| {
                    (initial_roll, feedback, session.backend().campaign.clone())
                })
            })
            .collect::<Vec<_>>();
        for prefix in 1..=SOURCE_HALF_TURN_BOUND {
            let mut survivors = Vec::new();
            let mut successes = Vec::new();
            for (initial_roll, feedback, mut turn_campaign) in sequences {
                let turn = turn_campaign.simulation();
                let roll_axis = if prefix == 1 || !feedback {
                    initial_roll
                } else {
                    let Some(roll) = level_three_source_pursuit_roll_from_compatibility_for_test(
                        turn,
                        desired_root,
                    ) else {
                        continue;
                    };
                    roll
                };
                let turn_command = GameCommand {
                    longitudinal: LongitudinalControl::Coast,
                    roll_axis,
                    ..GameCommand::default()
                };
                let turn_evidence = turn_campaign.step_with_tuning(
                    campaign_player_command(&turn_command),
                    CAMPAIGN_SPEED_INDEX,
                    session.backend().flight_binding.tuning(),
                );
                if turn_campaign.events().iter().any(|event| {
                    matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                }) {
                    continue;
                }
                let Some(turn_evidence) = turn_evidence.into_iter().next() else {
                    continue;
                };
                if matches!(
                    turn_evidence.movement_resolution,
                    "skipped" | "recovered-after-reject"
                ) {
                    continue;
                }
                let turn = turn_campaign.simulation();
                if !level_three_public_macro_state_is_unmodified(turn.state)
                    || turn.shared_spells().player_entity().life < initial_life
                    || turn.shared_spells().local_player().enabled_spell_holders != initial_holders
                {
                    continue;
                }
                let Some(accelerate_center) =
                    level_three_source_pursuit_roll_from_compatibility_for_test(turn, desired_root)
                else {
                    continue;
                };
                for accelerate_roll in
                    level_three_source_pursuit_roll_stencil_for_test(accelerate_center)
                {
                    let accelerate_command = GameCommand {
                        longitudinal: LongitudinalControl::Accelerate,
                        roll_axis: accelerate_roll,
                        ..GameCommand::default()
                    };
                    let mut accelerated_campaign = turn_campaign.clone();
                    let accelerated_evidence = accelerated_campaign.step_with_tuning(
                        campaign_player_command(&accelerate_command),
                        CAMPAIGN_SPEED_INDEX,
                        session.backend().flight_binding.tuning(),
                    );
                    if accelerated_campaign.events().iter().any(|event| {
                        matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                    }) {
                        continue;
                    }
                    let Some(accelerated_evidence) = accelerated_evidence.into_iter().next() else {
                        continue;
                    };
                    if matches!(
                        accelerated_evidence.movement_resolution,
                        "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                    ) || (
                        accelerated_evidence.committed.x,
                        accelerated_evidence.committed.y,
                    ) == (accelerated_evidence.before.x, accelerated_evidence.before.y)
                    {
                        continue;
                    }
                    let accelerated = accelerated_campaign.simulation();
                    if !level_three_public_macro_state_is_unmodified(accelerated.state)
                        || accelerated.shared_spells().player_entity().life < initial_life
                        || accelerated
                            .shared_spells()
                            .local_player()
                            .enabled_spell_holders
                            != initial_holders
                    {
                        continue;
                    }
                    let Some(score) = level_three_public_pursuit_score_for_test(
                        accelerated,
                        desired_root,
                        accelerate_roll,
                    ) else {
                        continue;
                    };
                    if score.2 < initial_distance {
                        successes.push((score, initial_roll, feedback));
                    }
                }
                survivors.push((initial_roll, feedback, turn_campaign));
            }
            if let Some((score, initial_roll, _)) = successes
                .into_iter()
                .min_by_key(|(score, initial_roll, feedback)| (*score, *initial_roll, *feedback))
            {
                return Some((
                    score,
                    GameCommand {
                        longitudinal: LongitudinalControl::Coast,
                        roll_axis: initial_roll,
                        ..GameCommand::default()
                    },
                ));
            }
            if survivors.is_empty() {
                return None;
            }
            sequences = survivors;
        }
        None
    }

    fn level_three_public_source_safe_pursuit_command_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
    ) -> Option<(LevelThreePublicPursuitScore, GameCommand)> {
        let before = session.backend().campaign.simulation();
        let (target, _, _) = level_three_dragon_launch_gap_for_test(before, desired_root)?;
        let state = before.state;
        let desired = i16::try_from(crate::heading_for_positions(
            state.position,
            target.position,
        ))
        .expect("source heading is 11-bit");
        let mut command = level_three_source_safe_flight_command(state, desired, false);
        // The existing terrain controller uses negative pitch to climb. A
        // distant body above the current carpet may require altitude before
        // its next safe translation can reduce the horizontal launch gap.
        if target.position.z > state.position.z {
            command.pitch_axis = -127;
        }
        let mut predicted = session.backend().campaign.clone();
        let evidence = predicted.step_with_tuning(
            campaign_player_command(&command),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        if std::env::var_os("MC_DRAGON_PURSUIT_DIAGNOSTIC").is_some() {
            let after = predicted.simulation();
            let same_target_sign = (state.target_speed >= 0 && after.state.target_speed >= 0)
                || (state.target_speed <= 0 && after.state.target_speed <= 0);
            let same_actual_sign = (state.actual_speed >= 0 && after.state.actual_speed >= 0)
                || (state.actual_speed <= 0 && after.state.actual_speed <= 0);
            let braking = same_target_sign
                && same_actual_sign
                && after.state.target_speed.unsigned_abs() <= state.target_speed.unsigned_abs()
                && after.state.actual_speed.unsigned_abs() <= state.actual_speed.unsigned_abs()
                && (after.state.target_speed.unsigned_abs() < state.target_speed.unsigned_abs()
                    || after.state.actual_speed.unsigned_abs() < state.actual_speed.unsigned_abs());
            let heading_improved =
                crate::angle_distance(i32::from(after.state.yaw), i32::from(desired))
                    .unsigned_abs()
                    < crate::angle_distance(i32::from(state.yaw), i32::from(desired))
                        .unsigned_abs();
            let climbing = command.pitch_axis < 0
                && after.state.position.z > state.position.z
                && i32::from(target.position.z).abs_diff(i32::from(after.state.position.z))
                    < i32::from(target.position.z).abs_diff(i32::from(state.position.z));
            let before_score =
                level_three_public_pursuit_score_for_test(before, desired_root, command.roll_axis);
            let after_score =
                level_three_public_pursuit_score_for_test(after, desired_root, command.roll_axis);
            eprintln!(
                "Dragon selected fallback diagnostic: tick={} target={target:?} desired={desired} command={command:?} before_state={state:#?} before_life={} before_holders={:?} movement={:?} after_state={:#?} after_life={} after_holders={:?} dispatch_errors={:?} unmodified={} braking={braking} heading_improved={heading_improved} climbing={climbing} scores={before_score:?}->{after_score:?}",
                session.identity().tick,
                before.shared_spells().player_entity().life,
                before.shared_spells().local_player().enabled_spell_holders,
                evidence
                    .first()
                    .map(|evidence| evidence.movement_resolution),
                after.state,
                after.shared_spells().player_entity().life,
                after.shared_spells().local_player().enabled_spell_holders,
                predicted
                    .events()
                    .iter()
                    .filter(|event| matches!(
                        event,
                        crate::native_world::Mc2DispatchEvent::Error { .. }
                    ))
                    .collect::<Vec<_>>(),
                level_three_public_macro_state_is_unmodified(after.state),
            );
        }
        if predicted
            .events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
        {
            return None;
        }
        let evidence = evidence.into_iter().next()?;
        if matches!(
            evidence.movement_resolution,
            "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
        ) {
            return None;
        }
        let after = predicted.simulation();
        if !level_three_public_macro_state_is_unmodified(after.state)
            || level_three_source_attributed_retreat_damage_for_test(before, after).is_none()
            || after.shared_spells().local_player().enabled_spell_holders
                != before.shared_spells().local_player().enabled_spell_holders
        {
            return None;
        }
        let same_speed_sign = (state.target_speed >= 0 && after.state.target_speed >= 0)
            || (state.target_speed <= 0 && after.state.target_speed <= 0);
        let same_actual_sign = (state.actual_speed >= 0 && after.state.actual_speed >= 0)
            || (state.actual_speed <= 0 && after.state.actual_speed <= 0);
        let braking = same_speed_sign
            && same_actual_sign
            && after.state.target_speed.unsigned_abs() <= state.target_speed.unsigned_abs()
            && after.state.actual_speed.unsigned_abs() <= state.actual_speed.unsigned_abs()
            && (after.state.target_speed.unsigned_abs() < state.target_speed.unsigned_abs()
                || after.state.actual_speed.unsigned_abs() < state.actual_speed.unsigned_abs());
        let heading_improved =
            crate::angle_distance(i32::from(after.state.yaw), i32::from(desired)).unsigned_abs()
                < crate::angle_distance(i32::from(state.yaw), i32::from(desired)).unsigned_abs();
        let climbing = command.pitch_axis < 0
            && after.state.position.z > state.position.z
            && i32::from(target.position.z).abs_diff(i32::from(after.state.position.z))
                < i32::from(target.position.z).abs_diff(i32::from(state.position.z));
        let before_score =
            level_three_public_pursuit_score_for_test(before, desired_root, command.roll_axis)?;
        let score =
            level_three_public_pursuit_score_for_test(after, desired_root, command.roll_axis)?;
        if !braking && !heading_improved && !climbing && score.0 >= before_score.0 {
            return None;
        }
        Some((score, command))
    }

    fn level_three_public_high_speed_pursuit_command_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
    ) -> Option<(LevelThreePublicPursuitScore, GameCommand)> {
        let center = level_three_source_pursuit_roll_for_test(session, desired_root)?;
        let stencil = level_three_source_pursuit_roll_stencil_for_test(center);
        if let Some(accelerating) = stencil
            .iter()
            .copied()
            .filter_map(|roll_axis| {
                level_three_public_high_speed_pursuit_candidate_for_test(
                    session,
                    desired_root,
                    roll_axis,
                )
            })
            .min_by_key(|(score, _)| *score)
        {
            return Some(accelerating);
        }
        let state = session.backend().campaign.simulation().state;
        let signed_brake = if state.target_speed < 0 {
            LongitudinalControl::Accelerate
        } else if state.target_speed > 0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Coast
        };
        let fallback = [LongitudinalControl::Coast, signed_brake]
            .into_iter()
            .flat_map(|longitudinal| {
                stencil
                    .iter()
                    .copied()
                    .map(move |roll_axis| (longitudinal, roll_axis))
            })
            .filter_map(|(longitudinal, roll_axis)| {
                level_three_public_pursuit_fallback_candidate_for_test(
                    session,
                    desired_root,
                    longitudinal,
                    roll_axis,
                )
            })
            .min_by_key(|(score, _)| *score);
        fallback
            .or_else(|| level_three_public_at_rest_pursuit_turn_for_test(session, desired_root))
            .or_else(|| {
                level_three_public_source_safe_pursuit_command_for_test(session, desired_root)
            })
    }
