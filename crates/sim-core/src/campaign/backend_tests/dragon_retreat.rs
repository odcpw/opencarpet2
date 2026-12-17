

    fn level_three_dragon_retreat_state_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
    ) -> Option<(u32, u32, u32)> {
        let player = compatibility.shared_spells().player_entity();
        let roots = level_three_dragon_fireball_targets_from_economy(compatibility.world_objects())
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .collect::<Vec<_>>();
        let minimum_root_distance = roots
            .iter()
            .map(|root| {
                let dx = i32::from(
                    root.position
                        .x
                        .wrapping_sub(player.position.x)
                        .cast_signed(),
                );
                let dy = i32::from(
                    root.position
                        .y
                        .wrapping_sub(player.position.y)
                        .cast_signed(),
                );
                crate::legacy_sqrt(
                    dx.wrapping_mul(dx)
                        .wrapping_add(dy.wrapping_mul(dy))
                        .cast_unsigned(),
                )
            })
            .min()?;
        let dragon_slots = roots
            .iter()
            .map(|root| root.source_slot)
            .collect::<BTreeSet<_>>();
        let hostile_owner_slots = dragon_slots
            .iter()
            .copied()
            .chain(level_three_imported_worm_attackers_for_test(compatibility))
            .collect::<BTreeSet<_>>();
        let player_latches = compatibility
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|root| {
                root.active
                    && root.model == 0
                    && root.action == 2
                    && root.word_0x96_150 == player.index
            })
            .count() as u32;
        let hostile_projectiles = compatibility
            .world_objects()
            .fireball_projectiles()
            .iter()
            .filter(|projectile| {
                projectile.active
                    && projectile.owner_entity_index != player.index
                    && hostile_owner_slots.contains(&projectile.owner_entity_index)
            })
            .count();
        let hostile_impacts = compatibility
            .world_objects()
            .model17_spawned_children()
            .iter()
            .filter(|impact| {
                impact.active
                    && impact.source_class == 10
                    && impact.model == 0
                    && impact.parent_entity_id != player.index
                    && hostile_owner_slots.contains(&impact.parent_entity_id)
            })
            .count();
        Some((
            minimum_root_distance,
            player_latches,
            u32::try_from(hostile_projectiles + hostile_impacts)
                .expect("bounded Dragon transient census fits u32"),
        ))
    }

    fn level_three_public_retreat_score_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        attributed_damage: u32,
        roll_axis: i8,
    ) -> Option<LevelThreePublicRetreatScore> {
        let (minimum_root_distance, player_latches, hostile_transients) =
            level_three_dragon_retreat_state_for_test(compatibility)?;
        let speed_deficit = u32::try_from(
            i32::from(crate::SPEED_LIMIT)
                .saturating_sub(i32::from(compatibility.state.actual_speed.max(0))),
        )
        .expect("nonnegative source speed deficit fits u32");
        Some((
            std::cmp::Reverse(minimum_root_distance),
            attributed_damage,
            player_latches,
            hostile_transients,
            speed_deficit,
            u32::from(compatibility.state.roll_accumulator.unsigned_abs()),
            u32::from(roll_axis.unsigned_abs()),
        ))
    }

    fn level_three_source_retreat_roll_from_compatibility_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
    ) -> Option<i8> {
        let player = compatibility.state.position;
        let nearest_root =
            level_three_dragon_fireball_targets_from_economy(compatibility.world_objects())
                .into_iter()
                .filter(|target| target.source_slot == target.root_slot)
                .min_by_key(|root| {
                    let dx = i64::from(i32::from(
                        root.position.x.wrapping_sub(player.x).cast_signed(),
                    ));
                    let dy = i64::from(i32::from(
                        root.position.y.wrapping_sub(player.y).cast_signed(),
                    ));
                    dx * dx + dy * dy
                })?;
        let desired_heading = crate::heading_for_positions(nearest_root.position, player) as i16;
        Some(crate::turn_toward(compatibility.state.yaw, desired_heading, 127) as i8)
    }

    fn level_three_source_retreat_roll_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Option<i8> {
        level_three_source_retreat_roll_from_compatibility_for_test(
            session.backend().campaign.simulation(),
        )
    }

    fn level_three_terminal_authored_dragon_mailbox_for_test(
        before: &crate::native_world::Mc2Simulation,
        after: &crate::native_world::Mc2Simulation,
        attacker: u16,
    ) -> bool {
        // A source-arrived player mailbox survives its producer's pre-kill.
        // Bind to the current authored guardian root and unchanged NewEvent
        // generation, not its numeric slot or an assumed imported generation.
        let player = before.shared_spells().player_entity().index;
        if after.shared_spells().player_entity().index != player
            || level_three_player_raw_mailbox_for_test(before) != (500, attacker)
            || level_three_player_raw_mailbox_for_test(after).1 != 0
            || before.world_objects().slot_generation(attacker)
                != after.world_objects().slot_generation(attacker)
        {
            return false;
        }
        let root = before.world_objects().authored_class5().iter().find(|root| {
            root.source_entity_index == attacker
                && matches!(root.authored_index, 141 | 142)
                && root.model == 0
                && root.active
                && root.life < 0
                && root.action == 5
        });
        root.is_some_and(|root| {
            after.world_objects().authored_class5().iter().any(|current| {
                current.source_entity_index == attacker
                    && current.authored_index == root.authored_index
                    && current.model == 0
                    && current.life < 0
                    && current.action == 5
            })
        }) && before
            .world_objects()
            .authored_dragons()
            .iter()
            .any(|root| root.source_entity_index == attacker)
    }

    fn level_three_source_attributed_retreat_damage_for_test(
        before: &crate::native_world::Mc2Simulation,
        after: &crate::native_world::Mc2Simulation,
    ) -> Option<u32> {
        let before_life = before.shared_spells().player_entity().life;
        let before_holders = before.shared_spells().local_player().enabled_spell_holders;
        if after.shared_spells().player_entity().life <= 0
            || after.shared_spells().local_player().enabled_spell_holders != before_holders
        {
            return None;
        }
        let roots = level_three_dragon_fireball_targets_from_economy(before.world_objects())
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .map(|root| root.source_slot)
            .collect::<BTreeSet<_>>();
        let has_live_chain = |attacker: u16| {
            before
                .world_objects()
                .fireball_projectiles()
                .iter()
                .any(|projectile| projectile.active && projectile.owner_entity_index == attacker)
                || before
                    .world_objects()
                    .model17_spawned_children()
                    .iter()
                    .any(|impact| {
                        impact.active
                            && impact.source_class == 10
                            && impact.model == 0
                            && impact.parent_entity_id == attacker
                    })
        };
        let generation_qualified_projectiles = [before, after]
            .into_iter()
            .flat_map(|compatibility| {
                compatibility
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .map(move |projectile| {
                        (
                            projectile.source_entity_index,
                            compatibility
                                .world_objects()
                                .slot_generation(projectile.source_entity_index),
                            projectile.owner_entity_index,
                        )
                    })
            })
            .collect::<BTreeSet<_>>();
        let dispatched_impacts = after
            .dispatch_events()
            .iter()
            .filter_map(|event| match event {
                crate::native_world::Mc2DispatchEvent::DynamicArena {
                    source_slot,
                    kind: crate::native_world::ArenaObjectKind::Model17SpawnedChild,
                    ..
                } => Some(*source_slot),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let generation_qualified_impacts = after
            .world_objects()
            .model17_spawned_children()
            .iter()
            .filter(|impact| {
                impact.source_class == 10
                    && impact.model == 0
                    && dispatched_impacts.contains(&impact.source_entity_index)
            })
            .map(|impact| {
                (
                    impact.source_entity_index,
                    after.world_objects().slot_generation(impact.source_entity_index),
                    impact.parent_entity_index,
                    impact.parent_entity_id,
                )
            })
            .collect::<BTreeSet<_>>();
        let player = after.shared_spells().player_entity().index;
        let event_start = before.world_objects().events().len();
        let new_effects = level_three_effect_records_after_for_test(
            before.effect_journal(),
            after.effect_journal(),
        )?;
        let player_damage_events = after.world_objects().events()[event_start..]
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    crate::native_world::EconomyEvent::DamageApplied {
                        target_entity_index,
                        damage: 500,
                        lethal: false,
                        ..
                    } if *target_entity_index == player
                )
            })
            .count();
        let competing_hostile_impacts = [before, after]
            .into_iter()
            .flat_map(|compatibility| compatibility.world_objects().model17_spawned_children())
            .filter(|impact| {
                impact.active
                    && impact.source_class == 10
                    && impact.model == 0
                    && roots.contains(&impact.parent_entity_id)
            })
            .map(|impact| impact.source_entity_index)
            .collect::<BTreeSet<_>>();
        let mut attributed_damage = 0_u32;
        for event in &after.world_objects().events()[event_start..] {
            if let crate::native_world::EconomyEvent::DamageApplied {
                target_entity_index,
                attacker_entity_index,
                damage,
                lethal,
            } = event
                && *target_entity_index == player
            {
                let direct_root =
                    roots.contains(attacker_entity_index) && has_live_chain(*attacker_entity_index);
                let terminal_root_mailbox = level_three_terminal_authored_dragon_mailbox_for_test(
                    before,
                    after,
                    *attacker_entity_index,
                );
                let imported_worm = level_three_imported_worm_attacker_for_test(
                    before,
                    *attacker_entity_index,
                    player,
                );
                let impact_root = level_three_generation_qualified_dragon_impact_root_for_test(
                    *attacker_entity_index,
                    &roots,
                    &generation_qualified_impacts,
                    &generation_qualified_projectiles,
                );
                let transient_impact = {
                    let candidates = before
                        .world_objects()
                        .fireball_projectiles()
                        .iter()
                        .filter(|projectile| {
                            projectile.active
                                && roots.contains(&projectile.owner_entity_index)
                                && projectile.target_source_entity_index == player
                        })
                        .collect::<Vec<_>>();
                    let parent_terminal = candidates.first().is_some_and(|projectile| {
                        !after
                            .world_objects()
                            .fireball_projectiles()
                            .iter()
                            .any(|current| {
                                current.active
                                    && current.source_entity_index == projectile.source_entity_index
                                    && after.world_objects().slot_generation(current.source_entity_index)
                                        == before
                                            .world_objects()
                                            .slot_generation(projectile.source_entity_index)
                            })
                    });
                    let impact_dispatches = after
                        .dispatch_events()
                        .iter()
                        .filter(|receipt| {
                            matches!(
                                receipt,
                                crate::native_world::Mc2DispatchEvent::DynamicArena {
                                    source_slot,
                                    kind: crate::native_world::ArenaObjectKind::Model17SpawnedChild,
                                    ..
                                } if source_slot == attacker_entity_index
                            )
                        })
                        .count();
                    let impact_sounds = new_effects
                        .iter()
                        .filter(|receipt| {
                            matches!(
                                receipt.effect,
                                crate::campaign::journal::CampaignEffect::Flight(
                                    FlightEvent::PrepareSound {
                                        audio_site: crate::MissionAudioSite::FireballImpact,
                                        entity_index,
                                        sound_id: 3,
                                        ..
                                    }
                                ) if entity_index == *attacker_entity_index
                            )
                        })
                        .count();
                    level_three_unique_transient_dragon_impact_for_test(
                        candidates.len(),
                        parent_terminal,
                        impact_dispatches,
                        impact_sounds,
                        player_damage_events,
                        competing_hostile_impacts
                            .iter()
                            .filter(|slot| **slot != *attacker_entity_index)
                            .count(),
                        before.world_objects().slot_generation(*attacker_entity_index),
                        after.world_objects().slot_generation(*attacker_entity_index),
                    )
                };
                if *lethal
                    || *damage != 500
                    || (!direct_root
                        && !terminal_root_mailbox
                        && impact_root.is_none()
                        && !transient_impact
                        && !imported_worm)
                {
                    return None;
                }
                attributed_damage = attributed_damage.saturating_add(500);
            }
        }
        if after.shared_spells().player_entity().life < before_life && attributed_damage == 0 {
            return None;
        }
        Some(attributed_damage)
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct LevelThreeImportedWormAttackerState {
        slot: u16,
        source_id: u16,
        generation: u32,
        active: bool,
        map_linked: bool,
        drawing_disabled: bool,
        class: u8,
        model: u8,
        action: u8,
        life: i32,
        target: u16,
    }

    fn level_three_source_imported_worm_attacker_for_test(
        state: LevelThreeImportedWormAttackerState,
        attacker: u16,
        player: u16,
    ) -> bool {
        state.slot == attacker
            && state.source_id == attacker
            && state.generation == 0
            && state.active
            && state.map_linked
            && !state.drawing_disabled
            && state.class == 5
            && state.model == 3
            && state.action == 26
            && state.life >= 0
            && state.target == player
    }

    fn level_three_imported_worm_attacker_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        attacker: u16,
        player: u16,
    ) -> bool {
        let economy = compatibility.world_objects();
        compatibility
            .entities()
            .get(usize::from(attacker))
            .is_some_and(|source| {
                level_three_source_imported_worm_attacker_for_test(
                    LevelThreeImportedWormAttackerState {
                        slot: source.index,
                        source_id: source.source_id,
                        generation: economy.slot_generation(attacker),
                        active: source.active,
                        map_linked: economy.map_chains().is_linked(attacker),
                        drawing_disabled: source.drawing_disabled(),
                        class: source.class,
                        model: source.model,
                        action: source.action,
                        life: source.life,
                        target: source.source_word_96(),
                    },
                    attacker,
                    player,
                )
            })
    }

    fn level_three_imported_worm_attackers_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
    ) -> BTreeSet<u16> {
        let player = compatibility.shared_spells().player_entity().index;
        compatibility
            .entities()
            .iter()
            .filter_map(|source| {
                level_three_imported_worm_attacker_for_test(compatibility, source.index, player)
                    .then_some(source.index)
            })
            .collect()
    }

    fn level_three_effect_records_after_for_test(
        before: &crate::campaign::journal::EffectJournal,
        after: &crate::campaign::journal::EffectJournal,
    ) -> Option<Vec<crate::campaign::journal::EffectRecord>> {
        const PAGE_CAPACITY: usize = 64;

        // A mature campaign journal normally sits at its retained-record cap,
        // so a vector-length slice cannot identify records appended by one
        // candidate step. Page from the generation-bound sequence cursor
        // instead, exhausting exactly the observed number of pending pages.
        let generation = 0;
        let mut cursor = before.cursor(generation);
        let head = after.cursor(generation).next_sequence;
        let pending = usize::try_from(head.checked_sub(cursor.next_sequence)?).ok()?;
        let page_count = pending.div_ceil(PAGE_CAPACITY);
        let mut records = Vec::with_capacity(pending);
        for _ in 0..page_count {
            let page = after.page(generation, cursor, PAGE_CAPACITY).ok()?;
            if page.next_cursor == cursor {
                return None;
            }
            records.extend(page.records);
            cursor = page.next_cursor;
        }
        (cursor.next_sequence == head).then_some(records)
    }

    fn level_three_generation_qualified_dragon_impact_root_for_test(
        attacker: u16,
        live_roots: &BTreeSet<u16>,
        impacts: &BTreeSet<(u16, u32, u16, u16)>,
        projectiles: &BTreeSet<(u16, u32, u16)>,
    ) -> Option<u16> {
        impacts
            .iter()
            .filter(|(impact_slot, _, _, _)| *impact_slot == attacker)
            .find_map(|(_, _, parent_slot, parent_root)| {
                live_roots
                    .contains(parent_root)
                    .then_some(*parent_root)
                    .filter(|root| {
                        projectiles.iter().any(|(projectile_slot, _, owner)| {
                            projectile_slot == parent_slot && owner == root
                        })
                    })
            })
    }

    fn level_three_unique_transient_dragon_impact_for_test(
        parent_candidates: usize,
        parent_terminal: bool,
        impact_dispatches: usize,
        impact_sounds: usize,
        player_damage_events: usize,
        competing_hostile_impacts: usize,
        attacker_generation_before: u32,
        attacker_generation_after: u32,
    ) -> bool {
        parent_candidates == 1
            && parent_terminal
            && impact_dispatches == 1
            && impact_sounds == 1
            && player_damage_events == 1
            && competing_hostile_impacts == 0
            && attacker_generation_after != attacker_generation_before
    }

    fn level_three_public_retreat_preserves_recovery_clearance_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        recovery_clearance: Option<u32>,
    ) -> bool {
        let Some(clearance) = recovery_clearance else {
            return true;
        };
        let roots = level_three_dragon_fireball_targets_from_economy(compatibility.world_objects())
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .map(|target| target.position)
            .collect::<Vec<_>>();
        level_three_position_outside_dragon_clearance_for_test(
            compatibility.state.position,
            &roots,
            clearance,
        ) && compatibility.world_objects().castle().is_some_and(|castle| {
            castle.active
                && compatibility.world_objects().player_castle_entity_index()
                    == castle.source_entity_index
                && level_three_castle_healing_footprint_outside_dragon_range_for_test(
                    castle.position,
                    &roots,
                )
        }) && !compatibility
            .world_objects()
            .authored_class5()
            .iter()
            .any(|root| {
                root.active
                    && root.model == 0
                    && root.action == 2
                    && root.word_0x96_150 == compatibility.state.entity_index
            })
    }

    fn level_three_public_high_speed_retreat_candidate_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        longitudinal: LongitudinalControl,
        roll_axis: i8,
        allow_braking_nonprogress: bool,
        recovery_clearance: Option<u32>,
    ) -> Option<(LevelThreePublicRetreatScore, GameCommand)> {
        let before = session.backend().campaign.simulation();
        let before_state = before.state;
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
        let compatibility = predicted.simulation();
        if !level_three_public_retreat_preserves_recovery_clearance_for_test(
            compatibility,
            recovery_clearance,
        ) {
            return None;
        }
        let progressed_xy =
            (evidence.committed.x, evidence.committed.y) != (evidence.before.x, evidence.before.y);
        let reduced_speed_toward_zero = {
            let did_not_cross_target = (before_state.target_speed >= 0
                && compatibility.state.target_speed >= 0)
                || (before_state.target_speed <= 0 && compatibility.state.target_speed <= 0);
            let did_not_cross_actual = (before_state.actual_speed >= 0
                && compatibility.state.actual_speed >= 0)
                || (before_state.actual_speed <= 0 && compatibility.state.actual_speed <= 0);
            let target_reduced = compatibility.state.target_speed.unsigned_abs()
                <= before_state.target_speed.unsigned_abs();
            let actual_reduced = compatibility.state.actual_speed.unsigned_abs()
                <= before_state.actual_speed.unsigned_abs();
            did_not_cross_target
                && did_not_cross_actual
                && target_reduced
                && actual_reduced
                && (compatibility.state.target_speed.unsigned_abs()
                    < before_state.target_speed.unsigned_abs()
                    || compatibility.state.actual_speed.unsigned_abs()
                        < before_state.actual_speed.unsigned_abs())
        };
        if !progressed_xy && !(allow_braking_nonprogress && reduced_speed_toward_zero) {
            return None;
        }
        if !allow_braking_nonprogress
            && matches!(
                evidence.movement_resolution,
                "rejected" | "rejected-and-stopped"
            )
        {
            return None;
        }
        if !level_three_public_macro_state_is_unmodified(compatibility.state) {
            return None;
        }
        let attributed_damage =
            level_three_source_attributed_retreat_damage_for_test(before, compatibility)?;
        Some((
            level_three_public_retreat_score_for_test(compatibility, attributed_damage, roll_axis)?,
            command,
        ))
    }

    fn level_three_player_raw_mailbox_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
    ) -> (i32, u16) {
        let player = compatibility.shared_spells().player_entity().index;
        let raw = compatibility.entities()[usize::from(player)].record_bytes();
        (
            i32::from_le_bytes(raw[98..102].try_into().unwrap()),
            u16::from_le_bytes(raw[102..104].try_into().unwrap()),
        )
    }

    fn level_three_public_retreat_candidate_census_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Vec<String> {
        let before = session.backend().campaign.simulation();
        let before_state = before.state;
        let center = level_three_source_retreat_roll_for_test(session).unwrap_or(0);
        let stencil = level_three_source_pursuit_roll_stencil_for_test(center);
        let signed_brake = if before_state.target_speed < 0 {
            LongitudinalControl::Accelerate
        } else if before_state.target_speed > 0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Coast
        };
        [LongitudinalControl::Accelerate, LongitudinalControl::Coast, signed_brake]
            .into_iter()
            .flat_map(|longitudinal| {
                stencil
                    .iter()
                    .copied()
                    .map(move |roll_axis| (longitudinal, roll_axis))
            })
            .map(|(longitudinal, roll_axis)| {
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
                let dispatch_error = predicted.events().iter().any(|event| {
                    matches!(
                        event,
                        crate::native_world::Mc2DispatchEvent::Error { .. }
                    )
                });
                let Some(evidence) = evidence.first() else {
                    return format!(
                        "{longitudinal:?}/{roll_axis}: reject=missing-player-evidence dispatch_error={dispatch_error}"
                    );
                };
                let after = predicted.simulation();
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
                    && after.state.target_speed.unsigned_abs()
                        <= before_state.target_speed.unsigned_abs()
                    && after.state.actual_speed.unsigned_abs()
                        <= before_state.actual_speed.unsigned_abs()
                    && (after.state.target_speed.unsigned_abs()
                        < before_state.target_speed.unsigned_abs()
                        || after.state.actual_speed.unsigned_abs()
                            < before_state.actual_speed.unsigned_abs());
                let state_unmodified = level_three_public_macro_state_is_unmodified(after.state);
                let attributed =
                    level_three_source_attributed_retreat_damage_for_test(before, after);
                let score = attributed.and_then(|damage| {
                    level_three_public_retreat_score_for_test(after, damage, roll_axis)
                });
                let mut rejection = Vec::new();
                if dispatch_error {
                    rejection.push("dispatch-error");
                }
                if matches!(
                    evidence.movement_resolution,
                    "skipped" | "recovered-after-reject"
                ) {
                    rejection.push("resolution-skip/recovery");
                }
                if !progressed_xy && !reduced_speed_toward_zero {
                    rejection.push("no-progress/no-brake");
                }
                if !state_unmodified {
                    rejection.push("modified-flight-state");
                }
                if attributed.is_none() {
                    rejection.push("unattributed/lethal/holder-loss");
                }
                if score.is_none() && attributed.is_some() {
                    rejection.push("no-live-root-score");
                }
                let event_start = before.world_objects().events().len();
                let new_damage_events = after
                    .world_objects()
                    .events()
                    .get(event_start..)
                    .unwrap_or_default()
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            crate::native_world::EconomyEvent::DamageApplied { .. }
                        )
                    })
                    .collect::<Vec<_>>();
                let dx = i32::from(
                    evidence
                        .committed
                        .x
                        .wrapping_sub(evidence.before.x)
                        .cast_signed(),
                );
                let dy = i32::from(
                    evidence
                        .committed
                        .y
                        .wrapping_sub(evidence.before.y)
                        .cast_signed(),
                );
                format!(
                    "{longitudinal:?}/{roll_axis}: reject={rejection:?} resolution={} delta=({dx},{dy}) speed=({},{}) life={}->{} mailbox={:?}->{:?} attributed={attributed:?} score={score:?} retreat={:?} holders={} dead={} state_unmodified={state_unmodified} state={:#?} damage_events={new_damage_events:?}",
                    evidence.movement_resolution,
                    after.state.target_speed,
                    after.state.actual_speed,
                    before.shared_spells().player_entity().life,
                    after.shared_spells().player_entity().life,
                    level_three_player_raw_mailbox_for_test(before),
                    level_three_player_raw_mailbox_for_test(after),
                    level_three_dragon_retreat_state_for_test(after),
                    after.shared_spells().local_player().enabled_spell_holders
                        == before.shared_spells().local_player().enabled_spell_holders,
                    after.shared_spells().player_entity().life <= 0,
                    after.state,
                )
            })
            .collect()
    }

    fn level_three_public_at_rest_retreat_turn_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        recovery_clearance: Option<u32>,
    ) -> Option<(LevelThreePublicRetreatScore, GameCommand)> {
        const SOURCE_HALF_TURN_BOUND: usize = 7 + (1_024_usize + 5 - 10).div_ceil(4);
        let state = session.backend().campaign.simulation().state;
        if (state.target_speed, state.actual_speed) != (0, 0) {
            return None;
        }
        let center = level_three_source_retreat_roll_for_test(session)?;
        let mut sequences = level_three_source_pursuit_roll_stencil_for_test(center)
            .into_iter()
            .flat_map(|initial_roll| {
                [false, true].into_iter().map(move |feedback| {
                    (
                        initial_roll,
                        feedback,
                        session.backend().campaign.clone(),
                        0_u32,
                    )
                })
            })
            .collect::<Vec<_>>();
        for prefix in 1..=SOURCE_HALF_TURN_BOUND {
            let mut survivors = Vec::new();
            let mut successes = Vec::new();
            for (initial_roll, feedback, mut turn_campaign, cumulative_damage) in sequences {
                let roll_axis = if prefix == 1 || !feedback {
                    initial_roll
                } else {
                    let Some(roll) = level_three_source_retreat_roll_from_compatibility_for_test(
                        turn_campaign.simulation(),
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
                let before_turn = turn_campaign.clone();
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
                if !level_three_public_retreat_preserves_recovery_clearance_for_test(
                    turn,
                    recovery_clearance,
                ) {
                    continue;
                }
                if !level_three_public_macro_state_is_unmodified(turn.state) {
                    continue;
                }
                let Some(turn_damage) = level_three_source_attributed_retreat_damage_for_test(
                    before_turn.simulation(),
                    turn,
                ) else {
                    continue;
                };
                let cumulative_damage = cumulative_damage.saturating_add(turn_damage);
                let Some(accelerate_center) =
                    level_three_source_retreat_roll_from_compatibility_for_test(turn)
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
                    let mut accelerate_campaign = turn_campaign.clone();
                    let accelerate_evidence = accelerate_campaign.step_with_tuning(
                        campaign_player_command(&accelerate_command),
                        CAMPAIGN_SPEED_INDEX,
                        session.backend().flight_binding.tuning(),
                    );
                    if accelerate_campaign.events().iter().any(|event| {
                        matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                    }) {
                        continue;
                    }
                    let Some(accelerate_evidence) = accelerate_evidence.into_iter().next() else {
                        continue;
                    };
                    if matches!(
                        accelerate_evidence.movement_resolution,
                        "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                    ) || (
                        accelerate_evidence.committed.x,
                        accelerate_evidence.committed.y,
                    ) == (accelerate_evidence.before.x, accelerate_evidence.before.y)
                    {
                        continue;
                    }
                    let accelerated = accelerate_campaign.simulation();
                    if !level_three_public_retreat_preserves_recovery_clearance_for_test(
                        accelerated,
                        recovery_clearance,
                    ) {
                        continue;
                    }
                    if !level_three_public_macro_state_is_unmodified(accelerated.state) {
                        continue;
                    }
                    let Some(accelerate_damage) =
                        level_three_source_attributed_retreat_damage_for_test(turn, accelerated)
                    else {
                        continue;
                    };
                    let Some(score) = level_three_public_retreat_score_for_test(
                        accelerated,
                        cumulative_damage.saturating_add(accelerate_damage),
                        accelerate_roll,
                    ) else {
                        continue;
                    };
                    successes.push((score, initial_roll, feedback));
                }
                survivors.push((initial_roll, feedback, turn_campaign, cumulative_damage));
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

    fn level_three_public_high_speed_retreat_command_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        recovery_clearance: Option<u32>,
    ) -> Option<(LevelThreePublicRetreatScore, GameCommand)> {
        let center = level_three_source_retreat_roll_for_test(session)?;
        let stencil = level_three_source_pursuit_roll_stencil_for_test(center);
        if let Some(accelerating) = stencil
            .iter()
            .copied()
            .filter_map(|roll_axis| {
                level_three_public_high_speed_retreat_candidate_for_test(
                    session,
                    LongitudinalControl::Accelerate,
                    roll_axis,
                    false,
                    recovery_clearance,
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
                level_three_public_high_speed_retreat_candidate_for_test(
                    session,
                    longitudinal,
                    roll_axis,
                    true,
                    recovery_clearance,
                )
            })
            .min_by_key(|(score, _)| *score);
        fallback.or_else(|| {
            level_three_public_at_rest_retreat_turn_for_test(session, recovery_clearance)
        })
    }

    fn step_level_three_public_translation_macro(
        session: &mut GameSession<Mc2CampaignBackend>,
        precise: bool,
    ) -> Vec<(crate::StepEvidence, crate::FlightState)> {
        let commands = level_three_public_translation_macro_commands(precise);
        let state = session.backend().campaign.simulation().state;
        assert_eq!((state.target_speed, state.actual_speed), (0, 0));
        commands
            .into_iter()
            .map(|command| {
                let evidence = step_level_three_public_macro_command(session, command);
                (evidence, session.backend().campaign.simulation().state)
            })
            .collect()
    }

    fn level_three_public_translation_macro_commands(precise: bool) -> Vec<GameCommand> {
        let controls: &[LongitudinalControl] = if precise {
            &[
                LongitudinalControl::Accelerate,
                LongitudinalControl::Decelerate,
            ]
        } else {
            &[
                LongitudinalControl::Accelerate,
                LongitudinalControl::Accelerate,
                LongitudinalControl::Decelerate,
                LongitudinalControl::Decelerate,
            ]
        };
        controls
            .iter()
            .map(|longitudinal| GameCommand {
                longitudinal: *longitudinal,
                ..GameCommand::default()
            })
            .collect()
    }

    fn level_three_public_macro_sequence_destination_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        commands: &[GameCommand],
    ) -> Option<crate::Position> {
        let mut candidate = session.backend().campaign.clone();
        let origin = candidate.simulation().state.position;
        for command in commands {
            if !level_three_public_macro_state_is_unmodified(candidate.simulation().state) {
                return None;
            }
            let evidence = candidate.step_with_tuning(
                campaign_player_command(command),
                CAMPAIGN_SPEED_INDEX,
                session.backend().flight_binding.tuning(),
            );
            if candidate
                .events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
            {
                return None;
            }
            let evidence = evidence.into_iter().next()?;
            if matches!(
                evidence.movement_resolution,
                "rejected" | "rejected-and-stopped" | "recovered-after-reject"
            ) || (evidence.movement_resolution == "redirected"
                && evidence.committed == evidence.before)
            {
                return None;
            }
        }
        let completed = candidate.simulation().state;
        ((completed.target_speed, completed.actual_speed) == (0, 0) && completed.position != origin)
            .then_some(completed.position)
    }

    fn level_three_turn_at_rest_commands_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        mut state: crate::FlightState,
        desired: i16,
    ) -> Vec<GameCommand> {
        assert_eq!((state.target_speed, state.actual_speed), (0, 0));
        let mut commands = Vec::new();
        for _ in 0..=192 {
            if crate::turn_toward(state.yaw, desired, 127) == 0
                && state.roll_accumulator == 0
                && state.pitch_accumulator == 0
            {
                return commands;
            }
            let mut best: Option<(
                (u32, u32, u32, u32),
                GameCommand,
                crate::FlightState,
                crate::StepEvidence,
            )> = None;
            for axis in -127_i16..=127 {
                let command = GameCommand {
                    longitudinal: LongitudinalControl::Coast,
                    roll_axis: axis as i8,
                    ..GameCommand::default()
                };
                let (candidate, evidence) =
                    predict_level_three_public_macro_command_from_state(session, state, &command);
                let error = u32::from(
                    crate::angle_distance(i32::from(candidate.yaw), i32::from(desired))
                        .unsigned_abs(),
                );
                let score = (
                    error
                        .saturating_mul(16)
                        .saturating_add(u32::from(candidate.roll_accumulator.unsigned_abs())),
                    error,
                    u32::from(candidate.roll_accumulator.unsigned_abs()),
                    u32::from(axis.unsigned_abs()),
                );
                if best
                    .as_ref()
                    .is_none_or(|(best_score, ..)| score < *best_score)
                {
                    best = Some((score, command, candidate, evidence));
                }
            }
            let (_, command, candidate, evidence) =
                best.expect("one public Coast+roll command remains available");
            assert_eq!(
                (evidence.before.x, evidence.before.y),
                (evidence.committed.x, evidence.committed.y),
                "turn-at-rest command must not translate the player"
            );
            commands.push(command);
            state = candidate;
        }
        panic!(
            "public Coast+roll feedback did not settle at heading {desired}: state={state:?} commands={}",
            commands.len()
        );
    }

    fn turn_level_three_public_macro_to_heading(
        session: &mut GameSession<Mc2CampaignBackend>,
        desired: i16,
    ) {
        // Source tangent headings can include 2048; live yaw and steering use
        // the equivalent 11-bit heading. Keep the final assertion canonical too.
        let desired = desired & 0x07ff;
        let state = session.backend().campaign.simulation().state;
        let commands = level_three_turn_at_rest_commands_for_test(session, state, desired);
        for command in commands {
            step_level_three_public_macro_command(session, command);
        }
        let actual = session.backend().campaign.simulation().state;
        assert_eq!(
            (
                actual.yaw,
                actual.roll_accumulator,
                actual.target_speed,
                actual.actual_speed
            ),
            (desired, 0, 0, 0)
        );
    }

    fn normalize_level_three_public_macro_to_rest(session: &mut GameSession<Mc2CampaignBackend>) {
        for _ in 0..=64 {
            let state = session.backend().campaign.simulation().state;
            assert!(
                level_three_public_macro_state_is_unmodified(state),
                "public rest normalization rejects modified motion state: {state:?}"
            );
            if state.target_speed == 0 && state.actual_speed == 0 && state.pitch_accumulator == 0 {
                return;
            }
            let longitudinal = if state.target_speed < 0 {
                LongitudinalControl::Accelerate
            } else if state.target_speed > 0 {
                LongitudinalControl::Decelerate
            } else {
                LongitudinalControl::Coast
            };
            let pitch_feedback = if state.pitch_accumulator > 0 {
                (-3 * i32::from(state.pitch_accumulator) - 1) / 2
            } else if state.pitch_accumulator < 0 {
                (-3 * i32::from(state.pitch_accumulator) + 1) / 2
            } else {
                0
            };
            step_level_three_public_macro_command(
                session,
                GameCommand {
                    longitudinal,
                    pitch_axis: i8::try_from(pitch_feedback.clamp(-127, 127))
                        .expect("clamped pitch feedback fits i8"),
                    ..GameCommand::default()
                },
            );
        }
        panic!(
            "ordinary public Coast/brake feedback did not normalize motion to rest: {:?}",
            session.backend().campaign.simulation().state
        );
    }
