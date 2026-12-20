    #[test]
    fn configured_level14_creature28_contact_death_preserves_frozen_absence_and_reclaim() {
        use crate::level_definition::LevelObjectiveConditionAccess;
        use sim_definition::adapter::{build_level_definition, objective_definition, stable_objective_id};

        let campaign = creature28_level14_campaign();
        let definition = campaign.definition().clone();
        let mut session = campaign.simulation().clone();
        let authored511 = admit_level14_creature28(&mut session);
        let original = definition.level_definition();
        let stage = original.objectives().len();
        assert_eq!(usize::from(session.runtime().stage_index), stage);
        assert!(stage < session.runtime().stages.len());
        assert_eq!(session.runtime().stages[stage].kind, 0);
        let mut objectives = original.objectives().to_vec();
        objectives.push(objective_definition(
            stable_objective_id("objective.configured.creature28_absence").unwrap(),
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature28),
            LevelObjectiveConditionAccess::SessionReset,
        ));
        let level = build_level_definition(
            original.entities().to_vec(), objectives, original.activation_groups().collect(),
        ).expect("configured absence admits the implemented package-present Creature28");
        assert_eq!(level.entities(), original.entities());
        assert_eq!(&level.objectives()[..stage], original.objectives());
        let rival_wizard_by_id = definition.rival_wizard_selectors().iter().map(|(id, selector)| {
            let target = crate::campaign::objectives::rival_wizard::target_from_selector(*selector).unwrap();
            assert_eq!(target.id(), id);
            let bound = crate::campaign::objectives::rival_wizard::bind_target(
                &target, session.players(), session.entities(),
            ).unwrap();
            (bound.id, bound.entity_index)
        }).collect();
        session.bind_semantic_level_definition(SemanticLevelBindings {
            level,
            authored_creature_kinds: definition.creature_bindings().clone(),
            authored_creature_entities: definition.authored_creature_entity_bindings(),
            initial_source_creatures: definition.initial_creature_bindings().clone(),
            creature_models: definition.creature_models().clone(),
            authored_spells: definition.spell_bindings().clone(),
            spell_families: definition.spell_families().clone(),
            authored_buildings: definition.building_bindings().clone(),
            authored_building_entities: definition.authored_building_entity_bindings(),
            initial_source_buildings: definition.initial_building_bindings().clone(),
            authored_scenery: definition.scenery_bindings().clone(),
            authored_scenery_entities: definition.authored_scenery_entity_bindings(),
            initial_source_scenery: definition.initial_scenery_bindings().clone(),
            authored_items: definition.item_bindings().clone(),
            authored_item_entities: definition.item_entity_bindings(),
            authored_switches: definition.switch_bindings().clone(),
            authored_switch_entities: definition.authored_switch_entity_bindings(),
            initial_source_switches: definition.initial_switch_bindings().clone(),
            initial_source_switch_entities: definition.initial_switch_entity_bindings().clone(),
            authored_mechanics: definition.mechanic_bindings().clone(),
            initial_source_mechanics: definition.initial_mechanic_bindings().clone(),
            authored_mechanic_entities: definition.mechanic_entity_bindings().clone(),
            initial_source_mechanic_entities: definition.initial_mechanic_entity_bindings().clone(),
            standing_building_chains: definition.standing_building_chains().clone(),
            rival_wizard_by_id,
        });
        let player = session.state.entity_index;
        let owner = usize::from(session.players().iter().find(|row| row.entity_index == player)
            .unwrap().player_color_index());
        {
            // Explicit semantic/source task control in the unused slot. The
            // original objectives, placements and runtime actors are retained.
            let runtime = &mut session.session.state.live.core.runtime;
            runtime.stage_index = u8::try_from(stage + 1).unwrap();
            runtime.bytes[65] = runtime.stage_index;
            runtime.stages[stage] = RuntimeStage {
                kind: 7, flags: 0, axis_x: 0, axis_y: 0, relation: RuntimeRelation::Scalar(28),
            };
            let offset = 192 + stage * 14;
            assert_eq!(&runtime.bytes[offset..offset + 14], &[0; 14]);
            runtime.bytes[offset] = 7;
            runtime.bytes[offset + 10..offset + 14].copy_from_slice(&28_u32.to_le_bytes());
            runtime.set_objective_stage_selector_for(owner, stage, 1);
            runtime.set_objective_text_selector_for(owner, stage);
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 1);
        let roots = session.creature_runtime_census().roots_of_kind(CreatureKind::Creature28)
            .filter(|identity| identity.living).map(|identity| identity.handle).collect::<Vec<_>>();
        assert!(roots.contains(&authored511));
        assert!(roots.len() >= 2, "all actual living reset and wave roots participate");
        let credit_before = session.world_objects().authored_bee_kill_census(player);
        let mut no_contact = session.clone();
        for handle in &roots {
            assert_eq!(session.source_arena().handle(handle.source_slot), Some(*handle));
            let life = session.entities()[usize::from(handle.source_slot)].life;
            area_damage::contact(&mut session.session.state.live.arena, None,
                handle.source_slot, u16::try_from(life + 1).unwrap(), player).unwrap();
            assert_eq!(session.entities()[usize::from(handle.source_slot)].life, life);
        }
        let mut evidence = Vec::new();
        let (frozen, buildings) = session.step_source_pass_with_player(
            0, crate::LatchedCommand::default(), crate::FlightTuning::CLASSIC, &mut evidence,
        ).unwrap();
        assert!(frozen[28]);
        assert!(roots.iter().all(|handle| {
            let row = &session.entities()[usize::from(handle.source_slot)];
            session.source_arena().handle(handle.source_slot) == Some(*handle)
                && row.life == -1 && row.action == 228 && !row.drawing_disabled()
        }));
        assert!(session.source_arena().rebuilt_class5_model_slots()[28].is_empty());
        session.advance_objectives(&frozen, &buildings).unwrap();
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 1,
            "same-pass semantic absence consumes the still-nonempty frozen membership");
        let (negative_frozen, negative_buildings) = no_contact.step_source_pass_with_player(
            0, crate::LatchedCommand::default(), crate::FlightTuning::CLASSIC, &mut Vec::new(),
        ).unwrap();
        no_contact.advance_objectives(&negative_frozen, &negative_buildings).unwrap();
        for candidate in [&session, &no_contact] {
            assert!(candidate.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })),
                "fatal source pass: {:?}", candidate.dispatch_events());
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        no_contact.step_outer_turn(PlayerCommand::default(), 0);
        for candidate in [&session, &no_contact] {
            assert!(candidate.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })),
                "following source pass: {:?}", candidate.dispatch_events());
        }
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 2,
            "the next source boundary freezes empty before the corpse hide cadence");
        assert_eq!(session.world_objects().authored_bee_kill_census(player), credit_before + roots.len() as u32);
        assert!(roots.iter().all(|handle| {
            let row = &session.entities()[usize::from(handle.source_slot)];
            row.action == 229 && u16::from_le_bytes([row.record[40], row.record[41]]) == player
        }));
        let mut hidden = vec![false; roots.len()];
        let mut reclaimed = vec![false; roots.len()];
        for turn in 0..16 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            no_contact.step_outer_turn(PlayerCommand::default(), 0);
            for candidate in [&session, &no_contact] {
                assert!(candidate.dispatch_events().iter().all(|event|
                    !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "cleanup turn{turn}: {:?}", candidate.dispatch_events());
            }
            let views = session.campaign_entity_presentations(0).unwrap();
            for (index, handle) in roots.iter().enumerate() {
                if reclaimed[index] { continue; }
                if hidden[index] {
                    assert!(session.source_arena().resolve(*handle).is_none());
                    reclaimed[index] = true;
                } else {
                    assert_eq!(session.source_arena().handle(handle.source_slot), Some(*handle));
                    if session.entities()[usize::from(handle.source_slot)].drawing_disabled() {
                        assert!(!views.iter().any(|view| view.entity_index == handle.source_slot));
                        assert!(session.world_objects().map_chains.is_linked(handle.source_slot));
                        assert!(!session.world_objects().free_source_slots().contains(&handle.source_slot));
                        hidden[index] = true;
                    }
                }
            }
            if reclaimed.iter().all(|done| *done) { break; }
        }
        assert!(hidden.iter().all(|seen| *seen) && reclaimed.iter().all(|done| *done));
        assert!(no_contact.creature_identity_for_source_slot(authored511.source_slot)
            .is_some_and(|identity| identity.handle == authored511 && identity.living));
        assert_eq!(no_contact.runtime().objectives[owner].stage_selectors[stage], 1,
            "same-elapsed no-contact retains a genuine living root and blocks absence");
    }

    #[test]
    fn ordinary_level_seven_firefly_contact_and_ranged_reach_player_damage() {
        use crate::campaign::source_arena::CreatureRootOrigin;
        use crate::level_definition::FIREFLY_CLASS_PROPERTIES;
        use crate::native_world::area_damage;
        use std::collections::{BTreeMap, BTreeSet};

        let package = std::env::var_os("MC_LEVEL7_HOUSE_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7"),
            PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(7).unwrap())
            .expect("whole ordinary Level7 owner package")
            .simulation()
            .clone();
        let player = session.state.entity_index;
        assert_eq!(player, 343);
        let player_handle = session.source_arena().handle(player).unwrap();
        let gate = session.entities()[205].clone();
        assert_eq!(
            (
                gate.class,
                gate.model,
                gate.action,
                gate.source_id,
                gate.phase
            ),
            (11, 0, 0, 9, 206)
        );
        assert_eq!(
            gate.position,
            Position {
                x: 29568,
                y: 56704,
                z: 3872
            }
        );
        let gate_handle = session.source_arena().handle(205).unwrap();
        let authored = [
            290, 291, 311, 312, 313, 314, 315, 316, 317, 318, 319, 320, 321, 322, 323, 324, 325,
            326, 327, 328,
        ];
        assert!(session.world_objects().authored_fireflies().iter().all(|row| {
            row.authored_index
                .is_none_or(|index| !authored.contains(&index))
        }));
        // Declared initial player life/max-life and placement. Upkeep retains
        // its real clamp and max-life-derived regeneration; no refill follows.
        // No actor, group, source phase, timer, RNG or projectile is modified.
        {
            let live = &mut session.session.state.live;
            live.player_life = 200_000;
            live.shared_spells.set_player_entity_life(200_000);
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.set_max_life(200_000);
            parent.set_life(200_000);
            let parent = parent.clone();
            live.shared_spells
                .sync_player_entity_from_authority(&parent);
        }
        let anchor = Position {
            z: session
                .canonical_terrain()
                .ground_height(gate.position)
                .wrapping_add(256),
            ..gate.position
        };
        session.set_entity_position(player, anchor).unwrap();
        let mut roots = BTreeMap::new();
        let mut publication = false;
        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            if session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 205, group: 9, authored_indices, .. }
                    if authored.iter().all(|index| authored_indices.contains(index))))
            {
                publication = true;
                for root in session.creature_runtime_census().roots_of_kind(CreatureKind::Firefly) {
                    if let CreatureRootOrigin::AuthoredRecord { authored_record } = root.origin
                        && authored.contains(&authored_record)
                    {
                        let row = session.world_objects().authored_class5().iter().find(|row|
                            row.source_entity_index == root.handle.source_slot).unwrap();
                        assert!(root.living && row.active && row.drawing_enabled);
                        assert_eq!(row.max_life, FIREFLY_CLASS_PROPERTIES.max_life);
                        assert_eq!(row.mana, FIREFLY_CLASS_PROPERTIES.max_life >> 1);
                        assert_eq!(row.particle_index, crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.particle);
                        let identity = session.world_objects().authored_fireflies().iter().find(|row|
                            row.source_entity_index == root.handle.source_slot).unwrap();
                        assert_eq!(identity.descriptor_index, crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.descriptor);
                        roots.insert(root.handle.source_slot, (root.handle, identity.entity_id));
                    }
                }
                break;
            }
            session.set_entity_position(player, anchor).unwrap();
        }
        assert!(
            publication && roots.len() == 20,
            "ordinary switch205 must publish all20 authored Fireflies: {roots:?}"
        );
        assert_eq!(
            (
                session.entities()[usize::from(player)].max_life,
                session.shared_spells().player_entity().max_life,
            ),
            (200_000, 200_000),
        );
        assert!(
            session.source_arena().handle(205) != Some(gate_handle)
                || session.entities()[205].drawing_disabled()
        );

        let mut launches = BTreeMap::new();
        let mut births = BTreeMap::new();
        // Sequences distinguish actual accepted writes even when a later
        // writer stores the identical tuple. Only the player callback's latest
        // consumed writer can qualify, exactly once.
        let mut pending = BTreeMap::new();
        area_damage::start_player_damage_trace(player_handle);
        let mut contacts = BTreeSet::new();
        let mut ranged = BTreeSet::new();
        let mut duel = None;
        let mut observations = Vec::new();
        let mut interceptions = 0;
        for turn in 0..960 {
            assert_eq!(
                (
                    session.entities()[usize::from(player)].max_life,
                    session.shared_spells().player_entity().max_life,
                ),
                (200_000, 200_000),
            );
            // Player-only interception uses an already emitted, current real
            // projectile. Its constructor, aim, movement and lifetime are intact.
            let shot = session
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|shot| {
                    shot.active
                        && !shot.drawing_disabled
                        && shot.origin == FireballProjectileOrigin::Firefly
                        && shot.target_source_entity_index == player
                        && session
                            .source_arena()
                            .handle(shot.source_entity_index)
                            .is_some_and(|handle| {
                                launches.contains_key(&(handle.source_slot, handle.generation))
                            })
                })
                .copied();
            // A Firefly keeps shooting while its target stays in range. Once a
            // shot lands, break range for one scan and return to that shooter's
            // orbit. Intercept its charge using only player movement.
            let shooter = duel.and_then(|(handle, retreat_until): (SourceEntityHandle, i32)| {
                if session.source_arena().handle(handle.source_slot) != Some(handle) {
                    return None;
                }
                session.world_objects().authored_class5().iter()
                    .find(|row| row.source_entity_index == handle.source_slot && row.active)
                    .map(|row| (row, retreat_until))
            });
            let position = if let Some((actor, retreat_until)) = shooter {
                let mut position = actor.position;
                let distance = if turn < retreat_until {
                    8192
                } else if matches!(actor.byte_0x46_70, 7 | 8) {
                    0
                } else {
                    2048
                };
                let yaw = session.entities()[usize::from(player)].yaw;
                crate::move_entity(&mut position, yaw, 0, -distance);
                position
            } else if let Some(shot) = shot {
                let mut position = shot.position;
                crate::move_entity(&mut position, shot.yaw, shot.pitch, shot.actual_speed);
                interceptions += 1;
                position
            } else {
                anchor
            };
            session
                .set_entity_position(player, position)
                .unwrap();
            session.start_firefly_attack_trace();
            area_damage::start_fireball_launch_trace();
            area_damage::start_effect_damage_trace(player);
            session.step_outer_turn(PlayerCommand::default(), 0);
            let attack = session.take_firefly_attack_trace();
            let effects = area_damage::take_effect_damage_trace();
            let _ = area_damage::take_fireball_launch_trace();
            for (impact, generation, parent, parent_generation, owner) in
                area_damage::take_fireball_impact_birth_trace()
            {
                births.insert((impact, generation), (parent, parent_generation, owner));
            }
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "turn{turn}: {:?}",
                session.dispatch_events()
            );
            assert_eq!(session.source_arena().handle(player), Some(player_handle));
            for launch in attack.launches {
                if roots
                    .get(&launch.producer.source_slot)
                    .is_none_or(|(handle, _)| *handle != launch.producer)
                {
                    continue;
                }
                let (_, owner) = roots[&launch.producer.source_slot];
                assert_eq!(
                    (
                        launch.target,
                        launch.selector,
                        launch.origin,
                        launch.owner,
                        launch.bound_target,
                        launch.payload
                    ),
                    (
                        Some(player_handle),
                        (9, 0),
                        FireballProjectileOrigin::Firefly,
                        owner,
                        player,
                        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
                    )
                );
                launches.insert(
                    (launch.projectile.source_slot, launch.projectile.generation),
                    launch,
                );
            }
            for receipt in attack.contacts {
                if roots
                    .get(&receipt.producer.source_slot)
                    .is_none_or(|(handle, _)| *handle != receipt.producer)
                {
                    continue;
                }
                let (_, owner) = roots[&receipt.producer.source_slot];
                assert_eq!(
                    (
                        receipt.current_producer,
                        receipt.target,
                        receipt.payload,
                        receipt.attacker
                    ),
                    (
                        Some(receipt.producer),
                        player_handle,
                        i32::from(FIREFLY_CLASS_PROPERTIES.contact_damage),
                        owner
                    )
                );
                let expected = if receipt.mailbox_before.1 != 0 {
                    receipt.payload
                } else {
                    receipt.mailbox_before.0.wrapping_add(receipt.payload)
                };
                assert_eq!(receipt.mailbox_after, (expected, owner));
                assert_eq!(
                    receipt.player_life_after, receipt.player_life_before,
                    "the contact queue is not the player damage consumer"
                );
                let sequence = receipt
                    .writer_sequence
                    .expect("accepted contact writer is observed");
                pending.insert(
                    sequence,
                    (
                        receipt.producer,
                        receipt.mailbox_after,
                        receipt.event_cursor,
                        area_damage::PlayerMailboxSource::Contact(receipt.producer),
                        false,
                    ),
                );
            }
            for receipt in effects {
                let Some(source) = receipt.source_slot else {
                    continue;
                };
                let Some(generation) = receipt
                    .source_impact
                    .as_ref()
                    .map(|row| row.0)
                    .or_else(|| receipt.source_raw_impact.as_ref().map(|row| row.0))
                else {
                    continue;
                };
                let Some((projectile, projectile_generation, owner)) =
                    births.get(&(source, generation))
                else {
                    continue;
                };
                let Some(launch) = launches.get(&(*projectile, *projectile_generation)) else {
                    continue;
                };
                if receipt.target_slot != player
                    || receipt.target_generation != player_handle.generation
                    || !receipt.source_scoped
                    || receipt.pulse.payload != FIREFLY_CLASS_PROPERTIES.ranged_damage
                    || receipt.pulse.owner != *owner
                {
                    continue;
                }
                let Some(sequence) = receipt.writer_sequence else {
                    continue;
                };
                let Some(mailbox) = receipt.mailbox_after else {
                    continue;
                };
                assert_eq!(mailbox.1, launch.owner);
                assert!(receipt.target_in_scanned_cells && mailbox.0 >= launch.payload);
                pending.insert(
                    sequence,
                    (
                        launch.producer,
                        mailbox,
                        receipt.event_cursor,
                        area_damage::PlayerMailboxSource::Effect(SourceEntityHandle {
                            source_slot: source,
                            generation,
                        }),
                        true,
                    ),
                );
            }
            let life_after = session.canonical_player_life_for_test();
            for consumed in area_damage::take_player_damage_consumptions() {
                let Some(writer) = consumed.writer else {
                    continue;
                };
                let Some((producer, mailbox, cursor, source, projectile)) =
                    pending.remove(&writer.sequence)
                else {
                    continue;
                };
                assert_eq!(
                    (
                        consumed.target,
                        writer.target,
                        writer.source,
                        writer.mailbox,
                        consumed.mailbox
                    ),
                    (player_handle, player_handle, source, mailbox, mailbox)
                );
                assert!(
                    consumed.event_cursor >= cursor,
                    "absolute append-only event cursor"
                );
                if consumed.life_after == consumed.life_before.wrapping_sub(mailbox.0)
                    && consumed.life_after < consumed.life_before
                    && matches!(session.world_objects().events().get(consumed.event_cursor),
                        Some(EconomyEvent::DamageApplied { target_entity_index,
                            attacker_entity_index, damage, lethal: false })
                        if *target_entity_index == player && *attacker_entity_index == mailbox.1 && *damage == mailbox.0)
                {
                    if projectile {
                        ranged.insert((producer.source_slot, producer.generation));
                        duel.get_or_insert((producer, turn + 1 + i32::from(FIREFLY_CLASS_PROPERTIES.scan_period)));
                    } else {
                        contacts.insert((producer.source_slot, producer.generation));
                    }
                    if observations.len() < 32 {
                        observations.push((
                            turn,
                            producer,
                            writer.sequence,
                            mailbox,
                            consumed.life_before,
                            consumed.life_after,
                            projectile,
                        ));
                    }
                }
            }
            let latest = area_damage::latest_player_mailbox_writer().map(|write| write.sequence);
            pending.retain(|sequence, _| Some(*sequence) == latest);
            assert!(
                life_after > 0,
                "declared survival resources exhausted: {observations:?}"
            );
            if contacts.intersection(&ranged).next().is_some() {
                break;
            }
        }
        assert!(
            contacts.intersection(&ranged).next().is_some(),
            "one ordinary authored generation must deliver contact300 and ranged500 through accepted mailboxes and actual player life damage: contacts={contacts:?} ranged={ranged:?} launches={launches:?} interceptions={interceptions} observations={observations:?}"
        );
    }

    #[test]
    fn configured_level7_creature22_global_cleanup_preserves_frozen_absence_and_chain_reclaim() {
        use crate::campaign::source_arena::CreatureRootOrigin;
        use crate::level_definition::LevelObjectiveConditionAccess;
        use sim_definition::adapter::{build_level_definition, objective_definition, stable_objective_id};

        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7");
        let campaign = CampaignSession::open(&package, CampaignSelection::ordinary(7).unwrap())
            .expect("the whole owner Level7 package opens");
        let definition = campaign.definition().clone();
        let mut session = campaign.simulation().clone();
        let original_level = definition.level_definition();
        let stage = original_level.objectives().len();
        assert_eq!(usize::from(session.runtime().stage_index), stage);
        assert!(stage < session.runtime().stages.len());
        assert_eq!(session.runtime().stages[stage].kind, 0, "append only in an unused source task slot");
        let mut objectives = original_level.objectives().to_vec();
        objectives.push(objective_definition(
            stable_objective_id("objective.configured.creature22_absence").unwrap(),
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature22),
            LevelObjectiveConditionAccess::SessionReset,
        ));
        let level = build_level_definition(
            original_level.entities().to_vec(), objectives, original_level.activation_groups().collect(),
        ).expect("configured absence admits the package-present implemented Creature22 lifecycle");
        assert_eq!(level.entities(), original_level.entities());
        assert_eq!(&level.objectives()[..stage], original_level.objectives(),
            "the configured task preserves every original objective");
        let rival_wizard_by_id = definition.rival_wizard_selectors().iter().map(|(id, selector)| {
            let target = crate::campaign::objectives::rival_wizard::target_from_selector(*selector).unwrap();
            assert_eq!(target.id(), id);
            let bound = crate::campaign::objectives::rival_wizard::bind_target(
                &target, session.players(), session.entities(),
            ).unwrap();
            (bound.id, bound.entity_index)
        }).collect();
        session.bind_semantic_level_definition(SemanticLevelBindings {
            level,
            authored_creature_kinds: definition.creature_bindings().clone(),
            authored_creature_entities: definition.authored_creature_entity_bindings(),
            initial_source_creatures: definition.initial_creature_bindings().clone(),
            creature_models: definition.creature_models().clone(),
            authored_spells: definition.spell_bindings().clone(),
            spell_families: definition.spell_families().clone(),
            authored_buildings: definition.building_bindings().clone(),
            authored_building_entities: definition.authored_building_entity_bindings(),
            initial_source_buildings: definition.initial_building_bindings().clone(),
            authored_scenery: definition.scenery_bindings().clone(),
            authored_scenery_entities: definition.authored_scenery_entity_bindings(),
            initial_source_scenery: definition.initial_scenery_bindings().clone(),
            authored_items: definition.item_bindings().clone(),
            authored_item_entities: definition.item_entity_bindings(),
            authored_switches: definition.switch_bindings().clone(),
            authored_switch_entities: definition.authored_switch_entity_bindings(),
            initial_source_switches: definition.initial_switch_bindings().clone(),
            initial_source_switch_entities: definition.initial_switch_entity_bindings().clone(),
            authored_mechanics: definition.mechanic_bindings().clone(),
            initial_source_mechanics: definition.initial_mechanic_bindings().clone(),
            authored_mechanic_entities: definition.mechanic_entity_bindings().clone(),
            initial_source_mechanic_entities: definition.initial_mechanic_entity_bindings().clone(),
            standing_building_chains: definition.standing_building_chains().clone(),
            rival_wizard_by_id,
        });
        let player = session.state.entity_index;
        let owner = usize::from(session.players().iter().find(|row| row.entity_index == player)
            .unwrap().player_color_index());
        {
            let runtime = &mut session.session.state.live.core.runtime;
            runtime.stage_index = u8::try_from(stage + 1).unwrap();
            runtime.bytes[65] = runtime.stage_index;
            runtime.stages[stage] = RuntimeStage {
                kind: 7, flags: 0, axis_x: 0, axis_y: 0, relation: RuntimeRelation::Scalar(22),
            };
            let offset = 192 + stage * 14;
            assert_eq!(&runtime.bytes[offset..offset + 14], &[0; 14],
                "the configured append must not erase a retained source task packet");
            runtime.bytes[offset] = 7;
            runtime.bytes[offset + 10..offset + 14].copy_from_slice(&22_u32.to_le_bytes());
        }
        // The appended task remains inactive until the real group exists;
        // source absence legitimately succeeds on a prebirth empty head.
        // Configured task selection and player travel are entry controls.
        // Switch194/id5 still produces the unchanged real group5 and row218.
        let switch = session.entities()[194].clone();
        assert_eq!((switch.class, switch.model, switch.action, switch.source_id), (11, 0, 0, 5));
        // Source6F850 first tests byte3E&7. The real reset starts at195,
        // so merely entering its area does not authorize the first visit.
        // Restore only the declared player entry pose while the ordinary
        // scheduler advances through the exact first phase-zero admission.
        assert_eq!(crate::entity_passes_for_speed_index(0), 1);
        let admission_visit = usize::from((8 - (switch.phase & 7)) & 7) + 1;
        assert!(admission_visit <= 8);
        for visit in 0..admission_visit {
            let entry_phase = session.entities()[194].phase;
            assert_eq!(entry_phase, switch.phase.wrapping_add(visit as u8));
            session.set_entity_position(player, switch.position).unwrap();
            session.state.actual_speed = 0;
            session.state.target_speed = 0;
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "switch visit{visit} phase{entry_phase}: {:?}", session.dispatch_events());
            let produced = session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 194, group: 5, authored_indices, .. }
                    if authored_indices.contains(&218)));
            assert_eq!(produced, entry_phase & 7 == 0,
                "real switch194 must reject earlier cadence visits and produce group5 on its first admitted visit");
            assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 0,
                "the configured absence task is not admitted before its real producer and body");
            if !produced {
                assert!(session.entities().iter().all(|row| session.creature_identity_for_source_slot(row.index)
                    .is_none_or(|identity| identity.origin != CreatureRootOrigin::AuthoredRecord {
                        authored_record: 218,
                    })), "the later authored22 root must not exist before the real producer fires");
            }
        }
        assert!(session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 194, group: 5, authored_indices, .. }
                if authored_indices.contains(&218))));
        let root = session.entities().iter().find_map(|row| {
            let identity = session.creature_identity_for_source_slot(row.index)?;
            ((row.class, row.model) == (5, 22) && matches!(identity.origin,
                CreatureRootOrigin::AuthoredRecord { authored_record: 218 }))
                .then(|| session.source_arena().handle(row.index)).flatten()
        }).expect("the ordinary switch creates the actual authored22 root");
        let mut chain = Vec::new();
        let mut next = Some(root);
        while let Some(handle) = next {
            assert!(!chain.contains(&handle), "actual body links are acyclic");
            let actor = creatures::creature_22::mc2::read_actor(session.source_arena(), handle).unwrap();
            if handle == root {
                assert_eq!(actor.length_or_ordinal, 15);
                assert!(actor.life > 0 && actor.mana > 0);
            } else {
                assert_eq!((actor.action, actor.root, actor.mana), (180, Some(root), 0));
            }
            chain.push(handle);
            next = actor.next;
        }
        assert_eq!(chain.len(), 15, "source4CB60 creates the root and seven actual pairs");
        assert_eq!(session.source_arena().rebuilt_class5_model_slots()[22], [root.source_slot],
            "action180 body parts do not inflate the living-root predicate");
        {
            let runtime = &mut session.session.state.live.core.runtime;
            runtime.set_objective_stage_selector_for(owner, stage, 1);
            runtime.set_objective_text_selector_for(owner, stage);
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "healthy configured-objective source pass: {:?}", session.dispatch_events());
        assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 1,
            "the actual living root blocks configured absence");
        let mut no_cleanup = session.clone();

        // Keep the production pass and objective epilogue as their existing
        // separate calls. The explicit source-global cleanup control is placed
        // at that boundary, after the real pass has frozen its model heads.
        // 1B5F0 genuinely includes22; 57390 terrain burial explicitly spares22.
        // This is neither public combat lethality nor an earned boss victory.
        let mut evidence = Vec::new();
        let (frozen, buildings) = session.step_source_pass_with_player(
            0, crate::LatchedCommand::default(), crate::FlightTuning::CLASSIC, &mut evidence,
        ).unwrap();
        assert!(frozen[22]);
        {
            let live = &mut session.session.state.live;
            let families = live.arena.rebuilt_class5_model_slots();
            assert_eq!(families[22], [root.source_slot]);
            let mut actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary);
            let lists = area_damage::capture_effect_lists(&mut live.arena, Some(actors.reborrow()));
            area_damage::apply_encounter_creature_kills(
                &mut live.arena, Some(actors), &lists, &families, player,
            ).unwrap();
        }
        let killed = creatures::creature_22::mc2::read_actor(session.source_arena(), root).unwrap();
        assert_eq!(killed.life, -1);
        assert_eq!(killed.climb_hold as u16, player, "the real global kill writer supplies killer credit");
        assert!(session.source_arena().rebuilt_class5_model_slots()[22].is_empty());
        session.advance_objectives(&frozen, &buildings).unwrap();
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 1,
            "the epilogue must retain the actual nonempty pass-start membership after cleanup writes");
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "{:?}", session.dispatch_events());
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 2,
            "the following source pass freezes empty and completes configured absence");
        let dying = creatures::creature_22::mc2::read_actor(session.source_arena(), root).unwrap();
        assert_eq!(dying.action, 181, "ordinary26F10 selects actual whole-chain death");
        assert!(chain.iter().all(|handle| session.source_arena().resolve(*handle).is_some()),
            "selecting181 retains all original generations until its actual visit");
        let prior_events = session.world_objects().events().len();
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "{:?}", session.dispatch_events());
        assert!(chain.iter().all(|handle| creatures::creature_22::mc2::read_actor(
            session.source_arena(), *handle).is_some_and(|actor| actor.hidden())),
            "actual26CC0 hides every original piece but retains its generation in this pass");
        let sphere = session.world_objects().events()[prior_events..].iter().find_map(|event| {
            if let EconomyEvent::ManaSphereSpawned { sphere_id, source_entity_index, mana } = event
                && *source_entity_index == root.source_slot && *mana == dying.mana {
                Some(*sphere_id as u16)
            } else { None }
        }).expect("the actual root181 visit converts its retained mana through36BA0");
        assert!(session.world_objects().spheres().iter().any(|row| row.source_entity_index == sphere
            && row.active && row.mana == dying.mana && row.owner_entity_index == dying.owner));
        assert!(session.campaign_entity_presentations(0).unwrap().iter()
            .all(|view| !chain.iter().any(|handle| handle.source_slot == view.entity_index)),
            "hidden root and body pieces disappear from the actual original presentation DTO");
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "{:?}", session.dispatch_events());
        assert!(chain.iter().all(|handle| session.source_arena().resolve(*handle).is_none()),
            "the following source boundary naturally reclaims all original generations");
        for _ in 0..3 {
            no_cleanup.step_outer_turn(PlayerCommand::default(), 0);
            assert!(no_cleanup.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        }
        assert!(creatures::creature_22::mc2::read_actor(no_cleanup.source_arena(), root)
            .is_some_and(|actor| actor.life >= 0 && !actor.hidden()));
        assert_eq!(no_cleanup.runtime().objectives[owner].stage_selectors[stage], 1,
            "ordinary no-cleanup source visits keep the same root alive and absence blocked");
    }

    #[test]
    fn configured_level18_creature23_contact_death_preserves_frozen_absence_and_reclaim() {
        use crate::level_definition::LevelObjectiveConditionAccess;
        use sim_definition::adapter::{build_level_definition, objective_definition, stable_objective_id};

        let package = std::env::var_os("MC_CREATURE23_LEVEL18_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/all-spells-20261104-integration/current-owner-package/level18"),
            PathBuf::from,
        );
        let campaign = CampaignSession::open(package, CampaignSelection::ordinary(18).unwrap())
            .expect("the unfiltered owner Level18 package opens");
        let definition = campaign.definition().clone();
        let mut session = campaign.simulation().clone();
        let original = definition.level_definition();
        let stage = original.objectives().len();
        assert_eq!(usize::from(session.runtime().stage_index), stage);
        assert!(stage < session.runtime().stages.len());
        assert_eq!(session.runtime().stages[stage].kind, 0);
        let mut objectives = original.objectives().to_vec();
        objectives.push(objective_definition(
            stable_objective_id("objective.configured.creature23_absence").unwrap(),
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature23),
            LevelObjectiveConditionAccess::SessionReset,
        ));
        let level = build_level_definition(
            original.entities().to_vec(), objectives, original.activation_groups().collect(),
        ).expect("configured absence admits the implemented package-present Creature23");
        assert_eq!(level.entities(), original.entities());
        assert_eq!(&level.objectives()[..stage], original.objectives(),
            "retain every original task and placement; only append the declared control");
        let rival_wizard_by_id = definition.rival_wizard_selectors().iter().map(|(id, selector)| {
            let target = crate::campaign::objectives::rival_wizard::target_from_selector(*selector).unwrap();
            assert_eq!(target.id(), id);
            let bound = crate::campaign::objectives::rival_wizard::bind_target(
                &target, session.players(), session.entities(),
            ).unwrap();
            (bound.id, bound.entity_index)
        }).collect();
        session.bind_semantic_level_definition(SemanticLevelBindings {
            level,
            authored_creature_kinds: definition.creature_bindings().clone(),
            authored_creature_entities: definition.authored_creature_entity_bindings(),
            initial_source_creatures: definition.initial_creature_bindings().clone(),
            creature_models: definition.creature_models().clone(),
            authored_spells: definition.spell_bindings().clone(),
            spell_families: definition.spell_families().clone(),
            authored_buildings: definition.building_bindings().clone(),
            authored_building_entities: definition.authored_building_entity_bindings(),
            initial_source_buildings: definition.initial_building_bindings().clone(),
            authored_scenery: definition.scenery_bindings().clone(),
            authored_scenery_entities: definition.authored_scenery_entity_bindings(),
            initial_source_scenery: definition.initial_scenery_bindings().clone(),
            authored_items: definition.item_bindings().clone(),
            authored_item_entities: definition.item_entity_bindings(),
            authored_switches: definition.switch_bindings().clone(),
            authored_switch_entities: definition.authored_switch_entity_bindings(),
            initial_source_switches: definition.initial_switch_bindings().clone(),
            initial_source_switch_entities: definition.initial_switch_entity_bindings().clone(),
            authored_mechanics: definition.mechanic_bindings().clone(),
            initial_source_mechanics: definition.initial_mechanic_bindings().clone(),
            authored_mechanic_entities: definition.mechanic_entity_bindings().clone(),
            initial_source_mechanic_entities: definition.initial_mechanic_entity_bindings().clone(),
            standing_building_chains: definition.standing_building_chains().clone(),
            rival_wizard_by_id,
        });
        let player = session.state.entity_index;
        let owner = usize::from(session.players().iter().find(|row| row.entity_index == player)
            .unwrap().player_color_index());
        {
            let runtime = &mut session.session.state.live.core.runtime;
            runtime.stage_index = u8::try_from(stage + 1).unwrap();
            runtime.bytes[65] = runtime.stage_index;
            runtime.stages[stage] = RuntimeStage {
                kind: 7, flags: 0, axis_x: 0, axis_y: 0, relation: RuntimeRelation::Scalar(23),
            };
            let offset = 192 + stage * 14;
            assert_eq!(&runtime.bytes[offset..offset + 14], &[0; 14]);
            runtime.bytes[offset] = 7;
            runtime.bytes[offset + 10..offset + 14].copy_from_slice(&23_u32.to_le_bytes());
            runtime.set_objective_stage_selector_for(owner, stage, 1);
            runtime.set_objective_text_selector_for(owner, stage);
        }
        let roots = session.source_arena().rebuilt_class5_model_slots()[23].iter()
            .map(|slot| session.source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
        assert!(!roots.is_empty());
        assert!(roots.iter().any(|handle| handle.source_slot == 29),
            "the unchanged reset supplies the actual model23 root29");
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 1,
            "actual living model23 roots block the configured semantic objective");
        let mut no_contact = session.clone();
        for handle in &roots {
            assert_eq!(session.source_arena().handle(handle.source_slot), Some(*handle));
            let life = session.entities()[usize::from(handle.source_slot)].life;
            assert!(life >= 0);
            area_damage::contact(
                &mut session.session.state.live.arena, None, handle.source_slot,
                u16::try_from(life + 1).unwrap(), player,
            ).expect("the existing contact writer queues source damage without selecting death");
            assert_eq!(session.entities()[usize::from(handle.source_slot)].life, life);
        }
        let mut evidence = Vec::new();
        let (frozen, buildings) = session.step_source_pass_with_player(
            0, crate::LatchedCommand::default(), crate::FlightTuning::CLASSIC, &mut evidence,
        ).unwrap();
        assert!(frozen[23], "membership is frozen before the real lethal callbacks");
        assert!(roots.iter().all(|handle| {
            let row = &session.entities()[usize::from(handle.source_slot)];
            session.source_arena().handle(handle.source_slot) == Some(*handle)
                && row.life == -1 && row.action == 188 && !row.drawing_disabled()
        }));
        assert!(session.source_arena().rebuilt_class5_model_slots()[23].is_empty());
        session.advance_objectives(&frozen, &buildings).unwrap();
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 1,
            "the same-pass objective must use its nonempty frozen head, not the rebuilt dead roots");
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        assert_eq!(session.runtime().objectives[owner].stage_selectors[stage], 2,
            "the next pass freezes empty and completes semantic Creature23 absence");
        let mut hidden = false;
        for _ in 0..16 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
            if roots.iter().all(|handle| session.source_arena().handle(handle.source_slot) == Some(*handle)
                && session.entities()[usize::from(handle.source_slot)].drawing_disabled()) {
                hidden = true;
                break;
            }
        }
        assert!(hidden, "ordinary prekill/death cadence hides every original generation");
        assert!(session.campaign_entity_presentations(0).unwrap().iter()
            .all(|view| roots.iter().all(|handle| view.entity_index != handle.source_slot)));
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(roots.iter().all(|handle| session.source_arena().resolve(*handle).is_none()),
            "the next source boundary reclaims the original root generations");
        no_contact.step_outer_turn(PlayerCommand::default(), 0);
        assert!(roots.iter().all(|handle| no_contact.source_arena().handle(handle.source_slot) == Some(*handle)
            && no_contact.entities()[usize::from(handle.source_slot)].life >= 0));
        assert_eq!(no_contact.runtime().objectives[owner].stage_selectors[stage], 1,
            "without contact the real same roots continue blocking absence");
    }

    #[test]
    fn level16_creature24_production_death_and_reclaim_reach_real_absence_objective() {
        let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level16");
        let mut campaign = CampaignSession::open(
            package,
            CampaignSelection::ordinary(16).unwrap(),
        )
        .expect("unmodified Level16 package opens with its real task5");
        let session = campaign.simulation_mut();
        let stage_index = session.session.definition.semantic_level().unwrap()
            .objectives().iter().position(|objective| {
                objective.condition() == ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature24)
            }).expect("actual task5 targets authored record404's Creature24 family");
        assert_eq!(stage_index, 4);
        let feature = session.session.state.live.mission.authored_features().iter()
            .find(|feature| feature.index == 404).copied().unwrap();
        assert_eq!((feature.kind, feature.subtype, feature.activation_group), (5, 24, 23));
        // Travel/progression are controls: use the real group and objective,
        // while constructors, damage, schedule, death and reclaim stay live.
        let dolmen_count = session.ordinary().dolmens().len();
        let dolmen_feature = session.session.state.live.mission.authored_features().iter()
            .find(|feature| feature.index == 524).copied().unwrap();
        assert_eq!((dolmen_feature.kind, dolmen_feature.subtype, dolmen_feature.activation_group), (2, 2, 23));
        let dolmen_position = dolmen_feature.world_position(
            session.canonical_terrain().ground_height(dolmen_feature.world_position(0)),
        );
        session.activate_authored_group_prerequisite_for_test(23).unwrap();
        assert_eq!(session.ordinary().dolmens().len(), dolmen_count + 1);
        let dolmen = session.ordinary().dolmens().iter()
            .find(|dolmen| dolmen.entity.position == dolmen_position)
            .expect("the same real group23 publishes its Dolmen alongside the creature family");
        let dolmen_slot = dolmen.entity.index;
        let dolmen_phase = dolmen.entity.phase;
        assert_eq!((dolmen.entity.class, dolmen.entity.model, dolmen.entity.action), (2, 2, 6));
        assert_eq!(dolmen.entity.particle_parameter_index, Some(39));
        let player = session.state.entity_index;
        let objective_index = session.session.state.live.core.players.iter()
            .find(|owner| owner.entity_index == player).unwrap().player_color_index() as usize;
        {
            let runtime = &mut session.session.state.live.core.runtime;
            for index in 0..runtime.objectives.len() {
                for selector in 0..runtime.objectives[index].stage_selectors.len() {
                    runtime.set_objective_stage_selector_for(index, selector, 0);
                }
                runtime.set_objective_level_end_for(index, 0);
            }
            runtime.set_objective_text_selector_for(objective_index, stage_index);
            runtime.set_objective_stage_selector_for(objective_index, stage_index, 1);
        }
        let roots = session.session.state.live.arena.entities.iter()
            .filter(|row| row.active && row.class == 5 && row.model == 24 && row.life >= 0)
            .map(|row| session.session.state.live.arena.handle(row.index).unwrap())
            .collect::<Vec<_>>();
        assert!(!roots.is_empty(), "ordinary group23 produces real Creature24 roots");
        assert!(session.session.state.live.activation.consumed.contains(&404));
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "live Creature24 source dispatch errors: {:?}", session.dispatch_events());
        assert_eq!(session.runtime().objectives[objective_index].stage_selectors[stage_index], 1,
            "living roots keep the real source model-head absence predicate false");
        assert_eq!(session.ordinary().dolmens().iter()
            .find(|dolmen| dolmen.entity.index == dolmen_slot).unwrap().entity.phase,
            dolmen_phase.wrapping_add(crate::entity_passes_for_speed_index(0)),
            "the authored Dolmen reaches every ordinary source callback");
        {
            let live = &mut session.session.state.live;
            for handle in &roots {
                assert!(live.arena.resolve(*handle).is_some(), "same living source generation");
                let row = &live.arena.entities[usize::from(handle.source_slot)];
                let damage = u16::try_from(row.life + 1).expect("source life fits damage payload");
                area_damage::contact(&mut live.arena, None, handle.source_slot, damage, player).unwrap();
            }
        }
        let mut completed = false;
        let mut reclaimed = false;
        for _ in 0..24 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "death/reclaim source dispatch errors: {:?}", session.dispatch_events());
            completed |= session.runtime().objectives[objective_index].stage_selectors[stage_index] == 2;
            reclaimed = roots.iter().all(|handle| session.session.state.live.arena.resolve(*handle).is_none());
            if completed && reclaimed { break; }
        }
        assert!(completed, "ordinary callbacks update the frozen list consumed by actual task5");
        assert!(reclaimed, "following source prologues reclaim every killed generation");
        assert!(session.session.state.live.arena.rebuilt_class5_model_slots()[24].is_empty());
        // Stage only travel and empty resources. The actual newly authored
        // Dolmen contact must select and deliver the next player visit's rate.
        session.set_entity_position(player, dolmen_position).unwrap();
        {
            let live = &mut session.session.state.live;
            live.core.state.actual_speed = 0;
            live.core.state.target_speed = 0;
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.max_mana = 20_000;
            parent.record[144..148].copy_from_slice(&20_000_i32.to_le_bytes());
            parent.set_mana(0);
            parent.set_mana_regen(0);
            parent.set_actual_speed(0);
            parent.set_control_flags(parent.control_flags & !0x1000);
            let parent = parent.clone();
            live.shared_spells.sync_player_entity_from_authority(&parent);
            live.shared_spells.player_mana = 0;
            live.shared_spells.caster.mana = 0;
            live.shared_spells.caster.control_flags = parent.control_flags;
            if let Some(fire) = live.core.context.spell_fire.as_mut() {
                fire.caster.mana = 0;
                fire.caster.control_flags = parent.control_flags;
            }
        }
        let mut contact_seen = false;
        let mut high_rate = false;
        let mut recharge_trace = Vec::new();
        for turn in 0..3 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "Dolmen recharge source dispatch errors: {:?}", session.dispatch_events());
            let parent = &session.session.state.live.arena.entities[usize::from(player)];
            // A lower Dolmen sets the bit before the player consumes it in
            // this pass; a higher Dolmen leaves it latched for the next pass.
            let latched = parent.control_flags & 0x1000 != 0;
            contact_seen |= if dolmen_slot < player {
                parent.mana_regen == 1_000 && !latched
            } else {
                latched
            };
            high_rate |= parent.mana_regen == 1_000;
            recharge_trace.push(format!("turn={turn} player={player} dolmen={dolmen_slot} count={} class={}/{} action={} life={} pos={:?} mana={} rate={} flags={:#x} dolmen_pos={:?}",
                session.runtime().player_count, parent.class, parent.model, parent.action,
                parent.life, parent.position, parent.mana, parent.mana_regen,
                parent.control_flags, session.ordinary().dolmens().iter()
                    .find(|dolmen| dolmen.entity.index == dolmen_slot).unwrap().entity.position));
            if contact_seen && high_rate { break; }
        }
        assert!(contact_seen && high_rate, "current Dolmen contact reaches real player upkeep: {recharge_trace:?}");
        let before_mana = session.session.state.live.arena.entities[usize::from(player)].mana;
        session.set_entity_position(player, Position {
            x: dolmen_position.x.wrapping_add(4096), ..dolmen_position
        }).unwrap();
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session.session.state.live.arena.entities[usize::from(player)].mana,
            before_mana + 1_000, "following player visit consumes the selected Dolmen rate");
    }

    #[test]
    fn real_authored_firefly_binds_or_thins_only_after_successful_allocation() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level4");
        let campaign = CampaignSession::open(package, CampaignSelection::ordinary(4).unwrap())
            .expect("real Cave owner package opens");
        let baseline = campaign.simulation();
        let feature = *baseline.session.state.live.mission.authored_features().iter()
            .find(|feature| feature.index == 683 && feature.kind == 5 && feature.subtype == 19)
            .expect("actual authored Firefly feature");
        let stage = baseline.session.state.live.mission.authored_stage_variable_for(
            feature, baseline.runtime().active_stage_variable_count(),
        ).expect("real Firefly StageVar binding");
        assert_eq!(stage.kind, 2);
        for (phase, admitted) in [(0_u16, true), (3, false)] {
            let mut candidate = baseline.clone();
            let row = &mut candidate.session.state.live.core.runtime.stage_variables[usize::from(stage.index)];
            row.flags = 0x20;
            row.word_2 = (row.word_2 & 0xff) | (phase << 8);
            let source = candidate.allocate_authored_firefly_feature(feature).unwrap()
                .expect("real authored producer allocates");
            let state = candidate.world_objects().authored_fireflies().iter()
                .find(|state| state.source_entity_index == source.source_entity_index).unwrap();
            assert_eq!((state.stage_var1, state.stage_var2, source.action),
                if admitted { (stage.index, 2, 159) } else { (0, 0, 153) });
            assert_eq!(candidate.runtime().stage_variables[usize::from(stage.index)].word_2 >> 8,
                phase + 1, "source binding advances once after successful allocation");
        }
        let mut exhausted = baseline.clone();
        while exhausted.session.state.live.arena.objects.allocate_slot().is_some() {}
        let before = exhausted.runtime().stage_variables[usize::from(stage.index)].word_2;
        assert!(exhausted.allocate_authored_firefly_feature(feature).unwrap().is_none());
        assert_eq!(exhausted.runtime().stage_variables[usize::from(stage.index)].word_2, before,
            "failed construction cannot advance the shared source StageVar counter");
    }

    #[test]
    fn configured_skeleton_alternate_stages_schedule_expiry_and_reclaim() {
        let seed = CampaignSession::open(
            level_three_descriptor_fixture_path(),
            CampaignSelection::LEVEL3,
        )
        .unwrap();
        let root = seed
            .simulation()
            .entities()
            .iter()
            .find(|row| row.active && (row.class, row.model, row.action) == (5, 9, 72))
            .map(|row| seed.simulation().source_arena().handle(row.index).unwrap())
            .unwrap();
        for mode in [0_u8, 13, 16] {
            let mut campaign = seed.clone();
            let session = campaign.simulation_mut();
            let player = session.state.entity_index;
            let before = session.entities()[usize::from(root.source_slot)].clone();
            assert!(session.canonical_player_life_for_test() > 0);
            // Explicit alternate-callback exception on a real reset root;
            // no ordinary alternate-mode producer is claimed. The production
            // prepass is retained: index0/mode0 returns, while13/16 retain79.
            let row =
                &mut session.session.state.live.arena.entities[usize::from(root.source_slot)];
            row.set_source_action(79);
            row.record[76] = 0;
            row.record[77] = mode;
            row.record[44..46].copy_from_slice(&player.to_le_bytes());
            row.record[50..52]
                .copy_from_slice(&(if mode == 13 { 1_u16 } else { 0_u16 }).to_le_bytes());
            session.start_model9_callback_trace(root);
            session
                .step_source_pass_with_player(
                    0,
                    crate::LatchedCommand::default(),
                    crate::FlightTuning::CLASSIC,
                    &mut Vec::new(),
                )
                .unwrap();
            let visits = session.take_model9_callback_trace();
            assert_eq!(visits.len(), 1, "mode{mode}");
            let visit = &visits[0];
            assert_eq!(
                (visit.source, visit.entry.action, visit.exit.action),
                (root, 79, 79)
            );
            assert_eq!(visit.exit_handle, Some(root));
            let after = &session.entities()[usize::from(root.source_slot)];
            assert_eq!(
                after.record[77], mode,
                "the real prepass retained the configured mode"
            );
            assert_eq!(after.phase, before.phase.wrapping_add(1));
            assert_eq!(after.record[66], after.phase);
            let effects = visit
                .new_effects
                .as_ref()
                .expect("current callback effect projections");
            let presentations = session.campaign_entity_presentations(0).unwrap();
            if mode == 0 {
                // Literal default return, not point-follow/damage fallback.
                assert!(effects.is_empty());
                assert_eq!(visit.entry, visit.exit);
                assert_eq!(
                    (after.position, after.entity_rng),
                    (before.position, before.entity_rng)
                );
                assert!(!after.drawing_disabled());
                assert!(
                    presentations
                        .iter()
                        .any(|row| row.entity_index == root.source_slot)
                );
                continue;
            }
            assert_eq!(after.source_word_2e(), 0);
            assert!(after.drawing_disabled());
            assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
            assert!(
                !presentations
                    .iter()
                    .any(|row| row.entity_index == root.source_slot)
            );
            let mut models = effects
                .iter()
                .map(|(_, view)| view.model)
                .collect::<Vec<_>>();
            models.sort_unstable();
            assert_eq!(models, if mode == 13 { vec![0, 73] } else { vec![0] });
            let children = effects
                .iter()
                .map(|(handle, view)| {
                    assert_eq!(view.class, 10);
                    assert!(!view.drawing_disabled());
                    assert_eq!(
                        session.source_arena().handle(handle.source_slot),
                        Some(*handle)
                    );
                    let child = &session.entities()[usize::from(handle.source_slot)];
                    assert_eq!((child.class, child.model), (view.class, view.model));
                    let plan = session.resolve_source_plan(handle.source_slot, player);
                    assert!(
                        matches!(&plan, Some(ResolvedSourcePlan::Callback(visit))
                        if visit.route == SourceRoute::Imported
                            && visit.handler == ExistingHandler::Class10Effects
                            && visit.phase == Some(child.phase)
                            && visit.key.selector == (BehaviorSelector::ClassAction {
                                class: 10, action: child.action,
                            })),
                        "mode{mode} child{handle:?} packet={child:?} resolved={plan:?}"
                    );
                    assert!(presentations.iter().any(|row| {
                        row.entity_index == handle.source_slot
                            && row.render_parameter_index == child.particle_parameter_index.unwrap()
                    }));
                    let callbacks = if view.model == 73 {
                        assert_eq!(view.life, 16, "unshortened source51A00 constructor life");
                        assert!(
                            (15..=16).contains(&child.life),
                            "a higher numeric newborn may already execute in its birth pass"
                        );
                        u16::try_from(16 - child.life).unwrap()
                    } else {
                        0
                    };
                    (*handle, view.model, callbacks)
                })
                .collect::<Vec<_>>();
            let mut pending = children;
            let mut reclaimed_models = Vec::new();
            // Natural source lifetimes:73 needs16 callbacks;0 retains its
            // own age gate and life<-1 hide. No post-birth fields are edited.
            for ordinal in 1_u8..=32 {
                let before = pending
                    .iter()
                    .map(|(handle, model, callbacks)| {
                        assert_eq!(
                            session.source_arena().handle(handle.source_slot),
                            Some(*handle)
                        );
                        (
                            *handle,
                            *model,
                            *callbacks,
                            session.entities()[usize::from(handle.source_slot)].clone(),
                        )
                    })
                    .collect::<Vec<_>>();
                session
                    .step_source_pass_with_player(
                        ordinal % 3,
                        crate::LatchedCommand::default(),
                        crate::FlightTuning::CLASSIC,
                        &mut Vec::new(),
                    )
                    .unwrap();
                if ordinal == 1 {
                    assert_ne!(
                        session.source_arena().handle(root.source_slot),
                        Some(root),
                        "the following owning prologue reclaims the original generation"
                    );
                    assert!(
                        session
                            .source_arena()
                            .free_source_slots()
                            .contains(&root.source_slot)
                            || session.source_arena().slot_generation(root.source_slot)
                                != root.generation,
                        "the original allocation is free or was reused at a newer generation"
                    );
                }
                let presentations = session.campaign_entity_presentations(0).unwrap();
                let mut next = Vec::new();
                for (handle, model, callbacks, before) in before {
                    if before.drawing_disabled() {
                        assert_ne!(
                            session.source_arena().handle(handle.source_slot),
                            Some(handle)
                        );
                        let free = session
                            .source_arena()
                            .free_source_slots()
                            .contains(&handle.source_slot);
                        assert!(
                            free || session.source_arena().slot_generation(handle.source_slot)
                                != handle.generation
                        );
                        if free {
                            assert!(!session.world_objects().map_chains.is_linked(handle.source_slot));
                        }
                        reclaimed_models.push(model);
                        continue;
                    }
                    assert_eq!(
                        session.source_arena().handle(handle.source_slot),
                        Some(handle)
                    );
                    let child = &session.entities()[usize::from(handle.source_slot)];
                    assert_eq!((child.class, child.model), (10, model));
                    assert_eq!(
                        child.phase,
                        before.phase.wrapping_add(1),
                        "mode{mode} child{handle:?} model{model} action{} life{} age{}",
                        child.action,
                        child.life,
                        child.source_dword_10()
                    );
                    if model == 73 || before.source_dword_10() & 3 == 0 {
                        assert_eq!(
                            child.life,
                            before.life - 1,
                            "real expiry/impact callback work"
                        );
                    } else {
                        assert_eq!(child.life, before.life);
                        assert_eq!(
                            child.source_dword_10(),
                            before.source_dword_10().wrapping_sub(1)
                        );
                    }
                    let callbacks = callbacks + 1;
                    if child.drawing_disabled() {
                        assert_eq!(child.life, if model == 73 { 0 } else { -2 });
                        if model == 73 {
                            assert_eq!(callbacks, 16, "all16 real source3A630 callbacks");
                        }
                        assert!(
                            !presentations
                                .iter()
                                .any(|row| row.entity_index == handle.source_slot),
                            "the naturally hidden incarnation is still current but not presented"
                        );
                    } else {
                        assert!(
                            presentations
                                .iter()
                                .any(|row| row.entity_index == handle.source_slot)
                        );
                    }
                    next.push((handle, model, callbacks));
                }
                pending = next;
                if pending.is_empty() {
                    break;
                }
            }
            assert!(
                pending.is_empty(),
                "mode{mode} natural expiry did not finish: {pending:?}"
            );
            reclaimed_models.sort_unstable();
            assert_eq!(reclaimed_models, models);
        }
    }

    #[test]
    fn configured_model9_point_peer_failures_publish_completed_movement_only() {
        // These are configured wrapper failure boundaries, not an ordinary
        // missing-carrier/alias producer. The separate untouched Level3 gate
        // proves the real reset roots' emergence and point following.
        let mut seed = CampaignSession::open(
            level_three_descriptor_fixture_path(),
            CampaignSelection::LEVEL3,
        )
        .unwrap();
        let session = seed.simulation_mut();
        let source_slot = session
            .entities()
            .iter()
            .find(|row| row.active && (row.class, row.model) == (5, 9))
            .unwrap()
            .index;
        let position = Position {
            x: 0x20ff,
            y: 0x30ff,
            z: 512,
        };
        let (bad_peer, reader_reason) = {
            let live = &mut session.session.state.live;
            assert!(matches!(
                live.core.runtime.stage_variables[2].relation,
                RuntimeRelation::AxisScalar(_)
            ));
            live.terrain.planes.ground_heights.fill(0);
            live.terrain.planes.secondary_heights.fill(255);
            live.terrain.planes.terrain_types.fill(13);
            live.terrain.planes.angles.fill(0);
            let source = &mut live.arena.entities[usize::from(source_slot)];
            source.set_source_action(79);
            source.record[76] = 2;
            source.record[77] = 1;
            source.record[56..58].fill(0);
            source.set_phase(8);
            source.set_position(position);
            source.set_yaw(0);
            source.set_source_roll(0);
            source.set_actual_speed(512);
            source.set_life(1000);
            source.clear_source_upkeep_owner();
            source.set_damage_result_words(0, 0);
            source.set_control_flags(source.control_flags & !(0x40000 | 0x800));
            live.arena
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .unwrap();
            // Allocate a real typed pickup, intentionally withholding its
            // shared spell record to make the current reader fail closed.
            let peer = live
                .arena
                .allocate_spell_pickup(u16::MAX, 1, 4, Position::default())
                .unwrap()
                .source_entity_index;
            assert_ne!(peer, source_slot);
            assert!(live.shared_spells.pickup(peer).is_none());
            let reason = source_target::read(
                &live.arena,
                source_target::Context {
                    spells: Some(&live.shared_spells),
                    ..source_target::Context::default()
                },
                peer,
            )
            .unwrap_err();
            assert!(reason.contains("lacks its current shared spell record"));
            (peer, reason)
        };
        let population = session.world_objects().source_creature_population;
        assert!(population > 0);
        let initial_map = session.world_objects().map_chains.clone();
        let initial_tile = initial_map.tile_of(source_slot);

        let mut moving = seed.clone();
        let session = moving.simulation_mut();
        let error = session
            .step_imported_model9_action79(source_slot, &[bad_peer])
            .unwrap_err();
        assert!(error.contains(reader_reason.as_str()), "{error}");
        let source = &session.entities()[usize::from(source_slot)];
        let mut expected = position;
        expected.z -= 128;
        crate::move_entity(&mut expected, 0, 0, 512);
        assert_eq!(source.position, expected);
        assert_eq!(source.life, 1000);
        let expected_tile = RenderableMapSeed {
            entity_index: source_slot,
            active: true,
            x: expected.x,
            y: expected.y,
        }
        .tile_index();
        assert_ne!(expected_tile, initial_tile, "movement crosses a map cell");
        assert_eq!(
            session.world_objects().map_chains.tile_of(source_slot),
            expected_tile
        );
        assert!(session.world_objects().map_chains.is_linked(source_slot));
        assert_eq!(session.world_objects().source_creature_population, population);

        let mut blocked = seed.clone();
        let session = blocked.simulation_mut();
        // Material0 has bit0, outside Skeleton's descriptor material mask;
        // all four source movement candidates are rejected.
        session
            .session
            .state
            .live
            .terrain
            .planes
            .terrain_types
            .fill(0);
        let error = session
            .step_imported_model9_action79(source_slot, &[bad_peer])
            .unwrap_err();
        assert!(error.contains(reader_reason.as_str()), "{error}");
        let source = &session.entities()[usize::from(source_slot)];
        assert_eq!((source.position, source.life), (position, -1));
        assert_ne!(source.control_flags & 0x40000, 0);
        assert_eq!(
            session.world_objects().source_creature_population,
            population - 1,
            "the authoritative source population write precedes peer failure"
        );
        assert_eq!(session.world_objects().map_chains, initial_map);
        assert_eq!(
            session.world_objects().map_chains.tile_of(source_slot),
            initial_tile
        );

        let mut before_movement = seed;
        let session = before_movement.simulation_mut();
        session.session.state.live.arena.entities[usize::from(source_slot)].record[56..58]
            .copy_from_slice(&u16::MAX.to_le_bytes());
        // An explicitly unlinked map boundary detects accidental map
        // publication after the invalid child chain's pre-movement return.
        session
            .session
            .state
            .live
            .arena
            .map_chains
            .set_map_entity_unlink(source_slot);
        let before_map = session.world_objects().map_chains.clone();
        let error = session
            .step_imported_model9_action79(source_slot, &[bad_peer])
            .unwrap_err();
        assert!(error.contains("invalid child-chain"), "{error}");
        assert!(!error.contains(reader_reason.as_str()));
        let source = &session.entities()[usize::from(source_slot)];
        assert_eq!(
            (source.position, source.life, source.source_roll()),
            (position, 1000, 0)
        );
        assert_eq!(session.world_objects().source_creature_population, population);
        assert_eq!(session.world_objects().map_chains, before_map);
        assert!(!session.world_objects().map_chains.is_linked(source_slot));
    }

    #[test]
    fn skeleton_damage_reaction_reads_retained_and_reused_current_source_address() {
        let package = std::env::var_os("MC_LEVEL23_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/creatures-20261104-integration/current-owner-package/level23"),
            PathBuf::from,
        );
        let mut campaign = CampaignSession::open(
            package, CampaignSelection::ordinary(23).unwrap(),
        ).unwrap();
        let masks = campaign.simulation().collision_mask_bank()
            .expect("qualified Level 23 retains its real collision masks").clone();
        let session = campaign.simulation_mut();
        let skeleton = 187_u16;
        let parent = 558_u16;
        let holder = 563_u16;
        let particles = session.session.definition.presentation.particles.clone();
        let frozen_models: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
        let mut direct74 = session.clone();
        let mut delegated73 = session.clone();
        for (probe, action, inner) in [(&mut direct74, 74, 0), (&mut delegated73, 73, 1)] {
            let live = &mut probe.session.state.live;
            let row = &mut live.arena.entities[usize::from(skeleton)];
            row.set_source_action(action);
            row.record[74] = inner;
            area_damage::contact(&mut live.arena, None, skeleton, 1, u16::MAX).unwrap();
        }
        direct74.step_imported_model9(skeleton, &frozen_models, &[]).unwrap();
        assert_eq!((direct74.entities()[usize::from(skeleton)].action,
            direct74.entities()[usize::from(skeleton)].source_word_96()), (74, u16::MAX),
            "actual 20C50 does not read the nonfatal attacker address");
        let error = delegated73.step_imported_model9(skeleton, &frozen_models, &[]).unwrap_err();
        assert!(error.contains("invalid damage target slot 65535"), "{error}");
        assert_eq!((delegated73.entities()[usize::from(skeleton)].life,
            delegated73.entities()[usize::from(skeleton)].action,
            delegated73.entities()[usize::from(skeleton)].source_word_96()), (999, 74, u16::MAX),
            "outer 203D0 reaches 20EC0 after publishing the same hit");
        let (target, original_handle) = {
            let live = &mut session.session.state.live;
            assert_eq!((live.arena.entities[usize::from(skeleton)].class,
                live.arena.entities[usize::from(skeleton)].model), (5, 9));
            assert_eq!((live.arena.entities[usize::from(parent)].class,
                live.arena.entities[usize::from(parent)].model), (3, 1));
            assert_eq!((live.arena.entities[usize::from(holder)].class,
                live.arena.entities[usize::from(holder)].model), (15, 4));
            let position = Position { x: 128, y: 128, z: 10_000 };
            let target = crate::world::effects::allocate(
                &mut live.arena, &mut live.terrain,
                sim_definition::adapter::mc2_effect_definition(crate::level_definition::EffectKind::Impact),
                position, &particles,
            ).unwrap().unwrap();
            assert_ne!(target, parent);
            assert_eq!(live.arena.entities[usize::from(target)].source_id, target);
            let handle = live.arena.handle(target).unwrap();
            // The real source contact writer leaves its mailbox pending while
            // the producing 10/0 effect runs its normal terminal lifetime.
            area_damage::contact(&mut live.arena, None, skeleton, 1, target).unwrap();
            let source = &mut live.arena.entities[usize::from(skeleton)];
            source.set_source_action(73);
            source.record[74] = 0;
            source.record[56..58].fill(0);
            let player = (live.core.state.entity_index, live.core.state.position);
            let mut actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary);
            let lists = area_damage::capture_effect_lists(&mut live.arena, Some(actors.reborrow()));
            let mut effects = std::mem::take(&mut live.arena.effects);
            for _ in 0..16 {
                if live.arena.entities[usize::from(target)].drawing_disabled() { break; }
                crate::world::effects::visit(
                    &mut live.arena, &mut live.terrain, target, &particles, &mut effects,
                    |arena, pulse| area_damage::apply_effect(
                        arena, Some(actors.reborrow()), Some(player), Some(&masks), &lists, pulse,
                    ),
                ).unwrap();
            }
            live.arena.effects = effects;
            assert!(live.arena.entities[usize::from(target)].drawing_disabled());
            assert_eq!(live.arena.handle(target), Some(handle));
            live.arena.rebuild_source_arena_with_terrain(&mut live.terrain, &[]).unwrap();
            assert!(live.arena.resolve(handle).is_none());
            assert!(!live.arena.entities[usize::from(target)].active);
            (target, handle)
        };
        let mut replacement = session.clone();
        session.step_imported_model9_action73(skeleton, &frozen_models, &[]).unwrap();
        let retained = &session.entities()[usize::from(skeleton)];
        assert_eq!((retained.action, retained.life, retained.record[69], retained.record[70]),
            (74, 999, 0, 0), "20EC0 reads the reclaimed fixed-address packet");

        {
            let live = &mut replacement.session.state.live;
            // Isolate the same legitimately reclaimed address for one real
            // source Bee constructor; its current typed ID differs from raw.
            live.arena.objects.slots.free_slots = vec![target];
            let parent_row = live.arena.entities[usize::from(parent)].clone();
            let born = creatures::bee::mc2::allocate_morph(
                &mut live.arena, &mut live.terrain, holder, parent,
                parent_row.source_id, parent_row.position,
            ).unwrap();
            assert_eq!(born.source_entity_index, target);
            assert_eq!(born.entity_id, parent_row.source_id);
            assert_ne!(live.arena.handle(target), Some(original_handle));
            assert_ne!(live.arena.entities[usize::from(target)].source_id, born.entity_id);
        }
        let mut same_owner = replacement.clone();
        {
            // Configured identity discriminator: the typed replacement's
            // copied parent ID matches the Skeleton, while its raw shadow's
            // former physical ID does not.
            let source = &mut same_owner.session.state.live.arena.entities[usize::from(skeleton)];
            source.source_id = parent;
            source.record[30..32].copy_from_slice(&parent.to_le_bytes());
        }
        same_owner.step_imported_model9_action73(skeleton, &frozen_models, &[]).unwrap();
        assert_eq!(same_owner.entities()[usize::from(skeleton)].action, 73,
            "20EC0 compares the current typed ID before selecting reaction pose");
        replacement.step_imported_model9_action73(skeleton, &frozen_models, &[]).unwrap();
        let reacted = &replacement.entities()[usize::from(skeleton)];
        assert_eq!((reacted.action, reacted.life, reacted.record[69], reacted.record[70]),
            (74, 999, 5, 2), "the reused typed Bee owns current class/model");
        let live = &replacement.session.state.live;
        let sentinel = &live.arena.entities[0];
        let actual = Mc2Simulation::model9_current_damage_target(
            &live.arena, source_target::Context::default(), 0,
        ).unwrap().unwrap();
        assert_eq!((actual.source_id, actual.class, actual.model),
            (sentinel.source_id, sentinel.class, sentinel.model));
        assert!(Mc2Simulation::model9_current_damage_target(
            &live.arena, source_target::Context::default(), u16::MAX,
        ).unwrap().is_none());
    }

    #[test]
    fn level_three_skeleton_action74_local_row_matches_frozen_table_callback() {
        let package = level_three_descriptor_fixture_path();
        let mut seed = CampaignSession::open(&package, CampaignSelection::LEVEL3).unwrap();
        let session = seed.simulation_mut();
        session.consume_authored_group(0, 0, 5).unwrap();
        let predator_slot = 122_u16;
        let (prey_slot, prey_position) = session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.model == 4)
            .map(|source| (source.source_entity_index, source.position))
            .unwrap();
        session
            .set_entity_position(
                predator_slot,
                Position {
                    x: prey_position.x.wrapping_sub(100),
                    ..prey_position
                },
            )
            .unwrap();
        let source = &mut session.session.state.live.arena.entities[usize::from(predator_slot)];
        assert_eq!((source.class, source.model), (5, 9));
        source.set_source_action(74);
        source.set_source_dword_10(0);
        source.phase = 0;
        source.record[66] = 0;
        source.record[61] = 0;
        source.record[56..58].fill(0);
        source.clear_source_upkeep_owner();
        let initial_life = source.life;

        for case in [
            "prey",
            "prey_allocation_failure",
            "dynamic_damage",
            "invalid_child",
        ] {
            let mut actual = seed.clone();
            let session = actual.simulation_mut();
            if case == "prey_allocation_failure" {
                session
                    .session
                    .state
                    .live
                    .arena
                    .objects
                    .exhaust_new_event_capacity_for_test()
                    .unwrap();
            }
            if matches!(case, "dynamic_damage" | "invalid_child") {
                let source =
                    &mut session.session.state.live.arena.entities[usize::from(predator_slot)];
                source.set_source_upkeep_payload(100);
                source.record[102..104].copy_from_slice(&prey_slot.to_le_bytes());
                if case == "invalid_child" {
                    // The kernel consumes damage before rejecting this link.
                    source.record[56..58].copy_from_slice(&u16::MAX.to_le_bytes());
                }
            }
            let model_slots = session
                .session
                .state
                .live
                .arena
                .rebuilt_class5_model_slots();
            let mut reference = actual.clone();
            let expected = {
                let session = reference.simulation_mut();
                let movement_pose = session.model9_particle_pose(201).unwrap();
                let reaction_pose = session.model9_particle_pose(202).unwrap();
                let source =
                    &session.session.state.live.arena.entities[usize::from(predator_slot)];
                let parameter = &session.session.definition.presentation.entity_parameters
                    [usize::from(source.parameter_relation.unwrap())];
                let scan_period = u16::from_le_bytes([parameter[26], parameter[27]]);
                let awareness_radius =
                    i32::from(i16::from_le_bytes([parameter[28], parameter[29]]));
                let scanned_model =
                    [4_u8, 12, 13][usize::from((u16::from(source.phase) / scan_period) % 3)];
                let candidates = model_slots[usize::from(scanned_model)]
                    .iter()
                    .copied()
                    .filter_map(|source_slot| {
                        session
                            .session
                            .state
                            .live
                            .arena
                            .class5_position(source_slot)
                            .map(
                                |position| campaign_shared_families::Model9ReactionCandidate {
                                    source_slot,
                                    position,
                                },
                            )
                    })
                    .collect::<Vec<_>>();
                let dynamic_targets = session.model9_dynamic_damage_targets();
                // Retain the previous full-table callback as the differential
                // oracle. The reference mutates the canonical source in place.
                let frozen = session.session.state.live.arena.entities.clone();
                let result = {
                    let live = &mut session.session.state.live;
                    let source = &mut live.arena.entities[usize::from(predator_slot)];
                    campaign_shared_families::step_model9_inner_20940(
                        source,
                        &live.terrain,
                        &frozen,
                        |slot| Ok(dynamic_targets.iter().copied().find(|target| target.source_slot == slot)
                            .or_else(|| frozen.get(usize::from(slot)).filter(|row| row.active)
                                .map(|row| campaign_shared_families::Model9DamageTarget {
                                    source_slot: slot, source_id: row.source_id, class: row.class, model: row.model,
                                }))),
                        movement_pose,
                        reaction_pose,
                        scan_period,
                        awareness_radius,
                        &candidates,
                    )
                    .map_err(|error| error.to_string())
                };
                result.and_then(|outcome| {
                    let position = session.session.state.live.arena.entities
                        [usize::from(predator_slot)]
                    .position;
                    if let Some(prey) = outcome.prey_to_consume {
                        session.convert_model9_prey(predator_slot, prey, scan_period, true)?;
                    }
                    session
                        .session
                        .state
                        .live
                        .arena
                        .objects
                        .map_chains
                        .sync_entity(RenderableMapSeed {
                            entity_index: predator_slot,
                            active: true,
                            x: position.x,
                            y: position.y,
                        })
                        .map_err(|error| {
                            format!("model-9 source slot {predator_slot} map sync failed: {error}")
                        })
                })
            };
            let observed = actual
                .simulation_mut()
                .step_imported_model9_inner_20940(predator_slot, &model_slots);
            assert_eq!(observed, expected, "{case}");
            let actual = actual.simulation();
            let reference = reference.simulation();
            assert_eq!(actual.entities(), reference.entities(), "{case}");
            assert_eq!(
                actual.campaign_state_hash(),
                reference.campaign_state_hash(),
                "{case}"
            );
            let source = &actual.entities()[usize::from(predator_slot)];
            if matches!(case, "dynamic_damage" | "invalid_child") {
                assert_eq!(source.life, initial_life - 100);
                assert_eq!(source.source_upkeep_word_62(), 0);
            }
            if case == "dynamic_damage" {
                assert_eq!((source.record[69], source.record[70]), (5, 4));
            }
            if case == "invalid_child" {
                assert!(observed.unwrap_err().contains("invalid child-chain"));
            } else {
                observed.unwrap();
            }
            if matches!(case, "prey" | "prey_allocation_failure") {
                assert!(
                    !actual
                        .world_objects()
                        .authored_class5()
                        .iter()
                        .find(|source| source.source_entity_index == prey_slot)
                        .unwrap()
                        .drawing_enabled
                );
                assert_eq!(
                    actual.world_objects().converted_skeleton_origins.is_empty(),
                    case == "prey_allocation_failure"
                );
            }
        }
    }

    #[test]
    fn level_three_skeleton_converts_nearby_archer_through_shared_source_arena() {
        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3).unwrap();
        let reset_hash = campaign.state_hash();
        let reset_counter = campaign
            .simulation()
            .world_objects()
            .class5_model9_constructor_phase;
        let runtime_bytes = std::fs::read(package.join("runtime.bin")).unwrap();
        if runtime_bytes[4] == 2 {
            assert_eq!(reset_counter, runtime_bytes[2_754 + 9]);
            assert_ne!(
                reset_counter, 0,
                "real Level 3 has already constructed Skeletons"
            );
        }
        let session = campaign.simulation_mut();
        session.consume_authored_group(0, 0, 5).unwrap();
        let predator_slot = 122_u16;
        let predator = &mut session.session.state.live.arena.entities[usize::from(predator_slot)];
        assert_eq!((predator.class, predator.model), (5, 9));
        // Incoming sub_203D0 mode-1/cadence boundary: it invokes sub_20940
        // without changing action73. Normal action74 owns sub_20C50's attack.
        predator.set_source_action(73);
        predator.set_source_byte_46(1);
        predator.set_source_dword_10(0);
        predator.set_phase(0);
        predator.record[61] = 0;
        let predator_id = predator.source_id;
        let (prey_slot, prey_position) = session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.model == 4)
            .map(|source| (source.source_entity_index, source.position))
            .unwrap();
        session
            .set_entity_position(
                predator_slot,
                Position {
                    x: prey_position.x.wrapping_sub(100),
                    ..prey_position
                },
            )
            .unwrap();
        let before_count = session
            .entities()
            .iter()
            .filter(|entity| entity.active && entity.class == 5 && entity.model == 9)
            .count();
        let mut allocation_failure = campaign.clone();
        allocation_failure
            .simulation_mut()
            .session
            .state
            .live
            .arena
            .objects
            .exhaust_new_event_capacity_for_test()
            .unwrap();
        allocation_failure.step(PlayerCommand::default(), 0);
        assert!(
            !allocation_failure
                .events()
                .iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
            "allocation failure is a normal conversion outcome: {:?}",
            allocation_failure.events()
        );
        let failed = allocation_failure.simulation();
        assert!(failed.world_objects().converted_skeleton_origins.is_empty());
        assert!(
            !failed
                .world_objects()
                .authored_class5()
                .iter()
                .find(|prey| prey.source_entity_index == prey_slot)
                .unwrap()
                .drawing_enabled,
            "NewEvent failure must not undo the source-ordered prey hide"
        );
        campaign.step(PlayerCommand::default(), 0);
        assert!(
            !campaign
                .events()
                .iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
            "conversion rejected: {:?}",
            campaign.events()
        );
        let session = campaign.simulation();
        assert_eq!(
            session
                .entities()
                .iter()
                .filter(|entity| entity.active && entity.class == 5 && entity.model == 9)
                .count(),
            before_count + 1,
            "predator={:?}, prey={:?}, events={:?}",
            session.entities()[usize::from(predator_slot)],
            session
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == prey_slot),
            campaign.events()
        );
        assert!(session.entities().iter().any(|entity| entity.active
            && entity.class == 5
            && entity.model == 9
            && entity.index != predator_slot
            && entity.source_id == predator_id
            && entity.position.x == prey_position.x));
        assert!(
            !session
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == prey_slot)
                .unwrap()
                .drawing_enabled
        );
        let child_slot = session
            .world_objects()
            .converted_skeleton_origins
            .iter()
            .find(|(_, producer)| **producer == predator_slot)
            .map(|(slot, _)| *slot)
            .unwrap();
        let identity = session
            .creature_identity_for_source_slot(child_slot)
            .unwrap();
        assert_eq!(
            session.entities()[usize::from(child_slot)].record[66],
            // UpdateEntities visits higher newly allocated slots in this same
            // pass and advances byte_0x3E_62 in their common epilogue.
            reset_counter.wrapping_add(u8::from(child_slot > predator_slot))
        );
        assert_eq!(
            session.world_objects().class5_model9_constructor_phase,
            reset_counter.wrapping_add(1)
        );
        assert_eq!(identity.kind, CreatureKind::Skeleton);
        assert_eq!(identity.root_slot, child_slot);
        assert!(identity.living);
        assert_eq!(
            identity.origin,
            crate::campaign::source_arena::CreatureRootOrigin::CreatureConversion {
                producer_slot: predator_slot,
            }
        );
        for _ in 0..24 {
            campaign.step(PlayerCommand::default(), 0);
            assert!(
                !campaign
                    .events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "converted Skeleton lifecycle rejected: {:?}",
                campaign.events()
            );
        }
        let session = campaign.simulation();
        assert!(
            !session
                .world_objects()
                .authored_class5()
                .iter()
                .any(|prey| prey.source_entity_index == prey_slot && prey.active)
        );
        let child = &session.entities()[usize::from(child_slot)];
        assert!(
            child.active && !child.drawing_disabled() && matches!(child.action, 73 | 74),
            "replacement must reach a live movement/reaction callback: {child:?}"
        );
        assert_ne!(
            (child.position.x, child.position.y),
            (prey_position.x, prey_position.y),
            "replacement must move after the constructor countdown: {child:?}"
        );
        // At the common hide boundary the conversion's semantic provenance
        // must expire with its source generation, not survive slot reuse.
        campaign
            .simulation_mut()
            .session
            .state
            .live
            .arena
            .entities[usize::from(child_slot)]
        .disable_drawing();
        campaign.step(PlayerCommand::default(), 0);
        assert!(
            !campaign
                .simulation()
                .world_objects()
                .converted_skeleton_origins
                .contains_key(&child_slot)
        );
        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);
        assert_eq!(
            campaign
                .simulation()
                .world_objects()
                .class5_model9_constructor_phase,
            reset_counter
        );
        assert!(
            campaign
                .simulation()
                .world_objects()
                .converted_skeleton_origins
                .is_empty()
        );
    }

    #[test]
    fn semantic_creature_dispatch_rejects_raw_selector_divergence_in_source_pass() {
        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let session = campaign.simulation_mut();
        session
            .consume_authored_group(0, 0, 3)
            .expect("real package group 3 materializes through the shared arena");
        let archer = session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.authored_index == 101)
            .copied()
            .expect("package-authored Archer is present in the shared arena");
        {
            let mut economy = session.fixture_world_objects_mut();
            let source = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == archer.source_entity_index)
                .expect("allocated Archer remains in the shared arena");
            source.model = 9;
            source.action = 72;
        }

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Error {
                    source_slot,
                    message,
                    ..
                } if *source_slot == archer.source_entity_index
                    && message.contains("semantic archer")
                    && message.contains("raw model")
            )
        }));
    }

    #[test]
    fn semantic_imported_creature_dispatch_rejects_raw_selector_divergence() {
        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("real Level 3 descriptor opens");
        let session = campaign.simulation_mut();
        let worm = session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Worm)
            .next()
            .expect("package-imported Worm root has semantic identity");
        let source =
            &mut session.session.state.live.arena.entities[usize::from(worm.handle.source_slot)];
        source.model = 9;

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Error {
                    source_slot,
                    message,
                    ..
                } if *source_slot == worm.handle.source_slot
                    && message.contains("semantic worm")
                    && message.contains("raw model")
            )
        }));

        // Use a real imported Builder identity to check the source-supported
        // post-build callback band. The package kind/model stay Builder;
        // wrong handler and wrong semantic-kind controls remain rejected.
        // This retained export has the same authored/entity/BLDGPRM bytes
        // as the earlier package and includes the real reset-House BUILD
        // footprints required by its ordinary entry constructor.
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7");
        let campaign = CampaignSession::open(package, CampaignSelection::ordinary(7).unwrap())
            .expect("actual Night7 package retains imported Builders");
        let builder = campaign.simulation().creature_runtime_census()
            .roots_of_kind(CreatureKind::Builder).next().expect("real imported Builder");
        assert_eq!(builder.raw_model, Some(12));
        for handler in [ExistingHandler::BuilderFamily, ExistingHandler::BuilderVillagerPostBuild,
            ExistingHandler::VillagerFamily]
        {
            assert!(validate_semantic_creature_dispatch(builder.handle.source_slot,
                Some(builder), handler).is_ok());
        }
        assert!(validate_semantic_creature_dispatch(builder.handle.source_slot,
            Some(builder), ExistingHandler::ArcherFamily).is_err());
        let wrong_kind = crate::campaign::source_arena::CreatureRuntimeIdentity {
            kind: CreatureKind::Villager, ..builder
        };
        assert!(validate_semantic_creature_dispatch(builder.handle.source_slot,
            Some(wrong_kind), ExistingHandler::VillagerFamily).is_err());
    }

    #[test]
    fn level_three_dragon_link_selector_follows_peer_then_inherits_attack() {
        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let player_entity_index = campaign
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;

        let skeleton_slots = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .filter(|entity| entity.active && entity.class == 5 && entity.model == 9)
            .map(|entity| entity.index)
            .collect::<Vec<_>>();
        assert_eq!(skeleton_slots.len(), 11);
        for source_slot in skeleton_slots {
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .entities[usize::from(source_slot)]
            .disable_drawing();
        }
        let _ = campaign.step(PlayerCommand::default(), 0);
        let _ = campaign.step(PlayerCommand::default(), 0);

        let mut dragon_slots = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .filter(|source| source.active && source.model == crate::native_world::creatures::dragon::DRAGON_MODEL)
            .map(|source| source.source_entity_index)
            .collect::<Vec<_>>();
        dragon_slots.sort_unstable();
        assert_eq!(dragon_slots.len(), 2);
        let follower_slot = dragon_slots[0];
        let peer_slot = dragon_slots[1];

        let terrain = campaign.simulation().session.state.live.terrain.clone();
        let mut follower_position = Position {
            x: (79_u16 << 8).wrapping_add(128),
            y: (143_u16 << 8).wrapping_add(128),
            z: 0,
        };
        follower_position.z = terrain.ground_height(follower_position);
        let mut peer_position = follower_position;
        peer_position.x = peer_position.x.wrapping_add(512);
        peer_position.z = terrain.ground_height(peer_position);
        let peer_heading = i16::try_from(crate::heading_for_positions(
            follower_position,
            peer_position,
        ))
        .expect("Dragon peer heading fits i16");
        {
            let mut economy = campaign.simulation_mut().fixture_world_objects_mut();
            assert!(economy.stage_authored_dragon_attack_prerequisite_for_test(
                follower_slot,
                follower_position,
                30,
            ));
            assert!(economy.stage_authored_dragon_attack_prerequisite_for_test(
                peer_slot,
                peer_position,
                1,
            ));
        }
        {
            let mut economy = campaign.simulation_mut().fixture_world_objects_mut();
            let follower = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == follower_slot)
                .expect("mutable follower Dragon");
            follower.action = crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION;
            follower.yaw = peer_heading;
            follower.roll = peer_heading;
            let peer = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == peer_slot)
                .expect("mutable peer Dragon");
            peer.action = crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION;
            economy
                .authored_dragons
                .iter_mut()
                .find(|state| state.source_entity_index == follower_slot)
                .expect("follower Dragon sidecar")
                .linked_entity_index = 0;
        }

        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let follower = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == follower_slot)
            .expect("linked follower remains live");
        let follower_link = live
            .arena
            .objects
            .authored_dragons()
            .iter()
            .find(|state| state.source_entity_index == follower_slot)
            .expect("linked follower sidecar")
            .linked_entity_index;
        assert_eq!(
            (
                follower.action,
                follower.source_byte_3e,
                follower_link,
                follower.actual_speed,
            ),
            (
                crate::native_world::creatures::dragon::DRAGON_LINK_ACTION,
                31,
                peer_slot,
                crate::native_world::creatures::dragon::DRAGON_ACTUAL_SPEED,
            )
        );

        let (follower_before, peer_before) = {
            let economy = &live.arena.objects;
            let follower = economy
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == follower_slot)
                .copied()
                .expect("follower before linked cadence");
            let peer = economy
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == peer_slot)
                .copied()
                .expect("peer before linked cadence");
            (follower, peer)
        };
        {
            let mut economy = campaign.simulation_mut().fixture_world_objects_mut();
            let follower = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == follower_slot)
                .expect("mutable linked follower");
            follower.action = crate::native_world::creatures::dragon::DRAGON_LINK_ACTION;
            follower.source_byte_3e = 60;
            let peer = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == peer_slot)
                .expect("mutable followed peer");
            peer.action = crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION;
            peer.source_byte_3e = 1;
            economy
                .authored_dragons
                .iter_mut()
                .find(|state| state.source_entity_index == follower_slot)
                .expect("follower Dragon sidecar")
                .linked_entity_index = peer_slot;
        }
        let follower_motion = crate::ground_creature_motion::step_ground_creature_motion(
            follower_before.position,
            follower_before.yaw,
            follower_before.roll,
            follower_before.actual_speed,
            &terrain,
            crate::ground_creature_motion::GroundCreatureMotionConfig {
                ground_clearance: 0,
                descent: -4,
                turn_limit: 34,
                terrain_mask: u32::MAX,
                maximum_tile_slope: 30,
                half_width: follower_before.shift_rot_x,
                half_height: follower_before.shift_rot_y,
            },
        );
        let expected_roll = i16::try_from(crate::heading_for_positions(
            follower_motion.position,
            peer_before.position,
        ))
        .expect("Dragon peer heading fits i16");
        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        let follower = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == follower_slot)
            .expect("cadence-following Dragon remains live");
        let follower_link = live
            .arena
            .objects
            .authored_dragons()
            .iter()
            .find(|state| state.source_entity_index == follower_slot)
            .expect("cadence-following Dragon sidecar")
            .linked_entity_index;
        assert_eq!(
            (
                follower.action,
                follower.source_byte_3e,
                follower_link,
                follower.roll,
                follower.actual_speed,
            ),
            (
                crate::native_world::creatures::dragon::DRAGON_LINK_ACTION,
                61,
                peer_slot,
                expected_roll,
                peer_before
                    .maximum_speed
                    .wrapping_add(peer_before.actual_speed),
            )
        );

        {
            let mut economy = campaign.simulation_mut().fixture_world_objects_mut();
            let follower = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == follower_slot)
                .expect("mutable linked follower");
            follower.action = crate::native_world::creatures::dragon::DRAGON_LINK_ACTION;
            follower.source_byte_3e = 90;
            let peer = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == peer_slot)
                .expect("mutable attacking peer");
            peer.action = crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION;
            peer.word_0x96_150 = player_entity_index;
            peer.source_byte_3e = 1;
            economy
                .authored_dragons
                .iter_mut()
                .find(|state| state.source_entity_index == follower_slot)
                .expect("follower Dragon sidecar")
                .linked_entity_index = peer_slot;
        }
        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        let follower = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == follower_slot)
            .expect("attack-inheriting follower remains live");
        let follower_link = live
            .arena
            .objects
            .authored_dragons()
            .iter()
            .find(|state| state.source_entity_index == follower_slot)
            .expect("attack-inheriting follower sidecar")
            .linked_entity_index;
        assert_eq!(
            (
                follower.action,
                follower.word_0x96_150,
                follower.source_byte_3e,
                follower_link,
            ),
            (
                crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION,
                player_entity_index,
                91,
                0,
            )
        );
    }

    #[test]
    fn cf14_level3_skeleton_and_dragon_deaths_unlock_goats_and_terrain_close() {
        use crate::game_session::ActorLifecycle;

        const SKELETON_SLOT: u16 = 93;
        const FIREBALL_DAMAGE: u16 = 500;

        fn skeleton(campaign: &CampaignSession) -> &EntitySnapshot {
            &campaign.simulation().session.state.live.arena.entities[usize::from(SKELETON_SLOT)]
        }

        fn apply_hit(campaign: &mut CampaignSession, owner_entity_index: u16) {
            let position = skeleton(campaign).position;
            campaign
                .simulation_mut()
                .apply_class10_model0_damage(
                    economy::damage::Class10Model0Step {
                        live: true,
                        first_impact: true,
                        damage_pulse: true,
                        owner_entity_index,
                        payload: FIREBALL_DAMAGE,
                        position,
                    },
                );
            assert_eq!(
                skeleton(campaign).source_upkeep_word_62(),
                owner_entity_index
            );
            assert_eq!(skeleton(campaign).source_upkeep_payload(), 500);
        }

        #[track_caller]
        fn step(campaign: &mut CampaignSession) {
            let _ = campaign.step(PlayerCommand::default(), 0);
            assert!(
                campaign
                    .simulation()
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "Skeleton lifecycle dispatch errors: {:?}",
                campaign.simulation().dispatch_events()
            );
        }

        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let baseline_hash = campaign.state_hash();
        let skeleton_handle = campaign
            .simulation()
            .source_arena()
            .handle(SKELETON_SLOT)
            .unwrap();
        let skeleton_page = |campaign: &CampaignSession| {
            campaign
                .simulation()
                .creature_page_sources()
                .find(|entry| entry.identity.handle == skeleton_handle)
        };
        let initial_skeleton = skeleton_page(&campaign).unwrap();
        assert_eq!(initial_skeleton.identity.kind, CreatureKind::Skeleton);
        assert_eq!(
            initial_skeleton.health,
            Some((1_000, skeleton(&campaign).max_life))
        );
        assert_eq!(initial_skeleton.lifecycle, ActorLifecycle::Alive);
        let player_entity_index = campaign
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;
        assert_eq!(
            (skeleton(&campaign).class, skeleton(&campaign).model),
            (5, 9)
        );
        assert_eq!(skeleton(&campaign).life, 1_000);
        assert_eq!(skeleton(&campaign).mana, 500);

        for _ in 0..24 {
            if skeleton(&campaign).action == 79 {
                break;
            }
            step(&mut campaign);
        }
        assert_eq!(
            skeleton(&campaign).action,
            79,
            "the real Level 3 countdown reaches its source movement callback"
        );

        let first_phase = skeleton(&campaign).phase;
        let sphere_count = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .spheres()
            .len();
        let burst_count = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .events()
            .iter()
            .filter(|event| matches!(event, EconomyEvent::DeathBurstSpawned {
                parent_entity_index: SKELETON_SLOT, ..
            }))
            .count();
        assert_eq!(burst_count, 0);
        apply_hit(&mut campaign, player_entity_index);
        step(&mut campaign);
        let first_hit = skeleton(&campaign);
        assert_eq!(first_hit.life, 500);
        assert_eq!(first_hit.action, 74);
        assert_eq!(first_hit.word_26(), player_entity_index);
        assert_eq!(first_hit.particle_parameter_index, Some(202));
        assert_eq!(first_hit.phase, first_phase.wrapping_add(1));
        assert_eq!(first_hit.source_upkeep_word_62(), 0);
        assert!(!first_hit.drawing_disabled());
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .spheres()
                .len(),
            sphere_count,
            "a nonlethal hit must not create death outputs"
        );
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .events()
                .iter()
                .filter(|event| matches!(event, EconomyEvent::DeathBurstSpawned {
                    parent_entity_index: SKELETON_SLOT, ..
                }))
                .count(),
            burst_count
        );

        let descriptor = &campaign.simulation().session.definition.presentation.entity_parameters
            [usize::from(MC2_SKELETON_ASSETS.descriptor)];
        let scan_period = u16::from_le_bytes([descriptor[26], descriptor[27]]);
        let attack_range = u16::from_le_bytes([descriptor[28], descriptor[29]]);
        assert_eq!(scan_period, 25);
        let mut abandoned_out_of_range_target = false;
        for _ in 0..25 {
            let phase_before = skeleton(&campaign).phase;
            assert_eq!(skeleton(&campaign).source_word_96(), player_entity_index);
            step(&mut campaign);
            assert_eq!(skeleton(&campaign).life, 500);
            if u16::from(phase_before) % scan_period == 0 {
                let target = &campaign.simulation().session.state.live.arena.entities
                    [usize::from(player_entity_index)];
                assert!(target.active && target.life >= 0 && target.control_flags & 0x400 == 0);
                assert!(
                    crate::distance_3d_wrapped(skeleton(&campaign).position, target.position)
                        >= u32::from(attack_range),
                    "the current player target is outside the source attack range"
                );
                assert_eq!(skeleton(&campaign).action, 73);
                abandoned_out_of_range_target = true;
                break;
            }
            assert_eq!(skeleton(&campaign).action, 74);
        }
        assert!(
            abandoned_out_of_range_target,
            "action 74 reaches the descriptor's attack-range check and returns to action 73"
        );

        apply_hit(&mut campaign, player_entity_index);
        let second_phase = skeleton(&campaign).phase;
        step(&mut campaign);
        assert_eq!(
            (
                skeleton(&campaign).life,
                skeleton(&campaign).action,
                skeleton(&campaign).source_upkeep_word_62(),
                skeleton(&campaign).source_upkeep_payload(),
                skeleton(&campaign).phase,
            ),
            (0, 74, 0, 500, second_phase.wrapping_add(1))
        );
        assert!(!skeleton(&campaign).drawing_disabled());

        apply_hit(&mut campaign, player_entity_index);
        let lethal_phase = skeleton(&campaign).phase;
        step(&mut campaign);
        assert_eq!(skeleton(&campaign).life, -500);
        let dying_skeleton = skeleton_page(&campaign).unwrap();
        assert_eq!(
            dying_skeleton.health,
            Some((-500, skeleton(&campaign).max_life))
        );
        assert_eq!(dying_skeleton.lifecycle, ActorLifecycle::Dying);
        assert_eq!(skeleton(&campaign).action, 76);
        assert_eq!(skeleton(&campaign).word_24(), player_entity_index);
        assert_eq!(skeleton(&campaign).word_26(), player_entity_index);
        assert_eq!(skeleton(&campaign).phase, lethal_phase.wrapping_add(1));
        assert!(!skeleton(&campaign).drawing_disabled());

        let pre_kill_phase = skeleton(&campaign).phase;
        step(&mut campaign);
        assert_eq!(skeleton(&campaign).action, 77);
        assert_eq!(skeleton(&campaign).phase, pre_kill_phase.wrapping_add(1));

        let source_rng_before_kill = skeleton(&campaign).entity_rng;
        let mut kill_phase = None;
        for _ in 0..8 {
            let phase_before = skeleton(&campaign).phase;
            step(&mut campaign);
            if skeleton(&campaign).drawing_disabled() {
                kill_phase = Some(phase_before);
                break;
            }
            assert_eq!(skeleton(&campaign).action, 77);
            assert_eq!(skeleton(&campaign).phase, phase_before.wrapping_add(1));
            assert_eq!(
                campaign
                    .simulation()
                    .session
                    .state
                    .live
                    .arena
                    .objects
                    .spheres()
                    .len(),
                sphere_count
            );
        }
        let kill_phase = kill_phase.expect("action 77 reaches its eight-phase kill cadence");
        assert_eq!(kill_phase & 7, 0);
        let hidden = skeleton(&campaign);
        assert_eq!(
            skeleton_page(&campaign).unwrap().lifecycle,
            ActorLifecycle::Hidden
        );
        assert!(
            hidden.active,
            "hide is retained for the rest of the source pass"
        );
        assert_eq!(hidden.action, 77);
        assert_eq!(hidden.phase, kill_phase.wrapping_add(1));
        assert_eq!(
            hidden.entity_rng,
            campaign_shared_families::next_source_rng16(source_rng_before_kill)
        );
        assert_eq!(hidden.source_player_entity_index(), 0);

        let economy = &campaign.simulation().session.state.live.arena.objects;
        assert_eq!(economy.spheres().len(), sphere_count + 1);
        let sphere = economy.spheres().last().expect("Skeleton mana sphere");
        assert_eq!(sphere.mana, 500);
        assert_eq!(sphere.owner_entity_index, 0);
        let bursts = economy.events().iter().filter_map(|event| match event {
            EconomyEvent::DeathBurstSpawned {
                source_entity_index, parent_entity_index, id_entity_index,
            } if *parent_entity_index == SKELETON_SLOT => Some((*source_entity_index, *id_entity_index)),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(bursts.len(), burst_count + 1);
        let (burst_slot, burst_id) = bursts[0];
        assert_eq!(burst_id, SKELETON_SLOT);
        let burst = &campaign.simulation().session.state.live.arena.entities[usize::from(burst_slot)];
        assert_eq!((burst.class, burst.model), (10, 1), "the receipt names the real source burst");

        step(&mut campaign);
        let reclaimed = skeleton(&campaign);
        assert!(skeleton_page(&campaign).is_none());
        assert!(!reclaimed.active);
        assert_eq!(reclaimed.class, 0);
        assert!(
            !campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .map_chains()
                .linked_entity_indices()
                .contains(&SKELETON_SLOT)
        );

        campaign.reset();
        assert_eq!(campaign.state_hash(), baseline_hash);
        assert_eq!(
            (skeleton(&campaign).class, skeleton(&campaign).model),
            (5, 9)
        );
        assert_eq!(skeleton(&campaign).life, 1_000);
        assert_eq!(skeleton(&campaign).action, 72);

        // The preceding production route proves one complete Skeleton death.
        // Stage the same retained hide boundary for all eleven package rows so
        // this continuation proves only the downstream frozen-census objective
        // chronology, not eleven copies of combat.
        let skeleton_slots = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .filter(|entity| entity.active && entity.class == 5 && entity.model == 9)
            .map(|entity| entity.index)
            .collect::<Vec<_>>();
        assert_eq!(skeleton_slots.len(), 11);
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .core
                .runtime
                .objectives[0]
                .stage_selectors[0],
            1
        );
        for source_slot in &skeleton_slots {
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .entities[usize::from(*source_slot)]
            .disable_drawing();
        }
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert!(skeleton_slots.iter().all(|source_slot| {
            let entity = &live.arena.entities[usize::from(*source_slot)];
            !entity.active && entity.class == 0
        }));
        assert_eq!(live.core.runtime.objectives[0].stage_selectors[0], 2);
        assert_eq!(live.core.runtime.objectives[0].text_selector, 1);
        assert!(
            !live.activation.consumed.contains(&141)
                && !live.activation.consumed.contains(&142),
            "post-pass objective completion cannot activate the next group in the completed entity pass"
        );
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                ))
        );

        // On the following ordinary source pass, the real imported
        // objective gate at slot 127 sees stage zero complete and activates
        // package group 1. That group contains exactly the two authored
        // Dragon rows 141/142; no level-specific spawn list is involved.
        const DRAGON_GATE_SLOT: u16 = 127;
        let global_rng_before_dragons = campaign.simulation().source_global_rng();
        let gate_phase_before = campaign.simulation().session.state.live.arena.entities
            [usize::from(DRAGON_GATE_SLOT)]
        .phase;
        step(&mut campaign);
        let dragon_events = campaign.simulation().dispatch_events();
        assert!(dragon_events.iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: DRAGON_GATE_SLOT,
                group: 1,
                authored_indices,
                ..
            } if authored_indices.as_ref() == [141, 142]
        )));
        let live = &campaign.simulation().session.state.live;
        assert_eq!(live.core.runtime.objectives[0].stage_selectors[1], 1);
        let gate = &live.arena.entities[usize::from(DRAGON_GATE_SLOT)];
        assert!(gate.drawing_disabled());
        assert!(
            gate.active,
            "the Dragon gate hide is retained through its epilogue"
        );
        assert_eq!(gate.phase, gate_phase_before.wrapping_add(1));

        let mut dragons = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .filter(|source| source.model == crate::native_world::creatures::dragon::DRAGON_MODEL)
            .copied()
            .collect::<Vec<_>>();
        dragons.sort_unstable_by_key(|source| source.authored_index);
        assert_eq!(
            dragons
                .iter()
                .map(|source| source.authored_index)
                .collect::<Vec<_>>(),
            [141, 142]
        );
        assert_eq!(live.arena.objects.authored_dragons().len(), 2);
        assert_eq!(live.arena.objects.authored_dragon_parts().len(), 32);
        let global_rng_at_new_event = global_rng_before_dragons
            .wrapping_mul(9_377)
            .wrapping_add(9_439);
        let next_rng = |rng: u16| rng.wrapping_mul(9_377).wrapping_add(9_439);
        let authored_positions = [
            Position {
                x: (79_u16 << 8).wrapping_add(128),
                y: (143_u16 << 8).wrapping_add(128),
                z: 0,
            },
            Position {
                x: (141_u16 << 8).wrapping_add(128),
                y: (144_u16 << 8).wrapping_add(128),
                z: 0,
            },
        ];
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        let mut same_pass_roots = 0;
        for (dragon_index, dragon) in dragons.iter().enumerate() {
            let root_handle = live.arena.handle(dragon.source_entity_index).unwrap();
            let root_page = campaign
                .simulation()
                .creature_page_sources()
                .find(|entry| entry.identity.handle == root_handle)
                .unwrap();
            assert_eq!(root_page.identity.kind, CreatureKind::Dragon);
            assert_eq!(root_page.health, Some((dragon.life, dragon.max_life)));
            assert_eq!(root_page.parent, None);
            let constructor_phase = u8::try_from(dragon_index).expect("two Dragons");
            let initial_rng = next_rng(
                dragon
                    .source_entity_index
                    .wrapping_add(global_rng_at_new_event as u16),
            );
            let was_visited = dragon.source_entity_index > DRAGON_GATE_SLOT;
            same_pass_roots += usize::from(was_visited);
            assert_eq!(
                (
                    dragon.action,
                    dragon.minimum_speed,
                    dragon.maximum_speed,
                    dragon.actual_speed,
                    dragon.max_life,
                    dragon.life,
                    dragon.max_mana,
                    dragon.mana,
                    dragon.subspell_index,
                    dragon.particle_index,
                    dragon.source_byte_39,
                ),
                (
                    crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION,
                    80,
                    16,
                    30,
                    4_000,
                    4_000,
                    4_500,
                    crate::native_world::creatures::dragon::DRAGON_SEGMENT_MANA,
                    crate::native_world::creatures::dragon::DRAGON_SUBSPELL_INDEX,
                    40,
                    30_u8.wrapping_sub(constructor_phase % 30).wrapping_add(4),
                )
            );
            assert_eq!(
                dragon.source_byte_3e,
                constructor_phase.wrapping_add(u8::from(was_visited))
            );
            assert_eq!(
                dragon.entity_rng,
                if was_visited && constructor_phase == 0 {
                    next_rng(next_rng(initial_rng))
                } else {
                    initial_rng
                },
                "only the phase-zero Dragon consumes the two action-1 wander draws"
            );
            let mut authored_position = authored_positions[dragon_index];
            authored_position.z = live.terrain.ground_height(authored_position);
            if was_visited {
                let heading = i16::try_from(initial_rng & 0x07ff)
                    .expect("Dragon heading")
                    .wrapping_sub(1);
                let transition = crate::ground_creature_motion::step_ground_creature_motion(
                    authored_position,
                    heading,
                    heading,
                    30,
                    &live.terrain,
                    crate::ground_creature_motion::GroundCreatureMotionConfig {
                        ground_clearance: 0,
                        descent: -4,
                        turn_limit: 34,
                        terrain_mask: u32::MAX,
                        maximum_tile_slope: 30,
                        half_width: dragon.shift_rot_x,
                        half_height: dragon.shift_rot_y,
                    },
                );
                let mut expected_position = transition.position;
                expected_position.z = expected_position
                    .z
                    .wrapping_add((dragon.source_entity_index % 100) as i16);
                assert_eq!(dragon.position, expected_position);
                assert_eq!(dragon.yaw, transition.yaw);
                assert_eq!(dragon.dword_0x10, 150);
            } else {
                assert_eq!(dragon.position, authored_position);
                assert_eq!(
                    dragon.dword_0x10,
                    i32::from(dragon.source_entity_index % 100)
                );
            }
            assert_eq!(
                receipts.iter().any(|receipt| matches!(
                    receipt,
                    ScheduleReceipt::CallbackCompleted { slot, .. }
                        if *slot == dragon.source_entity_index
                )),
                was_visited
            );
            assert_eq!(
                receipts.iter().any(|receipt| matches!(
                    receipt,
                    ScheduleReceipt::EpilogueCompleted { slot, .. }
                        if *slot == dragon.source_entity_index
                )),
                was_visited
            );

            let runtime = live
                .arena
                .objects
                .authored_class5_runtime()
                .iter()
                .find(|runtime| runtime.source_entity_index == dragon.source_entity_index)
                .expect("Dragon class-5 runtime");
            let sidecar = live
                .arena
                .objects
                .authored_dragons()
                .iter()
                .find(|state| state.source_entity_index == dragon.source_entity_index)
                .expect("Dragon runtime");
            assert_eq!(
                (
                    runtime.byte_0x38,
                    runtime.xtype,
                    runtime.descriptor_index,
                    runtime.pending_damage,
                    sidecar.word_0x36,
                    sidecar.control_flags,
                    sidecar.font_type_index,
                    sidecar.render_yaw,
                    sidecar.render_pitch,
                    sidecar.render_roll,
                    sidecar.render_fov,
                ),
                (1, 3, 71, 0, 96, 8, 0, 140, 171, 171, 140)
            );
            let mut part_slot = runtime.linked_head;
            let mut previous_position = dragon.position;
            for part_index in 0..crate::native_world::creatures::dragon::DRAGON_PART_COUNT {
                let part = live
                    .arena
                    .objects
                    .authored_dragon_parts()
                    .iter()
                    .find(|part| part.source_entity_index == part_slot)
                    .expect("Dragon body chain remains complete");
                assert_eq!(part.parent_entity_index, 0);
                assert_eq!(part.entity_id, dragon.source_entity_index);
                let part_handle = live.arena.handle(part_slot).unwrap();
                let part_page = campaign
                    .simulation()
                    .creature_page_sources()
                    .find(|entry| entry.identity.handle == part_handle)
                    .unwrap();
                assert_eq!(part_page.parent, Some(root_handle));
                assert_eq!(part_page.health, None);
                assert_eq!(part.particle_index, 19 + part_index as u16);
                assert_eq!(
                    (
                        part.model,
                        part.action,
                        part.max_life,
                        part.life,
                        part.mana,
                        part.subspell_index,
                    ),
                    (
                        0,
                        232,
                        4_000,
                        4_000,
                        if part_index == 0 {
                            crate::native_world::creatures::dragon::DRAGON_INITIAL_MANA
                        } else {
                            crate::native_world::creatures::dragon::DRAGON_SEGMENT_MANA
                        },
                        crate::native_world::creatures::dragon::DRAGON_SUBSPELL_INDEX,
                    )
                );
                assert_eq!(
                    (
                        part.source_byte_39,
                        part.pending_word_0x62,
                        part.pending_damage,
                        part.word_0x26,
                    ),
                    (dragon.source_byte_39, 0, 0, 0),
                    "NewEvent's raw Dragon copy starts with an empty segment mailbox"
                );
                assert_eq!(
                    part.source_byte_3e,
                    u8::try_from(part_index)
                        .expect("Dragon part index")
                        .wrapping_add(u8::from(part.source_entity_index > DRAGON_GATE_SLOT))
                );
                if part.source_entity_index > DRAGON_GATE_SLOT {
                    let (expected_yaw, expected_pitch) =
                        crate::combat::projectile::projectile_guidance_angles(
                            authored_position,
                            previous_position,
                        );
                    let mut expected_position = previous_position;
                    crate::move_entity(
                        &mut expected_position,
                        expected_yaw,
                        expected_pitch,
                        part.word_0x36.wrapping_neg(),
                    );
                    assert_eq!(
                        (part.position, part.yaw, part.pitch),
                        (expected_position, expected_yaw, expected_pitch),
                        "an ahead-of-cursor action-232 row follows its predecessor in the birth pass"
                    );
                } else {
                    assert_eq!(part.position, authored_position);
                }
                assert_eq!(
                    receipts.iter().any(|receipt| matches!(
                        receipt,
                        ScheduleReceipt::CallbackCompleted { slot, .. }
                            if *slot == part.source_entity_index
                    )),
                    part.source_entity_index > DRAGON_GATE_SLOT
                );
                previous_position = part.position;
                part_slot = part.next_entity_index;
            }
            assert_eq!(part_slot, 0);
        }
        assert!(
            same_pass_roots > 0,
            "the real allocator must leave at least one Dragon ahead of slot 127 so action 1 runs in the birth pass"
        );

        // The following ordinary pass reclaims the hidden objective gate and
        // visits every lower-slot Dragon/part that the fixed ascending cursor
        // could not reach in the birth pass.
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert!(!live.arena.entities[usize::from(DRAGON_GATE_SLOT)].active);
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        for source_slot in live
            .arena
            .objects
            .authored_class5()
            .iter()
            .filter(|source| source.model == crate::native_world::creatures::dragon::DRAGON_MODEL)
            .map(|source| source.source_entity_index)
            .chain(
                live.arena
                    .objects
                    .authored_dragon_parts()
                    .iter()
                    .map(|part| part.source_entity_index),
            )
        {
            assert!(receipts.iter().any(|receipt| matches!(
                receipt,
                ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == source_slot
            )));
            assert!(receipts.iter().any(|receipt| matches!(
                receipt,
                ScheduleReceipt::EpilogueCompleted { slot, .. } if *slot == source_slot
            )));
        }

        // Drive one real body row through the shared class-10 damage adapter.
        // The root is numerically earlier, so it cannot observe the segment's
        // lower life until the following UpdateEntities pass.
        let damaged_dragon_slot = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| {
                source.model == crate::native_world::creatures::dragon::DRAGON_MODEL
                    && source.action == crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION
            })
            .expect("a real Dragon is available for body damage")
            .source_entity_index;
        let mut damaged_part_slot = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5_runtime()
            .iter()
            .find(|runtime| runtime.source_entity_index == damaged_dragon_slot)
            .expect("damaged Dragon runtime")
            .linked_head;
        for _ in 0..8 {
            damaged_part_slot = campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .authored_dragon_parts()
                .iter()
                .find(|part| part.source_entity_index == damaged_part_slot)
                .expect("middle Dragon segment predecessor")
                .next_entity_index;
        }
        assert_ne!(damaged_part_slot, 0, "the Dragon has sixteen body rows");
        assert!(
            damaged_dragon_slot < damaged_part_slot,
            "the constructor's first body row follows its earlier root in the numeric arena"
        );
        let mut isolated_part_position = Position {
            x: 8_u16 << 8,
            y: 8_u16 << 8,
            z: 0,
        };
        isolated_part_position.z = campaign
            .simulation()
            .session
            .state
            .live
            .terrain
            .ground_height(isolated_part_position);
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .stage_authored_dragon_part_position_for_test(
                    damaged_part_slot,
                    isolated_part_position,
                )
        );
        let damaged_root_position = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("damaged Dragon root")
            .position;
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .stage_authored_dragon_attack_prerequisite_for_test(
                    damaged_dragon_slot,
                    damaged_root_position,
                    1,
                )
        );
        let death_spheres_before_damage = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .spheres()
            .len();
        let death_bursts_before_damage = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .death_bursts()
            .len();
        campaign
            .simulation_mut()
            .apply_class10_model0_damage(economy::damage::Class10Model0Step {
                live: true,
                first_impact: true,
                damage_pulse: true,
                owner_entity_index: player_entity_index,
                payload: FIREBALL_DAMAGE,
                position: isolated_part_position,
            });
        let queued_part = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == damaged_part_slot)
            .expect("the isolated body row receives the impact mailbox");
        assert_eq!(
            (
                queued_part.life,
                queued_part.pending_word_0x62,
                queued_part.pending_damage,
                queued_part.word_0x26,
            ),
            (4_000, player_entity_index, 500, 0)
        );
        let queued_root = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("the earlier root does not receive the isolated impact");
        assert_eq!(
            (queued_root.life, queued_root.pending_word_0x62),
            (4_000, 0)
        );

        let root_phase_before_part_hit = queued_root.source_byte_3e;
        let part_phase_before_hit = queued_part.source_byte_3e;
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let root_after_part_hit = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("Dragon root remains live before child propagation");
        let part_after_hit = live
            .arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == damaged_part_slot)
            .expect("damaged body row remains live");
        assert_eq!(
            (
                root_after_part_hit.life,
                root_after_part_hit.action,
                root_after_part_hit.source_byte_3e,
                part_after_hit.life,
                part_after_hit.pending_word_0x62,
                part_after_hit.pending_damage,
                part_after_hit.word_0x26,
                part_after_hit.source_byte_3e,
            ),
            (
                4_000,
                crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION,
                root_phase_before_part_hit.wrapping_add(1),
                3_500,
                0,
                0,
                player_entity_index,
                part_phase_before_hit.wrapping_add(1),
            ),
            "the earlier root visits before the later body row consumes its mailbox"
        );

        let root_phase_before_propagation = root_after_part_hit.source_byte_3e;
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let propagated_root = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("damaged Dragon root remains live");
        assert_eq!(
            (
                propagated_root.life,
                propagated_root.action,
                propagated_root.word_0x26,
                propagated_root.word_0x96_150,
                propagated_root.source_byte_3e,
            ),
            (
                3_500,
                crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION,
                player_entity_index,
                player_entity_index,
                root_phase_before_propagation.wrapping_add(1),
            ),
            "the following root visit copies the first lower-life segment and attacker"
        );
        assert_eq!(
            (
                live.arena.objects.spheres().len(),
                live.arena.objects.death_bursts().len(),
            ),
            (death_spheres_before_damage, death_bursts_before_damage),
            "a nonlethal body hit has no Dragon death outputs"
        );

        // Continue that same real Dragon through its lethal body hit. The
        // impact mailbox remains private to the segment until its later
        // numeric visit; the earlier root observes the lower child life on
        // the following pass, then PreKill changes the entire linked body to
        // action 5 before any later body slot is visited.
        let mut damaged_body_slots = Vec::new();
        let mut body_slot = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5_runtime()
            .iter()
            .find(|runtime| runtime.source_entity_index == damaged_dragon_slot)
            .expect("lethal Dragon runtime")
            .linked_head;
        while body_slot != 0 {
            damaged_body_slots.push(body_slot);
            body_slot = campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .authored_dragon_parts()
                .iter()
                .find(|part| part.source_entity_index == body_slot)
                .expect("lethal Dragon body chain")
                .next_entity_index;
        }
        assert_eq!(
            damaged_body_slots.len(),
            crate::native_world::creatures::dragon::DRAGON_PART_COUNT
        );
        let kill_census_before = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_bee_kill_census(player_entity_index);
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .stage_authored_dragon_part_position_for_test(
                    damaged_part_slot,
                    isolated_part_position,
                )
        );
        let lethal_part_position = isolated_part_position;
        campaign
            .simulation_mut()
            .apply_class10_model0_damage(economy::damage::Class10Model0Step {
                live: true,
                first_impact: true,
                damage_pulse: true,
                owner_entity_index: player_entity_index,
                payload: u16::try_from(crate::native_world::creatures::dragon::DRAGON_LIFE)
                    .expect("Dragon life fits the source payload"),
                position: lethal_part_position,
            });
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let root_before_lethal_propagation = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("Dragon root precedes the lethal segment");
        let lethal_part = live
            .arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == damaged_part_slot)
            .expect("lethal segment remains allocated");
        assert_eq!(
            (
                root_before_lethal_propagation.life,
                root_before_lethal_propagation.action,
                lethal_part.life,
                lethal_part.word_0x26,
            ),
            (
                3_500,
                crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION,
                -500,
                player_entity_index,
            ),
            "the root cannot consume a later segment's lethal mailbox in the same pass"
        );

        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let pre_kill_root = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("lethal Dragon reaches PreKill");
        assert_eq!(
            (
                pre_kill_root.life,
                pre_kill_root.action,
                pre_kill_root.word_0x24,
            ),
            (
                -500,
                crate::native_world::creatures::dragon::DRAGON_PRE_KILL_ACTION,
                player_entity_index,
            )
        );
        let immediate_body_death = live
            .arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.entity_id == damaged_dragon_slot && part.source_byte_3e & 7 == 0)
            .copied()
            .expect("the sixteen Dragon phases include an immediate action-5 cadence");
        let immediate_body_handle = live.arena.handle(immediate_body_death.source_entity_index)
            .expect("the real body generation is live before its kill visit");
        let dying_root_handle = live.arena.handle(damaged_dragon_slot)
            .expect("the real Dragon root generation is live before pre-kill");
        let root_phase_before_pre_kill = pre_kill_root.source_byte_3e;
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let dying_root = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("Dragon root remains allocated through the PreKill epilogue");
        let immediate_body_after = live
            .arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == immediate_body_death.source_entity_index)
            .expect("hidden body row remains allocated through its kill epilogue");
        assert_eq!(
            (
                dying_root.action,
                dying_root.active,
                dying_root.source_byte_3e,
                immediate_body_after.action,
                immediate_body_after.active,
                immediate_body_after.drawing_enabled,
                immediate_body_after.source_byte_3e,
            ),
            (
                crate::native_world::creatures::dragon::DRAGON_KILL_ACTION,
                true,
                root_phase_before_pre_kill.wrapping_add(1),
                crate::native_world::creatures::dragon::DRAGON_KILL_ACTION,
                true,
                false,
                immediate_body_death.source_byte_3e.wrapping_add(1),
            ),
            "PreKill changes the linked body before its later numeric action-5 visit"
        );
        assert!(live.arena.resolve(immediate_body_handle).is_some(),
            "the hidden body stays allocated through its same-pass epilogue");
        let hidden_body_page = campaign.simulation().creature_page_sources()
            .find(|entry| entry.identity.handle == immediate_body_handle).unwrap();
        assert_eq!(hidden_body_page.lifecycle, ActorLifecycle::Hidden);
        assert_eq!(hidden_body_page.parent, Some(dying_root_handle));
        assert_eq!(hidden_body_page.health, None);
        assert_eq!(
            live.arena
                .objects
                .authored_bee_kill_census(player_entity_index),
            kill_census_before.wrapping_add(1),
            "only the Dragon root's PreKill callback credits the real player"
        );
        assert!(live.arena.objects.events().iter().any(|event| matches!(
            event,
            EconomyEvent::ManaSphereSpawned {
                source_entity_index,
                mana,
                ..
            } if *source_entity_index == immediate_body_death.source_entity_index
                && *mana == immediate_body_death.mana
        )));
        assert!(live.arena.objects.events().iter().any(|event| matches!(
            event,
            EconomyEvent::DeathBurstSpawned {
                parent_entity_index,
                id_entity_index,
                ..
            } if *parent_entity_index == immediate_body_death.source_entity_index
                && *id_entity_index == damaged_dragon_slot
        )));

        let root_phase_at_kill_wait = dying_root.source_byte_3e;
        let callbacks_before_root_kill =
            usize::from(8_u8.wrapping_sub(root_phase_at_kill_wait & 7) & 7);
        for _ in 0..callbacks_before_root_kill {
            step(&mut campaign);
            let root = campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == damaged_dragon_slot)
                .expect("Dragon waits live for its action-5 cadence");
            assert!(root.active && root.action == crate::native_world::creatures::dragon::DRAGON_KILL_ACTION);
        }
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let hidden_root = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == damaged_dragon_slot)
            .expect("hidden Dragon root remains allocated through its kill epilogue");
        assert!(hidden_root.active && !hidden_root.drawing_enabled);
        assert!(live.arena.resolve(dying_root_handle).is_some(),
            "the hidden root stays allocated through its same-pass epilogue");
        assert!(live.arena.resolve(immediate_body_handle).is_none(),
            "the previous hidden body generation is reclaimed at the next boundary");
        assert!(campaign.simulation().creature_page_sources()
            .all(|entry| entry.identity.handle != immediate_body_handle));
        let hidden_root_page = campaign.simulation().creature_page_sources()
            .find(|entry| entry.identity.handle == dying_root_handle).unwrap();
        assert_eq!(hidden_root_page.lifecycle, ActorLifecycle::Hidden);
        assert!(live.arena.objects.events().iter().any(|event| matches!(
            event,
            EconomyEvent::ManaSphereSpawned {
                source_entity_index,
                mana,
                ..
            } if *source_entity_index == damaged_dragon_slot
                && *mana == crate::native_world::creatures::dragon::DRAGON_SEGMENT_MANA
        )));
        assert!(live.arena.objects.events().iter().any(|event| matches!(
            event,
            EconomyEvent::DeathBurstSpawned {
                parent_entity_index,
                id_entity_index,
                ..
            } if *parent_entity_index == damaged_dragon_slot
                && *id_entity_index == damaged_dragon_slot
        )));

        // Every body row owns an independent action-5 cadence. Within eight
        // further ordinary visits all sixteen rows have converted their own
        // mana and the following prologues reclaim the hidden root/body slots.
        for _ in 0..9 {
            let live = &campaign.simulation().session.state.live;
            let root_present = live
                .arena
                .objects
                .authored_class5()
                .iter()
                .any(|source| source.source_entity_index == damaged_dragon_slot);
            let body_present = live
                .arena
                .objects
                .authored_dragon_parts()
                .iter()
                .any(|part| part.entity_id == damaged_dragon_slot);
            if !root_present && !body_present {
                break;
            }
            step(&mut campaign);
        }
        let live = &campaign.simulation().session.state.live;
        assert!(live.arena.resolve(dying_root_handle).is_none(),
            "the hidden root generation is reclaimed at a following boundary");
        assert!(campaign.simulation().creature_page_sources().all(|entry| {
            entry.identity.handle != dying_root_handle && entry.parent != Some(dying_root_handle)
        }));
        assert!(
            live.arena
                .objects
                .authored_class5()
                .iter()
                .all(|source| source.source_entity_index != damaged_dragon_slot)
        );
        assert!(
            live.arena
                .objects
                .authored_dragon_parts()
                .iter()
                .all(|part| part.entity_id != damaged_dragon_slot)
        );
        let mut expected_death_sources = damaged_body_slots;
        expected_death_sources.push(damaged_dragon_slot);
        for source_slot in expected_death_sources {
            assert_eq!(
                live.arena
                    .objects
                    .events()
                    .iter()
                    .filter(|event| matches!(
                        event,
                        EconomyEvent::ManaSphereSpawned {
                            source_entity_index,
                            ..
                        } if *source_entity_index == source_slot
                    ))
                    .count(),
                1,
                "each Dragon root/body row converts its own mana exactly once"
            );
            assert_eq!(
                live.arena
                    .objects
                    .events()
                    .iter()
                    .filter(|event| matches!(
                        event,
                        EconomyEvent::DeathBurstSpawned {
                            parent_entity_index,
                            ..
                        } if *parent_entity_index == source_slot
                    ))
                    .count(),
                1,
                "each Dragon root/body row creates one death burst"
            );
        }

        // Continue one of those real package Dragons through its next
        // package-reached callbacks. Geometry and cadence are staged only to
        // avoid turning this focused behavior proof into a long flight route;
        // target selection, dispatch, NewEvent allocation, feedback, audio,
        // and the projectile scheduler remain the ordinary production path.
        let dragon_slot = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| {
                source.model == crate::native_world::creatures::dragon::DRAGON_MODEL
                    && source.action == crate::native_world::creatures::dragon::DRAGON_ROAM_ACTION
            })
            .expect("a real group-1 Dragon remains in ordinary roam")
            .source_entity_index;
        let dragon_before_target = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == dragon_slot)
            .copied()
            .expect("selected Dragon root");
        let terrain = &campaign.simulation().session.state.live.terrain;
        let target_transition = crate::ground_creature_motion::step_ground_creature_motion(
            dragon_before_target.position,
            dragon_before_target.yaw,
            dragon_before_target.roll,
            dragon_before_target.actual_speed,
            terrain,
            crate::ground_creature_motion::GroundCreatureMotionConfig {
                ground_clearance: 0,
                descent: -4,
                turn_limit: 34,
                terrain_mask: u32::MAX,
                maximum_tile_slope: 30,
                half_width: dragon_before_target.shift_rot_x,
                half_height: dragon_before_target.shift_rot_y,
            },
        );
        let mut target_position = target_transition.position;
        crate::move_entity(&mut target_position, target_transition.yaw, 0, 512);
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .stage_authored_dragon_attack_prerequisite_for_test(
                    dragon_slot,
                    dragon_before_target.position,
                    30,
                )
        );
        campaign
            .simulation_mut()
            .set_entity_position(player_entity_index, target_position)
            .expect("stage the real player in the real Dragon view cone");
        let projectile_count_before = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .fireball_projectiles()
            .len();
        let journal_before_target = campaign.simulation().effect_journal().records().len();
        step(&mut campaign);
        let targeted = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == dragon_slot)
            .copied()
            .expect("targeting Dragon remains live");
        assert_eq!(
            (
                targeted.action,
                targeted.word_0x96_150,
                targeted.source_byte_3e,
            ),
            (
                crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION,
                player_entity_index,
                31,
            )
        );
        assert_eq!(
            targeted.entity_rng,
            campaign_shared_families::next_source_rng16(
                campaign_shared_families::next_source_rng16(dragon_before_target.entity_rng)
            )
        );
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .fireball_projectiles()
                .len(),
            projectile_count_before,
            "action 1 only selects action 2; it does not recursively fire"
        );
        assert!(
            campaign.simulation().effect_journal().records()[journal_before_target..]
                .iter()
                .all(|record| !matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::DragonFireball,
                        ..
                    })
                ))
        );

        let dragon_before_fire = targeted;
        let terrain = &campaign.simulation().session.state.live.terrain;
        let fire_transition = crate::ground_creature_motion::step_ground_creature_motion(
            dragon_before_fire.position,
            dragon_before_fire.yaw,
            dragon_before_fire.roll,
            dragon_before_fire.actual_speed,
            terrain,
            crate::ground_creature_motion::GroundCreatureMotionConfig {
                ground_clearance: 0,
                descent: -4,
                turn_limit: 34,
                terrain_mask: u32::MAX,
                maximum_tile_slope: 30,
                half_width: dragon_before_fire.shift_rot_x,
                half_height: dragon_before_fire.shift_rot_y,
            },
        );
        let mut fire_target_position = fire_transition.position;
        crate::move_entity(&mut fire_target_position, fire_transition.yaw, 0, 2_048);
        let mut expected_launch_position = fire_transition.position;
        expected_launch_position.z = expected_launch_position.z.wrapping_add(140);
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .stage_authored_dragon_attack_prerequisite_for_test(
                    dragon_slot,
                    dragon_before_fire.position,
                    60,
                )
        );
        campaign
            .simulation_mut()
            .set_entity_position(player_entity_index, fire_target_position)
            .expect("stage the real target inside the Dragon fire range");
        let journal_before_fire = campaign.simulation().effect_journal().records().len();
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert!(player_entity_index < dragon_slot, "player source visit precedes Dragon fire");
        let source_target_position = live.core.state.position;
        let (expected_yaw, expected_pitch) = crate::combat::projectile::projectile_guidance_angles(
            fire_transition.position,
            source_target_position,
        );
        let fired = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == dragon_slot)
            .expect("firing Dragon remains live");
        assert_eq!(
            (fired.action, fired.word_0x96_150, fired.source_byte_3e,),
            (
                crate::native_world::creatures::dragon::DRAGON_ATTACK_ACTION,
                player_entity_index,
                61,
            )
        );
        let projectile = live
            .arena
            .objects
            .fireball_projectiles()
            .iter()
            .find(|projectile| {
                projectile.origin == FireballProjectileOrigin::Dragon
                    && projectile.owner_entity_index == dragon_slot
            })
            .expect("Dragon action 2 allocates the shared class-9 fireball");
        let projectile_visited = projectile.source_entity_index > dragon_slot;
        let mut expected_projectile_position = expected_launch_position;
        let mut expected_projectile_pitch = expected_pitch;
        if projectile_visited {
            // sub_1CC20 aims at the actor's position; the later sub_65820
            // visit guides toward the current actor's collision centre.
            let guidance_target = Position {
                z: source_target_position.z.wrapping_add(
                    live.arena.entities[usize::from(player_entity_index)].array_yaw(),
                ),
                ..source_target_position
            };
            let (_, desired_pitch) = crate::combat::projectile::projectile_guidance_angles(
                expected_launch_position,
                guidance_target,
            );
            expected_projectile_pitch = expected_projectile_pitch.wrapping_add(crate::turn_toward(
                expected_projectile_pitch,
                desired_pitch,
                22,
            )) & 0x07ff;
            crate::move_entity(
                &mut expected_projectile_position,
                expected_yaw,
                expected_projectile_pitch,
                crate::spells::fireball::FIREBALL_SPEED,
            );
        }
        assert_eq!(
            (
                projectile.source_class,
                projectile.source_model,
                projectile.action,
                projectile.payload,
                projectile.target_source_entity_index,
                projectile.position,
                projectile.yaw,
                projectile.pitch,
                projectile.acquisition_attempted,
            ),
            (
                9,
                0,
                0,
                500,
                player_entity_index,
                expected_projectile_position,
                expected_yaw,
                expected_projectile_pitch,
                // sub_1CC20 already bound word96; guided acquisition is not
                // attempted for that preselected source address.
                false,
            ),
            "Dragon source before={dragon_before_fire:?}, predicted_motion={fire_transition:?}, \
             target_before={fire_target_position:?}, target_after={:?}, source_after={fired:?}, \
             projectile_visited={projectile_visited}, projectile={projectile:?}",
            live.core.state.position,
        );
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        assert_eq!(
            receipts.iter().any(|receipt| matches!(
                receipt,
                ScheduleReceipt::CallbackCompleted { slot, .. }
                    if *slot == projectile.source_entity_index
            )),
            projectile_visited
        );
        assert_eq!(
            i16::from_le_bytes([
                live.arena.entities[usize::from(player_entity_index)].record[58],
                live.arena.entities[usize::from(player_entity_index)].record[59],
            ]),
            100,
            "sub_1CC20 applies target feedback only after allocation succeeds"
        );
        let launch_sounds = campaign.simulation().effect_journal().records()[journal_before_fire..]
            .iter()
            .filter(|record| {
                matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::DragonFireball,
                        entity_index,
                        player_index: -1,
                        sound_id: 8,
                    }) if entity_index == dragon_slot
                )
            })
            .count();
        assert_eq!(launch_sounds, 1);
        assert_eq!(
            crate::SOURCE_AUDIO_CALL_BINDINGS
                .iter()
                .find(|(tag, _)| *tag == SourceAudioCallTag::DragonAction02Fireball)
                .map(|(_, hash)| *hash),
            Some("328391c4a0c9cdb021d471d00d68353a68074f1301c07fe1aa3bd6c47991aa8d")
        );

        // The preceding route proves the complete death and source-boundary
        // reclaim of one real Dragon. Stage only that already-proven terminal
        // hide on the one remaining package Dragon so this continuation owns
        // the downstream semantic objective, objective gate, authored group,
        // and terrain-strip command lifecycle—not a duplicate combat proof.
        let remaining_dragons = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class5()
            .iter()
            .filter(|source| source.model == crate::native_world::creatures::dragon::DRAGON_MODEL)
            .map(|source| source.source_entity_index)
            .collect::<Vec<_>>();
        assert_eq!(remaining_dragons, [dragon_slot]);
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .core
                .runtime
                .objectives[0]
                .stage_selectors[1],
            1
        );
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .stage_authored_dragon_terminal_hide_for_test(dragon_slot)
        );
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert!(live.arena.objects.authored_dragons().is_empty());
        assert!(live.arena.objects.authored_dragon_parts().is_empty());
        assert_eq!(live.core.runtime.objectives[0].stage_selectors[1], 2);
        assert_eq!(live.core.runtime.objectives[0].text_selector, 2);
        assert!(
            live.arena
                .objects
                .terrain_strip_close_triggers()
                .is_empty()
        );
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 2, .. }
                ))
        );

        // The Dragon-extinction selector belongs to the package's real group-5
        // gate. On the following numeric pass it constructs exactly the eleven
        // Goats and eighteen Archers authored for Level 3. The Goat rows reuse
        // the one shared Goat behavior family; their generic class-5 records
        // remain the NewEvent/map/hash projection.
        const GROUP5_GATE_SLOT: u16 = 218;
        const TERRAIN_GATE_SLOT: u16 = 128;
        const TERRAIN_CONTROLLER_SLOT: u16 = 94;
        let group5_gate_phase_before = campaign.simulation().session.state.live.arena.entities
            [usize::from(GROUP5_GATE_SLOT)]
        .phase;
        step(&mut campaign);
        let events = campaign.simulation().dispatch_events();
        assert!(events.iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: GROUP5_GATE_SLOT,
                group: 5,
                authored_indices,
                ..
            } if authored_indices.as_ref() == (166_u16..=194).collect::<Vec<_>>().as_slice()
        )));
        assert!(events.iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated { group: 2, .. }
        )));
        let live = &campaign.simulation().session.state.live;
        let group5_gate = &live.arena.entities[usize::from(GROUP5_GATE_SLOT)];
        assert!(group5_gate.active && group5_gate.drawing_disabled());
        assert_eq!(group5_gate.phase, group5_gate_phase_before.wrapping_add(1));
        let goat_roots = live
            .arena
            .objects
            .authored_class5()
            .iter()
            .filter(|source| source.model == crate::goat::GOAT_MODEL)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(
            goat_roots
                .iter()
                .map(|source| source.authored_index)
                .collect::<Vec<_>>(),
            (166_u16..=176).collect::<Vec<_>>()
        );
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        for (constructor_phase, source) in goat_roots.iter().enumerate() {
            let goat = live
                .goats
                .goats()
                .iter()
                .find(|goat| goat.entity_index == source.source_entity_index)
                .expect("every authored Goat root has one behavior carrier");
            let visited = source.source_entity_index > GROUP5_GATE_SLOT;
            assert_eq!(
                receipts.iter().any(|receipt| matches!(
                    receipt,
                    ScheduleReceipt::CallbackCompleted { slot, .. }
                        if *slot == source.source_entity_index
                )),
                visited
            );
            assert_eq!(
                (
                    goat.source_id,
                    goat.action,
                    goat.max_life,
                    goat.life,
                    goat.mana,
                    goat.minimum_speed,
                    goat.maximum_speed,
                    goat.actual_speed,
                    goat.render_parameter_index,
                ),
                (
                    source.source_entity_index,
                    crate::goat::GOAT_CONSTRUCTOR_ACTION,
                    crate::goat::GOAT_CONSTRUCTOR_LIFE,
                    crate::goat::GOAT_CONSTRUCTOR_LIFE,
                    crate::goat::GOAT_CONSTRUCTOR_MANA,
                    crate::goat::GOAT_CONSTRUCTOR_MINIMUM_SPEED,
                    crate::goat::GOAT_CONSTRUCTOR_MAXIMUM_SPEED,
                    crate::goat::GOAT_CONSTRUCTOR_MAXIMUM_SPEED,
                    crate::goat::GOAT_RENDER_PARAMETER_INDEX,
                )
            );
            assert_eq!(
                (
                    goat.collision_half_width,
                    goat.collision_half_depth,
                    goat.collision_vertical_offset,
                    goat.collision_half_height,
                    goat.control_flags,
                    goat.phase,
                ),
                (
                    crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
                    crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
                    crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
                    crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
                    8_u32,
                    u8::try_from(constructor_phase)
                        .expect("eleven Goat phases fit u8")
                        .wrapping_add(u8::from(visited)),
                )
            );
            assert_eq!(
                (
                    source.entity_rng,
                    source.action,
                    source.source_byte_3e,
                    source.source_byte_39,
                    source.position,
                    source.active,
                    source.drawing_enabled,
                ),
                (
                    goat.rng,
                    goat.action,
                    goat.phase,
                    goat.proximity_countdown.cast_unsigned(),
                    goat.position,
                    true,
                    true,
                )
            );
        }
        assert_eq!(live.core.runtime.objectives[0].stage_selectors[2], 1);

        // The package's stage-2 Castle-mana selector is serviced post-pass.
        // Group 5 does not itself satisfy that objective, and its authored
        // model-32 gate (row 145) must remain inert until the objective phase
        // observes the real Castle and secured-mana carriers. Castle building
        // and mana collection are not under test here: stage only those two
        // upstream prerequisites, then leave objective timing, the imported
        // model-32 gate's dispatch, group construction, and cleanup to the
        // ordinary scheduler.
        let terrain_gate = &live.arena.entities[usize::from(TERRAIN_GATE_SLOT)];
        assert_eq!(
            (
                terrain_gate.class,
                terrain_gate.model,
                terrain_gate.action,
                terrain_gate.source_id,
                terrain_gate.level_gate,
            ),
            (11, 32, 32, 2, 2)
        );
        let terrain_gate_phase = terrain_gate.phase;
        let controller_position = campaign.simulation().session.state.live.arena.entities
            [usize::from(TERRAIN_CONTROLLER_SLOT)]
        .position;
        let expected_trigger_position = Position {
            z: live.terrain.ground_height(controller_position),
            ..controller_position
        };
        let player_entity_index = live.core.state.entity_index;
        let player_position = live.core.state.position;
        let denominator = live.arena.objects.owner_mana_global();
        assert!(denominator > 0);
        let castle_slot = campaign
            .simulation_mut()
            .fixture_world_objects_mut()
            .build_castle(player_position, player_entity_index)
            .expect("the package arena can stage the Castle-mana prerequisite");
        assert!(
            campaign
                .simulation_mut()
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle_slot, denominator)
        );
        let staged_economy = campaign.simulation().world_objects();
        let staged_castle = staged_economy
            .castle()
            .expect("the staged Castle remains the player Castle authority");
        assert_eq!(staged_economy.player_castle_entity_index(), castle_slot);
        assert_eq!(staged_castle.owner_entity_index, player_entity_index);
        assert!(
            100_i32
                * staged_economy
                    .owner_mana_aggregate(player_entity_index)
                    .saturating_add(staged_castle.mana)
                / staged_economy.owner_mana_global()
                >= 30
        );

        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        let post_objective_economy = &live.arena.objects;
        let post_objective_castle = post_objective_economy
            .castle()
            .expect("the player Castle remains live through objective service");
        let post_objective_percent = 100_i32
            * post_objective_economy
                .owner_mana_aggregate(player_entity_index)
                .saturating_add(post_objective_castle.mana)
            / post_objective_economy.owner_mana_global();
        assert_eq!(
            live.core.runtime.objectives[0].stage_selectors[2], 2,
            "post-pass Castle-mana percent is {post_objective_percent}"
        );
        let terrain_gate = &live.arena.entities[usize::from(TERRAIN_GATE_SLOT)];
        assert!(terrain_gate.active && !terrain_gate.drawing_disabled());
        assert_eq!(terrain_gate.phase, terrain_gate_phase.wrapping_add(1));
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 2, .. }
                ))
        );

        // Objective completion happens after numeric callbacks, so row 145
        // sees the completed selector and constructs the model-63 command only
        // on this following source pass.
        step(&mut campaign);
        let events = campaign.simulation().dispatch_events();
        assert!(
            events.iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot,
                    group: 2,
                    authored_indices,
                    ..
                } if *source_slot == TERRAIN_GATE_SLOT
                    && authored_indices.as_ref() == [146]
            )),
            "the following numeric pass must expose real group-2 activation: {events:?}"
        );
        let live = &campaign.simulation().session.state.live;
        let hidden_terrain_gate = &live.arena.entities[usize::from(TERRAIN_GATE_SLOT)];
        assert!(hidden_terrain_gate.active && hidden_terrain_gate.drawing_disabled());
        assert_eq!(
            hidden_terrain_gate.phase,
            terrain_gate_phase.wrapping_add(2)
        );
        let trigger = *live
            .arena
            .objects
            .terrain_strip_close_triggers()
            .iter()
            .find(|source| source.authored_index == 146)
            .expect("group 2 constructs authored terrain-strip row 146");
        let trigger_visited = trigger.source_entity_index > TERRAIN_GATE_SLOT;
        assert_eq!(
            (
                trigger.class,
                trigger.model,
                trigger.action,
                trigger.max_life,
                trigger.life,
                trigger.position,
                trigger.control_flags,
                trigger.drawing_enabled,
                trigger.active,
            ),
            (
                10,
                63,
                68,
                1,
                1,
                expected_trigger_position,
                if trigger_visited { 0x405 } else { 5 },
                !trigger_visited,
                !trigger_visited,
            )
        );
        assert_eq!(
            trigger.source_byte_3e,
            (trigger.source_entity_index as u8).wrapping_add(u8::from(trigger_visited))
        );
        let trigger_generation = live.arena.slot_generation(trigger.source_entity_index);
        let is_trigger_visit = |plan: &ResolvedSourcePlan| {
            plan.observed_dynamic_cursor_row().is_some_and(|row| {
                row.source_slot == trigger.source_entity_index
                    && row.generation == trigger_generation
                    && row.kind == ArenaObjectKind::TerrainStripCloseTrigger
            })
        };
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        assert_eq!(
            receipts.iter().any(|receipt| matches!(
                receipt,
                ScheduleReceipt::CallbackCompleted { slot, selector, .. }
                    if *slot == trigger.source_entity_index && is_trigger_visit(selector)
            )),
            trigger_visited
        );

        if !trigger_visited {
            step(&mut campaign);
        }
        let live = &campaign.simulation().session.state.live;
        let hidden_trigger = live
            .arena
            .objects
            .terrain_strip_close_triggers()
            .iter()
            .find(|source| source.source_entity_index == trigger.source_entity_index)
            .expect("close command remains allocated through its epilogue");
        assert_eq!(
            (
                hidden_trigger.control_flags,
                hidden_trigger.drawing_enabled,
                hidden_trigger.active,
                hidden_trigger.source_byte_3e,
                live.arena.entities[usize::from(TERRAIN_CONTROLLER_SLOT)].life,
            ),
            (
                0x405,
                false,
                false,
                (trigger.source_entity_index as u8).wrapping_add(1),
                2,
            )
        );
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        assert!(receipts.iter().any(|receipt| matches!(
            receipt,
            ScheduleReceipt::CallbackCompleted { slot, selector, .. }
                if *slot == trigger.source_entity_index && is_trigger_visit(selector)
        )));
        assert!(receipts.iter().any(|receipt| matches!(
            receipt,
            ScheduleReceipt::EpilogueCompleted { slot, original, .. }
                if *slot == trigger.source_entity_index && is_trigger_visit(original)
        )));

        let terrain_before_close = campaign.terrain_hash();
        let journal_before_close = campaign.simulation().effect_journal().records().len();
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert!(
            live.arena
                .objects
                .terrain_strip_close_triggers()
                .iter()
                .all(|source| source.source_entity_index != trigger.source_entity_index)
        );
        assert!(!live.arena.entities[usize::from(TERRAIN_GATE_SLOT)].active);
        assert_ne!(campaign.terrain_hash(), terrain_before_close);
        assert!(
            campaign.simulation().effect_journal().records()[journal_before_close..]
                .iter()
                .any(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index: TERRAIN_CONTROLLER_SLOT,
                        sound_id: 47,
                        ..
                    })
                ))
        );

        campaign.reset();
        assert_eq!(campaign.state_hash(), baseline_hash);
        assert!(
            campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .authored_dragons()
                .is_empty()
        );
        assert!(
            campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .authored_dragon_parts()
                .is_empty()
        );
    }

    #[test]
    fn imported_villager_hit_and_death_feedback_reaches_nyphur_player_in_source_pass() {
        for action in [105, 108] {
            let mut session = level_two_nyphur_possession_session();
            let player = session.nyphur_common_upkeep().unwrap().source_slot;
            let slot = session.ordinary().villagers()[0].entity_index;
            assert_eq!(session.nyphur_common_upkeep().unwrap().word_0x248, 0);
            {
                let live = &mut session.session.state.live;
                let actor = live
                    .ordinary
                    .villagers
                    .villagers_mut()
                    .iter_mut()
                    .find(|row| row.entity_index == slot)
                    .unwrap();
                actor.action = action;
                actor.stage_var_1 = 0;
                actor.stage_var_2 = 0;
                actor.reset_counter = 0;
                actor.linked_entity_index = 0;
                actor.kill_credit_entity = player.cast_signed();
                if action == 105 {
                    actor.pending_attacker = player.cast_signed();
                    actor.pending_damage = 1;
                }
                actor.publish_source(&mut live.arena.entities[usize::from(slot)]);
            }
            session.step_level2_source_pass(0);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            assert!(
                session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::Villager { source_slot, effects, .. }
                    if *source_slot == slot && effects.contains(&VillagerStepEffect::TargetPlayer {
                        player_source_entity_index: player,
                    }))),
                "action {action} must produce feedback in the ordinary scheduled callback"
            );
            assert_eq!(
                session.nyphur_common_upkeep().unwrap().word_0x248,
                200,
                "action {action} feedback must reach the authoritative player carrier"
            );
        }
    }

    #[test]
    fn authored_creature_sprite_selectors_follow_live_birth_and_movement() {
        use crate::game_session::ActorLifecycle;

        let package = std::env::var_os("MC_ACTOR_ARCHER_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/level2-day-block32-campaign-v2")
            },
            PathBuf::from,
        );
        let mut campaign =
            crate::campaign::CampaignSession::open(package, CampaignSelection::LEVEL2).unwrap();
        let session = campaign.simulation_mut();
        // Invoke the real package group constructor to isolate rendering from
        // the separately failing preceding objective/switch scenario.
        session.consume_authored_group(0, 0, 20).unwrap();
        let archer = session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.active && source.model == 4)
            .copied()
            .unwrap();
        let archer_handle = session
            .source_arena()
            .handle(archer.source_entity_index)
            .unwrap();
        let archer_page = |session: &Mc2Simulation| {
            session
                .creature_page_sources()
                .find(|row| row.identity.handle == archer_handle)
        };
        let check = |session: &Mc2Simulation| {
            let before = session.campaign_state_hash();
            let live = session
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == archer.source_entity_index)
                .unwrap();
            let sprites = session.campaign_entity_presentations(0).unwrap();
            let actor = archer_page(session).expect("current Archer incarnation");
            assert_eq!(actor.identity.kind, CreatureKind::Archer);
            assert_eq!(actor.health, Some((live.life, live.max_life)));
            assert_eq!(
                (
                    actor.pose.x,
                    actor.pose.y,
                    actor.pose.z,
                    actor.pose.yaw,
                    actor.pose.pitch
                ),
                (
                    live.position.x,
                    live.position.y,
                    live.position.z,
                    live.yaw,
                    live.pitch
                )
            );
            let row = sprites
                .iter()
                .find(|row| row.entity_index == archer.source_entity_index)
                .expect("spawned archer reaches shared selector production");
            assert_eq!(
                (row.position, row.yaw, row.render_parameter_index),
                (live.position, live.yaw, live.particle_index)
            );
            assert!(
                sprites
                    .windows(2)
                    .all(|pair| pair[0].entity_index < pair[1].entity_index)
            );
            assert_eq!(session.campaign_state_hash(), before);
        };
        check(session);
        session.step_outer_turn(PlayerCommand::default(), 0);
        check(session);
        let live = session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == archer.source_entity_index)
            .unwrap();
        assert_ne!(
            live.position, archer.position,
            "ordinary source cursor advances the creature"
        );
        {
            let mut economy = session.fixture_world_objects_mut();
            let live = economy
                .authored_class5
                .iter_mut()
                .find(|source| source.source_entity_index == archer.source_entity_index)
                .unwrap();
            live.drawing_enabled = false;
            assert!(live.active, "same-pass hide precedes source-slot reclaim");
        }
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != archer.source_entity_index),
            "hidden dynamic occupant cannot resurrect its previous imported sprite"
        );
        assert_eq!(
            archer_page(session).unwrap().lifecycle,
            ActorLifecycle::Hidden
        );
        campaign.reset();
        assert!(campaign.simulation().world_objects().authored_class5().is_empty());
    }

    #[test]
    fn grounded_rival_death_keeps_campaign_hud_and_visibility_readable() {
        let package = super::super::tests::level_two_fixture_path();
        let mut session = NativeWorld::inspect_level2(package)
            .expect("qualified Level 2 package")
            .level2_reset_session()
            .expect("rival death session");
        let before = session
            .campaign_presentation_opponent(CampaignSelection::LEVEL2)
            .expect("living opponent presentation");
        assert_ne!(before.fireball_holder_index, 0);
        assert_ne!(before.possession_holder_index, 0);
        let slot = before.entity_index;
        let label = session.campaign_player_label(slot).unwrap().unwrap();
        assert_eq!(label.player_color_index, 1);
        assert_eq!(&label.name_bytes[..usize::from(label.name_len)], b"Nyphur");
        let current = &session.entities()[usize::from(slot)];
        assert_eq!((label.life, label.max_life), (current.life, current.max_life));
        let before_read = session.state_hash();
        assert_eq!(session.campaign_player_label(slot).unwrap(), Some(label));
        assert_eq!(session.state_hash(), before_read, "current labels are non-consuming observations");
        // Detached admission negatives: a familiar slot/asset cannot replace
        // the current source class/model or its actual A4 relation.
        let mut missing_a4 = session.clone();
        missing_a4.arena.entities[usize::from(slot)].special_relation = EntitySpecialRelation::None;
        assert!(missing_a4.campaign_player_label(slot).is_err());
        let mut different_model = session.clone();
        different_model.arena.entities[usize::from(slot)].model = 2;
        assert_eq!(different_model.campaign_player_label(slot).unwrap(), None);
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == slot && row.player_label == Some(label)),
            "living rival has a sprite presentation"
        );
        let row = &session.arena.entities[usize::from(slot)];
        let parameter = row.parameter_relation.expect("rival collision parameter");
        let offset = &session.session.definition.presentation.entity_parameters
            [usize::from(parameter)][12..14];
        let mut position = row.position;
        position.z = session
            .terrain
            .ground_height(position)
            .wrapping_add(i16::from_le_bytes([offset[0], offset[1]]));
        session.set_entity_position(slot, position).unwrap();
        session.arena.entities[usize::from(slot)].set_source_action(2);
        session.arena.entities[usize::from(slot)].set_source_word_2c(0);
        let lists = area_damage::capture_effect_lists(&mut session.session.state.live.arena, None);
        session.step_rival_wizard_dying_action(slot, lists.mana_chain()).unwrap();
        let after = session
            .campaign_presentation_opponent(CampaignSelection::LEVEL2)
            .expect("released opponent spells are not entity references");
        assert_ne!(after.entity_control_flags & 0x20, 0);
        assert_eq!(after.fireball_holder_index, 0);
        assert_eq!(after.possession_holder_index, 0);
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != slot),
            "the source death-hide flag removes the rival sprite"
        );
        session.day_hud().expect("HUD after rival death");
        session
            .campaign_presentation_visibility(CampaignSelection::LEVEL2)
            .expect("minimap visibility after rival death");
        session.step_rival_wizard_banished_action(slot);
        session.day_hud().expect("HUD on subsequent banished pass");
        session.arena.entities[usize::from(slot)].source_id = 0;
        assert!(
            session
                .campaign_presentation_opponent(CampaignSelection::LEVEL2)
                .is_err(),
            "live-state reading must still reject a broken player/entity relation"
        );
    }

    #[test]
    fn level24_real_creature_groups_reach_their_original_absence_objectives() {
        use crate::campaign::spec::CampaignSelection;
        use crate::{PlayerCommand, native_world::Mc2DispatchEvent};
        let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/ribbon-20261104-integration/current-owner-package/level24");
        let campaign = crate::campaign::CampaignSession::open(
            &package,
            CampaignSelection::ordinary(24).unwrap(),
        )
        .expect("unmodified Level24 retains both original absence objectives");
        for (model, group, authored, stage) in [(18_u8, 2_u16, 234_u16, 1_usize), (25, 7, 297, 4)] {
            let mut simulation = campaign.simulation().clone();
            let feature = simulation
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == authored)
                .unwrap();
            assert_eq!(
                (feature.kind, feature.subtype, feature.activation_group),
                (5, i16::from(model), group as i16)
            );
            // Progression and lethal contacts are explicit controls. Keep the
            // actual package/group, constructors, callbacks, split timers,
            // frozen census, original objective and reclaim unmodified.
            simulation
                .activate_authored_group_prerequisite_for_test(group)
                .unwrap();
            let player = simulation.state.entity_index;
            let owner = simulation
                .players()
                .iter()
                .find(|owner| owner.entity_index == player)
                .unwrap()
                .player_color_index() as usize;
            {
                let runtime = &mut simulation.session.state.live.core.runtime;
                for index in 0..runtime.objectives.len() {
                    for selector in 0..runtime.objectives[index].stage_selectors.len() {
                        runtime.set_objective_stage_selector_for(index, selector, 0);
                    }
                    runtime.set_objective_level_end_for(index, 0);
                }
                runtime.set_objective_text_selector_for(owner, stage);
                runtime.set_objective_stage_selector_for(owner, stage, 1);
            }
            simulation.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(
                simulation.runtime().objectives[owner].stage_selectors[stage],
                1,
                "the real living model{model} group must prevent absence"
            );
            assert!(
                !simulation.source_arena().rebuilt_class5_model_slots()[usize::from(model)]
                    .is_empty()
            );
            let mut struck = Vec::new();
            let mut observed = Vec::new();
            let mut completed = false;
            for _ in 0..320 {
                let targets = simulation
                    .entities()
                    .iter()
                    .filter(|row| row.active && row.class == 5 && row.model == model)
                    .map(|row| {
                        (
                            simulation.source_arena().handle(row.index).unwrap(),
                            row.life >= 0 && (row.action != 200 || row.record[74] >= 3),
                        )
                    })
                    .collect::<Vec<_>>();
                for (handle, vulnerable) in targets {
                    if !observed.contains(&handle) {
                        observed.push(handle);
                    }
                    if vulnerable && !struck.contains(&handle) {
                        crate::native_world::area_damage::contact(
                            simulation.source_arena_mut(),
                            None,
                            handle.source_slot,
                            u16::MAX,
                            player,
                        )
                        .unwrap();
                        struck.push(handle);
                    }
                }
                simulation.step_outer_turn(PlayerCommand::default(), 0);
                assert!(
                    simulation
                        .dispatch_events()
                        .iter()
                        .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "actual group{group} callback failed: {:?}",
                    simulation.dispatch_events()
                );
                completed |= simulation.runtime().objectives[owner].stage_selectors[stage] == 2;
                if completed
                    && observed
                        .iter()
                        .all(|handle| simulation.source_arena().resolve(*handle).is_none())
                {
                    break;
                }
            }
            assert!(
                completed,
                "real task{} must consume the naturally empty model{model} head",
                stage + 1
            );
            assert!(
                observed
                    .iter()
                    .all(|handle| simulation.source_arena().resolve(*handle).is_none()),
                "every observed root and split child reaches following-pass reclaim"
            );
            assert!(
                simulation.source_arena().rebuilt_class5_model_slots()[usize::from(model)]
                    .is_empty()
            );
            if model == 25 {
                assert!(
                    observed.len() >= 4,
                    "large Cymmerians must produce their actual small bodies before absence"
                );
            }
        }
    }
