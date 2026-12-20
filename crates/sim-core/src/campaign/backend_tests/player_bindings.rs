

    #[test]
    fn campaign_backend_consumes_published_flight_tuning_across_level_packages() {
        let catalog = default_catalog().unwrap();
        for (ordinal, root) in [
            level_one_descriptor_fixture_path(),
            descriptor_fixture_path(),
            level_three_descriptor_fixture_path(),
        ]
        .into_iter()
        .enumerate()
        {
            let base = load_mc2_campaign(&root, &catalog).unwrap();
            let workspace_root = temporary_workspace_path(&format!("campaign-flight-{ordinal}"));
            let store =
                WorkspaceStore::create(&workspace_root, "campaign-flight-authoring", base.clone())
                    .unwrap();
            let mut existing = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(base.clone()),
                40 + u64::try_from(ordinal).unwrap(),
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            let initial = existing.snapshot();

            let speed_16 = publish_player_max_forward_speed(
                &store,
                &catalog,
                &base,
                &format!("publish-speed-16-{ordinal}"),
                16,
            );
            let speed_48 = publish_player_max_forward_speed(
                &store,
                &catalog,
                &speed_16,
                &format!("publish-speed-48-{ordinal}"),
                48,
            );
            assert_eq!(existing.identity().definition_hash, base.definition_hash());
            assert_eq!(existing.identity().generation, 1);
            let accelerate = GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                ..GameCommand::default()
            };
            for _ in 0..4 {
                existing.step(guard(&existing), accelerate.clone()).unwrap();
            }
            assert_eq!(existing.snapshot().value.player_motion.target_speed, 64);

            let reopened = existing
                .reopen(guard(&existing), Arc::new(speed_16.clone()))
                .unwrap();
            assert_eq!(reopened.identity.generation, 2);
            assert_eq!(reopened.identity.definition_revision, 2);
            assert_eq!(reopened.value, initial.value);
            for _ in 0..4 {
                existing.step(guard(&existing), accelerate.clone()).unwrap();
            }
            let capped_16 = existing.snapshot();
            assert_eq!(capped_16.value.player_motion.target_speed, 16);
            assert_eq!(capped_16.value.player_motion.actual_speed, 16);

            let mut authored_48 = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(speed_48),
                50 + u64::try_from(ordinal).unwrap(),
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            for _ in 0..4 {
                authored_48
                    .step(guard(&authored_48), accelerate.clone())
                    .unwrap();
            }
            let capped_48 = authored_48.snapshot();
            assert_eq!(capped_48.value.player_motion.target_speed, 48);
            assert_eq!(capped_48.value.player_motion.actual_speed, 48);
            assert_ne!(capped_48.value.player_pose, capped_16.value.player_pose);

            authored_48.reset(guard(&authored_48)).unwrap();
            for _ in 0..4 {
                authored_48
                    .step(guard(&authored_48), accelerate.clone())
                    .unwrap();
            }
            assert_eq!(authored_48.snapshot().value, capped_48.value);

            std::fs::remove_dir_all(&workspace_root).unwrap();
        }
    }

    #[test]
    fn campaign_backend_binds_strict_forward_acceleration_across_level_packages_and_reset() {
        const ACCELERATION_ID: &str = "flight.player.forward_acceleration";
        let catalog = default_catalog().unwrap();
        let acceleration_id = SemanticId::parse(ACCELERATION_ID).unwrap();
        for (ordinal, root) in [
            level_one_descriptor_fixture_path(),
            descriptor_fixture_path(),
            level_three_descriptor_fixture_path(),
        ]
        .into_iter()
        .enumerate()
        {
            let base = load_mc2_campaign(&root, &catalog).unwrap();
            assert_eq!(
                base.value(&acceleration_id),
                Some(&SemanticValue::Integer(i64::from(crate::SPEED_STEP)))
            );
            let descriptor = base
                .semantic_descriptor(&catalog, &acceleration_id)
                .expect("qualified campaign package exposes forward acceleration");
            assert_eq!(descriptor.access, Access::Writable);
            assert_eq!(descriptor.minimum, Some(1));
            assert_eq!(descriptor.maximum, Some(i64::from(i16::MAX)));

            let workspace_root =
                temporary_workspace_path(&format!("campaign-forward-acceleration-{ordinal}"));
            let store = WorkspaceStore::create(
                &workspace_root,
                "campaign-forward-acceleration-authoring",
                base.clone(),
            )
            .unwrap();
            let before_negative = store.state_bytes().unwrap();
            let invalid = ChangeSetBuilder::new(
                "campaign-forward-acceleration-authoring",
                &base,
                format!("reject-zero-forward-acceleration-{ordinal}"),
                RequestedTiming::SessionReset,
            )
            .set_integer_from(
                IntegerParameter::PlayerForwardAcceleration,
                i64::from(crate::SPEED_STEP),
                0,
            )
            .build()
            .unwrap();
            let invalid_validation = store.validate(&catalog, invalid).unwrap();
            assert!(!invalid_validation.accepted);
            assert_eq!(store.state_bytes().unwrap(), before_negative);

            let change_set = ChangeSetBuilder::new(
                "campaign-forward-acceleration-authoring",
                &base,
                format!("halve-forward-acceleration-{ordinal}"),
                RequestedTiming::SessionReset,
            )
            .set_integer_from(
                IntegerParameter::PlayerForwardAcceleration,
                i64::from(crate::SPEED_STEP),
                8,
            )
            .build()
            .unwrap();
            let (validation, diff) = store.diff(&catalog, change_set.clone()).unwrap();
            assert!(validation.accepted, "{:#?}", validation.diagnostics);
            assert_eq!(
                diff.iter()
                    .map(|entry| (entry.id.as_str(), &entry.before, &entry.after))
                    .collect::<Vec<_>>(),
                vec![(
                    ACCELERATION_ID,
                    &SemanticValue::Integer(16),
                    &SemanticValue::Integer(8),
                )]
            );
            assert_eq!(store.state_bytes().unwrap(), before_negative);

            let mut session = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(base.clone()),
                140 + u64::try_from(ordinal).unwrap(),
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            store
                .apply(
                    &catalog,
                    change_set,
                    &validation.receipt_hash,
                    PublicationFault::None,
                )
                .unwrap();
            let published = store.active_definition().unwrap();
            assert_eq!(
                published.semantic_target_value(&acceleration_id),
                Some(SemanticValue::Integer(8))
            );

            let accelerate = GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                ..GameCommand::default()
            };
            session.step(guard(&session), accelerate.clone()).unwrap();
            assert_eq!(
                (
                    session.snapshot().value.player_motion.target_speed,
                    session.snapshot().value.player_motion.actual_speed,
                ),
                (16, 16),
                "publication leaves the already-open package authority unchanged"
            );

            session
                .reopen(guard(&session), Arc::new(published))
                .unwrap();
            session.step(guard(&session), accelerate.clone()).unwrap();
            let authored_step = session.snapshot().value;
            assert_eq!(
                (
                    authored_step.player_motion.target_speed,
                    authored_step.player_motion.actual_speed,
                ),
                (8, 8),
                "ordinary input decode and entity integration consume the authored step"
            );

            session.reset(guard(&session)).unwrap();
            session.step(guard(&session), accelerate).unwrap();
            assert_eq!(session.snapshot().value, authored_step);

            std::fs::remove_dir_all(&workspace_root).unwrap();
        }
    }

    #[test]
    fn campaign_backend_binds_package_present_goat_policy_across_reopen_and_reset() {
        let catalog = default_catalog().unwrap();
        let policy_id = SemanticId::parse(ENEMY_DEFAULT_POLICY_ID).unwrap();
        let mut expected_vigilant = GoatBehaviorConfig::LEVEL_ONE;
        expected_vigilant.perception_cadence = 1;
        expected_vigilant.perception_radius = u16::MAX;
        expected_vigilant.perception_half_angle = 1_025;
        expected_vigilant.behavior_flags |= 0x10;

        for (ordinal, root, expected_goats) in [
            (0_u64, level_one_descriptor_fixture_path(), 33_usize),
            (1_u64, descriptor_fixture_path(), 36_usize),
            (2_u64, level_three_descriptor_fixture_path(), 11_usize),
        ] {
            let base = load_mc2_campaign(&root, &catalog).unwrap();
            assert_eq!(
                base.value(&policy_id),
                Some(&SemanticValue::Enum("classic_goat_v1".to_owned()))
            );
            assert_eq!(
                base.semantic_descriptor(&catalog, &policy_id)
                    .unwrap()
                    .access,
                Access::Writable
            );
            assert_eq!(
                base.level_definition()
                    .unwrap()
                    .entities()
                    .iter()
                    .filter(|entity| {
                        entity.kind() == LevelEntityKind::Creature(CreatureKind::Goat)
                    })
                    .count(),
                expected_goats
            );

            let workspace_root =
                temporary_workspace_path(&format!("campaign-goat-policy-{ordinal}"));
            let store = WorkspaceStore::create(
                &workspace_root,
                "campaign-goat-policy-authoring",
                base.clone(),
            )
            .unwrap();
            let mut old = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(base.clone()),
                80 + ordinal * 2,
                Mc2CampaignInputs::new(&root),
            )
            .unwrap_or_else(|error| {
                panic!("qualified campaign {ordinal} failed to open: {error:?}")
            });
            let mut authored = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(base.clone()),
                81 + ordinal * 2,
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            let vigilant = publish_enemy_goat_policy(
                &store,
                &catalog,
                &base,
                &format!("publish-vigilant-goat-policy-{ordinal}"),
                "vigilant_goat_v1",
            );

            assert_eq!(old.identity().definition_hash, base.definition_hash());
            assert_eq!(
                old.backend().campaign.simulation().goat_behavior_config(),
                GoatBehaviorConfig::LEVEL_ONE
            );
            let reopened = authored
                .reopen(guard(&authored), Arc::new(vigilant.clone()))
                .unwrap();
            assert_eq!(reopened.identity.generation, 2);
            assert_eq!(reopened.identity.definition_revision, 2);
            assert_eq!(
                authored
                    .backend()
                    .campaign
                    .simulation()
                    .goat_behavior_config(),
                expected_vigilant
            );
            let authored_frame_zero = authored.snapshot().value;
            authored.reset(guard(&authored)).unwrap();
            assert_eq!(authored.snapshot().value, authored_frame_zero);
            assert_eq!(
                authored
                    .backend()
                    .campaign
                    .simulation()
                    .goat_behavior_config(),
                expected_vigilant
            );

            if ordinal == 0 {
                old.step(guard(&old), GameCommand::default()).unwrap();
                authored
                    .step(guard(&authored), GameCommand::default())
                    .unwrap();
                let old_campaign = &old.backend().campaign;
                let authored_campaign = &authored.backend().campaign;
                let engagements = |campaign: &CampaignSession| {
                    campaign
                        .events()
                        .iter()
                        .filter_map(|event| match event {
                            Mc2DispatchEvent::Goat { events, .. } => Some(events.as_ref()),
                            _ => None,
                        })
                        .flatten()
                        .filter(|event| {
                            matches!(event, GoatStepEvent::EngagementBoundaryReached { .. })
                        })
                        .count()
                };
                assert_eq!(engagements(old_campaign), 0);
                let authored_engagements = engagements(authored_campaign);
                assert!(authored_engagements > 0);

                let old_snapshot = old.snapshot().value;
                let authored_snapshot = authored.snapshot().value;
                assert_eq!(authored_snapshot.tick, old_snapshot.tick);
                assert_eq!(authored_snapshot.terrain_hash, old_snapshot.terrain_hash);
                assert_eq!(authored_snapshot.player_pose, old_snapshot.player_pose);
                assert_eq!(authored_snapshot.player_motion, old_snapshot.player_motion);
                assert_eq!(
                    authored_campaign.simulation().source_global_rng(),
                    old_campaign.simulation().source_global_rng()
                );

                let player_entity_index =
                    authored_campaign.simulation().shared_spells().players()[0].entity_index;
                let old_goats = old_campaign.simulation().goats();
                let authored_goats = authored_campaign.simulation().goats();
                let mut changed = 0;
                for (old_goat, authored_goat) in old_goats.iter().zip(authored_goats) {
                    assert_eq!(
                        authored_goat.behavior_flags,
                        expected_vigilant.behavior_flags
                    );
                    let mut normalized = authored_goat.clone();
                    normalized.behavior_flags = old_goat.behavior_flags;
                    if &normalized == old_goat {
                        continue;
                    }
                    changed += 1;
                    assert_eq!(authored_goat.action, 14);
                    assert_eq!(authored_goat.stage_var_2, 10);
                    assert_eq!(authored_goat.target_entity_index, Some(player_entity_index));
                    assert_eq!(authored_goat.rng, old_goat.rng);
                    normalized.action = old_goat.action;
                    normalized.stage_var_2 = old_goat.stage_var_2;
                    normalized.target_entity_index = old_goat.target_entity_index;
                    normalized.actual_speed = old_goat.actual_speed;
                    assert_eq!(&normalized, old_goat);
                }
                assert_eq!(changed, authored_engagements);

                let authored_after_step = authored.snapshot().value;
                authored.reset(guard(&authored)).unwrap();
                authored
                    .step(guard(&authored), GameCommand::default())
                    .unwrap();
                assert_eq!(authored.snapshot().value, authored_after_step);
            }

            std::fs::remove_dir_all(workspace_root).unwrap();
        }

        // No-Claim: this proves the package-present Goat policy binding for
        // the three qualified definitions and one exact ordinary Level-1
        // engagement decision through publication, reopen, and reset. It
        // does not author Goat placement/population, damage/death, movement
        // parameters, other creature families, or prove an organic campaign.
    }

    #[test]
    fn campaign_backend_binds_real_reset_goat_max_life_before_ordinary_damage_after_reopen_and_reset()
     {
        use crate::Position;

        const PACKAGE_MAX_LIFE: u32 = 600;
        const AUTHORED_MAX_LIFE: u32 = 1_200;
        const DAMAGE: i32 = 700;

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let goat = sim_definition::adapter::stable_entity_id("creature.goat.at_110_38").unwrap();
        let target = base.level_definition().unwrap().entity(&goat).unwrap();
        assert_eq!(
            target.creature_health().map(|health| (
                health.default_max_life(),
                health.max_life(),
                health.max_life_access(),
            )),
            Some((
                PACKAGE_MAX_LIFE,
                PACKAGE_MAX_LIFE,
                LevelEntityParameterAccess::SessionReset,
            ))
        );
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == GOAT_MAX_LIFE_CAPABILITY_ID && requirement.exact_version == 1
        }));

        let workspace_root = temporary_workspace_path("campaign-goat-max-life");
        let store = WorkspaceStore::create(&workspace_root, "campaign-goat-max-life", base.clone())
            .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            96,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let goat_slot = session
            .backend()
            .campaign
            .simulation()
            .goats()
            .iter()
            .find(|candidate| candidate.position.x >> 8 == 110 && candidate.position.y >> 8 == 38)
            .map(|candidate| candidate.entity_index)
            .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-goat-max-life",
            &base,
            "raise-one-level-one-goat-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(goat.clone(), PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
        .build()
        .unwrap();
        let validation = store.validate(&catalog, change_set.clone()).unwrap();
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let published = store.active_definition().unwrap();

        let inspect = |session: &GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend().campaign.simulation();
            let typed = compatibility
                .goats()
                .iter()
                .find(|candidate| candidate.entity_index == goat_slot)
                .unwrap();
            let raw = &compatibility.entities()[usize::from(goat_slot)];
            (
                typed.max_life,
                typed.life,
                typed.action,
                raw.max_life,
                raw.life,
            )
        };
        let damage = |session: &mut GameSession<Mc2CampaignBackend>| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .submit_goat_damage(goat_slot, DAMAGE, attacker)
                .unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        };

        assert_eq!(
            inspect(&session),
            (600, 600, 15, 600, 600),
            "publication must not mutate the already-open Goat authority"
        );
        damage(&mut session);
        let package_after_damage = inspect(&session);
        assert_eq!(package_after_damage.1, -100);
        assert_eq!(package_after_damage.2, 12);

        let reopened = session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        assert_eq!(inspect(&session), (1_200, 1_200, 15, 1_200, 1_200));
        let authored_frame_zero = session.snapshot().value;
        damage(&mut session);
        let authored_after_damage = inspect(&session);
        assert_eq!(authored_after_damage.1, 500);
        assert_ne!(authored_after_damage.2, 12);

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value, authored_frame_zero);
        assert_eq!(inspect(&session), (1_200, 1_200, 15, 1_200, 1_200));
        damage(&mut session);
        assert_eq!(inspect(&session).1, 500);

        const LETHAL_VISIT_MAX_LIFE: u32 = 200;
        let changes = ChangeSetBuilder::new(
            "campaign-goat-max-life",
            &published,
            "admit-a-lethal-paid-fireball-visit",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(goat, AUTHORED_MAX_LIFE, LETHAL_VISIT_MAX_LIFE)
        .build()
        .unwrap();
        let validation = store.validate(&catalog, changes.clone()).unwrap();
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                changes,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let lethal_visit = store.active_definition().unwrap();

        // The same authored combat property also reaches a real paid public
        // producer. Each definition gets one fixed incoming Fireball; no Goat
        // state, life, source timer or RNG is changed to manufacture a hit.
        for (definition, maximum) in [
            (base.clone(), PACKAGE_MAX_LIFE as i32),
            (published.clone(), AUTHORED_MAX_LIFE as i32),
            (lethal_visit, LETHAL_VISIT_MAX_LIFE as i32),
        ] {
            use crate::game_session::{ActorLifecycle, ActorPageRequest, MAX_ACTOR_PAGE_SIZE};
            let mut public = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(definition),
                96,
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            let sim = public.backend().campaign.simulation();
            let target = sim
                .goats()
                .iter()
                .find(|goat| goat.entity_index == goat_slot)
                .unwrap()
                .clone();
            assert_eq!((target.max_life, target.life), (maximum, maximum));
            let target_handle = sim.source_arena().handle(goat_slot).unwrap();
            let lifetime = public
                .backend()
                .actor_lifetime_id(guard(&public), target_handle);
            let observe = |session: &GameSession<Mc2CampaignBackend>| {
                session
                    .actors(
                        guard(session),
                        ActorPageRequest::new(0, MAX_ACTOR_PAGE_SIZE).unwrap(),
                    )
                    .unwrap()
                    .value
                    .actors
                    .into_iter()
                    .find(|row| row.actor == lifetime)
            };
            let entry = observe(&public).expect("the page contains the actual reset Goat");
            assert_eq!(
                (entry.max_life, entry.life, entry.lifecycle),
                (Some(maximum), Some(maximum), ActorLifecycle::Alive)
            );
            assert_eq!(
                entry.entity_id.as_ref().map(|id| id.as_str()),
                Some("creature.goat.at_110_38")
            );
            let player = sim.state.entity_index;
            let player_handle = sim.source_arena().handle(player).unwrap();
            let holder = sim.shared_spells().local_player().enabled_spell_holders[0];
            let holder_handle = sim.source_arena().handle(holder).unwrap();
            let shared = sim.shared_spells();
            let holder_packet = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|row| row.index == holder)
                .unwrap();
            let fireball = crate::level_definition::FIREBALL_PROPERTIES.tiers[0];
            // Holder manaRegen is sub68D50's Castle requirement, not the
            // player's debit. sub68DE0 queues maxMana on the parent only
            // after the actual launch; later player upkeep consumes it.
            assert_eq!(holder_packet.mana_regen, fireball.castle_mana_required);
            assert_eq!(holder_packet.max_mana, fireball.mana_cost);
            // Put the real launch axis above this Goat, including its actual
            // typed collision offset. Invert the ordinary left-hand256 offset
            // once, as in the retained Firefly public-shot boundary below.
            let target_top = Position {
                z: target
                    .position
                    .z
                    .wrapping_add(target.collision_vertical_offset)
                    .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET),
                ..target.position
            };
            let hand = Position {
                z: target_top.z.wrapping_add(1024),
                ..target_top
            };
            let aim = crate::combat::projectile::projectile_guidance_angles(hand, target_top);
            let mut position = Position {
                z: hand.z.wrapping_sub(sim.state.entity_fov),
                ..hand
            };
            let auxiliary = sim.shared_spells().beyond_sight_auxiliary().next_entity;
            let hand_yaw = aim.0.wrapping_sub(auxiliary).wrapping_sub(512);
            crate::move_entity(&mut position, hand_yaw.wrapping_add(1024), 0, 256);
            let sim = public.backend_mut().campaign.simulation_mut();
            sim.set_entity_position(player, position).unwrap();
            sim.state.actual_speed = 0;
            sim.state.target_speed = 0;
            sim.set_level2_player_aim_for_test(aim.0, aim.1);
            let mut no_cast = public.backend().campaign.clone();
            let tuning = public.backend().flight_binding.tuning();
            let resource_visits = |sim: &crate::native_world::Mc2Simulation| {
                sim.cf10_production_schedule_receipts()
                    .into_iter()
                    .filter_map(|receipt| match receipt {
                        crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                            slot,
                            original,
                            current: crate::campaign::schedule::CurrentOccupant::Known { selector, .. },
                            ..
                        } if slot == holder || slot == player => Some((
                            slot,
                            original.observed_player_resources()?,
                            selector.observed_player_resources()?,
                        )),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            crate::native_world::area_damage::start_fireball_launch_trace();
            crate::native_world::start_fireball_terminal_trace();
            crate::native_world::area_damage::start_effect_damage_trace(goat_slot);
            public
                .step(
                    guard(&public),
                    GameCommand {
                        cast_left: true,
                        ..Default::default()
                    },
                )
                .unwrap();
            let mut elapsed = 1;
            let mut accepted = crate::native_world::area_damage::take_effect_damage_trace();
            let mut terminals = crate::native_world::take_fireball_terminal_trace();
            let launches = crate::native_world::area_damage::take_fireball_launch_trace();
            let own_launches = launches
                .iter()
                .copied()
                .filter(|(_, _, owner)| *owner == player)
                .collect::<Vec<_>>();
            assert_eq!(
                own_launches.len(),
                1,
                "one paid public Fireball: {launches:?}"
            );
            let (shot, shot_generation, _) = own_launches[0];
            let sim = public.backend().campaign.simulation();
            let mut payment_visits = resource_visits(sim);
            let (_, before_charge, after_charge) = payment_visits.iter()
                .find(|(slot, _, _)| *slot == holder)
                .expect("the actual public holder receives its source callback");
            assert_eq!(before_charge.0, player_handle);
            assert!(before_charge.1 >= fireball.mana_cost);
            assert_eq!(*after_charge, (
                player_handle,
                before_charge.1,
                if before_charge.2 >= 0 { -fireball.mana_cost }
                else { before_charge.2.wrapping_sub(fireball.mana_cost) },
                before_charge.3,
            ), "the successful holder queues the exact source charge before later upkeep");
            let mut mana_after_turn = vec![sim.shared_spells().player_entity().mana];
            let mut visits = Vec::new();
            for _ in 0..12 {
                let sim = public.backend().campaign.simulation();
                assert!(
                    sim.dispatch_events()
                        .iter()
                        .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "{:?}",
                    sim.dispatch_events()
                );
                assert_eq!(sim.source_arena().handle(player), Some(player_handle));
                assert_eq!(sim.source_arena().handle(holder), Some(holder_handle));
                let goat = sim
                    .goats()
                    .iter()
                    .find(|goat| goat.entity_index == goat_slot)
                    .unwrap();
                visits.push((
                    goat.position,
                    goat.life,
                    goat.pending_damage,
                    goat.pending_attacker,
                ));
                if goat.life < maximum {
                    break;
                }
                crate::native_world::start_fireball_terminal_trace();
                crate::native_world::area_damage::start_effect_damage_trace(goat_slot);
                public.step(guard(&public), GameCommand::default()).unwrap();
                elapsed += 1;
                terminals.extend(crate::native_world::take_fireball_terminal_trace());
                accepted.extend(crate::native_world::area_damage::take_effect_damage_trace());
                let sim = public.backend().campaign.simulation();
                payment_visits.extend(resource_visits(sim));
                mana_after_turn.push(sim.shared_spells().player_entity().mana);
            }
            let impact_births =
                crate::native_world::area_damage::take_fireball_impact_birth_trace();
            let terminal = terminals.iter().find(|terminal| terminal.projectile.source_slot == shot
                && terminal.projectile.generation == shot_generation && terminal.owner == player
                && terminal.target_handle == Some(target_handle)
                && terminal.collision_target == Some(goat_slot))
                .unwrap_or_else(|| panic!("actual Fireball must collide with original Goat: max={maximum} aim={aim:?} target={target:?} launches={launches:?} terminals={terminals:?} visits={visits:?}"));
            let impact = terminal
                .impact
                .expect("the same real collision produces its ordinary impact");
            assert!(impact_births.contains(&(
                impact.source_slot,
                impact.generation,
                shot,
                shot_generation,
                player
            )));
            let owned_write = accepted.iter().find(|receipt| receipt.source_scoped
                && receipt.source_slot == Some(impact.source_slot)
                && receipt.target_slot == goat_slot && receipt.target_generation == target_handle.generation
                && receipt.pulse.owner == player && receipt.pulse.payload == 250
                && receipt.mailbox_after == Some((250, player))
                && receipt.mailbox_before != receipt.mailbox_after
                && (receipt.source_raw_impact.as_ref().is_some_and(|(generation, packet)|
                    *generation == impact.generation && (packet.class, packet.model) == (10, 0))
                    || receipt.source_impact.as_ref().is_some_and(|(generation, packet)|
                        *generation == impact.generation && (packet.source_class, packet.model) == (10, 0))))
                .unwrap_or_else(|| panic!("the actual impact generation must write the original Goat mailbox: impact={impact:?} receipts={accepted:?} visits={visits:?}"));
            assert!(owned_write.target_in_scanned_cells);
            let sim = public.backend().campaign.simulation();
            let goat = sim
                .goats()
                .iter()
                .find(|goat| goat.entity_index == goat_slot)
                .unwrap();
            assert_eq!(sim.source_arena().handle(goat_slot), Some(target_handle));
            assert_eq!(
                (goat.max_life, goat.life),
                (maximum, maximum - 250),
                "the authored600/1200 maximum changes real combat: visits={visits:?}"
            );
            assert_eq!((goat.pending_damage, goat.pending_attacker), (250, 0));
            assert_eq!(
                goat.current_attacker, player as i16,
                "the first observed subtraction retains the accepted mailbox owner"
            );
            assert_eq!(sim.entities()[usize::from(goat_slot)].life, goat.life);
            let hit = observe(&public).expect("the paid hit retains the same observed lifetime");
            let lethal = maximum == LETHAL_VISIT_MAX_LIFE as i32;
            assert_eq!(hit.life, Some(maximum - 250));
            assert_eq!(
                hit.lifecycle,
                if lethal {
                    ActorLifecycle::Dying
                } else {
                    ActorLifecycle::Alive
                }
            );
            let (_, before_debit, after_debit) = payment_visits.iter()
                .find(|(slot, before, _)| *slot == player && before.2 <= -fireball.mana_cost)
                .unwrap_or_else(|| panic!("the player must actually consume the queued paid charge: {payment_visits:?}"));
            assert_eq!(before_debit.0, player_handle);
            assert_eq!(after_debit.0, player_handle);
            assert!(before_debit.1 >= fireball.mana_cost);
            assert_eq!(after_debit.1, before_debit.1.wrapping_add(before_debit.2)
                .clamp(0, before_debit.3));
            assert!(before_debit.1 - after_debit.1 >= fireball.mana_cost);
            let mut paid_balance_difference = false;
            for turn in 0..elapsed {
                no_cast.step_with_tuning(PlayerCommand::default(), CAMPAIGN_SPEED_INDEX, tuning);
                assert!(
                    no_cast
                        .simulation()
                        .dispatch_events()
                        .iter()
                        .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
                );
                paid_balance_difference |= no_cast.simulation().shared_spells().player_entity().mana
                    .saturating_sub(mana_after_turn[turn]) >= fireball.mana_cost;
            }
            assert!(paid_balance_difference,
                "equal-elapsed no-cast must retain at least the actual paid cost: cast={mana_after_turn:?} visits={payment_visits:?}");
            assert_eq!(
                no_cast.simulation().source_arena().handle(goat_slot),
                Some(target_handle)
            );
            assert_eq!(
                no_cast
                    .simulation()
                    .goats()
                    .iter()
                    .find(|goat| goat.entity_index == goat_slot)
                    .unwrap()
                    .life,
                maximum,
                "equal-elapsed no-cast retains the published maximum"
            );

            if lethal {
                let mut hidden = false;
                let mut reclaimed = false;
                for _ in 0..32 {
                    public.step(guard(&public), GameCommand::default()).unwrap();
                    let sim = public.backend().campaign.simulation();
                    match observe(&public) {
                        Some(row) => {
                            assert_eq!(row.entity_id, entry.entity_id);
                            assert!(matches!(
                                row.lifecycle,
                                ActorLifecycle::Dying | ActorLifecycle::Hidden
                            ));
                            hidden |= row.lifecycle == ActorLifecycle::Hidden;
                        }
                        None => {
                            assert!(sim.source_arena().resolve(target_handle).is_none());
                            reclaimed = true;
                            break;
                        }
                    }
                }
                assert!(
                    hidden && reclaimed,
                    "the paid lethal hit reaches hidden publication then reclaim"
                );

                // The reclaim pass may itself allocate the newly freed
                // address. Otherwise let the ordinary left hand run through
                // its tier-zero Fireball cooldown.
                let current = |session: &GameSession<Mc2CampaignBackend>| {
                    session
                        .backend()
                        .campaign
                        .simulation()
                        .source_arena()
                        .handle(goat_slot)
                };
                let mut replacement = current(&public);
                for _ in 0..12 {
                    if replacement.is_some() {
                        break;
                    }
                    public
                        .step(
                            guard(&public),
                            GameCommand {
                                cast_left: true,
                                ..Default::default()
                            },
                        )
                        .unwrap();
                    replacement = current(&public);
                }
                let arena = public.backend().campaign.simulation().source_arena();
                let replacement = replacement.unwrap_or_else(|| {
                    panic!(
                        "ordinary continuation did not reallocate retired Goat {target_handle:?}; free head {:?}",
                        arena.free_source_slots().last(),
                    )
                });
                assert_eq!(replacement.source_slot, target_handle.source_slot);
                assert_ne!(replacement.generation, target_handle.generation);
                assert!(arena.resolve(target_handle).is_none());
                let occupant = arena.resolve(replacement).expect("new occupant is current");
                let replacement_id = public.backend().actor_lifetime_id(guard(&public), replacement);
                assert_ne!(replacement_id, lifetime);
                let page = public
                    .actors(
                        guard(&public),
                        ActorPageRequest::new(0, MAX_ACTOR_PAGE_SIZE).unwrap(),
                    )
                    .unwrap()
                    .value;
                let contains = |id| page.actors.iter().any(|row| row.actor == id);
                assert!(
                    !contains(lifetime),
                    "the old Goat lifetime cannot reappear on reuse"
                );

                use crate::campaign::source_arena::SourceEntityView;
                use crate::native_world::ArenaObjectKind;
                let (is_goat, description) = match occupant {
                    SourceEntityView::Dynamic(ArenaObjectKind::AuthoredClass5) => {
                        let actor = arena
                            .authored_class5()
                            .iter()
                            .find(|row| row.source_entity_index == goat_slot && row.active)
                            .expect("current authored class-5 replacement");
                        (
                            actor.model == crate::goat::GOAT_MODEL,
                            format!("authored class 5 model {}", actor.model),
                        )
                    }
                    SourceEntityView::Dynamic(kind) => (false, format!("dynamic {kind:?}")),
                    SourceEntityView::Imported(row) => (
                        (row.class, row.model) == (crate::goat::GOAT_CLASS, crate::goat::GOAT_MODEL),
                        format!("class {} model {}", row.class, row.model),
                    ),
                };
                assert_eq!(
                    contains(replacement_id),
                    is_goat,
                    "only current Goats belong in this page"
                );
                eprintln!(
                    "paid Goat reclaim reuse at tick {}: {target_handle:?} -> {replacement:?}, {description}",
                    public.identity().tick,
                );
            }
        }

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 1 Goat's guarded
        // maximum-life publication, old-session isolation, explicit
        // reopen/reset materialization, ordinary mailbox vectors and one real
        // paid public Fireball against each bound maximum. The controlled
        // lethal maximum follows the same bound actor through reclaim and
        // ordinary address reuse. Non-Goat occupants are outside the page.
    }

    #[test]
    fn campaign_backend_moves_real_reset_goat_before_ordinary_visit_after_reopen_and_reset() {
        let package_tile = TilePosition { x: 110, y: 38 };
        let authored_tile = TilePosition { x: 111, y: 38 };

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let goat = sim_definition::adapter::stable_entity_id("creature.goat.at_110_38").unwrap();
        let target = base.level_definition().unwrap().entity(&goat).unwrap();
        assert_eq!(target.position(), package_tile);
        assert_eq!(
            target.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-reset-goat-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-reset-goat-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            97,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let goat_slot = session
            .backend()
            .campaign
            .simulation()
            .goats()
            .iter()
            .find(|candidate| {
                candidate.position.x >> 8 == package_tile.x
                    && candidate.position.y >> 8 == package_tile.y
            })
            .map(|candidate| candidate.entity_index)
            .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-reset-goat-placement",
            &base,
            "move-one-level-one-reset-goat",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(goat, package_tile, authored_tile)
        .build()
        .unwrap();
        let validation = store.validate(&catalog, change_set.clone()).unwrap();
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let published = store.active_definition().unwrap();

        let positions = |session: &GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend().campaign.simulation();
            let typed = compatibility
                .goats()
                .iter()
                .find(|candidate| candidate.entity_index == goat_slot)
                .unwrap();
            let raw = &compatibility.entities()[usize::from(goat_slot)];
            (typed.position, raw.position, typed.phase)
        };
        let package = positions(&session);
        assert_eq!((package.0.x >> 8, package.0.y >> 8), (110, 38));
        assert_eq!(package.0, package.1);

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        let authored = positions(&session);
        assert_eq!((authored.0.x >> 8, authored.0.y >> 8), (111, 38));
        assert_eq!(authored.0, authored.1);
        let authored_frame_zero = session.snapshot().value;

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let visited = positions(&session);
        assert_ne!(visited.0, authored.0);
        assert_eq!(visited.2, authored.2.wrapping_add(1));
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::Goat { source_slot, .. } if *source_slot == goat_slot
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value, authored_frame_zero);
        let reset = positions(&session);
        assert_eq!(reset.0, authored.0);
        assert_eq!(reset.0, reset.1);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 1 Goat placement crosses
        // guarded publication, explicit reopen, the ordinary typed Goat visit,
        // and reset. It does not prove the other 79 Goat
        // placements, authored-group Goat construction, combat, save/replay,
        // or Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_real_authored_goat_variant_at_level_three_group_five_after_reopen_and_reset()
     {
        const GOAT_RECORD: u16 = 166;
        const PACKAGE_MAX_LIFE: u32 = 600;
        const AUTHORED_MAX_LIFE: u32 = 1_200;
        const GROUP_FIVE_ROWS: &[u16] = &[
            166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182,
            183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194,
        ];
        let package_tile = TilePosition { x: 64, y: 69 };
        let authored_tile = TilePosition { x: 65, y: 69 };

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let goat = sim_definition::adapter::stable_entity_id("creature.goat.at_64_69").unwrap();
        let target = base.level_definition().unwrap().entity(&goat).unwrap();
        assert_eq!(target.position(), package_tile);
        assert_eq!(
            target.position_access(),
            LevelEntityPositionAccess::SessionReset
        );
        assert_eq!(
            target.creature_health().map(|health| (
                health.default_max_life(),
                health.max_life(),
                health.max_life_access(),
            )),
            Some((
                PACKAGE_MAX_LIFE,
                PACKAGE_MAX_LIFE,
                LevelEntityParameterAccess::SessionReset,
            ))
        );

        let workspace_root = temporary_workspace_path("campaign-authored-goat-variant");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-authored-goat-variant",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            98,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-authored-goat-variant",
            &base,
            "move-and-strengthen-one-level-three-authored-goat",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(goat.clone(), package_tile, authored_tile)
        .set_entity_max_life_from(goat, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
        .build()
        .unwrap();
        let validation = store.validate(&catalog, change_set.clone()).unwrap();
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let published = store.active_definition().unwrap();

        let construct = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(5)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 5,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_FIVE_ROWS
            )));
            let source = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == GOAT_RECORD)
                .copied()
                .unwrap();
            let typed = compatibility
                .goats()
                .iter()
                .find(|candidate| candidate.entity_index == source.source_entity_index)
                .cloned()
                .unwrap();
            (source, typed)
        };

        let (package_source, package_goat) = construct(&mut session);
        assert_eq!(
            (
                package_source.position.x >> 8,
                package_source.position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );
        assert_eq!((package_source.max_life, package_source.life), (600, 600));
        assert_eq!((package_goat.max_life, package_goat.life), (600, 600));

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let authored_frame_zero = session.snapshot().value;
        let (authored_source, authored_goat) = construct(&mut session);
        assert_eq!(
            (
                authored_source.position.x >> 8,
                authored_source.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        assert_eq!(authored_source.position, authored_goat.position);
        assert_eq!(
            (authored_source.max_life, authored_source.life),
            (1_200, 1_200)
        );
        assert_eq!((authored_goat.max_life, authored_goat.life), (1_200, 1_200));
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .map_chains()
                .is_linked(authored_source.source_entity_index)
        );

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let visited = session
            .backend()
            .campaign
            .simulation()
            .goats()
            .iter()
            .find(|candidate| candidate.entity_index == authored_source.source_entity_index)
            .unwrap();
        assert_eq!(visited.max_life, 1_200);
        assert_eq!(
            visited.phase,
            authored_goat.phase.wrapping_add(1),
            "ordinary Goat dispatch must consume the authored carrier"
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value, authored_frame_zero);
        let (reset_source, reset_goat) = construct(&mut session);
        assert_eq!(reset_source.position, authored_source.position);
        assert_eq!(reset_goat.max_life, 1_200);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-qualified Level 3 group-5
        // boundary and proves one authored Goat's position and maximum life
        // reach its ordinary constructor, typed visit, map link, and reset.
        // It does not prove the other group-5 creatures, organic prior
        // progression, Goat combat/death, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_real_level_one_fireball_cost_to_activation_and_source_charge() {
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == FIREBALL_MANA_COST_CAPABILITY_ID
                && requirement.exact_version == 1
        }));
        let workspace_root = temporary_workspace_path("campaign-fireball-cost-200");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-fireball-authoring", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            61,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        assert_level_one_fireball_cost_mirrors(&session, 100);

        let authored =
            publish_fireball_mana_cost(&store, &catalog, &base, "publish-fireball-cost-200", 200);
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_left: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert_eq!(player_spell_projectile_count(&session), 1);
        let base_projectiles = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .fireball_projectiles()
            .to_vec();
        let base_rng = session.backend().campaign.simulation().source_global_rng();
        let base_effects = session
            .backend()
            .campaign
            .simulation()
            .effect_journal()
            .records()
            .to_vec();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .mana_regen,
            -100,
            "the already-open session must retain its package-default cost"
        );

        let reopened = session
            .reopen(guard(&session), Arc::new(authored.clone()))
            .unwrap();
        assert_eq!(
            (
                reopened.identity.generation,
                reopened.identity.definition_revision
            ),
            (2, 2)
        );
        assert_level_one_fireball_cost_mirrors(&session, 200);
        let authored_frame_zero = session.snapshot().value;
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_left: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert_eq!(player_spell_projectile_count(&session), 1);
        let authored_projectiles = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .fireball_projectiles();
        // The projectile carries one fifth of the mana charged on this cast.
        assert_eq!(base_projectiles.len(), 1);
        assert_eq!(base_projectiles[0].source_mana, 20);
        let mut expected_projectiles = base_projectiles;
        expected_projectiles[0].source_mana = 40;
        assert_eq!(
            authored_projectiles,
            expected_projectiles.as_slice(),
            "mana cost must not rewrite projectile identity or trajectory"
        );
        assert_eq!(
            session.backend().campaign.simulation().source_global_rng(),
            base_rng,
            "mana cost must not alter the accepted-cast RNG schedule"
        );
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .effect_journal()
                .records(),
            base_effects.as_slice(),
            "mana cost must not alter unrelated accepted-cast effects"
        );
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .mana_regen,
            -200
        );

        session.reset(guard(&session)).unwrap();
        assert_level_one_fireball_cost_mirrors(&session, 200);
        assert_eq!(player_spell_projectile_count(&session), 0);
        assert_eq!(session.snapshot().value, authored_frame_zero);
        std::fs::remove_dir_all(workspace_root).unwrap();
        // No-Claim: this proves reset-time cost binding for the already-enabled
        // local Level 1 tier-zero holder through affordability, first-pulse
        // source charge, and projectile construction. It does not author
        // higher tiers, pickup/acquisition, enemy holders, impact/damage,
        // presentation, save migration, or Level 2/3 Fireball ownership.
    }
