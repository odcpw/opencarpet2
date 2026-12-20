

    #[test]
    fn configured_reward_jar_uses_actual_factory_schedule_paid_claim_and_natural_child_cleanup() {
        use crate::campaign::{
            mc2_level_definition::Mc2LevelDefinition,
            schedule::{CurrentOccupant, ScheduleReceipt, SourcePass},
            source_arena::SourceEntityHandle,
        };
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};
        use crate::native_world::{
            EconomyEvent, CampaignSpellState, Mc2Simulation, source_target,
        };
        use crate::native_world::{
            PossessionSourceReceipt, start_possession_trace, take_possession_trace,
        };
        type Game = GameSession<Mc2CampaignBackend>;
        fn sim(game: &Game) -> &Mc2Simulation {
            game.backend().campaign.simulation()
        }
        fn sim_mut(game: &mut Game) -> &mut Mc2Simulation {
            game.backend_mut().campaign.simulation_mut()
        }
        fn step(game: &mut Game, command: GameCommand) {
            game.advance(game.identity().guard(), command).unwrap();
            assert!(
                sim(game)
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                sim(game).dispatch_events()
            );
        }
        fn jar(game: &Game) -> Option<SourceEntityHandle> {
            let rows = sim(game)
                .entities()
                .iter()
                .filter(|row| row.active && (row.class, row.model, row.action) == (10, 91, 98))
                .collect::<Vec<_>>();
            assert!(
                rows.len() <= 1,
                "one configured source91, no shipped occurrence"
            );
            rows.first()
                .map(|row| sim(game).source_arena().handle(row.index).unwrap())
        }
        fn visit_phases(game: &Game, handle: SourceEntityHandle) -> Vec<u8> {
            sim(game)
                .cf10_production_schedule_receipts()
                .into_iter()
                .filter_map(|receipt| match receipt {
                    ScheduleReceipt::CallbackCompleted {
                        slot,
                        pass: SourcePass::UpdateEntities,
                        selector,
                        ..
                    } if slot == handle.source_slot => selector.observed_phase(),
                    _ => None,
                })
                .collect()
        }
        fn settle_original_corridor(game: &mut Game) {
            // Source5B100: actual initial life1 closes the byte-height strip
            // to life3. A positive length/4 step converges within256 visits.
            let handle = sim(game).source_arena().handle(195).unwrap();
            let source = &sim(game).entities()[195];
            assert_eq!((source.class, source.model, source.action), (14, 2, 7));
            assert!(matches!(source.life, 1 | 3));
            let extent = i32::from(source.source_word_96() as i16);
            assert!(((2 * ((extent << 8) + 512) + 128) >> 8) / 4 > 0);
            for _ in 0..256 {
                if sim(game).entities()[195].life == 3 {
                    break;
                }
                step(game, GameCommand::default());
                assert_eq!(sim(game).source_arena().handle(195), Some(handle));
                assert!(
                    jar(game).is_none(),
                    "neutral closure cannot publish group37"
                );
            }
            assert_eq!(sim(game).entities()[195].life, 3);
        }
        let package = std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES")
            .map_or_else(
                || {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj")
                },
                PathBuf::from,
            )
            .join("level4");
        let original =
            CampaignSession::open(&package, CampaignSelection::ordinary(4).unwrap()).unwrap();
        let bytes = std::fs::read(package.join("authored-level.bin")).unwrap();
        let mut features = crate::mission_content::authored_feature::parse_authored_features(&bytes).unwrap();
        assert!(
            !features
                .iter()
                .any(|row| (row.kind, row.subtype) == (10, 91))
        );
        assert!(
            !original
                .simulation()
                .entities()
                .iter()
                .any(|row| row.active && (row.class, row.model) == (10, 91))
        );
        assert_eq!(
            (
                features[582].kind,
                features[582].subtype,
                features[582].activation_group
            ),
            (10, 63, 37)
        );
        let index = features
            .iter()
            .rev()
            .find(|row| row.kind == 0 && row.index != 0)
            .unwrap()
            .index;
        let switch = &original.simulation().entities()[124];
        assert_eq!(
            (switch.class, switch.model, switch.action, switch.source_id),
            (11, 0, 0, 37)
        );
        // One dormant source-language row, outside the closing corridor at the
        // source-admitted approach. Every shipped feature/objective survives.
        let row = &mut features[usize::from(index)];
        row.kind = 10;
        row.subtype = 91;
        row.tile_x = switch.position.x >> 8;
        row.tile_y = switch.position.y.wrapping_sub(768) >> 8;
        row.activation_group = 37;
        let mut configured_bytes = bytes;
        let offset = crate::mission_content::authored_feature::AUTHORED_FEATURE_OFFSET + usize::from(index) * 20;
        for (field, value) in [
            (0, row.kind),
            (2, u16::try_from(row.subtype).unwrap()),
            (4, row.tile_x),
            (6, row.tile_y),
            (8, row.activation_group as u16),
        ] {
            configured_bytes[offset + field..offset + field + 2].copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(
            crate::mission_content::authored_feature::parse_authored_features(&configured_bytes).unwrap(),
            features
        );
        let translated = Mc2LevelDefinition::catalog_binding(
            &configured_bytes,
            CampaignSelection::ordinary(4).unwrap(),
        )
        .unwrap();
        let id = translated
            .item_entity_by_authored_record
            .get(&index)
            .unwrap();
        let item = translated.semantic.entity(id).unwrap();
        assert_eq!(item.kind(), LevelEntityKind::Item(ItemKind::RewardJar));
        assert_eq!(
            item.reward_jar(),
            Some(sim_definition::level_definition::RewardJarDefinition::default())
        );
        let base = original.simulation().semantic_level_definition().unwrap();
        let mut entities = base.entities().to_vec();
        entities.push(item.clone());
        let level = build_level_definition(
            entities,
            base.objectives().to_vec(),
            base.activation_groups().collect(),
        )
        .unwrap();
        let mut bindings = original
            .simulation()
            .configured_source_bindings_for_test(level);
        assert!(
            bindings
                .authored_items
                .insert(index, ItemKind::RewardJar)
                .is_none()
        );
        assert!(
            bindings
                .authored_item_entities
                .insert(index, id.clone())
                .is_none()
        );
        let input = Mc2CampaignInputs::new(&package)
            .with_configured_source_for_test(features.clone(), bindings.clone())
            .unwrap();
        let configured_bindings = bindings.clone();
        let definition = Arc::new(
            load_configured_mc2_campaign_for_test(&input, &default_catalog().unwrap()).unwrap(),
        );
        let mut invalid = features.clone();
        invalid[124].parameter_1 ^= 1;
        assert!(
            GameSession::open(
                &Mc2CampaignAdapter,
                Arc::clone(&definition),
                2091,
                Mc2CampaignInputs::new(&package)
                    .with_configured_source_for_test(invalid, bindings)
                    .unwrap()
            )
            .is_err()
        );
        let mut game =
            GameSession::open(&Mc2CampaignAdapter, Arc::clone(&definition), 2091, input).unwrap();
        assert_eq!(sim(&game).entities(), original.simulation().entities());
        for _ in 0..16 {
            step(&mut game, GameCommand::default());
            assert!(jar(&game).is_none());
        }
        game.reset(guard(&game)).unwrap();
        // Explicit prior learned Possession and player budget; neither claims
        // an earned spell/resource. No NPC, phase, life, objective or RNG edit.
        let mut carry = game.backend().semantic_spell_carry().unwrap();
        if !carry.acquired.contains(&SpellKind::Possession) {
            carry.acquired.push(SpellKind::Possession);
        }
        carry.selected = Some(SpellKind::Possession);
        // Use the existing prior-carry materializer on this configured source
        // baseline. The public save-entry package rebuild is not under test:
        // it reconstructs the owner's original feature bytes, losing this
        // deliberately added dormant row. Preserve every existing tier/XP.
        let families = carry
            .acquired
            .iter()
            .map(|kind| mc2_spell_family(*kind).unwrap())
            .collect::<Vec<_>>();
        sim_mut(&mut game)
            .apply_carried_spell_families(&families, Some(1))
            .unwrap();
        assert_eq!(sim(&game).mission().authored_features(), features);
        assert_eq!(
            sim(&game).configured_source_bindings_for_test(configured_bindings.level.clone()),
            configured_bindings
        );
        for previous in &carry.progression {
            let family = usize::from(mc2_spell_family(previous.spell).unwrap());
            let owner = sim(&game).shared_spells().local_player();
            assert_eq!(
                (
                    owner.persistent_spell_experience[family],
                    owner.runtime_spell_experience[family],
                    owner.spell_unlocked_levels[family],
                    owner.family_selected_tiers[family]
                ),
                (
                    previous.persistent_experience,
                    previous.runtime_experience,
                    previous.unlocked_tier,
                    previous.selected_tier
                )
            );
        }
        assert_eq!(sim(&game).entities()[195].life, 1);
        sim_mut(&mut game)
            .stage_player_mana_for_test(20000)
            .unwrap();
        step(
            &mut game,
            GameCommand {
                assign_spell: Some(SpellAssignment {
                    spell_id: SemanticId::parse("spell.possession").unwrap(),
                    tier: 0,
                    hand: SpellAssignmentHand::Left,
                    holder_actor: None,
                }),
                ..Default::default()
            },
        );
        settle_original_corridor(&mut game);
        let player = sim(&game).state.entity_index;
        let player_handle = sim(&game).source_arena().handle(player).unwrap();
        let holder = sim(&game)
            .shared_spells()
            .local_player()
            .enabled_spell_holders[1];
        let holder = sim(&game).source_arena().handle(holder).unwrap();
        let switch = sim(&game).entities()[124].clone();
        let switch_handle = sim(&game).source_arena().handle(124).unwrap();
        let mut approach = switch.position;
        approach.y = approach.y.wrapping_sub(768);
        approach.z = sim(&game)
            .canonical_terrain()
            .ground_height(approach)
            .checked_add(sim(&game).profile().ground_clearance)
            .unwrap();
        assert!(
            approach.z
                <= sim(&game)
                    .canonical_terrain()
                    .ceiling_height(approach)
                    .unwrap()
                    .checked_sub(sim(&game).profile().ceiling_clearance)
                    .unwrap()
        );
        assert!(
            !sim(&game)
                .canonical_terrain()
                .cave_collision_blocked(approach)
        );
        let extent = |row: &crate::native_world::EntitySnapshot, offset| {
            i16::from_le_bytes(row.record_bytes()[offset..offset + 2].try_into().unwrap())
        };
        let parent = &sim(&game).entities()[usize::from(player)];
        assert!(crate::combat::collision::source_entities_overlap_xy(
            switch.position,
            extent(&switch, 88),
            extent(&switch, 90),
            approach,
            extent(parent, 88),
            extent(parent, 90)
        ));
        sim_mut(&mut game)
            .set_entity_position(player, approach)
            .unwrap();
        let mut activation = false;
        let expected_group = features
            .iter()
            .filter(|row| row.kind != 0 && row.activation_group == 37)
            .map(|row| row.index)
            .collect::<Vec<_>>();
        let mut activation_phases = Vec::new();
        for _ in 0..16 {
            step(&mut game, GameCommand::default());
            for receipt in sim(&game).cf10_production_schedule_receipts() {
                if let ScheduleReceipt::CallbackCompleted {
                    slot: 124,
                    pass: SourcePass::UpdateEntities,
                    selector,
                    ..
                } = receipt
                {
                    activation_phases.push(selector.observed_phase());
                }
            }
            for event in sim(&game).dispatch_events() {
                if let Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot: 124,
                    group: 37,
                    authored_indices,
                    ..
                } = event
                {
                    assert_eq!(
                        authored_indices.as_ref(),
                        expected_group.as_slice(),
                        "complete unchanged source group37 plus exactly one declared jar"
                    );
                    assert!(authored_indices.contains(&582) && authored_indices.contains(&index));
                    activation = true;
                }
            }
            if jar(&game).is_some() {
                break;
            }
        }
        let current_switch = &sim(&game).entities()[124];
        assert!(
            activation,
            "switch124 no activation: source={:?} player={:?} declared={approach:?} phases={activation_phases:?} configured={:?} dispatch={:?}",
            (
                current_switch.class,
                current_switch.model,
                current_switch.action,
                current_switch.control_flags,
                current_switch.phase,
                current_switch.position
            ),
            sim(&game).state.position,
            sim(&game).mission().authored_features()[usize::from(index)],
            sim(&game).dispatch_events()
        );
        assert_eq!(sim(&game).source_arena().handle(124), Some(switch_handle));
        let source = jar(&game).expect("actual source group must construct91");
        let packet = &sim(&game).entities()[usize::from(source.source_slot)];
        assert_eq!(
            (packet.class, packet.model, packet.action, packet.source_id),
            (10, 91, 98, source.source_slot)
        );
        assert_eq!(
            (
                packet.life,
                packet.max_life,
                packet.subspell_index,
                packet.source_dword_10(),
                packet.control_flags
            ),
            (10000, 10000, 200, 0, 1)
        );
        assert!(
            !sim(&game)
                .world_objects()
                .map_chains()
                .is_linked(source.source_slot)
        );
        assert!(
            !sim(&game)
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|dto| dto.entity_index == source.source_slot)
        );
        let position = packet.position;
        // Inspect two consecutive real callbacks: exact15 parent draws and
        // three generic child births per visit, even-only ALL26 source XP.
        let mut sampled = Vec::new();
        let mut saw_even = false;
        let mut saw_odd = false;
        let mut checked_castle_refresh = false;
        for _ in 0..4 {
            let before = sim(&game).entities()[usize::from(source.source_slot)].clone();
            let xp = *sim(&game).shared_spells().spell_experience();
            let owner = sim(&game).shared_spells().local_player();
            let castle_slot = owner.enabled_spell_holders[2];
            let castle_handle = sim(&game).source_arena().handle(castle_slot);
            let castle_before = sim(&game).entities()[usize::from(castle_slot)].clone();
            let castle_tier =
                crate::spell_activation::applied_spell_tier(owner.family_selected_tiers[2]).unwrap();
            let castle_profile = sim(&game)
                .shared_spells()
                .source_spell_profile(
                    sim(&game).source_arena(),
                    castle_before.model,
                    castle_tier,
                    castle_before.source_spell_parent_entity_index(),
                )
                .unwrap();
            let events = sim(&game).world_objects().events().len();
            step(&mut game, GameCommand::default());
            let phases = visit_phases(&game, source);
            if phases.is_empty() {
                continue;
            }
            assert_eq!(phases, vec![before.phase]);
            let after = &sim(&game).entities()[usize::from(source.source_slot)];
            assert_eq!(
                (after.life, after.max_life, after.position, after.phase),
                (10000, 10000, position, before.phase.wrapping_add(1))
            );
            assert_eq!(
                after.entity_rng,
                (0..15).fold(before.entity_rng, |rng, _| rng
                    .wrapping_mul(9377)
                    .wrapping_add(9439))
            );
            let births = sim(&game).world_objects().events()[events..]
                .iter()
                .filter_map(|event| match *event {
                    EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        mana,
                    } if source_entity_index == source.source_slot => Some((sphere_id, mana)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                births.len(),
                3,
                "actual three successful generic constructors"
            );
            let mut rng = before.entity_rng;
            for (id, mana) in births {
                let mut draw = || {
                    rng = rng.wrapping_mul(9377).wrapping_add(9439);
                    rng
                };
                let speed = (draw() % 0x300).max(64) as i16;
                let vertical = ((draw() & 127) + 128) as i16;
                let variant = (draw() % 9).wrapping_sub(1);
                assert_eq!(mana, i32::from(draw() % 0xa00) + 1);
                let yaw = (draw() & 2047) as i16;
                let slot = u16::try_from(id).unwrap();
                let handle = sim(&game).source_arena().handle(slot).unwrap();
                let sphere = sim(&game)
                    .world_objects()
                    .spheres()
                    .iter()
                    .find(|row| row.active && row.source_entity_index == slot)
                    .unwrap();
                assert_eq!(
                    (sphere.max_life, sphere.mana, sphere.entity_rng),
                    (
                        140,
                        mana,
                        slot.wrapping_add(sim(&game).source_global_rng() as u16)
                    )
                );
                assert_ne!(sphere.control_flags & 0x2000, 0);
                assert_eq!(sphere.owner_entity_index, 0);
                // These are live fields AFTER any eligible same-pass child
                // callback; constructor yaw/vertical may already have moved.
                let child_visits=sim(&game).cf10_production_schedule_receipts().into_iter().filter(|receipt|matches!(receipt,ScheduleReceipt::CallbackCompleted{slot:current,pass:SourcePass::UpdateEntities,selector,..} if *current==slot&&selector.observed_dynamic_handle()==Some(handle))).count();
                assert_eq!(sphere.life, 140 - i32::try_from(child_visits).unwrap());
                let ordinal = crate::world::mana::mana_sphere_size_ordinal(mana);
                let base = if variant == u16::MAX {
                    52
                } else {
                    105 + 8 * [0_u16, 1, 4, 3, 2, 5, 7, 6][usize::from(variant)]
                };
                assert_eq!(sphere.particle_index, base + u16::from(ordinal));
                let particle = sim(&game).session.definition.presentation.particles
                    [usize::from(sphere.particle_index)];
                assert_eq!(
                    (
                        sphere.collision_yaw,
                        sphere.collision_pitch,
                        sphere.collision_roll,
                        sphere.collision_fov
                    ),
                    (
                        (particle.rotation_speed / 2) as i16,
                        (particle.speed / 2) as i16,
                        (particle.speed / 2) as i16,
                        (particle.rotation_speed / 2) as i16
                    )
                );
                if child_visits == 0 {
                    assert_eq!(
                        (sphere.actual_speed, sphere.roll, sphere.vertical_velocity),
                        (speed, yaw, vertical)
                    );
                }
                let target = source_target::read(
                    sim(&game).source_arena(),
                    source_target::Context::default(),
                    slot,
                )
                .unwrap()
                .unwrap();
                assert_eq!(
                    (
                        target.class,
                        target.model,
                        sphere.action,
                        target.position,
                        target.life
                    ),
                    (10, 39, 41, sphere.position, sphere.life)
                );
                assert!(sim(&game).world_objects().map_chains().is_linked(slot));
                assert!(
                    sim(&game)
                        .campaign_entity_presentations(0)
                        .unwrap()
                        .iter()
                        .any(|dto| dto.entity_index == slot
                            && dto.position == sphere.position
                            && dto.render_parameter_index == sphere.particle_index)
                );
                sampled.push((handle, mana));
            }
            let even = before.phase & 1 == 0;
            saw_even |= even;
            saw_odd |= !even;
            if even {
                // The actual carry-created idle holder is before the jar in
                // this numeric pass; no later holder visit can obscure the
                // precise SetSpell write at source6D8B0's family2 boundary.
                assert!(castle_slot < source.source_slot);
                assert_eq!(sim(&game).source_arena().handle(castle_slot), castle_handle);
                let holder = &sim(&game).entities()[usize::from(castle_slot)];
                assert_eq!(
                    (holder.class, holder.model),
                    (castle_before.class, castle_before.model)
                );
                assert_eq!(
                    &castle_before.record_bytes()[50..52],
                    &[0, 0],
                    "actual idle cold SetSpell branch"
                );
                assert_eq!(
                    (
                        holder.subspell_index,
                        holder.activation_value,
                        holder.byte_3b,
                        holder.byte_3c,
                        holder.font_type_index,
                        holder.mana_regen,
                        holder.max_mana,
                        holder.mana,
                        holder.level_gate
                    ),
                    (
                        castle_profile.subspell_index,
                        castle_profile.word_0x30,
                        castle_profile.byte_0x3b,
                        0,
                        0,
                        castle_profile.mana_regen,
                        castle_profile.max_mana,
                        castle_profile.mana,
                        castle_tier as i8
                    )
                );
                checked_castle_refresh = true;
            }
            for family in 0..26 {
                let add = if even {
                    CampaignSpellState::source_reward_experience_increment(family as u8)
                        .unwrap()
                } else {
                    0
                };
                let expected = xp[family].wrapping_add(add);
                let expected = if even && family == 2 {
                    expected.min(7)
                } else {
                    expected
                };
                assert_eq!(
                    sim(&game).shared_spells().spell_experience()[family],
                    expected,
                    "family{family} phase{}",
                    before.phase
                );
                let owner = sim(&game).shared_spells().local_player();
                assert_eq!(
                    sim(&game)
                        .session
                        .state
                        .live
                        .core
                        .players
                        .iter()
                        .find(|row| row.entity_index == player)
                        .unwrap()
                        .runtime_spell_experience[family],
                    owner.runtime_spell_experience[family]
                );
            }
            if saw_even && saw_odd {
                break;
            }
        }
        assert!(saw_even && saw_odd && checked_castle_refresh);
        let target_handle = sampled.last().unwrap().0;
        let target = sim(&game)
            .possession_guidance_target_top_for_test(target_handle.source_slot)
            .unwrap();
        // One declared legal source-hand pose, computed once from the real
        // sphere and raw parent FOV. One public cast; all later input neutral.
        let fov = sim(&game).shared_spells().player_entity().array_fov();
        let mut hand = crate::Position {
            x: target.x.wrapping_add(2048),
            y: target.y,
            z: target.z.checked_add(512).unwrap(),
        };
        let yaw = crate::combat::projectile::projectile_guidance_angles(hand, target).0;
        let hand_yaw = yaw
            .wrapping_sub(
                sim(&game)
                    .shared_spells()
                    .beyond_sight_auxiliary()
                    .next_entity,
            )
            .wrapping_sub(512);
        let mut origin = crate::Position {
            z: hand.z.checked_sub(fov).unwrap(),
            ..hand
        };
        crate::move_entity(&mut origin, hand_yaw.wrapping_add(1024), 0, 256);
        origin.z = origin
            .z
            .max(
                sim(&game)
                    .canonical_terrain()
                    .ground_height(origin)
                    .checked_add(sim(&game).profile().ground_clearance)
                    .unwrap(),
            )
            .max(
                sim(&game)
                    .canonical_terrain()
                    .ground_height(hand)
                    .checked_add(crate::spells::fireball::FIREBALL_COLLISION_HALF_HEIGHT)
                    .unwrap()
                    .checked_sub(fov)
                    .unwrap(),
            );
        hand.z = origin.z.checked_add(fov).unwrap();
        for (at, clearance) in [
            (origin, sim(&game).profile().ceiling_clearance),
            (hand, crate::spells::fireball::FIREBALL_COLLISION_HALF_HEIGHT),
        ] {
            assert!(
                at.z <= sim(&game)
                    .canonical_terrain()
                    .ceiling_height(at)
                    .unwrap()
                    .checked_sub(clearance)
                    .unwrap(),
                "source hand clearance {at:?}"
            );
        }
        assert!(
            !sim(&game)
                .canonical_terrain()
                .cave_collision_blocked(origin)
        );
        assert_eq!(
            crate::resolve_legacy_movement(
                &mut crate::FlightState::default(),
                origin,
                origin,
                sim(&game).profile(),
                sim(&game).canonical_terrain()
            ),
            crate::MovementResolution::Accept(origin)
        );
        let aim = crate::combat::projectile::projectile_guidance_angles(hand, target);
        sim_mut(&mut game)
            .set_entity_position(player, origin)
            .unwrap();
        sim_mut(&mut game).set_level2_player_aim_for_test(aim.0, aim.1);
        let mut no_cast = game.backend().campaign.clone();
        let cost = sim(&game).session.definition.possession_properties.tiers[0].mana_cost;
        let mut launches = Vec::new();
        let mut charged = false;
        let mut debit = 0;
        let mut impacts = Vec::new();
        let mut writes = Vec::new();
        let mut claimed = None;
        let mut hidden = None;
        let mut reclaimed = false;
        for turn in 0..192 {
            let before_lives = sampled
                .iter()
                .filter_map(|(handle, _)| {
                    (sim(&game).source_arena().handle(handle.source_slot) == Some(*handle)).then(|| {
                        (
                            *handle,
                            sim(&game)
                                .world_objects()
                                .spheres()
                                .iter()
                                .find(|row| row.active && row.source_entity_index == handle.source_slot)
                                .unwrap()
                                .life,
                        )
                    })
                })
                .collect::<Vec<_>>();
            let event_start = sim(&game).world_objects().events().len();
            start_possession_trace();
            step(
                &mut game,
                GameCommand {
                    cast_left: turn == 0,
                    ..Default::default()
                },
            );
            let receipts = take_possession_trace();
            for (handle, life) in before_lives {
                if sim(&game).source_arena().resolve(handle).is_some() {
                    let visits=sim(&game).cf10_production_schedule_receipts().into_iter().filter(|receipt|matches!(receipt,ScheduleReceipt::CallbackCompleted{pass:SourcePass::UpdateEntities,selector,..} if selector.observed_dynamic_handle()==Some(handle))).count();
                    let current = sim(&game)
                        .world_objects()
                        .spheres()
                        .iter()
                        .find(|row| row.active && row.source_entity_index == handle.source_slot)
                        .unwrap();
                    assert_eq!(
                        current.life,
                        life - i32::try_from(visits).unwrap(),
                        "source140 countdown {handle:?} turn{turn}"
                    );
                } else {
                    assert_eq!(life, 0, "only natural hidden spheres retire");
                }
            }
            for receipt in receipts {
                match receipt {
                    PossessionSourceReceipt::ImpactBirth {
                        effect,
                        projectile,
                        holder: actual_holder,
                        owner,
                        ..
                    } if actual_holder == holder && owner == player_handle => {
                        impacts.push((effect, projectile))
                    }
                    PossessionSourceReceipt::MailboxWrite {
                        effect,
                        target,
                        source_id,
                        amount,
                        possessor,
                        ..
                    } if source_id == player
                        && possessor == player
                        && sampled.iter().any(|row| row.0 == target) =>
                    {
                        writes.push((effect, target, amount))
                    }
                    _ => {}
                }
            }
            for row in sim(&game)
                .world_objects()
                .possession_projectiles()
                .iter()
                .filter(|row| {
                    row.source_id_entity_index == player
                        && row.holder_entity_index == holder.source_slot
                })
            {
                if let Some(handle) = sim(&game).source_arena().handle(row.source_entity_index)
                    && !launches.contains(&handle)
                {
                    launches.push(handle);
                }
            }
            for receipt in sim(&game).cf10_production_schedule_receipts() {
                if let ScheduleReceipt::EpilogueCompleted {
                    slot,
                    original,
                    current: CurrentOccupant::Known { selector, .. },
                    ..
                } = receipt
                {
                    if let (Some(before), Some(after)) = (
                        original.observed_player_resources(),
                        selector.observed_player_resources(),
                    ) {
                        if slot == holder.source_slot
                            && before.0 == player_handle
                            && after
                                == (
                                    player_handle,
                                    before.1,
                                    if before.2 >= 0 {
                                        -cost
                                    } else {
                                        before.2.wrapping_sub(cost)
                                    },
                                    before.3,
                                )
                        {
                            charged = true;
                        }
                        if slot == player
                            && before.0 == player_handle
                            && after.0 == player_handle
                            && before.2 <= -cost
                            && after.1 == before.1.wrapping_add(before.2).clamp(0, before.3)
                        {
                            debit += before.1 - after.1;
                        }
                    }
                }
            }
            for event in &sim(&game).world_objects().events()[event_start..] {
                if let EconomyEvent::ManaSphereClaimed {
                    sphere_id,
                    owner_entity_index,
                } = *event
                {
                    if owner_entity_index == player {
                        if let Some((handle, _)) = sampled
                            .iter()
                            .find(|row| u32::from(row.0.source_slot) == sphere_id)
                        {
                            assert_eq!(
                                sim(&game).source_arena().handle(handle.source_slot),
                                Some(*handle)
                            );
                            assert!(
                                writes.iter().any(|(effect, target, _)| target == handle
                                    && impacts.iter().any(|(actual, projectile)| actual == effect
                                        && launches.contains(projectile))),
                                "actual paid projectile->impact->mailbox->claim {handle:?} {impacts:?} {writes:?}"
                            );
                            if claimed.is_none() {
                                claimed = Some(*handle);
                            }
                        }
                    }
                }
            }
            if let Some(handle) = claimed {
                if sim(&game).source_arena().resolve(handle).is_some() {
                    let sphere = sim(&game)
                        .world_objects()
                        .spheres()
                        .iter()
                        .find(|row| row.active && row.source_entity_index == handle.source_slot)
                        .unwrap();
                    assert_eq!(
                        sim(&game).source_arena().handle(handle.source_slot),
                        Some(handle)
                    );
                    assert_eq!(
                        (sphere.owner_entity_index, sphere.player_entity_index),
                        (player, player)
                    );
                    let view = source_target::read(
                        sim(&game).source_arena(),
                        source_target::Context::default(),
                        handle.source_slot,
                    )
                    .unwrap()
                    .unwrap();
                    assert_eq!((view.position, view.life), (sphere.position, sphere.life));
                    if sphere.control_flags & 0x400 != 0 {
                        if hidden.is_none() {
                            hidden = Some(turn);
                        }
                        assert_eq!(sphere.life, 0, "natural source countdown hides at zero");
                        assert!(
                            !sim(&game)
                                .campaign_entity_presentations(0)
                                .unwrap()
                                .iter()
                                .any(|dto| dto.entity_index == handle.source_slot)
                        );
                    } else {
                        assert!(
                            sim(&game)
                                .campaign_entity_presentations(0)
                                .unwrap()
                                .iter()
                                .any(|dto| dto.entity_index == handle.source_slot
                                    && dto.position == sphere.position
                                    && dto.render_parameter_index == sphere.particle_index)
                        );
                    }
                } else {
                    assert_eq!(hidden, Some(turn - 1), "following-boundary retirement");
                    if let Some(current) = sim(&game).source_arena().handle(handle.source_slot) {
                        assert!(current.generation > handle.generation);
                        assert!(sim(&game).world_objects().events()[event_start..].iter().any(|event|matches!(event,EconomyEvent::ManaSphereSpawned{sphere_id,source_entity_index,..} if *sphere_id==u32::from(current.source_slot)&&*source_entity_index==source.source_slot)));
                        let replacement = sim(&game)
                            .world_objects()
                            .spheres()
                            .iter()
                            .find(|row| row.active && row.source_entity_index == current.source_slot)
                            .unwrap();
                        let view = source_target::read(
                            sim(&game).source_arena(),
                            source_target::Context::default(),
                            current.source_slot,
                        )
                        .unwrap()
                        .unwrap();
                        assert_eq!(
                            (view.class, view.model, view.position),
                            (10, 39, replacement.position)
                        );
                        assert!(
                            sim(&game)
                                .world_objects()
                                .map_chains()
                                .is_linked(current.source_slot)
                        );
                        assert!(
                            !sim(&game)
                                .source_arena()
                                .free_source_slots()
                                .contains(&current.source_slot)
                        );
                    } else {
                        assert!(
                            !sim(&game)
                                .world_objects()
                                .map_chains()
                                .is_linked(handle.source_slot)
                        );
                        assert!(
                            sim(&game)
                                .source_arena()
                                .free_source_slots()
                                .contains(&handle.source_slot)
                        );
                    }
                    reclaimed = true;
                }
            }
            assert_eq!(jar(&game), Some(source));
            assert_eq!(
                (
                    sim(&game).entities()[usize::from(source.source_slot)].life,
                    sim(&game).entities()[usize::from(source.source_slot)].position
                ),
                (10000, position)
            );
            // Mirrored neutral source schedule proves ownership was caused by
            // this one public cast, not source generation or elapsed time.
            no_cast.step(crate::PlayerCommand::default(), 0);
            assert!(!no_cast.simulation().world_objects().events().iter().any(|event|matches!(event,EconomyEvent::ManaSphereClaimed{sphere_id,owner_entity_index} if *owner_entity_index==player&&sampled.iter().any(|row|u32::from(row.0.source_slot)==*sphere_id))));
            if reclaimed {
                break;
            }
        }
        eprintln!(
            "jar91 source={source:?} sampled={sampled:?} launches={launches:?} impacts={impacts:?} writes={writes:?} paid={charged}/{debit} claimed={claimed:?} hidden={hidden:?} reclaimed={reclaimed}"
        );
        assert_eq!(launches.len(), 1);
        assert!(charged);
        assert_eq!(debit, cost);
        assert!(claimed.is_some() && hidden.is_some() && reclaimed);
        let owner = sim(&game).shared_spells().local_player();
        let thresholds =
            CampaignSpellState::source_spell_tier_thresholds_for_test(0).unwrap();
        let total =
            owner.persistent_spell_experience[0].wrapping_add(owner.runtime_spell_experience[0]);
        let tier = thresholds
            .iter()
            .rposition(|threshold| total >= *threshold)
            .unwrap() as i8;
        assert!(
            tier > 0,
            "actual repeated even-phase jar XP reaches a Fireball tier"
        );
        assert_eq!(owner.spell_unlocked_levels[0], tier);
        assert_eq!(
            game.backend()
                .render_observation()
                .player_spells
                .iter()
                .find(|row| row.id.as_str() == "spell.fireball")
                .unwrap()
                .unlocked_tier,
            tier as u8
        );
        assert!(
            sim(&game).effect_journal().records().iter().any(|record| {
                if let CampaignEffect::Flight(crate::FlightEvent::PrepareSound {
                    entity_index: 0,
                    player_index: -1,
                    sound_id: 61,
                    ..
                }) = record.effect
                {
                    let audio = record.audio.as_ref().unwrap();
                    assert_eq!(
                        (
                            audio.command.volume_q15,
                            audio.command.pan_q16,
                            audio.command.sound_flags,
                            audio.command.rate_delta_percent
                        ),
                        (0x7fff, 0x7fff, 0, 0)
                    );
                    true
                } else {
                    false
                }
            }),
            "actual jar progression reaches source61 preparation"
        );
        game.reset(guard(&game)).unwrap();
        assert!(jar(&game).is_none());
        assert_eq!(sim(&game).entities()[124].source_id, 37);
        assert!(!sim(&game).entities()[124].drawing_disabled());
        game.reopen(guard(&game), definition).unwrap();
        assert!(jar(&game).is_none());
        assert_eq!(
            sim(&game)
                .semantic_level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|row| row.kind() == LevelEntityKind::Item(ItemKind::RewardJar))
                .count(),
            1
        );
        settle_original_corridor(&mut game);
        let mut approach = sim(&game).entities()[124].position;
        approach.y = approach.y.wrapping_sub(768);
        approach.z = sim(&game)
            .canonical_terrain()
            .ground_height(approach)
            .checked_add(sim(&game).profile().ground_clearance)
            .unwrap();
        assert!(
            !sim(&game)
                .canonical_terrain()
                .cave_collision_blocked(approach)
        );
        assert!(
            approach.z
                <= sim(&game)
                    .canonical_terrain()
                    .ceiling_height(approach)
                    .unwrap()
                    .checked_sub(sim(&game).profile().ceiling_clearance)
                    .unwrap()
        );
        let player = sim(&game).state.entity_index;
        sim_mut(&mut game)
            .set_entity_position(player, approach)
            .unwrap();
        for _ in 0..16 {
            step(&mut game, GameCommand::default());
            if jar(&game).is_some() {
                break;
            }
        }
        let replay = jar(&game).expect("ordinary producer rearms after neutral reset/reopen");
        let row = &sim(&game).entities()[usize::from(replay.source_slot)];
        assert_eq!(
            (row.life, row.max_life, row.source_id),
            (10000, 10000, replay.source_slot)
        );
    }
