

    fn position_player_at_bee_fireball_boundary_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        position: crate::Position,
    ) {
        let compatibility = session.backend_mut().campaign.simulation_mut();
        let player_slot = compatibility.state.entity_index;
        compatibility
            .set_entity_position(player_slot, position)
            .expect("Bee combat boundary remains map-linked");
        compatibility.set_level2_player_aim_for_test(0, 0);
    }

    fn real_bee_source_shot_hits_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        bee: crate::native_world::BeeCreatureRuntime,
        player_position: crate::Position,
        yaw: i16,
        pitch: i16,
    ) -> bool {
        let backend = session.backend();
        let mut shot = backend.campaign.clone();
        let attacker = shot.simulation().state.entity_index;
        // A pending earlier mailbox is not evidence for this new request.
        if bee.pending_attacker_entity_index == attacker && bee.pending_damage > 0 {
            return false;
        }
        let generation = shot
            .simulation()
            .world_objects()
            .slot_generation(bee.source_entity_index);
        let compatibility = shot.simulation_mut();
        compatibility
            .set_entity_position(attacker, player_position)
            .expect("forecast uses the same map-linked Bee launch boundary");
        compatibility.set_level2_player_aim_for_test(yaw, pitch);
        let command = GameCommand {
            select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
            cast_selected: true,
            ..GameCommand::default()
        };
        let tuning = backend.flight_binding.tuning();
        let economy = shot.simulation().world_objects();
        let carrier_occurrences_before = economy
            .fireball_projectiles()
            .iter()
            .map(|flyer| flyer.source_entity_index)
            .chain(
                economy
                    .model17_spawned_children()
                    .iter()
                    .map(|impact| impact.source_entity_index),
            )
            .map(|slot| (slot, economy.slot_generation(slot)))
            .collect::<BTreeSet<_>>();
        let mut saw_new_cast_carrier = false;
        shot.step_with_tuning(
            backend.campaign_player_command(&command).unwrap(),
            CAMPAIGN_SPEED_INDEX,
            tuning,
        );
        // This is a staged-position fixture forecast, not organic play proof.
        // Only ordinary production construction, acquisition, terrain,
        // collision, allocator and mailbox callbacks can admit the shot.
        for turn in 0..=24 {
            let compatibility = shot.simulation();
            let player = compatibility.shared_spells().player_entity();
            let numeric = &compatibility.entities()[usize::from(attacker)];
            if player.life <= 0
                || numeric.life <= 0
                || numeric.action != 0
                || shot
                    .events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
            {
                return false;
            }
            let economy = compatibility.world_objects();
            saw_new_cast_carrier |= economy.fireball_projectiles().iter().any(|flyer| {
                flyer.owner_entity_index == attacker
                    && flyer.source_subspell_index == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && !carrier_occurrences_before.contains(&(
                        flyer.source_entity_index,
                        economy.slot_generation(flyer.source_entity_index),
                    ))
            }) || economy.model17_spawned_children().iter().any(|impact| {
                impact.source_class == 10
                    && impact.model == 0
                    && impact.parent_entity_id == attacker
                    && impact.subspell_index == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && !carrier_occurrences_before.contains(&(
                        impact.source_entity_index,
                        economy.slot_generation(impact.source_entity_index),
                    ))
            });
            if saw_new_cast_carrier
                && economy.slot_generation(bee.source_entity_index) == generation
                && economy.bee_creatures().iter().any(|target| {
                    target.source_entity_index == bee.source_entity_index
                        && target.authored_index() == bee.authored_index()
                        && target.life == bee.life.wrapping_sub(250)
                        && target.damage_attacker_entity_index == attacker
                })
            {
                return true;
            }
            if turn < 24 {
                prepare_real_bee_public_impact_wait_for_test(&mut shot);
                shot.step_with_tuning(
                    campaign_player_command(&GameCommand::default()),
                    CAMPAIGN_SPEED_INDEX,
                    tuning,
                );
            }
        }
        false
    }

    fn aim_real_player_fireball_at_bee_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        bee: crate::native_world::BeeCreatureRuntime,
    ) {
        let compatibility = session.backend().campaign.simulation();
        let player_slot = compatibility.state.entity_index;
        let player_fov = compatibility.state.entity_fov;
        let aim_yaw_offset = compatibility
            .shared_spells()
            .beyond_sight_auxiliary()
            .next_entity;
        let terrain = compatibility.canonical_terrain();
        let bees = compatibility.world_objects().bee_creatures();
        // Project the next source movement for initial acquisition. Subsequent
        // real flyer callbacks home on the then-current Bee, rather than
        // assuming its yaw/speed stay fixed throughout a longer flight.
        let mut predicted_target = bee.position;
        crate::move_entity(&mut predicted_target, bee.yaw, 0, bee.actual_speed);
        predicted_target.z = predicted_target
            .z
            .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET);
        let mut candidates = (0..8)
            .flat_map(|direction| {
                [256_i16, 512, 1_024, 1_536, 2_048].map(|height| (direction, height))
            })
            .filter_map(|(direction, height)| {
                let mut launch_position = predicted_target;
                crate::move_entity(
                    &mut launch_position,
                    bee.yaw.wrapping_add(1_024 + direction * 256),
                    0,
                    3_072,
                );
                launch_position.z = crate::FlightWorld::ground_height(terrain, launch_position)
                    .wrapping_add(height)
                    .wrapping_add(player_fov);
                let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(
                    launch_position,
                    predicted_target,
                );
                // The public cast chooses left 0x0100. Its 256-unit hand
                // shift uses raw parent yaw before the actual A4 aim offset.
                let hand_yaw = yaw.wrapping_sub(aim_yaw_offset).wrapping_sub(512);
                let mut player_position = crate::Position {
                    z: launch_position.z.wrapping_sub(player_fov),
                    ..launch_position
                };
                crate::move_entity(&mut player_position, hand_yaw.wrapping_add(1_024), 0, 256);
                if crate::FlightWorld::ground_height(terrain, player_position) >= player_position.z
                {
                    return None;
                }
                let clearance = bees
                    .iter()
                    .filter(|other| other.active && other.drawing_enabled && other.life >= 0)
                    .map(|other| crate::distance_3d_wrapped(player_position, other.position))
                    .min()
                    .unwrap();
                if clearance < 2_048 {
                    return None;
                }
                // Keep the selected Bee ahead of other swarm members in the
                // real source acquisition score; the public flyer owns the
                // actual acquisition and all later collision/mailbox work.
                let target_score = crate::combat::projectile::projectile_target_score(
                    launch_position,
                    yaw,
                    pitch,
                    bee.position,
                )?;
                if bees.iter().any(|other| {
                    other.active
                        && other.drawing_enabled
                        && other.life >= 0
                        && other.source_entity_index != bee.source_entity_index
                        && crate::combat::projectile::projectile_target_score(
                            launch_position,
                            yaw,
                            pitch,
                            other.position,
                        )
                        .is_some_and(|score| score <= target_score)
                }) {
                    return None;
                }
                // Five source yaw units per homing callback cannot repair
                // a distant crossing shot against a moving Bee. Prefer its
                // travel axis (head-on or tail chase), then the lowest height
                // admitted by the actual scheduler below.
                // Extra vertical clearance is not a better firing solution.
                let crossing_angle = crate::angle_distance(i32::from(yaw), i32::from(bee.yaw)).min(
                    crate::angle_distance(
                        i32::from(yaw),
                        i32::from(bee.yaw.wrapping_add(1_024) & 0x07ff),
                    ),
                );
                Some((
                    crossing_angle,
                    height,
                    clearance,
                    player_position,
                    yaw,
                    pitch,
                ))
            })
            .collect::<Vec<_>>();
        candidates.sort_by_key(|(crossing_angle, height, clearance, _, _, _)| {
            (*crossing_angle, *height, std::cmp::Reverse(*clearance))
        });
        let (_, _, clearance, player_position, yaw, pitch) = candidates
            .into_iter()
            .find(|(_, _, _, position, yaw, pitch)| {
                real_bee_source_shot_hits_for_test(session, bee, *position, *yaw, *pitch)
            })
            .unwrap_or_else(|| panic!(
                "no source-executed Fireball candidate hits the requested Bee while clearing the swarm: tick={}, bee={bee:?}",
                session.identity().tick,
            ));
        assert!(clearance >= 2_048);
        let compatibility = session.backend_mut().campaign.simulation_mut();
        compatibility
            .set_entity_position(player_slot, player_position)
            .expect("Bee Fireball boundary remains map-linked");
        compatibility.set_level2_player_aim_for_test(yaw, pitch);
    }

    fn assert_real_level_two_bee_player_alive_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        phase: &str,
    ) {
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.shared_spells().player_entity();
        let source = &compatibility.entities()[usize::from(player.index)];
        assert!(
            player.life > 0 && source.life > 0 && source.action == 0,
            "Bee driver must keep the actual caster alive during {phase}: tick={}, shared_life={}, source_life={}, action={}, flags={:#x}",
            session.identity().tick,
            player.life,
            source.life,
            source.action,
            source.control_flags,
        );
    }

    fn heal_real_level_two_owned_castle_player_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        assert_real_level_two_bee_player_alive_for_test(session, "Castle healing entry");
        // The preceding real mana refill has already placed the player in
        // the owned Castle. Add only ordinary upkeep turns until full life.
        let (max_life, life_rate) = {
            let player = session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity();
            (player.max_life, player.max_life / 250)
        };
        assert!(life_rate > 0);
        let bound = usize::try_from(max_life / life_rate).unwrap() + 2;
        for _ in 0..bound {
            assert_real_level_two_bee_player_alive_for_test(session, "owned Castle healing");
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            let castle = compatibility
                .world_objects()
                .castle()
                .expect("the real healing Castle remains live");
            assert!(castle.active && castle.mana > 0);
            assert_eq!(
                compatibility.world_objects().player_castle_entity_index(),
                castle.source_entity_index
            );
            assert!(
                compatibility
                    .world_objects()
                    .player_castle_shift_aabb_overlap(player)
            );
            assert_eq!(
                compatibility.player_life_regen_for_test(),
                life_rate,
                "owned Castle source upkeep must select its actual life-recharge rate"
            );
            if player.life == max_life {
                return;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let player = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity();
        assert_eq!(
            player.life, max_life,
            "ordinary owned Castle upkeep must finish healing before the next Bee exchange"
        );
    }

    fn real_bee_clear_boundary_for_test(
        campaign: &CampaignSession,
        origin: crate::Position,
        headings: &[i16],
        distance: i16,
    ) -> crate::Position {
        let bees = campaign.simulation().world_objects().bee_creatures();
        let (clearance, position) = headings
            .iter()
            .map(|&heading| {
                let mut position = origin;
                crate::move_entity(&mut position, heading, 0, distance);
                let clearance = bees
                    .iter()
                    .filter(|bee| bee.active && bee.drawing_enabled && bee.life >= 0)
                    .map(|bee| crate::distance_3d_wrapped(position, bee.position))
                    .min()
                    .unwrap_or(u32::MAX);
                (clearance, position)
            })
            .max_by_key(|(clearance, _)| *clearance)
            .expect("the existing combat boundary has candidate headings");
        assert!(
            clearance >= 2_048,
            "every ordinary waiting boundary must clear all live Bee contact radii: tick={}, clearance={clearance}, position={position:?}",
            campaign.tick(),
        );
        position
    }

    fn retreat_real_bee_player_boundary_for_test(session: &mut GameSession<Mc2CampaignBackend>) {
        retreat_real_bee_campaign_boundary_for_test(&mut session.backend_mut().campaign);
    }

    fn retreat_real_bee_campaign_boundary_for_test(campaign: &mut CampaignSession) {
        let compatibility = campaign.simulation();
        let origin = compatibility.state.position;
        if compatibility.world_objects().bee_creatures().iter().all(|bee| {
            !bee.active
                || !bee.drawing_enabled
                || bee.life < 0
                || crate::distance_3d_wrapped(origin, bee.position) >= 8_192
        }) {
            return;
        }
        let position = real_bee_clear_boundary_for_test(
            campaign,
            origin,
            &[0, 256, 512, 768, 1_024, 1_280, 1_536, 1_792],
            20_000,
        );
        let compatibility = campaign.simulation_mut();
        let player_slot = compatibility.state.entity_index;
        compatibility
            .set_entity_position(player_slot, position)
            .expect("Bee combat boundary remains map-linked");
        compatibility.set_level2_player_aim_for_test(0, 0);
    }

    fn prepare_real_bee_public_impact_wait_for_test(campaign: &mut CampaignSession) {
        let compatibility = campaign.simulation();
        let player_slot = compatibility.state.entity_index;
        let economy = compatibility.world_objects();
        let constructor_completed = economy
            .fireball_projectiles()
            .iter()
            .any(|projectile| projectile.owner_entity_index == player_slot)
            || economy.model17_spawned_children().iter().any(|impact| {
                impact.source_class == 10
                    && impact.model == 0
                    && impact.parent_entity_id == player_slot
            });
        if constructor_completed {
            // Preserve the scheduled public constructor's launch boundary.
            // Once it exists, the owner need not remain inside Bee contact
            // while the independent projectile/impact consumes its payload.
            retreat_real_bee_campaign_boundary_for_test(campaign);
        }
    }

    fn step_real_bee_public_impact_wait_for_test(session: &mut GameSession<Mc2CampaignBackend>) {
        prepare_real_bee_public_impact_wait_for_test(&mut session.backend_mut().campaign);
        session
            .step(guard(session), GameCommand::default())
            .unwrap();
    }

    fn drive_real_bee_to_fireball_action_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        authored_index: u16,
    ) -> crate::native_world::BeeCreatureRuntime {
        let convergence_state = |session: &GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            let source = &compatibility.entities()[usize::from(player.index)];
            let record = source.record_bytes();
            (
                session.identity().tick,
                (
                    player.life,
                    source.life,
                    source.action,
                    source.control_flags,
                ),
                (
                    source.position,
                    player.position,
                    compatibility.state.position,
                ),
                (
                    compatibility.state.target_speed,
                    compatibility.state.actual_speed,
                ),
                (
                    i32::from_le_bytes(record[98..102].try_into().unwrap()),
                    u16::from_le_bytes(record[102..104].try_into().unwrap()),
                ),
                (
                    crate::FlightWorld::ground_height(
                        compatibility.canonical_terrain(),
                        source.position,
                    ),
                    crate::FlightWorld::material_mask(
                        compatibility.canonical_terrain(),
                        source.position,
                    ),
                    crate::FlightWorld::ceiling_height(
                        compatibility.canonical_terrain(),
                        source.position,
                    ),
                ),
                compatibility
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .filter(|bee| bee.active && bee.drawing_enabled && bee.life >= 0)
                    .map(|bee| {
                        (
                            bee.authored_index(),
                            bee.source_entity_index,
                            (
                                bee.action,
                                bee.target_entity_index,
                                bee.source_byte_3e,
                                bee.action_window,
                                bee.dword_0x10,
                            ),
                            (
                                bee.position,
                                bee.yaw,
                                bee.actual_speed,
                                bee.minimum_speed,
                                bee.maximum_speed,
                            ),
                            (
                                bee.subspell_index,
                                bee.pending_damage,
                                bee.pending_attacker_entity_index,
                            ),
                            (
                                crate::distance_3d_wrapped(source.position, bee.position),
                                crate::distance_3d_wrapped(player.position, bee.position),
                                crate::distance_3d_wrapped(
                                    compatibility.state.position,
                                    bee.position,
                                ),
                            ),
                            compatibility
                                .entities()
                                .get(usize::from(bee.source_entity_index))
                                .map(|raw| {
                                    (
                                        (
                                            raw.index, raw.active, raw.class, raw.model,
                                            raw.action, raw.life,
                                        ),
                                        (raw.position, raw.yaw, raw.actual_speed),
                                        crate::distance_3d_wrapped(source.position, raw.position),
                                        compatibility
                                            .world_objects()
                                            .slot_generation(bee.source_entity_index),
                                    )
                                }),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        for _ in 0..160 {
            assert_real_level_two_bee_player_alive_for_test(session, "Bee convergence");
            let bee = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.authored_index() == Some(authored_index))
                .copied()
                .expect("production Bee remains before its public Fireball callback");
            let state = session.backend().campaign.simulation().state;
            let braking = state.target_speed != 0 || state.actual_speed != 0;
            if bee.action == 17 && bee.active && bee.drawing_enabled && bee.life >= 0 && !braking {
                return bee;
            }
            assert!(
                !matches!(bee.action, 20 | 21),
                "Bee {authored_index} reached death before the selected Fireball"
            );
            let player_position = if bee.action == 23 && !braking {
                // All five headings remain inside the source 682-angle
                // acquisition cone and the 5120 radius. Pick against the
                // whole swarm, including attackers other than this Bee.
                real_bee_clear_boundary_for_test(
                    &session.backend().campaign,
                    bee.position,
                    &[
                        bee.yaw,
                        bee.yaw.wrapping_add(256),
                        bee.yaw.wrapping_sub(256),
                        bee.yaw.wrapping_add(512),
                        bee.yaw.wrapping_sub(512),
                    ],
                    4_096,
                )
            } else {
                real_bee_clear_boundary_for_test(
                    &session.backend().campaign,
                    bee.position,
                    &[0, 256, 512, 768, 1_024, 1_280, 1_536, 1_792],
                    20_000,
                )
            };
            position_player_at_bee_fireball_boundary_for_test(session, player_position);
            let before_turn = convergence_state(session);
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
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            let source = &compatibility.entities()[usize::from(player.index)];
            if player.life <= 0 || source.life <= 0 || source.action != 0 {
                let damage_visits = compatibility
                    .dispatch_events()
                    .iter()
                    .rev()
                    .filter_map(|event| match event {
                        crate::native_world::Mc2DispatchEvent::Economy {
                            pass,
                            source_slot,
                            event:
                                crate::native_world::EconomyEvent::DamageApplied {
                                    target_entity_index,
                                    attacker_entity_index,
                                    damage,
                                    lethal,
                                },
                        } if *target_entity_index == player.index => Some((
                            *pass,
                            *source_slot,
                            *attacker_entity_index,
                            *damage,
                            *lethal,
                        )),
                        _ => None,
                    })
                    .take(8)
                    .collect::<Vec<_>>();
                panic!(
                    "one ordinary convergence turn killed the actual caster for Bee {authored_index}: before={before_turn:#?}, after={:#?}, source_damage_visits={damage_visits:?}",
                    convergence_state(session),
                );
            }
        }
        let bee = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(authored_index))
            .copied();
        panic!("Bee {authored_index} did not return to source action 17: {bee:?}");
    }

    fn fire_real_player_fireball_at_bee_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        authored_index: u16,
    ) -> crate::native_world::BeeCreatureRuntime {
        let bee = drive_real_bee_to_fireball_action_for_test(session, authored_index);
        let life_before = bee.life;
        aim_real_player_fireball_at_bee_for_test(session, bee);
        assert_real_level_two_bee_player_alive_for_test(session, "first Bee public request");
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert_real_level_two_bee_player_alive_for_test(
            session,
            "immediately after first Bee public cast",
        );
        for _ in 0..=24 {
            assert_real_level_two_bee_player_alive_for_test(
                session,
                "first Bee public impact wait",
            );
            let compatibility = session.backend().campaign.simulation();
            let current = compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.authored_index() == Some(authored_index))
                .copied()
                .expect("the public Fireball leaves its real Bee addressable");
            if current.life == life_before.wrapping_sub(250)
                && current.damage_attacker_entity_index == compatibility.state.entity_index
            {
                assert!(matches!(current.action, 18 | 20));
                retreat_real_bee_player_boundary_for_test(session);
                return current;
            }
            step_real_bee_public_impact_wait_for_test(session);
        }
        panic!(
            "one ordinary semantic Fireball did not reach Bee {authored_index}'s source mailbox"
        );
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) struct BeeFireballDamageReceipt {
        pub(super) authored_index: u16,
        pub(super) source_slot: u16,
        pub(super) generation: u32,
        pub(super) life_before: i32,
        pub(super) life_after: i32,
    }

    struct BeeFireballShot {
        recipients: Vec<BeeFireballDamageReceipt>,
        impacts: Vec<(u16, u32)>,
    }

    fn take_bee_fireball_shot_for_test(
        attacker: u16,
        recipients: Vec<BeeFireballDamageReceipt>,
    ) -> BeeFireballShot {
        use crate::native_world::area_damage;
        let launches = area_damage::take_fireball_launch_trace();
        let impacts = area_damage::take_fireball_impact_birth_trace()
            .into_iter()
            .filter(|&(_, _, parent, parent_generation, owner)| {
                owner == attacker && launches.contains(&(parent, parent_generation, owner))
            })
            .map(|(slot, generation, _, _, _)| (slot, generation))
            .collect::<Vec<_>>();
        let contacts = area_damage::take_effect_damage_trace();
        for recipient in &recipients {
            assert!(contacts.iter().any(|hit| {
                hit.target_slot == recipient.source_slot
                    && hit.target_generation == recipient.generation
                    && hit.pulse.owner == attacker
                    && hit.pulse.payload == 250
                    && hit.mailbox_after == Some((250, attacker))
                    && hit.source_handle.is_some_and(|impact| {
                        impacts.contains(&(impact.source_slot, impact.generation))
                    })
            }), "the exact Bee delta must come from this paid Fireball's impact mailbox: {recipient:?}");
        }
        BeeFireballShot { recipients, impacts }
    }

    fn real_level_two_new_event_replaceable_slots_for_test(
        economy: &crate::native_world::WorldObjectState,
    ) -> BTreeSet<u16> {
        const SOURCE_REPLACEABLE_FLAG: u32 = 0x0002_0000;

        let mut slots = BTreeSet::new();
        macro_rules! collect_flagged {
            ($rows:expr) => {
                slots.extend(
                    $rows
                        .iter()
                        .filter(|row| {
                            row.active && row.control_flags & SOURCE_REPLACEABLE_FLAG != 0
                        })
                        .map(|row| row.source_entity_index),
                );
            };
        }
        collect_flagged!(economy.spheres());
        collect_flagged!(economy.death_bursts());
        collect_flagged!(economy.authored_model1());
        collect_flagged!(economy.model59_smoke_children());
        collect_flagged!(economy.authored_model5_water_splashes());
        collect_flagged!(economy.authored_model13());
        collect_flagged!(economy.authored_model6());
        collect_flagged!(economy.model13_spawned_children());
        collect_flagged!(economy.model17_spawned_children());
        collect_flagged!(economy.model76_tail_spawns());
        slots.extend(
            economy
                .castle_children()
                .iter()
                .filter(|child| {
                    child.active
                        && child.source_class == 5
                        && child.model == 15
                        && child.control_flags & SOURCE_REPLACEABLE_FLAG != 0
                })
                .map(|child| child.source_entity_index),
        );
        slots
    }

    fn bee_fireball_readiness_snapshot_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        boundary: &str,
        activation_cursor: u64,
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
            .find(|holder| holder.index == local.enabled_spell_holders[0]);
        let numeric_player = &compatibility.entities()[usize::from(player.index)];
        let auxiliary = shared.beyond_sight_auxiliary();
        let holder_state = holder.map(|holder| {
            let record = holder.record_bytes();
            let cooldown_word36 = u16::from_le_bytes([record[58], record[59]]);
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
                    cooldown_word36,
                ),
                (
                    holder.mana,
                    holder.max_mana,
                    holder.mana_regen,
                    holder.source_spell_parent_entity_index(),
                ),
            )
        });
        let requests = compatibility
            .effect_journal()
            .records()
            .iter()
            .filter(|record| record.sequence >= activation_cursor)
            .filter(|record| {
                matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        FlightEvent::RequestSpellActivation { .. }
                    )
                )
            })
            .take(8)
            .map(|record| (record.sequence, record.turn, &record.effect))
            .collect::<Vec<_>>();
        let projectiles = compatibility
            .world_objects()
            .fireball_projectiles()
            .iter()
            .filter(|projectile| projectile.owner_entity_index == player.index)
            .map(|projectile| {
                (
                    projectile.source_entity_index,
                    projectile.active,
                    projectile.life,
                    projectile.source_subspell_index,
                    projectile.position,
                )
            })
            .collect::<Vec<_>>();
        format!(
            "boundary={boundary}; tick={}; selected={:?}; player=(slot {},action {},life {},mana {},max {},regen {},flags {:#x}); numeric=(action {},life {},mana {},regen {},flags {:#x}); holder={holder_state:?}; hands=({},{},{},{}) ui={}; family0=(holder {},eligible {},acquired {},tier {}); a4=({},{},{}); castle_mana={:?}; free={}; requests_since={activation_cursor}:{requests:?}; projectiles={projectiles:?}",
            session.identity().tick,
            session
                .backend()
                .semantic_spell_state_for_test()
                .map(|(_, selected)| selected),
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
            local.left_spell_slot_raw,
            local.left_subspell_index,
            local.right_spell_slot_raw,
            local.right_subspell_index,
            local.selected_spell_ui_index,
            local.enabled_spell_holders[0],
            local.spell_hand_eligibility[0],
            local.acquired_spell_flags[0],
            local.family_selected_tiers[0],
            auxiliary.next_entity,
            auxiliary.entity_index2,
            local
                .type_str_164_auxiliary()
                .map_or(0, |carrier| carrier.byte_0x154_340),
            compatibility
                .world_objects()
                .castle()
                .map(|castle| (castle.active, castle.mana)),
            compatibility.world_objects().free_slot_count(),
        )
    }

    fn fire_real_player_fireball_at_bee_swarm_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        requested_authored_index: u16,
        exact_package_rows: &[u16],
    ) -> BeeFireballShot {
        // The prior hit returns with a live impact tail; do not spend its
        // cleanup turns at the previous single-Bee launch position.
        retreat_real_bee_player_boundary_for_test(session);
        // A class-10/model-0 impact remains in the source arena for its
        // authored eight-life callback tail.  Do not pile another cast onto
        // an occupied projectile/effect arena: ordinary no-input turns own
        // its expiry, following-pass reclaim, and player mana recharge.
        for _ in 0..=24 {
            assert_real_level_two_bee_player_alive_for_test(
                session,
                "Bee projectile cleanup or impact wait",
            );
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
            step_real_bee_public_impact_wait_for_test(session);
        }
        let mut stable_aimed_bee = None;
        for _ in 0..exact_package_rows.len() {
            let current_row = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .filter(|bee| bee.active && bee.drawing_enabled && bee.life >= 0)
                .filter_map(|bee| {
                    bee.authored_index()
                        .filter(|row| exact_package_rows.contains(row))
                })
                // Retain the caller's live target. A newly activated lower
                // authored row must not steal all sixteen casts intended for
                // the requested Bee; fall back only after that Bee retires.
                .min_by_key(|row| (*row != requested_authored_index, *row));
            let Some(current_row) = current_row else {
                break;
            };
            let _converged = drive_real_bee_to_fireball_action_for_test(session, current_row);
            stable_aimed_bee = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| {
                    bee.active
                        && bee.drawing_enabled
                        && bee.life >= 0
                        && bee.authored_index() == Some(current_row)
                })
                .copied();
            if stable_aimed_bee.is_some() {
                break;
            }
        }
        let aimed_bee = stable_aimed_bee.unwrap_or_else(|| {
            panic!(
                "no stable current package Bee remains after requested row {requested_authored_index}"
            )
        });
        let aimed_authored_index = aimed_bee
            .authored_index()
            .expect("stable package Bee retains its authored row");
        let (attacker, before, projectile_slots_before, impact_occurrences_before) = {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            let shared = compatibility.shared_spells();
            let player = shared.local_player();
            let holder_slot = player.enabled_spell_holders[0];
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|holder| holder.index == holder_slot)
                .expect("local player retains the acquired Fireball holder");
            assert!(holder.active);
            assert_eq!((holder.class, holder.model, holder.action), (15, 0, 0));
            assert_eq!(
                holder.source_spell_parent_entity_index(),
                player.entity_index
            );
            assert!((0..=2).contains(&holder.level_gate));
            assert!(shared.player_mana() >= holder.max_mana);
            let replaceable_slots = real_level_two_new_event_replaceable_slots_for_test(economy);
            assert!(
                economy.free_slot_count() > 0 || !replaceable_slots.is_empty(),
                "NewEvent admission requires an ordinary free row or a current source-replaceable row: live={:?}",
                economy.live_arena_slots()
            );
            assert!(
                economy
                    .fireball_projectiles()
                    .iter()
                    .all(|projectile| projectile.owner_entity_index != player.entity_index)
            );
            assert!(
                economy
                    .model17_spawned_children()
                    .iter()
                    .all(|impact| impact.parent_entity_id != player.entity_index)
            );
            let before = economy
                .bee_creatures()
                .iter()
                .filter(|bee| {
                    bee.active
                        && bee.drawing_enabled
                        && bee.life >= 0
                        && bee
                            .authored_index()
                            .is_some_and(|row| exact_package_rows.contains(&row))
                })
                .map(|bee| {
                    (
                        bee.authored_index().expect("filtered package Bee row"),
                        bee.source_entity_index,
                        economy.slot_generation(bee.source_entity_index),
                        bee.life,
                    )
                })
                .collect::<Vec<_>>();
            (
                compatibility.state.entity_index,
                before,
                economy
                    .fireball_projectiles()
                    .iter()
                    .map(|projectile| projectile.source_entity_index)
                    .collect::<BTreeSet<_>>(),
                economy
                    .model17_spawned_children()
                    .iter()
                    .map(|impact| {
                        (
                            impact.source_entity_index,
                            economy.slot_generation(impact.source_entity_index),
                        )
                    })
                    .collect::<BTreeSet<_>>(),
            )
        };
        assert!(before.iter().any(|(row, slot, generation, life)| {
            *row == aimed_authored_index
                && *slot == aimed_bee.source_entity_index
                && *generation
                    == session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .slot_generation(*slot)
                && *life == aimed_bee.life
        }));

        aim_real_player_fireball_at_bee_for_test(session, aimed_bee);
        crate::native_world::area_damage::start_fireball_launch_trace();
        crate::native_world::area_damage::start_effect_damage_trace_for_targets(
            &before.iter().map(|(_, slot, _, _)| *slot).collect::<Vec<_>>(),
        );
        assert_real_level_two_bee_player_alive_for_test(session, "Bee swarm public request");
        let activation_cursor = session.backend().campaign.effect_cursor().next_sequence;
        let mut readiness_trace = vec![bee_fireball_readiness_snapshot_for_test(
            session,
            "before_request",
            activation_cursor,
        )];
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert_real_level_two_bee_player_alive_for_test(
            session,
            "immediately after Bee swarm public cast",
        );

        readiness_trace.push(bee_fireball_readiness_snapshot_for_test(
            session,
            "after_request",
            activation_cursor,
        ));
        let mut projectile_slot = None;
        let mut observed_projectile_occurrence = None;
        let mut saw_class10_impact = false;
        let mut saw_completed_impact_callback = false;
        let mut observed_impact_occurrence = None;
        let mut saw_retired_cast = false;
        let mut trajectory_trace = Vec::new();
        for _ in 0..=24 {
            assert_real_level_two_bee_player_alive_for_test(
                session,
                "Bee projectile cleanup or impact wait",
            );
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            projectile_slot = projectile_slot.or_else(|| {
                economy
                    .fireball_projectiles()
                    .iter()
                    .find(|projectile| {
                        !projectile_slots_before.contains(&projectile.source_entity_index)
                            && projectile.owner_entity_index == attacker
                            && projectile.source_subspell_index
                                == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    })
                    .map(|projectile| {
                        observed_projectile_occurrence = Some((
                            projectile.source_entity_index,
                            economy.slot_generation(projectile.source_entity_index),
                        ));
                        projectile.source_entity_index
                    })
            });
            trajectory_trace.push((
                session.identity().tick,
                economy
                    .fireball_projectiles()
                    .iter()
                    .find(|projectile| {
                        Some(projectile.source_entity_index) == projectile_slot
                            && observed_projectile_occurrence.is_none_or(|(slot, generation)| {
                                projectile.source_entity_index == slot
                                    && economy.slot_generation(slot) == generation
                            })
                    })
                    .map(|projectile| {
                        (
                            projectile.position,
                            projectile.yaw,
                            projectile.pitch,
                            projectile.target_source_entity_index,
                            projectile.life,
                            crate::FlightWorld::ground_height(
                                compatibility.canonical_terrain(),
                                projectile.position,
                            ),
                            crate::FlightWorld::material_mask(
                                compatibility.canonical_terrain(),
                                projectile.position,
                            ),
                        )
                    }),
                economy
                    .bee_creatures()
                    .iter()
                    .find(|bee| bee.source_entity_index == aimed_bee.source_entity_index)
                    .map(|bee| (bee.position, bee.action, bee.life)),
                economy
                    .authored_model5_water_splashes()
                    .iter()
                    .rev()
                    .filter(|splash| splash.entity_id == attacker)
                    .take(2)
                    .map(|splash| (splash.source_entity_index, splash.position))
                    .collect::<Vec<_>>(),
            ));
            let completed_impact_callback = economy
                .model17_spawned_children()
                .iter()
                .find(|impact| {
                    !impact_occurrences_before.contains(&(
                        impact.source_entity_index,
                        economy.slot_generation(impact.source_entity_index),
                    )) && impact.source_class == 10
                        && impact.model == 0
                        && impact.parent_entity_id == attacker
                        && impact.subspell_index == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                        && projectile_slot.is_none_or(|projectile_slot| {
                            impact.parent_entity_index == projectile_slot
                        })
                })
                .map(|impact| {
                    projectile_slot = Some(impact.parent_entity_index);
                    saw_class10_impact = true;
                    observed_impact_occurrence = Some((
                        impact.source_entity_index,
                        economy.slot_generation(impact.source_entity_index),
                    ));
                    impact.control_flags & 2 != 0
                })
                .unwrap_or(false);
            let recipients = before
                .iter()
                .filter_map(|&(row, source_slot, generation, life_before)| {
                    economy
                        .bee_creatures()
                        .iter()
                        .find(|bee| {
                            bee.authored_index() == Some(row)
                                && bee.source_entity_index == source_slot
                                && economy.slot_generation(source_slot) == generation
                        })
                        .filter(|bee| {
                            bee.life == life_before.wrapping_sub(250)
                                && bee.damage_attacker_entity_index == attacker
                        })
                        .map(|bee| BeeFireballDamageReceipt {
                            authored_index: row,
                            source_slot,
                            generation,
                            life_before,
                            life_after: bee.life,
                        })
                })
                .collect::<Vec<_>>();
            if !recipients.is_empty() {
                // Under NewEvent's zero-free replacement path the impact can
                // apply this exact mailbox damage and be overwritten before
                // the multi-pass observer sees its typed row.  The public
                // activation plus the player-owned payload projectile (or an
                // observed impact's parent slot) and generation-qualified
                // recipient delta are the durable source identities.
                let shot = take_bee_fireball_shot_for_test(attacker, recipients);
                retreat_real_bee_player_boundary_for_test(session);
                return shot;
            }
            // Pool pressure may replace the real flyer or its terrain
            // impact before the observer sees an impact callback. Retirement
            // of the original slot generation is a terminal miss only after
            // another ordinary turn, with no surviving player cast carriers
            // or pending player-owned Bee damage. The damage branch above
            // still takes priority, and a miss spends the existing cast budget.
            let impact_retired = observed_impact_occurrence.is_some_and(|(slot, generation)| {
                economy.model17_spawned_children().iter().all(|impact| {
                    impact.source_entity_index != slot
                        || economy.slot_generation(slot) != generation
                })
            }) && economy
                .fireball_projectiles()
                .iter()
                .all(|projectile| projectile.owner_entity_index != attacker);
            let projectile_retired =
                observed_projectile_occurrence.is_some_and(|(slot, generation)| {
                    economy.fireball_projectiles().iter().all(|projectile| {
                        projectile.source_entity_index != slot
                            || economy.slot_generation(slot) != generation
                    })
                });
            let pending_player_bee_damage = economy
                .bee_creatures()
                .iter()
                .any(|bee| bee.pending_attacker_entity_index == attacker && bee.pending_damage > 0);
            let cast_retired = (impact_retired || projectile_retired)
                && economy
                    .fireball_projectiles()
                    .iter()
                    .all(|projectile| projectile.owner_entity_index != attacker)
                && economy.model17_spawned_children().iter().all(|impact| {
                    impact.source_class != 10
                        || impact.model != 0
                        || impact.parent_entity_id != attacker
                })
                && !pending_player_bee_damage;
            if cast_retired && saw_retired_cast {
                let shot = take_bee_fireball_shot_for_test(attacker, Vec::new());
                retreat_real_bee_player_boundary_for_test(session);
                return shot;
            }
            saw_retired_cast = cast_retired;
            if completed_impact_callback {
                if saw_completed_impact_callback && !pending_player_bee_damage {
                    let shot = take_bee_fireball_shot_for_test(attacker, Vec::new());
                    retreat_real_bee_player_boundary_for_test(session);
                    return shot;
                }
                saw_completed_impact_callback = true;
            }
            step_real_bee_public_impact_wait_for_test(session);
        }
        let current = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .bee_creatures()
            .iter()
            .filter_map(|bee| {
                bee.authored_index()
                    .filter(|row| exact_package_rows.contains(row))
                    .map(|row| (row, bee.source_entity_index, bee.life, bee.action))
            })
            .collect::<Vec<_>>();
        readiness_trace.push(bee_fireball_readiness_snapshot_for_test(
            session,
            "end_wait",
            activation_cursor,
        ));
        panic!(
            "ordinary Fireball aimed at Bee {aimed_authored_index} did not damage the current package swarm: projectile={projectile_slot:?}, impact={saw_class10_impact}, before={before:?}, current={current:?}, readiness={readiness_trace:#?}, trajectory={trajectory_trace:#?}"
        );
    }

    fn fire_real_public_fireball_away_from_bee_swarm_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> bool {
        // The preceding owning exchange already returned to its qualified
        // staged boundary. This discriminator only uses ordinary public input.
        let player = session.backend().campaign.simulation().state.entity_index;
        for _ in 0..=24 {
            let economy = session.backend().campaign.simulation().world_objects();
            if !economy
                .fireball_projectiles()
                .iter()
                .any(|row| row.owner_entity_index == player)
                && !economy.model17_spawned_children().iter().any(|row| {
                    row.source_class == 10 && row.model == 0 && row.parent_entity_id == player
                })
            {
                break;
            }
            step_public_bee_command_for_test(session, GameCommand::default(), &mut BTreeSet::new());
        }
        let compatibility = session.backend().campaign.simulation();
        let before = compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .map(|row| {
                (
                    row.authored_index(),
                    row.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(row.source_entity_index),
                    row.life,
                )
            })
            .collect::<Vec<_>>();
        assert!(before.iter().any(|row| row.3 >= 0));
        assert!(
            compatibility.world_objects().bee_creatures().iter().all(
                |row| !bee_is_public_target_for_test(row)
                    || crate::distance_3d_wrapped(compatibility.state.position, row.position)
                        > crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE
            ),
            "the existing clear boundary excludes source acquisition of the moving swarm"
        );
        let old_flyers = compatibility
            .world_objects()
            .fireball_projectiles()
            .iter()
            .map(|row| {
                (
                    row.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(row.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let old_impacts = compatibility
            .world_objects()
            .model17_spawned_children()
            .iter()
            .map(|row| {
                (
                    row.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(row.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let event_start = compatibility.world_objects().events().len();
        let command = GameCommand {
            select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
            cast_selected: true,
            // Aim at the nearby ground rather than leaving a shot alive long
            // enough to acquire one of the distant moving source creatures.
            look_pitch: 512_i16.wrapping_sub(compatibility.state.display_pitch),
            ..GameCommand::default()
        };
        step_public_bee_command_for_test(session, command, &mut BTreeSet::new());
        let mut saw_flyer = false;
        let mut saw_impact = false;
        let mut retired = false;
        for _ in 0..=24 {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            saw_flyer |= economy.fireball_projectiles().iter().any(|row| {
                row.owner_entity_index == player
                    && !old_flyers.contains(&(
                        row.source_entity_index,
                        economy.slot_generation(row.source_entity_index),
                    ))
            });
            saw_impact |= economy.model17_spawned_children().iter().any(|row| {
                row.source_class == 10
                    && row.model == 0
                    && row.parent_entity_id == player
                    && !old_impacts.contains(&(
                        row.source_entity_index,
                        economy.slot_generation(row.source_entity_index),
                    ))
            });
            for (authored, slot, generation, life) in &before {
                let current = economy
                    .bee_creatures()
                    .iter()
                    .find(|row| {
                        row.source_entity_index == *slot
                            && row.authored_index() == *authored
                            && economy.slot_generation(*slot) == *generation
                    })
                    .expect("the deliberately missed shot retains every current Bee occurrence");
                assert_eq!(current.life, *life);
                assert_ne!(current.pending_attacker_entity_index, player);
            }
            assert!(
                !economy.events()[event_start..]
                    .iter()
                    .any(|event| matches!(event,
                        crate::native_world::EconomyEvent::DamageApplied {
                            attacker_entity_index, ..
                        } if *attacker_entity_index == player
                    )),
                "the real public ground shot must miss every actual damage recipient"
            );
            retired = saw_flyer
                && saw_impact
                && !economy
                    .fireball_projectiles()
                    .iter()
                    .any(|row| row.owner_entity_index == player)
                && !economy.model17_spawned_children().iter().any(|row| {
                    row.source_class == 10 && row.model == 0 && row.parent_entity_id == player
                });
            if retired {
                break;
            }
            step_public_bee_command_for_test(session, GameCommand::default(), &mut BTreeSet::new());
        }
        assert!(
            saw_flyer && saw_impact && retired,
            "the deliberate miss constructs and retires a real public flyer/impact within24 callbacks"
        );
        saw_flyer && saw_impact && retired
    }

    #[test]
    fn campaign_backend_public_fireball_hits_moving_level_two_bee_and_reclaims_impact() {
        const BEE_ROWS: [u16; 9] = [210, 211, 212, 229, 230, 231, 236, 237, 257];
        let root = descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::new(definition), 75, Mc2CampaignInputs::new(&root),
        ).unwrap();
        for group in [4, 21, 17] {
            session.backend_mut().campaign.simulation_mut()
                .activate_authored_group_prerequisite_for_test(group).unwrap();
        }
        let economy = session.backend().campaign.simulation().world_objects();
        let bee = *economy.bee_creatures().iter()
            .find(|bee| bee.authored_index() == Some(210)).unwrap();
        let generation = economy.slot_generation(bee.source_entity_index);
        let shot = fire_real_player_fireball_at_bee_swarm_for_test(&mut session, 210, &BEE_ROWS);
        assert!(shot.recipients.iter().any(|hit| {
            hit.authored_index == 210 && hit.source_slot == bee.source_entity_index
                && hit.generation == generation && hit.life_before == 3_000 && hit.life_after == 2_750
        }), "the requested live source Bee must consume the real Fireball mailbox: {:?}", shot.recipients);
        let current = session.backend().campaign.simulation().world_objects().bee_creatures().iter()
            .find(|row| row.source_entity_index == bee.source_entity_index).unwrap();
        assert_ne!(current.position, bee.position, "the paid hit tracks the source Bee's actual movement");
        assert!(!shot.impacts.is_empty(), "the paid flyer must create a generation-bound class-10 impact");
        for _ in 0..=32 {
            let economy = session.backend().campaign.simulation().world_objects();
            if shot.impacts.iter().all(|&(slot, generation)| {
                economy.model17_spawned_children().iter().all(|impact| {
                    impact.source_entity_index != slot || economy.slot_generation(slot) != generation
                })
            }) { break; }
            step_real_bee_public_impact_wait_for_test(&mut session);
        }
        let economy = session.backend().campaign.simulation().world_objects();
        assert!(shot.impacts.iter().all(|&(slot, generation)| {
            economy.model17_spawned_children().iter().all(|impact| {
                impact.source_entity_index != slot || economy.slot_generation(slot) != generation
            })
        }), "each exact impact generation must reach ordinary source reclaim");
    }

    #[test]
    fn campaign_backend_public_fireballs_track_real_level_two_moving_bee_swarm_recipient() {
        const BEE_ROWS: [u16; 9] = [210, 211, 212, 229, 230, 231, 236, 237, 257];

        let root = descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            75,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(4)
            .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(21)
            .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(17)
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .filter_map(|bee| bee.authored_index())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(BEE_ROWS)
        );

        let mut terminal = BTreeSet::new();
        let mut exact_damage = 0;
        let first_shot =
            fire_real_player_fireball_at_bee_swarm_for_test(&mut session, BEE_ROWS[0], &BEE_ROWS);
        for receipt in first_shot.recipients {
            assert_eq!(receipt.life_after, receipt.life_before.wrapping_sub(250));
            exact_damage += receipt.life_before - receipt.life_after;
            if receipt.life_after < 0 {
                terminal.insert((receipt.authored_index, receipt.source_slot));
            }
        }
        let first_impact_occurrences = first_shot.impacts;
        assert!(!first_impact_occurrences.is_empty());

        let second_shot =
            fire_real_player_fireball_at_bee_swarm_for_test(&mut session, BEE_ROWS[0], &BEE_ROWS);
        for receipt in second_shot.recipients {
            assert_eq!(receipt.life_after, receipt.life_before.wrapping_sub(250));
            exact_damage += receipt.life_before - receipt.life_after;
            if receipt.life_after < 0 {
                terminal.insert((receipt.authored_index, receipt.source_slot));
            }
        }
        let economy = session.backend().campaign.simulation().world_objects();
        assert!(first_impact_occurrences.iter().all(|&(slot, generation)| {
            economy.model17_spawned_children().iter().all(|impact| {
                impact.source_entity_index != slot || economy.slot_generation(slot) != generation
            })
        }));

        for _ in 2..16 {
            for receipt in fire_real_player_fireball_at_bee_swarm_for_test(
                &mut session,
                BEE_ROWS[0],
                &BEE_ROWS,
            ).recipients {
                assert_eq!(receipt.life_after, receipt.life_before.wrapping_sub(250));
                exact_damage += receipt.life_before - receipt.life_after;
                if receipt.life_after < 0 {
                    terminal.insert((receipt.authored_index, receipt.source_slot));
                }
            }
            if !terminal.is_empty() {
                break;
            }
        }
        assert!(!terminal.is_empty());
        assert_eq!(exact_damage % 250, 0);

        for _ in 0..24 {
            let live_rows = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .filter_map(|bee| bee.authored_index())
                .collect::<BTreeSet<_>>();
            if terminal.iter().all(|(row, _)| !live_rows.contains(row)) {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .all(|bee| !terminal
                    .iter()
                    .any(|(row, _)| bee.authored_index() == Some(*row)))
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    crate::native_world::EconomyEvent::DeathBurstSpawned {
                        parent_entity_index,
                        ..
                    } if terminal.iter().any(|(_, source_slot)| source_slot == parent_entity_index)
                ))
        );

        let saw_miss = fire_real_public_fireball_away_from_bee_swarm_for_test(&mut session);
        let aimed_row = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .bee_creatures()
            .iter()
            .filter(|bee| bee.active && bee.drawing_enabled && bee.life >= 0)
            .filter_map(|bee| bee.authored_index().filter(|row| BEE_ROWS.contains(row)))
            .min()
            .expect("the deliberate miss retains a live package Bee");
        let later_receipts =
            fire_real_player_fireball_at_bee_swarm_for_test(&mut session, aimed_row, &BEE_ROWS).recipients;
        let saw_later_hit = !later_receipts.is_empty();
        for receipt in later_receipts {
            assert_eq!(receipt.life_after, receipt.life_before.wrapping_sub(250));
        }
        let census = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .bee_creatures()
            .iter()
            .filter_map(|bee| {
                bee.authored_index()
                    .filter(|row| BEE_ROWS.contains(row))
                    .map(|row| (row, bee.source_entity_index, bee.life, bee.action))
            })
            .collect::<Vec<_>>();
        let economy = session.backend().campaign.simulation().world_objects();
        let canonical_slots = economy
            .live_arena_slots()
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        for bee in economy
            .bee_creatures()
            .iter()
            .filter(|bee| bee.active && bee.drawing_enabled)
        {
            assert_eq!(
                canonical_slots.get(&bee.source_entity_index),
                Some(&crate::native_world::ArenaObjectKind::BeeCreature),
                "every live typed Bee must remain the canonical current occupant of its numeric source slot: bee={bee:?}, generation={}, occupant={:?}",
                economy.slot_generation(bee.source_entity_index),
                canonical_slots.get(&bee.source_entity_index),
            );
        }
        assert!(
            saw_miss && saw_later_hit,
            "an ordinary moving-swarm miss must be followed by a later exact package-Bee hit: miss={saw_miss}, later_hit={saw_later_hit}, census={census:?}"
        );
    }
