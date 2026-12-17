

    #[test]
    fn campaign_backend_moves_real_level_one_dynamic_castle_pickup_through_group_one_after_reopen()
    {
        const PICKUP_RECORD: u16 = 31;
        const PRODUCER_SLOT: u16 = 48;
        const CASTLE_FAMILY: u8 = 2;
        const GROUP_ONE_ROWS: &[u16] = &[
            31, 99, 104, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 168, 169, 170, 171, 172,
            173, 174, 175,
        ];

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let castle =
            sim_definition::adapter::stable_entity_id("spell_pickup.castle.at_194_213").unwrap();
        let package_tile = TilePosition { x: 194, y: 213 };
        let authored_tile = TilePosition { x: 180, y: 180 };
        let package_entity = base.level_definition().unwrap().entity(&castle).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::SpellPickup(SpellKind::Castle)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-castle-pickup-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-castle-pickup-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            73,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();

        let change_set = ChangeSetBuilder::new(
            "campaign-castle-pickup-placement",
            &base,
            "move-level-one-castle-pickup",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(castle.clone(), package_tile, authored_tile)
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
        assert_eq!(published.revision(), 2);
        assert_eq!(
            published
                .level_definition()
                .unwrap()
                .entity(&castle)
                .unwrap()
                .position(),
            authored_tile
        );

        let move_player_outside_group_one = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.state.entity_index;
            let outside = crate::Position {
                x: 0,
                y: 0,
                z: compatibility.state.position.z,
            };
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player, outside)
                .unwrap();
        };
        let step_until_group_one = |session: &mut GameSession<Mc2CampaignBackend>| {
            for _ in 0..8 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
            assert!(
                session
                    .backend()
                    .campaign
                    .events()
                    .iter()
                    .any(|event| matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot: PRODUCER_SLOT,
                            group: 1,
                            authored_indices,
                            ..
                        } if authored_indices.as_ref() == GROUP_ONE_ROWS
                    ))
            );
        };

        move_player_outside_group_one(&mut session);
        step_until_group_one(&mut session);
        let package_pickup = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|pickup| pickup.authored_index == PICKUP_RECORD)
            .copied()
            .unwrap();
        assert_eq!(
            (
                package_pickup.position.x >> 8,
                package_pickup.position.y >> 8
            ),
            (package_tile.x, package_tile.y),
            "publication must not mutate the already-open package authority"
        );
        assert_eq!(session.identity().definition_hash, base.definition_hash());

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == PICKUP_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        assert!(compatibility.shared_spells().dynamic_pickups().is_empty());
        let authored_reset_hash = session.backend().campaign.state_hash();

        move_player_outside_group_one(&mut session);
        step_until_group_one(&mut session);
        let compatibility = session.backend().campaign.simulation();
        let authored_pickup = compatibility
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|pickup| pickup.authored_index == PICKUP_RECORD)
            .copied()
            .unwrap();
        let source_slot = authored_pickup.source_entity_index;
        assert_eq!(authored_pickup.family, CASTLE_FAMILY);
        assert_eq!(
            (
                authored_pickup.position.x >> 8,
                authored_pickup.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        let shared_pickup = compatibility
            .shared_spells()
            .dynamic_pickups()
            .iter()
            .find(|pickup| pickup.index == source_slot)
            .unwrap();
        assert_eq!(shared_pickup.position, authored_pickup.position);
        assert_eq!(shared_pickup.model, CASTLE_FAMILY);
        assert_eq!(
            compatibility.world_objects().map_chains().tile_of(source_slot),
            u16::from_le_bytes([authored_tile.x as u8, authored_tile.y as u8])
        );

        let player = compatibility.state.entity_index;
        let package_position = crate::Position {
            x: package_tile.x.wrapping_shl(8).wrapping_add(128),
            y: package_tile.y.wrapping_shl(8).wrapping_add(128),
            z: authored_pickup.position.z,
        };
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, package_position)
            .unwrap();
        for _ in 0..4 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(
            !session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::SpellAcquisition {
                        source_slot: slot,
                        family: CASTLE_FAMILY,
                        result: Some(_),
                        ..
                    } if *slot == source_slot
                )),
            "a definition-only fake would still acquire at the package position"
        );

        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, authored_pickup.position)
            .unwrap();
        for _ in 0..4 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            if session.backend().campaign.events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::SpellAcquisition {
                        source_slot: slot,
                        family: CASTLE_FAMILY,
                        result: Some(_),
                        ..
                    } if *slot == source_slot
                )
            }) {
                break;
            }
        }
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::SpellAcquisition {
                        source_slot: slot,
                        family: CASTLE_FAMILY,
                        result: Some(_),
                        ..
                    } if *slot == source_slot
                ))
        );
        assert_eq!(
            session.backend().campaign.simulation().players()[0].enabled_spell_holders
                [usize::from(CASTLE_FAMILY)],
            source_slot,
            "the ordinary acquisition callback must publish the authored pickup as the player's Castle holder"
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert!(reset.shared_spells().dynamic_pickups().is_empty());
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == PICKUP_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves the real Level 1 Castle authored-feature row
        // crosses guarded publication, explicit reopen, ordinary group-1
        // construction, map/shared-spell projection, position-sensitive
        // acquisition, and reset-template retention. The exact package census
        // makes the other four dynamic spell pickups authorable through this
        // same typed binding, but this test does not re-prove their distinct
        // package-group producers, later spell behavior, save/replay, or Unity.
    }

    #[test]
    fn campaign_backend_real_level_one_fireball_damage_reaches_typed_goat_death_sphere() {
        const GOAT_SLOT: u16 = 105;
        const FIREBALL_DAMAGE: u16 = 500;

        let root = level_one_descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            77,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let player_entity = session.backend().campaign.simulation().state.entity_index;
        let goat = session
            .backend()
            .campaign
            .simulation()
            .goats()
            .iter()
            .find(|goat| goat.entity_index == GOAT_SLOT)
            .cloned()
            .expect("nearest package Goat is reset-live");
        assert_eq!((goat.life, goat.mana), (600, 300));

        for _ in 0..2 {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .apply_fireball_impact_to_firefly_for_test(
                    goat.position,
                    player_entity,
                    FIREBALL_DAMAGE,
                );
        }
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .goats()
                .iter()
                .find(|goat| goat.entity_index == GOAT_SLOT)
                .map(|goat| (goat.pending_attacker, goat.pending_damage)),
            Some((player_entity.cast_signed(), 1_000)),
            "two ordinary Fireball impact pulses accumulate in the typed Goat mailbox"
        );

        let mut sphere_slot = None;
        for _ in 0..32 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            sphere_slot = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .events()
                .iter()
                .find_map(|event| match event {
                    crate::native_world::EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index: GOAT_SLOT,
                        mana: 300,
                        ..
                    } => u16::try_from(*sphere_id).ok(),
                    _ => None,
                });
            if sphere_slot.is_some() {
                break;
            }
        }
        assert!(
            sphere_slot.is_some(),
            "typed Goat death must feed its ordinary 300-mana model-39 producer"
        );
        let produced_slot = sphere_slot.unwrap();
        let birth_economy = session.backend().campaign.simulation().world_objects();
        let produced_generation = birth_economy.slot_generation(produced_slot);
        assert!(
            birth_economy.spheres().iter().any(|sphere| {
                sphere.source_entity_index == produced_slot
                    && sphere.id == u32::from(produced_slot)
                    && sphere.active
                    && !sphere.pending_delete
                    && sphere.mana == 300
            }),
            "the birth receipt names the live exact 300-mana source carrier"
        );
        // A birth callback refreshes owner rows after the pass's published
        // sub_60F00 census. The next ordinary source boundary publishes it.
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let published_economy = session.backend().campaign.simulation().world_objects();
        assert_eq!(
            published_economy.slot_generation(produced_slot),
            produced_generation
        );
        assert!(
            published_economy.spheres().iter().any(|sphere| {
                sphere.source_entity_index == produced_slot
                    && sphere.id == u32::from(produced_slot)
                    && sphere.active
                    && !sphere.pending_delete
                    && sphere.mana == 300
            }),
            "the publication boundary retains the original sphere occurrence"
        );

        let source_slots = session
            .backend()
            .package_campaign
            .simulation()
            .goats()
            .iter()
            .filter(|goat| goat.mana == 300)
            .map(|goat| goat.entity_index)
            .collect::<BTreeSet<_>>();
        let economy = session.backend().campaign.simulation().world_objects();
        let mut seen = BTreeSet::new();
        let mut selected_receipt = None;
        for (event_index, event) in economy.events().iter().enumerate() {
            if let crate::native_world::EconomyEvent::ManaSphereSpawned {
                sphere_id,
                source_entity_index,
                mana: 300,
            } = *event
            {
                let slot = u16::try_from(sphere_id).expect("source sphere slot");
                record_qualified_level_one_goat_birth(
                    &source_slots,
                    &mut seen,
                    event_index,
                    source_entity_index,
                    slot,
                )
                .unwrap();
                if source_entity_index == GOAT_SLOT {
                    selected_receipt = Some((event_index, source_entity_index, slot));
                }
            }
        }
        let selected_receipt = selected_receipt.expect("selected ordinary Goat birth");
        assert_eq!(selected_receipt.2, sphere_slot.unwrap());
        assert_eq!(
            economy.owner_mana_global(),
            19_577,
            "the 300-mana sphere replaces the reset Goat's counted body"
        );
        let before_negative = seen.clone();
        assert!(
            record_qualified_level_one_goat_birth(
                &source_slots,
                &mut seen,
                selected_receipt.0,
                selected_receipt.1,
                selected_receipt.2,
            )
            .is_err(),
            "a duplicate receipt cannot add another 300 mana"
        );
        assert!(
            record_qualified_level_one_goat_birth(
                &source_slots,
                &mut seen,
                economy.events().len(),
                selected_receipt.1,
                selected_receipt.2,
            )
            .is_err(),
            "a second event cannot convert the same qualified Goat twice"
        );
        assert!(!source_slots.contains(&0));
        assert!(
            record_qualified_level_one_goat_birth(
                &source_slots,
                &mut seen,
                economy.events().len(),
                0,
                selected_receipt.2,
            )
            .is_err(),
            "an unqualified producer cannot inflate the denominator"
        );
        assert_eq!(
            seen, before_negative,
            "rejected receipts leave the ledger unchanged"
        );
    }

    #[test]
    fn campaign_backend_real_level_one_public_possession_claims_house_and_exposes_owner_marker() {
        use crate::Position;
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq8-level1-collision-v5-night");
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            77,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let (house, player, color) = {
            let state = session.backend().campaign.simulation();
            let house = *state
                .ordinary()
                .houses()
                .iter()
                .find(|house| {
                    house.active
                        && house.action == 52
                        && !house.parameter.possession_blocked()
                        && house.owner_entity_index == 0
                })
                .expect("actual Level1 contains an eligible neutral live House");
            let player = state.state.entity_index;
            let color = state
                .players()
                .iter()
                .find(|row| row.entity_index == player)
                .unwrap()
                .player_color_index();
            assert!(
                state
                    .campaign_entity_presentations(0)
                    .unwrap()
                    .iter()
                    .all(|row| row.entity_index != house.entity_index),
                "the neutral House marker starts source-hidden"
            );
            (house, player, color)
        };
        // Isolate firing geometry only. Ownership, holder activation, flyer,
        // effect allocation, mailbox and action52 all use the public step.
        let position = Position {
            y: house.position.y.wrapping_add(1_024),
            z: house.position.z.wrapping_add(512),
            ..house.position
        };
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, position)
            .unwrap();
        session
            .step(
                guard(&session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.possession").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let (yaw, pitch) = {
            let state = session.backend().campaign.simulation();
            let mut launch = state.state.position;
            launch.z = launch.z.wrapping_add(state.state.entity_fov);
            let target = Position {
                z: house
                    .position
                    .z
                    .wrapping_add(house.collision_vertical_offset),
                ..house.position
            };
            crate::combat::projectile::projectile_guidance_angles(launch, target)
        };
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_level2_player_aim_for_test(yaw, pitch);
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let mut saw_flyer = false;
        let mut saw_effect = false;
        let mut saw_house_callback = false;
        for _ in 0..32 {
            let state = session.backend().campaign.simulation();
            saw_flyer |= state
                .world_objects()
                .possession_projectiles()
                .iter()
                .any(|row| row.source_id_entity_index == player);
            saw_effect |= state
                .world_objects()
                .possession_effects()
                .iter()
                .any(|row| row.source_id_entity_index == player);
            saw_house_callback |= state.dispatch_events().iter().any(|event| match event {
                Mc2DispatchEvent::House { events, .. } => events.iter().any(|event| {
                    matches!(event,
                    crate::house::HouseStepEvent::Possessed {
                        entity_index, owner_entity_index, payload: 0, .. }
                        if *entity_index == house.entity_index && *owner_entity_index == player)
                }),
                _ => false,
            });
            if state.ordinary().houses().iter().any(|row| {
                row.entity_index == house.entity_index && row.owner_entity_index == player
            }) && !state
                .world_objects()
                .possession_effects()
                .iter()
                .any(|row| row.active)
            {
                // Source model12 writes on every live callback. Its higher
                // slot may rewrite an already consumed House mailbox later
                // in the pass; assert cleanup only once that pulse expires.
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let state = session.backend().campaign.simulation();
        let owned = state
            .ordinary()
            .houses()
            .iter()
            .find(|row| row.entity_index == house.entity_index)
            .unwrap();
        assert_eq!(
            owned.owner_entity_index, player,
            "public Possession must reach the actual House callback: flyer={saw_flyer}, effect={saw_effect}, house={owned:?}"
        );
        assert!(saw_flyer && saw_effect && saw_house_callback);
        assert_eq!(
            (
                owned.pending_possession_owner,
                owned.pending_possession_payload
            ),
            (0, 0)
        );
        assert_eq!(owned.control_flags & 1, 0);
        assert_eq!(state.world_objects().source_owner(house.entity_index), player);
        let marker = state
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|row| row.entity_index == house.entity_index)
            .expect("claimed House exposes its marker");
        assert_eq!(marker.render_parameter_index, 177 + u16::from(color));
    }

    #[test]
    fn campaign_backend_real_level_one_possession_claim_feeds_stage_one_castle_carrier() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq8-level1-collision-v5-night");
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let possession_id = SemanticId::parse("spell.possession").unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            77,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();

        let player_entity = session.backend().campaign.simulation().state.entity_index;
        // The full lifecycle test proves the real waypoint -> row-99 route.
        // This bounded producer isolation starts at its separately-proven
        // package group-3 output so failures localise to death-sphere,
        // Possession, or carrier scheduling.
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(3)
            .expect("focused producer setup materializes the package Archer group");
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .owner_mana_global(),
            19_577,
            "the published census stays at reset until the next source pass"
        );
        let archer = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.authored_index == 101)
            .copied()
            .expect("package group-3 production constructs Archer row 101");
        assert!(
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .fixture_world_objects_mut()
                .stage_archer_mailbox_damage_for_test(
                    archer.source_entity_index,
                    player_entity,
                    archer.max_life.saturating_add(1),
                )
        );
        let mut target_slot = None;
        for _ in 0..16 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            target_slot = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .events()
                .iter()
                .find_map(|event| match event {
                    crate::native_world::EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        ..
                    } if *source_entity_index == archer.source_entity_index => {
                        u16::try_from(*sphere_id).ok()
                    }
                    _ => None,
                });
            if target_slot.is_some() {
                break;
            }
        }
        let target_slot = target_slot.expect("ordinary Archer kill must produce a mana sphere");
        for _ in 0..128 {
            let settled = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.source_entity_index == target_slot)
                .is_some_and(|sphere| {
                    sphere.velocity_x == 0
                        && sphere.velocity_y == 0
                        && sphere.vertical_velocity == 0
                });
            if settled {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let target_position = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .filter(|sphere| {
                sphere.active
                    && !sphere.pending_delete
                    && sphere.owner_entity_index == 0
                    && sphere.player_entity_index == 0
            })
            .expect("the real Archer death sphere starts neutral")
            .position;
        let settled_sphere = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .expect("death sphere remains installed after its bounded settle");
        assert_eq!(
            (
                settled_sphere.velocity_x,
                settled_sphere.velocity_y,
                settled_sphere.vertical_velocity,
            ),
            (0, 0, 0),
            "focused possession geometry starts from an ordinarily settled death sphere"
        );
        let compatibility = session.backend().campaign.simulation();
        let before_poll = compatibility.state_hash();
        let neutral = compatibility.campaign_entity_presentations(0).unwrap();
        let neutral = neutral
            .iter()
            .find(|row| row.entity_index == target_slot)
            .unwrap();
        assert_eq!(
            (neutral.render_parameter_index, neutral.base_tmap),
            (53, 58)
        );
        assert_eq!(neutral.position, target_position);
        assert_eq!(
            compatibility.state_hash(),
            before_poll,
            "sprite polling is observational"
        );
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player_entity, target_position)
            .unwrap();
        session
            .step(
                guard(&session),
                GameCommand {
                    select_spell: Some(possession_id),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .players()[0]
                .selected_spell_ui_index,
            1,
            "semantic Possession selection must reach source UI family one"
        );
        let (sphere_position, target_top, player_yaw, player_fov, aim_yaw_offset) = {
            let compatibility = session.backend().campaign.simulation();
            (
                compatibility
                    .world_objects()
                    .spheres()
                    .iter()
                    .find(|sphere| sphere.source_entity_index == target_slot)
                    .expect("death sphere remains live after semantic selection")
                    .position,
                compatibility
                    .possession_guidance_target_top_for_test(target_slot)
                    .expect("death sphere has an exact source guidance top"),
                compatibility.state.yaw,
                compatibility.state.entity_fov,
                compatibility
                    .shared_spells()
                    .beyond_sight_auxiliary()
                    .next_entity,
            )
        };
        let mut target_position = sphere_position;
        crate::move_entity(
            &mut target_position,
            player_yaw.wrapping_add(1_024),
            0,
            crate::spells::possession::POSSESSION_PROJECTILE_SPEED,
        );
        let mut launch_position = target_position;
        launch_position.z = launch_position.z.wrapping_add(player_fov);
        let (launch_yaw, launch_pitch) =
            crate::combat::projectile::projectile_guidance_angles(launch_position, target_top);
        // cast_selected overwrites the parent's direction bits with 0x0100.
        // Invert the ordinary holder's left-hand displacement, retaining the
        // sphere-guidance top and the real projectile/effect claim lifecycle.
        let hand_yaw = launch_yaw.wrapping_sub(aim_yaw_offset).wrapping_sub(512);
        crate::move_entity(&mut target_position, hand_yaw.wrapping_add(1_024), 0, 256);
        let compatibility = session.backend_mut().campaign.simulation_mut();
        compatibility
            .set_entity_position(player_entity, target_position)
            .unwrap();
        compatibility.set_level2_player_aim_for_test(launch_yaw, launch_pitch);
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();

        let mut claimed_slot = None;
        let mut saw_projectile = false;
        let mut saw_effect = false;
        let mut first_projectile = None;
        let mut first_effect = None;
        for _ in 0..32 {
            let economy = session.backend().campaign.simulation().world_objects();
            saw_projectile |= !economy.possession_projectiles().is_empty();
            saw_effect |= !economy.possession_effects().is_empty();
            first_projectile =
                first_projectile.or_else(|| economy.possession_projectiles().first().copied());
            first_effect = first_effect.or_else(|| economy.possession_effects().first().copied());
            claimed_slot = economy
                .spheres()
                .iter()
                .find(|sphere| sphere.active && sphere.owner_entity_index == player_entity)
                .map(|sphere| sphere.source_entity_index);
            if claimed_slot.is_some() {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let claimed_slot = claimed_slot.unwrap_or_else(|| {
            let economy = session
                .backend()
                .campaign
                .simulation()
                .world_objects();
            panic!(
                "ordinary Possession did not claim the Archer sphere: saw_projectile={saw_projectile}, saw_effect={saw_effect}, first_projectile={first_projectile:?}, first_effect={first_effect:?}, projectile={:?}, effect={:?}, sphere={:?}",
                economy.possession_projectiles(),
                economy.possession_effects(),
                economy
                    .spheres()
                    .iter()
                    .find(|sphere| sphere.source_entity_index == target_slot)
            )
        });
        let claimed_generation = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .slot_generation(claimed_slot);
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
                    crate::native_world::EconomyEvent::ManaSphereClaimed {
                        owner_entity_index,
                        ..
                    } if *owner_entity_index == player_entity
                ))
        );
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.source_entity_index == target_slot)
                .map(|sphere| (sphere.owner_entity_index, sphere.player_entity_index)),
            Some((player_entity, player_entity)),
            "the selected real sphere must publish the claimed source player relation"
        );
        let compatibility = session.backend().campaign.simulation();
        let claimed = compatibility.campaign_entity_presentations(0).unwrap();
        let claimed = claimed
            .iter()
            .find(|row| row.entity_index == claimed_slot)
            .unwrap();
        assert_eq!(
            (claimed.render_parameter_index, claimed.base_tmap),
            (106, 67)
        );

        // This focused producer isolation stages only the already-tested
        // Castle root constructor. The full lifecycle test below remains the
        // positive proof for ordinary pickup, semantic cast, projectile, and
        // root construction.
        let claimed_position = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == claimed_slot)
            .expect("claimed sphere remains live before collection")
            .position;
        let castle_position = crate::Position {
            // Stay just beyond the root's strict direct-absorption extent so
            // the production carrier, not the Castle AABB, owns collection.
            // The sphere starts moving 16 units back toward the root once
            // the outbound carrier enters its 1,024-unit attraction radius.
            // At 2,304 units the two rows meet outside the Castle's
            // 1,664+28 direct-absorption extent, so this isolation observes
            // the carrier's strict 3-D collection path.
            x: claimed_position.x.wrapping_add(2_304),
            y: claimed_position.y,
            z: claimed_position.z,
        };
        let castle_slot = session
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_world_objects_mut()
            .build_castle(castle_position, player_entity)
            .expect("focused producer isolation stages a stable stage-one Castle root");

        let mut carrier_slot = None;
        let mut targeted = false;
        let mut collected = false;
        let mut deposited = 0;
        let mut saw_balloon_sprite = false;
        let castle_sprites = session
            .backend()
            .campaign
            .simulation()
            .campaign_entity_presentations(0)
            .unwrap();
        let castle_sprite = castle_sprites
            .iter()
            .find(|row| row.entity_index == castle_slot)
            .expect("the production Castle root reaches the shared world selector");
        assert_eq!(
            (
                castle_sprite.render_parameter_index,
                castle_sprite.base_tmap
            ),
            (177, 96)
        );
        assert_eq!(castle_sprite.source_id, player_entity);
        for _ in 0..128 {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            if let Some(carrier) = economy.castle_children().iter().find(|carrier| {
                carrier.active
                    && carrier.source_class == 3
                    && carrier.model == 3
                    && carrier.action == 9
                    && carrier.id_entity_index == player_entity
            }) {
                carrier_slot = Some(carrier.source_entity_index);
                targeted |= carrier.target_sphere_slot == claimed_slot;
                let sprites = compatibility.campaign_entity_presentations(0).unwrap();
                let sprite = sprites
                    .iter()
                    .find(|row| row.entity_index == carrier.source_entity_index)
                    .expect("ordinary Castle upkeep balloon reaches the shared sprite selector");
                assert_eq!(
                    (
                        sprite.render_parameter_index,
                        sprite.base_tmap,
                        sprite.render_mode
                    ),
                    (169, 88, 0)
                );
                assert_eq!(sprite.source_id, player_entity);
                assert_eq!(sprite.position, carrier.position);
                saw_balloon_sprite = true;
            }
            collected |= economy.events().iter().any(|event| {
                matches!(
                    event,
                    crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                        sphere_id,
                        defender_slot,
                        ..
                    } if *sphere_id == u32::from(claimed_slot)
                        && Some(*defender_slot) == carrier_slot
                )
            });
            deposited = economy
                .events()
                .iter()
                .filter_map(|event| match event {
                    crate::native_world::EconomyEvent::CastleDefenderArrived {
                        defender_slot,
                        castle_id,
                        mana,
                    } if *castle_id == castle_slot && Some(*defender_slot) == carrier_slot => {
                        Some(*mana)
                    }
                    _ => None,
                })
                .sum();
            if targeted && collected && deposited > 0 {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(
            carrier_slot.is_some(),
            "stage-one Castle upkeep must allocate its carrier"
        );
        assert!(
            targeted,
            "the carrier scheduler must select the claimed sphere"
        );
        assert!(
            collected,
            "the ordinary carrier callback must collect its target: carrier={:?}, sphere={:?}, castle={:?}, events={:?}",
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .castle_children(),
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.source_entity_index == claimed_slot),
            session.backend().campaign.simulation().world_objects().castle(),
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .events()
                .iter()
                .rev()
                .take(16)
                .collect::<Vec<_>>()
        );
        assert!(saw_balloon_sprite);
        let compatibility = session.backend().campaign.simulation();
        assert!(
            compatibility
                .world_objects()
                .spheres()
                .iter()
                .all(|sphere| sphere.source_entity_index != claimed_slot),
            "the collected sphere must be reclaimed"
        );
        if let Some(reused) = compatibility
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|row| row.entity_index == claimed_slot)
        {
            // NewEvent reuses reclaimed fixed addresses. A later effect at
            // this slot is valid, but the old sphere binding must be gone.
            assert_ne!(
                compatibility.world_objects().slot_generation(claimed_slot),
                claimed_generation
            );
            let current = &compatibility.entities()[usize::from(claimed_slot)];
            assert_ne!((current.class, current.model), (5, 39));
            assert_ne!((reused.render_parameter_index, reused.base_tmap), (106, 67));
            assert_eq!(
                current.particle_parameter_index,
                Some(reused.render_parameter_index)
            );
            assert_eq!(current.source_id, reused.source_id);
        }
        assert!(
            deposited > 0,
            "the loaded carrier must return mana to the Castle"
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .castle()
                .is_some_and(|castle| castle.mana >= deposited),
            "the Castle root is the authoritative deposited-mana carrier"
        );
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .owner_mana_global(),
            21_577,
            "the Castle deposit and three living Archers retain the four bodies' original mana"
        );
    }

    fn record_qualified_level_one_goat_birth(
        source_slots: &BTreeSet<u16>,
        seen: &mut BTreeSet<(usize, u16, u16)>,
        event_index: usize,
        source_slot: u16,
        sphere_slot: u16,
    ) -> Result<(), &'static str> {
        if !source_slots.contains(&source_slot) {
            return Err("300-mana birth has no qualified reset Goat producer");
        }
        if seen
            .iter()
            .any(|(index, source, _)| *index == event_index || *source == source_slot)
        {
            return Err("qualified Goat birth receipt or producer was duplicated");
        }
        seen.insert((event_index, source_slot, sphere_slot));
        Ok(())
    }

    #[test]
    fn campaign_backend_real_level_one_castle_pickup_cast_reaches_mana_objective_and_group_six() {
        let root = level_one_descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            77,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        complete_real_level_one_castle_route_to_group_six(&mut session);
    }

#[test]
fn qualified_castle_layouts_survive_reset_and_restore_the_historical_boundary() {
    let package = descriptor_fixture_path();
    let cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let mut campaign = crate::campaign::CampaignSession::open(
        &package, crate::campaign::spec::CampaignSelection::LEVEL2,
    ).unwrap();
    let present = |campaign: &crate::campaign::CampaignSession| {
        (1..=7).map(|stage| campaign.simulation().world_objects().has_castle_stage_footprint(stage))
            .collect::<Vec<_>>()
    };
    let original = present(&campaign);
    assert!(original[..3].iter().all(|present| *present));
    assert!(original[3..].iter().any(|present| !*present));
    let mut unbound = campaign.clone();
    unbound.rebuild_for_spell_carry(&[0, 1], Some(0)).unwrap();
    let original_carried_entry = present(&unbound);
    assert!(original_carried_entry.iter().all(|present| !*present));
    campaign.bind_castle_gameplay_cache(&cache).unwrap();
    assert!(present(&campaign).iter().all(|present| *present));
    campaign.rebuild_for_spell_carry(&[0, 1], Some(0)).unwrap();
    assert!(present(&campaign).iter().all(|present| *present), "mission spell carry keeps shared BUILD layouts");
    campaign.simulation_mut().set_historical_castle_economy(true);
    assert_eq!(present(&campaign), original_carried_entry);
    campaign.simulation_mut().reset();
    assert_eq!(present(&campaign), original_carried_entry);
    campaign.simulation_mut().set_castle_replay_rules(false, true);
    assert_eq!(present(&campaign), original_carried_entry, "current targeting can coexist with historical layouts");
    campaign.simulation_mut().set_castle_replay_rules(true, false);
    assert!(present(&campaign).iter().all(|present| *present), "historical targeting can coexist with current layouts");
    campaign.simulation_mut().set_historical_castle_economy(false);
    assert!(present(&campaign).iter().all(|present| *present));
    campaign.simulation_mut().reset();
    assert!(present(&campaign).iter().all(|present| *present));
}
