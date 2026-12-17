use super::*;

#[test]
fn ordinary_level_seven_materializes_owner_house_39_and_runs_its_build() {
    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let narrow = generated.join("mc-bhq6-ordinary-20261024-b/level7");
    let geometry = std::env::var_os("MC_LEVEL7_HOUSE_PACKAGE").map_or_else(
        || generated.join("settlement-20261105-integration/owner-collision-closure-v4/level7"),
        PathBuf::from,
    );
    let read = |root: &PathBuf, name: &str| std::fs::read(root.join(name)).unwrap();
    for name in ["authored-level.bin", "entities.bin", "building-parameters.bin"] {
        assert_eq!(read(&narrow, name), read(&geometry, name), "the two packages retain the same owner {name}");
    }
    let parameters = crate::campaign::source_facts::decode_building_parameters(
        &read(&narrow, "building-parameters.bin"),
    ).expect("actual owner building parameters");
    let expected = *parameters.get(&39).expect("actual source House parameter");
    assert!(!crate::house::decode_house_construction_inputs(
        &read(&narrow, "feature-construction-inputs.bin"),
    ).unwrap().contains_key(&39), "narrow package must exercise the full-table join");
    assert!(crate::house::decode_house_construction_inputs(
        &read(&geometry, "feature-construction-inputs.bin"),
    ).unwrap().contains_key(&39), "the second real package retains BUILD 39 geometry");

    let error = crate::campaign::CampaignSession::open(
        narrow,
        crate::campaign::spec::CampaignSelection::ordinary(7).unwrap(),
    ).err().expect("the incomplete package cannot construct its authored house");
    assert!(error.to_string().contains("missing ordinary BUILD 39"),
        "missing geometry must not be synthesized from the parameter table: {error}");

    let mut campaign = crate::campaign::CampaignSession::open(
        geometry,
        crate::campaign::spec::CampaignSelection::ordinary(7).unwrap(),
    ).expect("real Night 7 with retained BUILD geometry");
    let house = campaign.simulation().ordinary().houses().iter()
        .find(|house| house.entity_index == 82).expect("real source House 82");
    assert_eq!((house.building_index, house.action, house.parameter),
        (39, crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION, expected));
    assert!(campaign.simulation().ordinary().house_build_footprints.contains_key(&39));
    let mut built = false;
    for _ in 0..64 {
        campaign.step(PlayerCommand::default(), 0);
        assert!(!campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::Error { source_slot: 82, .. }
        )), "actual House 82 dispatch failed: {:?}", campaign.simulation().dispatch_events());
        built |= campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::House { source_slot: 82, events, .. }
                if events.iter().any(|event| matches!(event,
                    HouseStepEvent::ConstructionPass { .. } | HouseStepEvent::ConstructionCompleted { .. }
                ))
        ));
        if built { break; }
    }
    assert!(built, "the ordinary source scheduler must run real House 82's BUILD consumer");
}

#[test]
fn level_two_economy_projection_tracks_source_order_failure_rng_and_reset() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    assert!(
        inspection.campaign_castle_stage_footprints.contains_key(&1),
        "Castle lifecycle projection requires the validated stage-1 BUILD footprint"
    );
    let mut first = inspection
        .level2_reset_session()
        .expect("Level 2 reset session");
    let second = inspection
        .level2_reset_session()
        .expect("independent Level 2 reset session");
    let baseline_hash = first.world_objects().reset_hash();
    let baseline_free_slots = first.world_objects().free_slot_count();
    assert_eq!(baseline_free_slots, second.world_objects().free_slot_count());
    assert_eq!(baseline_hash, second.world_objects().reset_hash());
    let raw_map_entries = raw_source_map_chain_entries(
        &inspection.terrain_planes().entity_indices,
        |source_entity_index| {
            inspection
                .entities()
                .get(usize::from(source_entity_index))
                .map(EntitySnapshot::old_map_entity)
        },
    )
    .expect("validated Level 2 raw map chains");
    let holder_rows = first.shared_spells().dynamic_pickups().to_vec();
    let holder_slots = holder_rows
        .iter()
        .map(|holder| holder.index)
        .collect::<Vec<_>>();
    let mut expected_linked = raw_map_entries
        .iter()
        .map(|entry| entry.entity_index)
        .collect::<Vec<_>>();
    expected_linked.extend(holder_slots.iter().copied());
    expected_linked.sort_unstable();
    assert_eq!(
        first.world_objects().map_chains().linked_entity_indices(),
        expected_linked
    );
    let mut expected_by_tile = BTreeMap::<u16, Vec<u16>>::new();
    for entry in &raw_map_entries {
        expected_by_tile
            .entry(entry.tile)
            .or_default()
            .push(entry.entity_index);
    }
    for holder in &holder_rows {
        let tile = RenderableMapSeed {
            entity_index: holder.index,
            active: holder.active,
            x: holder.position.x,
            y: holder.position.y,
        }
        .tile_index();
        expected_by_tile
            .entry(tile)
            .or_default()
            .insert(0, holder.index);
    }
    for (tile, expected_chain) in expected_by_tile {
        assert_eq!(
            first
                .world_objects()
                .map_chains()
                .entity_chain((tile & 0xff) as u8, (tile >> 8) as u8),
            expected_chain
        );
    }

    let sphere_slot = *first.world_objects().slots.free_slots.last().expect("free sphere slot");
    let seed = sphere_slot.wrapping_add(inspection.runtime().random_state as u16);
    let sphere_rng = next_rng16(seed);
    let expected_yaw =
        i16::try_from((i32::from(sphere_rng % 0x71) + i32::from(0x120_i16) - 56) & 0x07ff)
            .expect("sphere yaw");
    let sphere_id = first
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(
            42,
            Position {
                x: 384,
                y: 62_080,
                z: 1_024,
            },
            0x120,
            0x4321,
            321,
            121,
        )
        .expect("sphere allocation");
    assert_eq!(sphere_id, u32::from(sphere_slot));
    let sphere = &first.world_objects().spheres()[0];
    assert_eq!(sphere.source_entity_index, sphere_slot);
    assert_eq!(sphere.entity_rng, next_rng16(sphere_rng));
    assert_eq!(sphere.yaw, expected_yaw);
    assert_eq!(sphere.mana, 321);
    assert_eq!(sphere.owner_entity_index, 121);
    assert_eq!(first.world_objects().source_owner(42), 0);
    assert_eq!(
        first.world_objects().events()[0],
        EconomyEvent::ManaSphereSpawned {
            sphere_id,
            source_entity_index: 42,
            mana: 321,
        }
    );
    assert_eq!(first.world_objects().free_slot_count(), baseline_free_slots - 1);

    assert!(first.fixture_world_objects_mut().claim_mana_sphere(sphere_slot, 111));
    assert_eq!(
        first.world_objects().events()[1],
        EconomyEvent::ManaSphereClaimed {
            sphere_id,
            owner_entity_index: 111,
        }
    );
    assert!(!first.fixture_world_objects_mut().claim_mana_sphere(sphere_slot, 111));

    let carrier_slot = first
        .fixture_world_objects_mut()
        .spawn_mana_carrier(
            Position {
                x: 384,
                y: 62_080,
                z: 1_024,
            },
            111,
            sphere_id,
        )
        .expect("carrier allocation");
    let carrier = first.world_objects().carrier().expect("active carrier");
    assert_eq!(carrier.source_entity_index, carrier_slot);
    assert_eq!(carrier.speed, MANA_CARRIER_SPEED);
    assert_eq!(carrier.life, MANA_CARRIER_MAX_LIFE);
    assert_eq!(carrier.max_mana, MANA_CARRIER_MAX_MANA);
    assert_eq!(
        first.world_objects().events()[2],
        EconomyEvent::ManaCarrierSpawned {
            source_entity_index: carrier_slot,
            owner_entity_index: 111,
        }
    );
    assert!(
        first
            .fixture_world_objects_mut()
            .absorb_sphere_into_carrier(sphere_slot, carrier_slot)
    );
    let collected_sphere = first
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("collected sphere remains allocated through its callback");
    assert!(collected_sphere.active);
    assert!(collected_sphere.pending_delete);
    assert_ne!(collected_sphere.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(collected_sphere.assigned_carrier_id, 0);
    assert_eq!(
        first.world_objects().carrier().expect("carrier").carried_mana,
        321
    );
    assert_eq!(
        first.world_objects().events()[3],
        EconomyEvent::ManaSphereCollected {
            sphere_id,
            carrier_id: u32::from(carrier_slot),
            mana: 321,
        }
    );
    first
        .fixture_world_objects_mut()
        .reclaim_inactive_slots_at_source_boundary();
    assert!(
        !first
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == sphere_slot)
    );
    assert!(!first.world_objects().map_chains().is_linked(sphere_slot));
    assert!(first.world_objects().slots.free_slots.contains(&sphere_slot));

    let castle_slot = first
        .fixture_world_objects_mut()
        .build_castle(
            Position {
                x: 1_024,
                y: 1_024,
                z: 0,
            },
            111,
        )
        .expect("castle allocation");
    assert_eq!(
        first.world_objects().castle().expect("castle").life,
        CASTLE_STAGE_ONE_LIFE
    );
    assert_eq!(
        first.world_objects().events()[4],
        EconomyEvent::CastleBuilt {
            source_entity_index: castle_slot,
            owner_entity_index: 111,
        }
    );
    assert!(first.fixture_world_objects_mut().return_carrier_to_castle(carrier_slot));
    assert_eq!(first.world_objects().castle().expect("castle").mana, 0);
    assert!(first.world_objects().carrier().expect("returning carrier").active);
    let castle_position = first.world_objects().castle().expect("castle").position;
    let below_ground_far = Position {
        x: castle_position.x.wrapping_add(4_096),
        y: castle_position.y,
        z: i16::MIN,
    };
    let carrier_z_before_failed_move = first.world_objects().carrier().expect("carrier").position.z;
    assert!(
        !first
            .fixture_world_objects_mut()
            .step_carrier_to_castle(carrier_slot, below_ground_far)
    );
    assert_eq!(
        first
            .world_objects()
            .carrier()
            .expect("unchanged carrier")
            .position
            .z,
        carrier_z_before_failed_move
    );
    assert!(
        first
            .fixture_world_objects_mut()
            .step_carrier_to_castle(carrier_slot, castle_position)
    );
    assert_eq!(first.world_objects().castle().expect("castle").mana, 321);
    assert_eq!(
        first
            .world_objects()
            .carrier()
            .expect("arrived carrier")
            .carried_mana,
        0
    );
    assert_eq!(
        first.world_objects().events()[5],
        EconomyEvent::ManaCarrierArrived {
            carrier_id: u32::from(carrier_slot),
            castle_id: castle_slot,
            mana: 321,
        }
    );

    assert!(first.fixture_world_objects_mut().submit_damage(castle_slot, 100, 77));
    assert!(first.fixture_world_objects_mut().submit_damage(castle_slot, 200, 77));
    assert_eq!(
        first.world_objects().castle().expect("castle").pending_damage,
        300
    );
    assert_eq!(first.fixture_world_objects_mut().resolve_damage(castle_slot), Some(false));
    assert_eq!(
        first.world_objects().castle().expect("castle").life,
        CASTLE_STAGE_ONE_LIFE - 300
    );
    assert_eq!(
        first.world_objects().events()[6],
        EconomyEvent::DamageApplied {
            target_entity_index: castle_slot,
            attacker_entity_index: 77,
            damage: 300,
            lethal: false,
        }
    );
    let remaining_life = first.world_objects().castle().expect("castle").life;
    assert!(
        first
            .fixture_world_objects_mut()
            .submit_damage(castle_slot, remaining_life + 1, 88)
    );
    assert_eq!(first.fixture_world_objects_mut().resolve_damage(castle_slot), Some(true));
    let dead_castle = first.world_objects().castle().expect("castle");
    assert!(dead_castle.active);
    assert_eq!(dead_castle.killer_entity_index, 88);
    assert_eq!(
        first.world_objects().events()[7],
        EconomyEvent::DamageApplied {
            target_entity_index: castle_slot,
            attacker_entity_index: 88,
            damage: remaining_life + 1,
            lethal: true,
        }
    );
    assert!(first.fixture_world_objects_mut().step_castle_action(castle_slot));
    assert_eq!(first.world_objects().castle().expect("castle").action, 6);
    assert!(first.fixture_world_objects_mut().step_castle_action(castle_slot));
    let reset_castle = first.world_objects().castle().expect("reset Castle");
    assert!(!reset_castle.active);
    assert_eq!((reset_castle.action, reset_castle.level), (4, 0));

    first.fixture_world_objects_mut().reclaim_inactive_slots();
    // The caller-side `sub_5FD00` pass releases the final Castle mana
    // after `sub_605E0`; that sphere remains active while the carrier is
    // still live, so two arena slots remain occupied.
    assert_eq!(first.world_objects().free_slot_count(), baseline_free_slots - 2);
    assert_eq!(first.world_objects().spheres().len(), 1);
    assert!(first.world_objects().spheres()[0].active);
    assert!(first.world_objects().carrier().is_some());
    assert!(first.world_objects().castle().is_none());

    let failed_hash_before = first.world_objects().reset_hash();
    first.fixture_world_objects_mut().slots.free_slots.clear();
    assert!(
        first
            .fixture_world_objects_mut()
            .spawn_mana_sphere_from_death(43, Position::default(), 0, 0x9876, 12, 0)
            .is_none()
    );
    assert_eq!(first.world_objects().spheres().len(), 1);
    assert!(first.world_objects().spheres()[0].active);
    assert_eq!(first.world_objects().free_slot_count(), 0);
    assert_ne!(first.world_objects().reset_hash(), failed_hash_before);
    assert_eq!(first.world_objects().source_rng.get(&43), Some(&0x9876));

    assert_eq!(second.world_objects().reset_hash(), baseline_hash);
    first.reset();
    assert_eq!(first.world_objects().reset_hash(), baseline_hash);
    assert_eq!(first.world_objects().free_slot_count(), baseline_free_slots);
    assert!(first.world_objects().spheres().is_empty());
    assert!(first.world_objects().carrier().is_none());
    assert!(first.world_objects().castle().is_none());

    let fractional_ids = first.fixture_world_objects_mut().spawn_mana_spheres_from_death(
        44,
        Position::default(),
        0,
        0x2468,
        3_500,
        111,
        true,
    );
    assert_eq!(fractional_ids.len(), 1);
    let fractional_mana = fractional_ids
        .iter()
        .map(|id| {
            first
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.id == *id)
                .expect("fractional sphere")
                .mana
        })
        .collect::<Vec<_>>();
    assert_eq!(fractional_mana, vec![3_500]);
    assert_eq!(fractional_mana.iter().sum::<i32>(), 3_500);
    assert_eq!(first.world_objects().events().len(), 1);
    first.reset();
    assert_eq!(first.world_objects().reset_hash(), baseline_hash);

    let mut merge_session = inspection
        .level2_reset_session()
        .expect("merge projection session");
    let neutral_id = merge_session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(45, Position::default(), 0, 0x1111, 100, 0)
        .expect("neutral sphere");
    let owned_id = merge_session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(46, Position::default(), 0, 0x2222, 50, 111)
        .expect("owned sphere");
    merge_session.fixture_world_objects_mut().begin_turn();
    assert!(merge_session.fixture_world_objects_mut().merge_mana_spheres(
        u16::try_from(neutral_id).expect("sphere slot"),
        u16::try_from(owned_id).expect("sphere slot")
    ));
    let merged = merge_session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.id == neutral_id)
        .expect("merged target");
    assert_eq!(merged.owner_entity_index, 111);
    assert_eq!(merged.mana, 150);
    assert!(
        merge_session
            .world_objects()
            .spheres()
            .iter()
            .all(|sphere| sphere.id != owned_id)
    );
    assert_eq!(
        merge_session.world_objects().events(),
        &[EconomyEvent::ManaSpheresMerged {
            target_sphere_id: neutral_id,
            source_sphere_id: owned_id,
            owner_entity_index: 111,
            mana: 50,
        }]
    );

    let mut carrier_gates = inspection
        .level2_reset_session()
        .expect("carrier gate session");
    let carrier_position = Position::default();
    let carrier_slot = carrier_gates
        .fixture_world_objects_mut()
        .spawn_mana_carrier(carrier_position, 111, 0)
        .expect("carrier allocation");
    let wrong_owner = carrier_gates
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(47, carrier_position, 0, 0x3333, 1, 112)
        .expect("wrong-owner sphere");
    assert!(!carrier_gates.fixture_world_objects_mut().absorb_sphere_into_carrier(
        u16::try_from(wrong_owner).expect("sphere slot"),
        carrier_slot
    ));
    let far_sphere = carrier_gates
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(
            48,
            Position {
                x: 2_048,
                ..carrier_position
            },
            0,
            0x4444,
            1,
            111,
        )
        .expect("far sphere");
    assert!(!carrier_gates.fixture_world_objects_mut().absorb_sphere_into_carrier(
        u16::try_from(far_sphere).expect("sphere slot"),
        carrier_slot
    ));
    let near_non_overlap = carrier_gates
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(
            49,
            Position {
                x: 400,
                ..carrier_position
            },
            0,
            0x5555,
            1,
            111,
        )
        .expect("near non-overlap sphere");
    assert!(!carrier_gates.fixture_world_objects_mut().absorb_sphere_into_carrier(
        u16::try_from(near_non_overlap).expect("sphere slot"),
        carrier_slot
    ));
    let near = carrier_gates
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(50, carrier_position, 0, 0x6666, 1, 111)
        .expect("near sphere");
    assert!(
        carrier_gates
            .fixture_world_objects_mut()
            .absorb_sphere_into_carrier(u16::try_from(near).expect("sphere slot"), carrier_slot)
    );
    assert_eq!(
        carrier_gates
            .world_objects()
            .carrier()
            .expect("carrier")
            .target_sphere_id,
        0
    );

    let mut castle_lifecycle = inspection
        .level2_reset_session()
        .expect("Castle lifecycle session");
    let lifecycle_slot = castle_lifecycle
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("lifecycle Castle");
    let construction_anchor = Position {
        x: 3_072,
        y: 4_096,
        z: 512,
    };
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .set_castle_anchor(lifecycle_slot, construction_anchor)
    );
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .start_castle_construction(lifecycle_slot)
    );
    castle_lifecycle.fixture_world_objects_mut().slots.free_slots.clear();
    assert!(
        !castle_lifecycle
            .fixture_world_objects_mut()
            .step_castle_action(lifecycle_slot)
    );
    let blocked = castle_lifecycle.world_objects().castle().expect("blocked Castle");
    assert_eq!(
        (blocked.action, blocked.build_state, blocked.level),
        (5, 0, 0)
    );
    castle_lifecycle.reset();
    assert_eq!(
        castle_lifecycle
            .world_objects()
            .map_chains()
            .linked_entity_indices(),
        expected_linked
    );
    let lifecycle_slot = castle_lifecycle
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("lifecycle Castle retry");
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .set_castle_anchor(lifecycle_slot, construction_anchor)
    );
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .start_castle_construction(lifecycle_slot)
    );
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .step_castle_action(lifecycle_slot)
    );
    let construction = castle_lifecycle
        .world_objects()
        .castle()
        .expect("construction Castle");
    assert_eq!(
        (
            construction.construction_model,
            construction.construction_action,
            construction.construction_control_flags
        ),
        (42, 44, 1)
    );
    assert_eq!(castle_lifecycle.world_objects().castle_children().len(), 2);
    assert_eq!(
        castle_lifecycle.world_objects().castle_children()[0],
        CastleChild {
            source_entity_index: construction.construction_slot,
            entity_rng: construction
                .construction_slot
                .wrapping_add(castle_lifecycle.world_objects().global_rng as u16),
            id_entity_index: 111,
            source_class: 10,
            parent_entity_index: lifecycle_slot,
            owner_entity_index: 111,
            player_entity_index: 0,
            position: construction_anchor,
            axis_position: Position::default(),
            model: 42,
            action: 44,
            mana: 0,
            max_mana: 0,
            life: 0,
            max_life: 0,
            speed: CASTLE_CHILD_DEFAULT_SPEED,
            target_sphere_slot: 0,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            damage_attacker_entity_index: 0,
            killer_entity_index: 0,
            source_byte_3e: construction.construction_slot as u8,
            source_byte_39: 0,
            source_byte_3b: 0,
            cave_collision_cooldown: 1,
            source_dword_10: 0,
            source_word_2e: 0,
            construction_target_height: 0,
            source_subspell_index: 0,
            yaw: 0,
            roll: 0,
            visual_index: 0,
            control_flags: 0x0001_0001,
            chain_previous_slot: 0,
            chain_next_slot: 0,
            source_byte_43: 0,
            source_word_4a: 0,
            active: true,
        }
    );
    assert!(
        !castle_lifecycle
            .world_objects()
            .map_chains()
            .tracks(construction.construction_slot)
    );
    assert!(
        !castle_lifecycle
            .world_objects()
            .map_chains()
            .is_linked(construction.construction_slot)
    );
    let stage_child = castle_lifecycle
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 79)
        .expect("source sub_613D0 stage controller");
    // `sub_613D0` owns this row through word32/word34; NewEvent leaves
    // parentId zero for the controller constructor.
    assert_eq!(stage_child.parent_entity_index, 0);
    assert_eq!(stage_child.id_entity_index, 111);
    assert_eq!(
        stage_child.position.z,
        castle_lifecycle
            .canonical_terrain()
            .ground_height(construction.position)
            .saturating_add(384)
    );
    let lifecycle_castle = castle_lifecycle.world_objects().castle().expect("Castle");
    assert_eq!(lifecycle_castle.controller_chain_count, 1);
    assert_eq!(
        lifecycle_castle.controller_chain_head,
        lifecycle_castle.controller_chain_slots[0]
    );
    assert_eq!(
        lifecycle_castle.controller_chain_tail,
        lifecycle_castle.controller_chain_slots[0]
    );
    assert_eq!(stage_child.chain_previous_slot, lifecycle_slot);
    assert_eq!(stage_child.chain_next_slot, 0);
    assert_eq!(
        (stage_child.source_byte_43, stage_child.source_word_4a),
        (1, 1)
    );
    assert_eq!(lifecycle_castle.source_class, 3);
    assert_eq!(lifecycle_castle.source_model, 2);
    assert_eq!(lifecycle_castle.source_byte_38, 33);
    assert_eq!(lifecycle_castle.source_particle_parameter, 177);
    assert_eq!(
        castle_lifecycle.world_objects().player_castle_entity_index(),
        lifecycle_slot
    );
    assert_eq!(castle_lifecycle.world_objects().player_castle_stage(), 1);
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .complete_castle_construction(lifecycle_slot)
    );
    assert!(
        castle_lifecycle
            .fixture_world_objects_mut()
            .step_castle_action(lifecycle_slot)
    );
    let built = castle_lifecycle.world_objects().castle().expect("built Castle");
    assert_eq!((built.action, built.build_state, built.level), (4, 0, 1));

    // Source sub_60810/sub_613D0 stage-two vector: the table updates
    // life/capacity and the controller anchor drops from +384 to +224.
    let mut stage_two = inspection
        .level2_reset_session()
        .expect("stage-two Castle session");
    let stage_two_slot = stage_two
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("stage-two Castle");
    assert!(
        stage_two
            .fixture_world_objects_mut()
            .start_castle_construction(stage_two_slot)
    );
    assert!(stage_two.fixture_world_objects_mut().step_castle_action(stage_two_slot));
    {
        let mut economy = stage_two.fixture_world_objects_mut();
        assert!(economy.set_castle_controller_coefficient(2, 0x2a));
        let castle = economy.castle.first_mut().expect("stage-two Castle");
        castle.action = 5;
        castle.build_state = 0;
        castle.level = 1;
        for child in &mut economy.castle_children {
            if child.parent_entity_index == stage_two_slot && child.model == 42 {
                child.active = false;
            }
        }
    }
    assert!(stage_two.fixture_world_objects_mut().step_castle_action(stage_two_slot));
    let stage_two_castle = stage_two.world_objects().castle().expect("stage-two Castle");
    assert_eq!(
        (
            stage_two_castle.level,
            stage_two_castle.life,
            stage_two_castle.max_life,
            stage_two_castle.mana_capacity
        ),
        (2, 40_000, 40_000, 18_000)
    );
    let stage_two_child = stage_two
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 79)
        .expect("stage-two controller");
    assert_eq!(stage_two_child.position.z, 224);
    assert_eq!(stage_two_child.source_byte_43, 0x2a);
    assert_eq!(stage_two_child.source_word_4a, 2);
    let stage_two_castle = stage_two.world_objects().castle().expect("stage-two Castle");
    assert_eq!(stage_two_castle.controller_chain_count, 4);
    assert_eq!(
        stage_two_castle.controller_chain_head,
        stage_two_castle.controller_chain_slots[0]
    );
    assert_eq!(
        stage_two_castle.controller_chain_tail,
        stage_two_castle.controller_chain_slots[3]
    );
    let stage_two_chain = stage_two
        .world_objects()
        .castle_children()
        .iter()
        .filter(|child| child.active && child.model == 79)
        .collect::<Vec<_>>();
    assert_eq!(stage_two_chain.len(), 4);
    for (index, child) in stage_two_chain.iter().enumerate() {
        let expected_previous = if index == 0 {
            stage_two_slot
        } else {
            stage_two_chain[index - 1].source_entity_index
        };
        let expected_next = stage_two_chain
            .get(index + 1)
            .map_or(0, |next| next.source_entity_index);
        assert_eq!(child.chain_previous_slot, expected_previous);
        assert_eq!(child.chain_next_slot, expected_next);
        assert_eq!((child.source_byte_43, child.source_word_4a), (0x2a, 2));
    }

    let mut defense_lifecycle = inspection
        .level2_reset_session()
        .expect("Castle defense lifecycle session");
    let defense_root = defense_lifecycle
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("defense Castle");
    assert!(
        defense_lifecycle
            .fixture_world_objects_mut()
            .set_castle_stage_coefficient(1, 128)
    );
    assert!(
        defense_lifecycle
            .fixture_world_objects_mut()
            .start_castle_construction(defense_root)
    );
    assert!(
        defense_lifecycle
            .fixture_world_objects_mut()
            .step_castle_action(defense_root)
    );
    assert!(
        defense_lifecycle
            .fixture_world_objects_mut()
            .start_castle_defense_child(defense_root)
    );
    assert!(
        defense_lifecycle
            .fixture_world_objects_mut()
            .step_castle_action(defense_root)
    );
    let defense = defense_lifecycle.world_objects().castle().expect("defense child");
    assert_eq!(
        (
            defense.defense_model,
            defense.defense_action,
            defense.defense_control_flags
        ),
        (41, 43, 0)
    );
    assert_eq!((defense.life, defense.max_life), (10_000, 10_000));
    assert_eq!(defense_lifecycle.world_objects().castle_children().len(), 3);
    assert_eq!(
        defense_lifecycle
            .world_objects()
            .castle_children()
            .iter()
            .filter(|child| child.active && child.model == 41)
            .count(),
        1
    );
    assert_eq!(
        defense_lifecycle
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.active && child.model == 41)
            .expect("defense child")
            .position,
        defense_lifecycle
            .world_objects()
            .castle()
            .expect("defense Castle")
            .anchor_position
    );

    let mut action4_session = inspection
        .level2_reset_session()
        .expect("Castle action-4 session");
    let action4_slot = action4_session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("action-4 Castle");
    let action4_position = action4_session.world_objects().castle().expect("Castle").position;
    let action4_sphere = action4_session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(51, action4_position, 0, 0x7777, 100, 111)
        .expect("Castle absorption sphere");
    action4_session.fixture_world_objects_mut().begin_turn();
    assert!(
        action4_session
            .fixture_world_objects_mut()
            .step_castle_action(action4_slot)
    );
    assert_eq!(action4_session.world_objects().castle().expect("Castle").mana, 0);
    assert_eq!(
        action4_session.world_objects().castle().expect("Castle").phase,
        (action4_slot as u8).wrapping_add(1)
    );
    assert!(
        action4_session
            .fixture_world_objects_mut()
            .step_castle_action(action4_slot)
    );
    assert_eq!(
        action4_session.world_objects().castle().expect("Castle").mana,
        100
    );
    let absorbed_sphere = action4_session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.id == action4_sphere)
        .expect("absorbed sphere remains allocated through its callback");
    assert!(absorbed_sphere.active);
    assert!(absorbed_sphere.pending_delete);
    assert_ne!(absorbed_sphere.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    // Source EndOfCastleProjectile calls sub_609E0 before the stage
    // maintenance chain. Non-lethal damage sets byte-195, while the
    // separate word80 upgrade mailbox requests state-0 construction.
    let mut damage_session = inspection
        .level2_reset_session()
        .expect("Castle damage session");
    let damage_slot = damage_session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("damage Castle");
    {
        let mut economy = damage_session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(damage_slot).unwrap();
        castle.source_word_80 = 111;
        castle.source_word_7c = 10;
        castle.phase = 0;
    }
    let sphere = damage_session.fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(51, Position::default(), 0, 0x7777, 100, 111)
        .expect("same-pass Castle sphere");
    assert!(
        damage_session
            .fixture_world_objects_mut()
            .submit_damage(damage_slot, 1, 111)
    );
    assert!(damage_session.fixture_world_objects_mut().step_castle_action(damage_slot));
    let damage_transition = damage_session.world_objects().castle().expect("Castle");
    assert_eq!(
        (damage_transition.action, damage_transition.build_state),
        (5, 0)
    );
    assert_eq!(damage_session.world_objects().player_castle_aux_flags(), 4);
    assert_ne!(damage_transition.control_flags & 0x40, 0);
    assert_eq!((damage_transition.source_word_80, damage_transition.source_word_7c), (0, 10));
    assert_eq!(damage_transition.mana, 100, "upgrade still runs the source even-phase collection tail");
    assert!(damage_session.world_objects().spheres().iter().any(|row| row.id == sphere && row.pending_delete));

    // Source sub_5FD00 releases only overflow above stage capacity. The
    // anchor is deliberately separated from the root to prove the later
    // source-order model-39 scan does not immediately reclaim that sphere.
    let mut release_session = inspection
        .level2_reset_session()
        .expect("Castle release session");
    let release_slot = release_session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("release Castle");
    let release_anchor = Position {
        x: 8_192,
        y: 8_192,
        z: 0,
    };
    assert!(
        release_session
            .fixture_world_objects_mut()
            .set_castle_anchor(release_slot, release_anchor)
    );
    {
        let mut economy = release_session.fixture_world_objects_mut();
        economy.player_mana = 0;
        let castle = economy.castle.first_mut().expect("release Castle");
        castle.mana = castle.mana_capacity + 1_000;
        // Force the source's even-phase maintenance branch for this
        // vector while retaining the slot-seeded default in production.
        castle.phase &= !1;
    }
    assert!(
        release_session
            .fixture_world_objects_mut()
            .step_castle_action(release_slot)
    );
    let release_castle = release_session.world_objects().castle().expect("release Castle");
    assert_eq!(release_castle.mana, release_castle.mana_capacity);
    assert!(
        release_session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.active
                && sphere.owner_entity_index == 111
                && sphere.mana == 1_000)
    );

    // When the requested source fraction is larger than the remaining
    // arena, sub_5FD00 recomputes the share from the committed count; it
    // does not silently lose the unreleased remainder.
    let mut partial_release = inspection
        .level2_reset_session()
        .expect("partial Castle release session");
    let partial_slot = partial_release
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("partial release Castle");
    {
        let mut economy = partial_release.fixture_world_objects_mut();
        economy.player_mana = 0;
        economy.slots.free_slots.truncate(2);
        let castle = economy.castle.first_mut().expect("partial release Castle");
        castle.mana = castle.mana_capacity + 3_500;
        castle.phase &= !1;
    }
    assert!(
        partial_release
            .fixture_world_objects_mut()
            .step_castle_action(partial_slot)
    );
    let partial = partial_release
        .world_objects()
        .spheres()
        .iter()
        .filter(|sphere| sphere.active && sphere.owner_entity_index == 111)
        .map(|sphere| sphere.mana)
        .collect::<Vec<_>>();
    assert_eq!(partial, vec![1_750, 1_750]);
    assert_eq!(partial.iter().sum::<i32>(), 3_500);
    action4_session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("Castle")
        .timer = 2;
    assert!(
        action4_session
            .fixture_world_objects_mut()
            .step_castle_action(action4_slot)
    );
    assert_eq!(action4_session.world_objects().castle().expect("Castle").timer, 1);
    assert!(
        action4_session
            .fixture_world_objects_mut()
            .step_castle_action(action4_slot)
    );
    let timer_transition = action4_session.world_objects().castle().expect("Castle");
    assert_eq!(
        (
            timer_transition.action,
            timer_transition.build_state,
            timer_transition.timer
        ),
        (5, 3, 0)
    );

    // Source sub_605E0/sub_5FCA0 lowers maxMana by ten percent before
    // releasing overflow, then restores the next stage's exact table
    // values. The stage transition itself is not blocked when the arena
    // has no free slots for the optional overflow spheres.
    let mut teardown = inspection
        .level2_reset_session()
        .expect("Castle teardown session");
    let teardown_slot = teardown
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("teardown Castle");
    assert!(
        teardown
            .fixture_world_objects_mut()
            .start_castle_construction(teardown_slot)
    );
    assert!(teardown.fixture_world_objects_mut().step_castle_action(teardown_slot));
    {
        let mut economy = teardown.fixture_world_objects_mut();
        economy.set_player_spell_cleanup_context(1, 4, 777);
        economy.set_player_spell_holder_counters(17, 9);
        let castle = economy.castle.first_mut().expect("teardown Castle");
        castle.action = 6;
        castle.level = 2;
        castle.life = -10_000;
        castle.max_life = 40_000;
        castle.mana = 20_000;
        castle.mana_capacity = 18_000;
    }
    let terminal_cursor_rows = teardown
        .world_objects()
        .live_arena_cursor_rows()
        .into_iter()
        .filter(|row| {
            matches!(
                row.kind,
                ArenaObjectKind::CastleChild | ArenaObjectKind::CastleController
            )
        })
        .map(|row| (row.source_slot, row.generation, row.kind))
        .collect::<Vec<_>>();
    let mut expected_terminal_cursor_rows = teardown
        .world_objects()
        .castle_children()
        .iter()
        .filter(|child| child.active)
        .filter_map(|child| {
            let kind = match child.model {
                42 => ArenaObjectKind::CastleChild,
                79 => ArenaObjectKind::CastleController,
                _ => return None,
            };
            Some((
                child.source_entity_index,
                teardown
                    .world_objects()
                    .slot_generation(child.source_entity_index),
                kind,
            ))
        })
        .collect::<Vec<_>>();
    expected_terminal_cursor_rows.sort_unstable_by_key(|row| row.0);
    assert_eq!(terminal_cursor_rows, expected_terminal_cursor_rows);
    assert!(teardown.fixture_world_objects_mut().step_castle_action(teardown_slot));
    let downgraded = teardown.world_objects().castle().expect("downgraded Castle");
    assert!(downgraded.active);
    assert_eq!(
        (
            downgraded.action,
            downgraded.build_state,
            downgraded.level,
            downgraded.life,
            downgraded.max_life,
            downgraded.mana,
            downgraded.mana_capacity,
            downgraded.timer
        ),
        // `sub_5FD00` uses the floor share for each allocated sphere;
        // its two-unit quotient remainder stays in the Castle payload.
        (4, 0, 1, 10_000, 20_000, 8_502, 8_500, 5)
    );
    assert_eq!(
        (
            downgraded.shift_pitch,
            downgraded.shift_roll,
            downgraded.shift_yaw,
            downgraded.shift_fov
        ),
        (1_664, 1_664, -8_192, 0x4000)
    );
    assert_eq!(
        teardown.world_objects().player_castle_entity_index(),
        teardown_slot
    );
    assert_eq!(teardown.world_objects().player_castle_stage(), 1);
    assert_eq!(teardown.world_objects().player_spell_slot_2(), 777);
    assert_eq!(teardown.world_objects().player_spell_holder_action(), 8);
    assert_eq!(
        (downgraded.source_word_2e, downgraded.source_word_30),
        (0, 5)
    );
    assert!(
        teardown
            .world_objects()
            .events()
            .contains(&EconomyEvent::CastleDestructionSound {
                source_entity_index: teardown_slot,
                sound_id: 30,
            })
    );
    assert!(
        teardown
            .world_objects()
            .events()
            .contains(&EconomyEvent::CastleStageDestroyed {
                source_entity_index: teardown_slot,
                previous_level: 2,
                next_level: 1,
            })
    );
    let callback_child_rows = teardown
        .world_objects()
        .castle_children()
        .iter()
        .filter(|child| child.active)
        .map(|child| {
            (
                child.source_entity_index,
                child.source_class,
                child.model,
                child.action,
                child.parent_entity_index,
                child.chain_previous_slot,
                child.chain_next_slot,
            )
        })
        .collect::<Vec<_>>();
    let model3_slot = callback_child_rows
        .iter()
        .find(|row| (row.1, row.2, row.3) == (3, 3, 9))
        .map(|row| row.0)
        .expect("source model-3 callback row");
    let model42_slot = callback_child_rows
        .iter()
        .find(|row| (row.1, row.2, row.3) == (10, 42, 44))
        .map(|row| row.0)
        .expect("source model-42 callback row");
    assert_eq!(
        callback_child_rows,
        vec![
            (model42_slot, 10, 42, 44, teardown_slot, 0, 0),
            (
                downgraded.controller_chain_slots[0],
                10,
                79,
                0x56,
                0,
                teardown_slot,
                0
            ),
            (model3_slot, 3, 3, 9, 0, 0, 0),
        ]
    );

    teardown.select_campaign_entry_stage();
    teardown.step_outer_turn(PlayerCommand::default(), 0);
    assert!(teardown.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == teardown_slot
        )
    }));
    let terminal_dispatch_rows = teardown
        .dispatch_events()
        .iter()
        .filter_map(|event| match event {
            Mc2DispatchEvent::DynamicArena {
                source_slot, kind, ..
            } if matches!(
                kind,
                ArenaObjectKind::CastleChild | ArenaObjectKind::CastleController
            ) =>
            {
                Some((*source_slot, *kind))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        terminal_dispatch_rows,
        vec![
            (model42_slot, ArenaObjectKind::CastleChild),
            (
                downgraded.controller_chain_slots[0],
                ArenaObjectKind::CastleController
            ),
        ]
    );
    let live_cursor_rows = teardown.world_objects().live_arena_cursor_rows();
    let terminal_child = terminal_cursor_rows
        .iter()
        .find(|(_, _, kind)| *kind == ArenaObjectKind::CastleChild)
        .copied()
        .expect("terminal construction row");
    let terminal_controller = terminal_cursor_rows
        .iter()
        .find(|(_, _, kind)| *kind == ArenaObjectKind::CastleController)
        .copied()
        .expect("terminal controller row");
    let terminal_child_live = live_cursor_rows
        .iter()
        .find(|row| row.source_slot == terminal_child.0)
        .copied()
        .expect("stage teardown reuses the construction slot");
    assert_eq!(terminal_child_live.kind, terminal_child.2);
    assert_eq!(terminal_child_live.generation, terminal_child.1);
    assert!(!teardown.world_objects().map_chains().is_linked(terminal_child.0));
    assert!(!teardown.world_objects().slots.free_slots.contains(&terminal_child.0));
    let terminal_controller_live = live_cursor_rows
        .iter()
        .find(|row| row.source_slot == terminal_controller.0)
        .copied()
        .expect("stage teardown reuses the controller slot");
    // The source stage transition may immediately repopulate this slot
    // with the next live model-79 controller; either that controller or a
    // source-order replacement is valid, but the row must be new, linked,
    // and outside the free stack.
    assert_eq!(
        terminal_controller_live.kind,
        ArenaObjectKind::CastleController
    );
    assert_ne!(terminal_controller_live.generation, terminal_controller.1);
    assert!(
        teardown
            .world_objects()
            .map_chains()
            .is_linked(terminal_controller.0)
    );
    let terminal_post_turn_rows = terminal_cursor_rows
        .iter()
        .map(|(source_slot, generation, _)| {
            (
                *source_slot,
                *generation,
                live_cursor_rows
                    .iter()
                    .find(|row| row.source_slot == *source_slot)
                    .map(|row| (row.source_slot, row.generation, row.kind)),
                teardown.world_objects().map_chains().is_linked(*source_slot),
                teardown.world_objects().slots.free_slots.contains(source_slot),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        terminal_post_turn_rows,
        vec![
            (
                terminal_child.0,
                terminal_child.1,
                Some((
                    terminal_child_live.source_slot,
                    terminal_child_live.generation,
                    terminal_child_live.kind,
                )),
                false,
                false,
            ),
            (
                terminal_controller.0,
                terminal_controller.1,
                Some((
                    terminal_controller_live.source_slot,
                    terminal_controller_live.generation,
                    terminal_controller_live.kind,
                )),
                true,
                false,
            ),
        ]
    );
    assert_eq!(
        teardown
            .world_objects()
            .castle_children()
            .iter()
            .filter(|child| child.active)
            .map(|child| {
                (
                    child.source_entity_index,
                    child.source_class,
                    child.model,
                    child.action,
                    child.parent_entity_index,
                    child.chain_previous_slot,
                    child.chain_next_slot,
                )
            })
            .collect::<Vec<_>>(),
        vec![
            (model42_slot, 10, 42, 44, teardown_slot, 0, 0),
            (
                downgraded.controller_chain_slots[0],
                10,
                79,
                0x56,
                0,
                teardown_slot,
                0,
            ),
            (model3_slot, 3, 3, 9, 0, 0, 0),
        ]
    );

    // A final-stage teardown also completes with an exhausted arena and
    // clears the player Castle link plus the model-1 spell holder.
    let mut final_teardown = inspection
        .level2_reset_session()
        .expect("final Castle teardown session");
    let final_baseline_hash = final_teardown.world_objects().reset_hash();
    let final_baseline_holder = final_teardown.world_objects().player_spell_slot_2();
    let final_slot = final_teardown
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("final Castle");
    {
        let mut economy = final_teardown.fixture_world_objects_mut();
        economy.set_player_spell_cleanup_context(1, 4, 888);
        let castle = economy.castle.first_mut().expect("final Castle");
        castle.action = 6;
        castle.level = 1;
        castle.life = -1;
        castle.max_life = 20_000;
    }
    assert!(final_teardown.fixture_world_objects_mut().step_castle_action(final_slot));
    let destroyed = final_teardown.world_objects().castle().expect("destroyed Castle");
    assert!(!destroyed.active);
    assert_eq!((destroyed.source_word_2e, destroyed.source_word_30), (0, 5));
    assert_eq!(final_teardown.world_objects().player_castle_entity_index(), 0);
    assert_eq!(final_teardown.world_objects().player_castle_stage(), 0);
    assert_eq!(final_teardown.world_objects().player_spell_slot_2(), 0);
    assert!(
        final_teardown
            .world_objects()
            .events()
            .contains(&EconomyEvent::CastleDestroyed {
                source_entity_index: final_slot,
                killer_entity_index: 0,
            })
    );
    final_teardown.fixture_world_objects_mut().reset();
    assert_eq!(final_teardown.world_objects().reset_hash(), final_baseline_hash);
    assert_eq!(
        final_teardown.world_objects().player_spell_slot_2(),
        final_baseline_holder
    );
}

#[test]
fn level_two_bee_ordinary_hits_accumulate_before_own_callback() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::LEVEL2,
    )
    .expect("qualified semantic Level 2 campaign");
    let session = campaign.simulation_mut();
    session.select_campaign_entry_stage();
    let producer = session
        .arena
        .entities()
        .iter()
        .find(|entity| {
            entity.active
                && entity.class == 11
                && entity.model == 32
                && entity.source_id == 21
                && !entity.drawing_disabled()
        })
        .expect("real model32 group21 producer");
    let stage = usize::try_from(producer.level_gate).unwrap();
    for objective in 0..session.runtime.objectives.len() {
        session
            .runtime
            .set_objective_stage_selector_for(objective, stage, 2);
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .copied()
        .expect("real authored Bee constructor");
    let attacker = session.state.entity_index;
    let second_attacker = session
        .arena
        .entities()
        .iter()
        .find(|entity| entity.active && entity.class == 3 && entity.model == 1)
        .expect("real hostile player carrier")
        .source_id;
    {
        let mut economy = session.fixture_world_objects_mut();
        assert!(economy.submit_authored_bee_damage(bee.source_entity_index, 100, attacker));
        assert!(economy.submit_authored_bee_damage(bee.source_entity_index, 200, second_attacker));
        let pending = economy
            .bee_creatures()
            .iter()
            .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
            .unwrap();
        assert_eq!(
            (
                pending.pending_damage,
                pending.pending_attacker_entity_index
            ),
            (300, second_attacker)
        );
    }
    // The arena's real source visits consume both hits exactly once.
    // A constructor-selected linked action may defer consumption one pass.
    for _ in 0..3 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        let callback = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
            .unwrap();
        if callback.pending_attacker_entity_index == 0 {
            break;
        }
    }
    let callback = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
        .unwrap();
    assert_eq!(callback.pending_damage, 300);
    assert_eq!(callback.pending_attacker_entity_index, 0);
    assert_eq!(callback.life, bee.life.wrapping_sub(300));
    // This focused producer/consumer regression does not establish public
    // aiming, spell casting, or the full death/mana gameplay result.
}

#[test]
fn level_two_economy_dispatch_uses_one_terrain_and_reset_authority() {
    use crate::campaign::source_arena::CreatureRootOrigin;
    use crate::native_world::creatures::archer::ArcherOrigin;

    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let expected_selectors = [
        17_u8, 19, 22, 26, 29, 30, 31, 32, 33, 34, 35, 39, 40, 42, 44, 47, 50, 55, 59, 60, 62, 64,
        74,
    ];
    assert_eq!(
        inspection
            .campaign_house_build_footprints
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        expected_selectors,
    );
    for building_index in expected_selectors {
        let footprint = inspection
            .campaign_house_build_footprints
            .get(&building_index)
            .expect("qualified Level 2 House BUILD footprint");
        assert_eq!(footprint.index, building_index);
        assert_eq!(
            footprint.cells().len(),
            usize::from(footprint.width) * usize::from(footprint.height)
        );
    }

    let mut session = inspection
        .level2_reset_session()
        .expect("cache-loaded Level 2 session");
    session.select_campaign_entry_stage();
    let baseline_terrain_hash = session.terrain_hash();
    let baseline_campaign_hash = session.campaign_state_hash();
    let baseline_ordinary_hash = session.ordinary().reset_hash();
    let baseline_free_count = session.world_objects().slots.free_slots.len();
    let baseline_arena_slots = session.world_objects().live_arena_slots();
    let baseline_family_counts = (
        session
            .ordinary()
            .houses()
            .iter()
            .filter(|house| house.active)
            .count(),
        session
            .ordinary()
            .villagers()
            .iter()
            .filter(|villager| villager.active)
            .count(),
        session
            .ordinary()
            .dolmens()
            .iter()
            .filter(|dolmen| dolmen.entity().active)
            .count(),
        session.world_objects().live_arena_slots(),
    );
    let house = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|house| house.parameter.produces_villagers())
        .expect("qualified Level 2 resident-producing House");
    assert!(
        inspection
            .campaign_house_build_footprints
            .contains_key(&house.building_index)
    );

    // Possession is a source mailbox consumed by the same ordinary House
    // visit.  Its owner relation is projected into the shared economy
    // source-owner map, not a parallel test carrier.
    let possession_owner = session.state.entity_index;
    session
        .fixture_ordinary_mut()
        .submit_house_possession(house.entity_index, possession_owner, 1)
        .expect("qualified House possession mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::House { events, .. }
                if events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::Possessed {
                        entity_index,
                        owner_entity_index,
                        payload: 1,
                    } if *entity_index == house.entity_index
                        && *owner_entity_index == possession_owner
                ))
        )
    }));
    assert_eq!(
        session.world_objects().source_owner(house.entity_index),
        possession_owner
    );
    session.reset();
    assert_eq!(session.world_objects().source_owner(house.entity_index), 0);

    // The qualified owner row starts with two occupants. The existing
    // resident-entry operation supplies the third occupant before the
    // ordinary House source visit; no House row is rewritten here.
    assert_eq!(house.occupants, 2);
    assert_eq!(
        session
            .fixture_ordinary_mut()
            .houses
            .try_enter_resident(house.entity_index),
        HouseResidentEntry::Entered
    );
    session
        .fixture_ordinary_mut()
        .inject_house_damage(house.entity_index, 1, 111)
        .expect("qualified House resident damage mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::House { events, .. }
                if events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::ResidentRequested {
                        entity_index,
                        model: 4,
                        action: 33,
                        ..
                    } if *entity_index == house.entity_index
                ))
        )
    }));
    let origin = CreatureRootOrigin::HouseSpawn { house_slot: house.entity_index };
    let resident = session.creature_runtime_census()
        .roots_of_kind(CreatureKind::Archer)
        .find(|resident| resident.origin == origin && resident.living)
        .expect("resident constructor reaches shared Level 2 arena");
    let resident_slot = resident.handle.source_slot;
    let source = session.world_objects().authored_class5().iter()
        .find(|source| source.source_entity_index == resident_slot)
        .copied()
        .expect("Archer's live class-5 source row");
    // The newborn's action-33 visit consumes the House's one-point mailbox
    // before this pass returns and selects the real attacker.
    assert_eq!((source.model, source.action, source.life, source.word_0x96_150),
        (4, 34, 999, 111));
    let resident_hash = session.world_objects().reset_hash();
    let archer_origin = ArcherOrigin::HouseSpawn(house.entity_index);
    {
        let resident = session
            .arena
            .objects
            .authored_class5_archer
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == resident_slot)
            .expect("resident semantic identity remains authoritative");
        assert_eq!(resident.origin, archer_origin);
        resident.origin = ArcherOrigin::InitialPackage;
    }
    assert_ne!(session.world_objects().reset_hash(), resident_hash);
    session
        .arena
        .objects
        .authored_class5_archer
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == resident_slot)
        .expect("resident semantic identity remains restorable")
        .origin = archer_origin;
    assert_eq!(session.world_objects().reset_hash(), resident_hash);
    assert_eq!(
        session.world_objects().source_owner(resident_slot),
        0,
        "source House births leave the Archer's owner unset"
    );
    assert!(
        session
            .world_objects()
            .map_chains()
            .is_linked(resident_slot)
    );
    session.reset();

    // A rejected NewEvent allocation drops only the requested resident.
    // The live House callback has already consumed its damage mailbox,
    // changed life/occupancy, and reached the common byte-0x3E epilogue.
    assert_eq!(
        session
            .fixture_ordinary_mut()
            .houses
            .try_enter_resident(house.entity_index),
        HouseResidentEntry::Entered
    );
    session.arena.objects.slots.free_slots.clear();
    session.arena.objects.replacement_cursor_exclusions = (1_u16..1_000).collect();
    let damage_before = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .expect("damage-exhaustion House row");
    let damage_terrain_before = session.terrain_hash();
    session
        .fixture_ordinary_mut()
        .inject_house_damage(house.entity_index, 1, 111)
        .expect("damage-exhaustion mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    let damage_after = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .expect("damage-exhaustion House result");
    assert_eq!(damage_after.life, damage_before.life.wrapping_sub(1));
    assert_eq!(damage_after.occupants, damage_before.occupants - 1);
    assert_eq!(damage_after.pending_damage, 0);
    assert_eq!(damage_after.pending_attacker, 0);
    assert_eq!(damage_after.phase, damage_before.phase.wrapping_add(1));
    assert_eq!(session.terrain_hash(), damage_terrain_before);
    assert!(session.world_objects().house_residents().is_empty());
    assert!(!session.creature_runtime_census().roots_of_kind(CreatureKind::Archer)
        .any(|resident| resident.origin == origin));
    assert!(session.world_objects().map_chains().is_linked(house.entity_index));
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Error { source_slot, .. }
            if *source_slot == house.entity_index
    )));
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::House { source_slot, events, .. }
            if *source_slot == house.entity_index
                && events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::ResidentRequested {
                        attacker_entity_index: 111,
                        ..
                    }
                ))
    )));
    session.reset();

    // The periodic source branch consumes an eligibility draw and then a
    // resident-selection draw before NewEvent is attempted. Exhausting the
    // allocator must not rewind either draw.
    let periodic_capacity = house.capacity;
    assert!(periodic_capacity > 5);
    let periodic_seed = (0..=u16::MAX)
        .find(|seed| {
            let after_eligibility = next_rng16(*seed);
            i32::from(after_eligibility % periodic_capacity.cast_unsigned())
                > i32::from(periodic_capacity) - (i32::from(periodic_capacity) >> 4) - 2
        })
        .expect("qualified House has an eligible periodic RNG seed");
    {
        let mut ordinary = session.fixture_ordinary_mut();
        let periodic = ordinary
            .house_mut(house.entity_index)
            .expect("periodic House row");
        periodic.phase = 0;
        periodic.occupants = i32::from(periodic_capacity);
        periodic.rng = periodic_seed;
    }
    session.arena.objects.slots.free_slots.clear();
    session.arena.objects.replacement_cursor_exclusions = (1_u16..1_000).collect();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let periodic_after = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .expect("periodic House result");
    assert_eq!(
        periodic_after.rng,
        next_rng16(next_rng16(periodic_seed))
    );
    assert_eq!(periodic_after.occupants, i32::from(periodic_capacity));
    assert_eq!(periodic_after.phase, 1);
    assert!(session.world_objects().house_residents().is_empty());
    assert!(!session.creature_runtime_census().roots_of_kind(CreatureKind::Archer)
        .any(|resident| resident.origin == origin));
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Error { source_slot, .. }
            if *source_slot == house.entity_index
    )));
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::House { source_slot, events, .. }
            if *source_slot == house.entity_index
                && events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::ResidentRequested {
                        attacker_entity_index: 0,
                        ..
                    }
                ))
    )));
    session.reset();

    // Source NewEvent exhaustion skips only the requested resident. The
    // House occupant/RNG mutation, terrain removal, draw-disable, and
    // UpdateEntities byte-0x3E epilogue remain committed.
    session
        .fixture_ordinary_mut()
        .inject_house_damage(house.entity_index, house.life.wrapping_add(1), 111)
        .expect("exhaustion House damage mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    let failed_house = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .expect("failed House source row");
    let mut expected_removal_terrain = session.canonical_terrain().clone();
    let expected_removal = expected_removal_terrain
        .apply_house_removal(
            failed_house.position,
            failed_house.rng,
            failed_house.occupants,
            failed_house.parameter.produces_villagers(),
            inspection
                .campaign_house_build_footprints
                .get(&failed_house.building_index)
                .expect("qualified removal footprint"),
        )
        .expect("independent source-shaped House removal result");

    // Definition/terrain failures are different from ordinary NewEvent
    // exhaustion: they abort the scheduler visit and restore the complete
    // pre-turn simulation snapshot, leaving only one typed error receipt.
    let mut malformed = session.clone();
    assert!(
        malformed
            .fixture_ordinary_mut()
            .house_build_footprints
            .remove(&house.building_index)
            .is_some()
    );
    let malformed_live_before = malformed.session.state.live.clone();
    let malformed_terrain_before = malformed.terrain_hash();
    let malformed_ordinary_before = malformed.ordinary().reset_hash();
    let malformed_economy_before = malformed.world_objects().reset_hash();
    let malformed_map_before = malformed.world_objects().map_chains().linked_entity_indices();
    let malformed_house_before = malformed
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .expect("malformed-footprint House before visit");
    malformed.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(malformed.session.state.live, malformed_live_before);
    assert_eq!(malformed.terrain_hash(), malformed_terrain_before);
    assert_eq!(malformed.ordinary().reset_hash(), malformed_ordinary_before);
    assert_eq!(malformed.world_objects().reset_hash(), malformed_economy_before);
    assert_eq!(
        malformed.world_objects().map_chains().linked_entity_indices(),
        malformed_map_before
    );
    assert_eq!(
        malformed
            .ordinary()
            .houses()
            .iter()
            .copied()
            .find(|candidate| candidate.entity_index == house.entity_index),
        Some(malformed_house_before)
    );
    assert_eq!(
        malformed
            .dispatch_events()
            .iter()
            .filter(|event| matches!(
                event,
                Mc2DispatchEvent::Error { source_slot, .. }
                    if *source_slot == house.entity_index
            ))
            .count(),
        1
    );
    assert!(!malformed.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::House { source_slot, .. }
            if *source_slot == house.entity_index
    )));

    let mut prefix = session.clone();
    let prefix_slot = *prefix
        .world_objects()
        .slots.free_slots
        .last()
        .expect("one ordinary NewEvent slot for prefix proof");
    prefix.arena.objects.slots.free_slots = vec![prefix_slot];
    prefix.arena.objects.replacement_cursor_exclusions = (1_u16..1_000).collect();
    prefix.step_outer_turn(PlayerCommand::default(), 0);
    let position = expected_removal.residents[0].position;
    let resident_tile = (position.y & 0xff00) | (position.x >> 8);
    let mut expected_prefix_terrain = expected_removal_terrain.clone();
    // The terrain-only reference does not perform NewEvent. The successful
    // prefix allocation links the first resident at the head of its cell.
    expected_prefix_terrain.planes.entity_indices[usize::from(resident_tile)] =
        prefix_slot as i16;
    assert_eq!(prefix.canonical_terrain(), &expected_prefix_terrain);
    assert_eq!(
        prefix.world_objects().map_chains().tile_head(resident_tile),
        prefix_slot
    );
    let prefix_house = prefix
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .expect("one-slot prefix House tombstone");
    assert_eq!(prefix_house.rng, expected_removal.final_rng);
    assert_eq!(prefix_house.occupants, expected_removal.final_occupants);
    let prefix_residents = prefix
        .creature_runtime_census()
        .entries()
        .iter()
        .filter(|resident| resident.origin == origin)
        .map(|resident| (resident.kind, resident.handle.source_slot))
        .collect::<Vec<_>>();
    assert_eq!(prefix_residents, [(CreatureKind::Archer, prefix_slot)]);
    let prefix_archer = prefix
        .world_objects()
        .authored_class5()
        .iter()
        .find(|resident| resident.source_entity_index == prefix_slot)
        .expect("ordinary Archer owns the successful prefix birth");
    assert_eq!(
        (prefix_archer.model, prefix_archer.action, prefix_archer.life),
        (4, 34, 999)
    );
    assert!(prefix.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::House { source_slot, events, .. }
            if *source_slot == house.entity_index
                && events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::RemoveFootprint { .. }
                ))
    )));

    session.arena.objects.slots.free_slots.clear();
    session.arena.objects.replacement_cursor_exclusions = (1_u16..1_000).collect();
    let failed_terrain_hash = session.terrain_hash();
    let failed_map = session.world_objects().map_chains().linked_entity_indices();
    let failed_source_rng = session.world_objects().source_rng.clone();
    let failed_global_rng = session.world_objects().global_rng;
    let failed_live_arena = session.world_objects().live_arena_slots();
    let failed_house_owner = session.world_objects().source_owner(house.entity_index);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Error { source_slot, .. }
            if *source_slot == house.entity_index
    )));
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::House { source_slot, events, .. }
                if *source_slot == house.entity_index
                    && events.iter().any(|event| matches!(
                        event,
                        HouseStepEvent::RemoveFootprint { .. }
                    ))
        )
    }));
    let removed_house = session
        .ordinary()
        .houses()
        .iter()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .copied()
        .expect("removed House tombstone");
    assert!(!removed_house.active);
    assert_eq!(removed_house.action, 53);
    assert_eq!(removed_house.phase, failed_house.phase.wrapping_add(1));
    assert_eq!(removed_house.rng, expected_removal.final_rng);
    assert_eq!(removed_house.occupants, expected_removal.final_occupants);
    assert_eq!(session.world_objects().house_residents().len(), 0);
    assert_eq!(session.canonical_terrain(), &expected_removal_terrain);
    assert_ne!(session.terrain_hash(), failed_terrain_hash);
    assert_eq!(session.world_objects().source_rng, failed_source_rng);
    assert_eq!(
        session.world_objects().global_rng,
        next_rng32(failed_global_rng)
    );
    assert_eq!(session.world_objects().live_arena_slots(), failed_live_arena);
    assert_eq!(
        session.world_objects().source_owner(house.entity_index),
        failed_house_owner
    );
    assert_eq!(
        session.world_objects().map_chains().linked_entity_indices(),
        failed_map,
        "DisableEntityDrawing retains the House map link through the dispatch pass"
    );
    let hidden_raw = &session.arena.entities[usize::from(house.entity_index)];
    assert!(hidden_raw.active);
    assert_eq!(hidden_raw.class, 10);
    assert!(hidden_raw.drawing_disabled());
    assert_eq!(
        session.arena.objects.owner_class.get(&house.entity_index),
        Some(&10)
    );
    assert!(!session.world_objects().slots.free_slots.contains(&house.entity_index));
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!session.world_objects().map_chains().is_linked(house.entity_index));
    assert!(session.world_objects().slots.free_slots.contains(&house.entity_index));
    let reclaimed_raw = &session.arena.entities[usize::from(house.entity_index)];
    assert!(!reclaimed_raw.active);
    assert_eq!(reclaimed_raw.class, 0);
    assert!(
        !session
            .arena
            .objects
            .owner_class
            .contains_key(&house.entity_index)
    );
    assert_eq!(session.world_objects().source_owner(house.entity_index), 0);
    assert_eq!(
        session.world_objects().slots.values.get(&house.entity_index),
        Some(&expected_removal.final_rng),
        "sub_57F20 preserves the reclaimed House RNG in the free-row carrier"
    );
    session.reset();
    assert_eq!(session.terrain_hash(), baseline_terrain_hash);
    assert_eq!(session.campaign_state_hash(), baseline_campaign_hash);

    // Action-53 returns source-ordered resident constructors as part of
    // the same ordinary removal transaction.
    session
        .fixture_ordinary_mut()
        .inject_house_damage(house.entity_index, house.life.wrapping_add(1), 111)
        .expect("qualified House damage mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    let expected_birth_slots = session
        .world_objects()
        .slots
        .free_slots
        .iter()
        .rev()
        .take(2)
        .copied()
        .collect::<Vec<_>>();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::House { events, .. }
                if events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::RemoveFootprint { entity_index, .. }
                        if *entity_index == house.entity_index
                ))
        )
    }));
    assert_ne!(session.terrain_hash(), baseline_terrain_hash);
    let removal_residents = session
        .creature_runtime_census()
        .entries()
        .iter()
        .filter(|resident| resident.origin == origin)
        .map(|resident| (resident.handle.source_slot, resident.raw_model.unwrap()))
        .collect::<Vec<_>>();
    let mut expected_births = vec![(expected_birth_slots[0], 4), (expected_birth_slots[1], 12)];
    expected_births.sort_unstable();
    assert_eq!(removal_residents, expected_births);
    let dispatched_resident_slots = session
        .dispatch_events()
        .iter()
        .filter_map(|event| match event {
            Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::HouseResident | ArenaObjectKind::AuthoredClass5,
                ..
            } if expected_birth_slots.contains(source_slot) => Some(*source_slot),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        dispatched_resident_slots,
        expected_births.iter().map(|&(slot, _)| slot).collect::<Vec<_>>()
    );
    let arena_map = session.world_objects().map_chains();
    for (slot, model) in removal_residents {
        assert!(arena_map.is_linked(slot));
        let position = if model == 4 {
            session
                .world_objects()
                .authored_class5()
                .iter()
                .find(|resident| resident.source_entity_index == slot)
                .unwrap()
                .position
        } else {
            session
                .world_objects()
                .house_residents()
                .iter()
                .find(|resident| resident.source_entity_index == slot)
                .unwrap()
                .position
        };
        let tile = (position.y & 0xff00) | (position.x >> 8);
        assert_eq!(
            session.canonical_terrain().planes.entity_indices[usize::from(tile)],
            arena_map.tile_head(tile) as i16
        );
    }
    let replay_dispatch = session.dispatch_events().to_vec();
    let replay_terrain_hash = session.terrain_hash();
    let replay_campaign_hash = session.campaign_state_hash();
    let replay_ordinary_hash = session.ordinary().reset_hash();

    session.reset();
    assert_eq!(session.terrain_hash(), baseline_terrain_hash);
    assert_eq!(session.campaign_state_hash(), baseline_campaign_hash);
    assert_eq!(session.ordinary().reset_hash(), baseline_ordinary_hash);
    assert_eq!(session.world_objects().slots.free_slots.len(), baseline_free_count);
    assert_eq!(session.world_objects().live_arena_slots(), baseline_arena_slots);
    assert!(session.world_objects().house_residents().is_empty());
    assert_eq!(
        (
            session
                .ordinary()
                .houses()
                .iter()
                .filter(|house| house.active)
                .count(),
            session
                .ordinary()
                .villagers()
                .iter()
                .filter(|villager| villager.active)
                .count(),
            session
                .ordinary()
                .dolmens()
                .iter()
                .filter(|dolmen| dolmen.entity().active)
                .count(),
            session.world_objects().live_arena_slots(),
        ),
        baseline_family_counts
    );

    session
        .fixture_ordinary_mut()
        .inject_house_damage(house.entity_index, house.life.wrapping_add(1), 111)
        .expect("replay House damage mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.dispatch_events(), replay_dispatch.as_slice());
    assert_eq!(session.terrain_hash(), replay_terrain_hash);
    assert_eq!(session.campaign_state_hash(), replay_campaign_hash);
    assert_eq!(session.ordinary().reset_hash(), replay_ordinary_hash);
}

#[test]
fn level_two_direct_arena_cursor_matches_census_through_reclaim_and_reuse() {
    fn assert_matches_census(economy: &WorldObjectState) {
        let before = economy.clone();
        let expected = economy.live_arena_cursor_rows();
        for slot in (0..=1_000).chain(std::iter::once(u16::MAX)) {
            assert_eq!(
                economy.live_arena_cursor_row(slot),
                expected.iter().find(|row| row.source_slot == slot).copied(),
                "direct cursor differs at source slot {slot}"
            );
        }
        for row in expected {
            assert_eq!(economy.live_arena_cursor_row(row.source_slot), Some(row));
        }
        assert_eq!(economy, &before, "cursor queries are observational");
    }

    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let terrain = SessionTerrain::from_inspection(&inspection);
    let mut economy = inspection
        .level2_reset_session()
        .expect("qualified reset session")
        .world_objects()
        .clone();
    assert_matches_census(&economy);

    let slot = u16::try_from(
        economy
            .spawn_mana_sphere_from_death(77, Position::default(), 0, 0x1234, 500, 111, &terrain)
            .expect("ordinary sphere allocation"),
    )
    .expect("source slot fits");
    let generation = economy.slot_generation(slot);
    let original_sphere = economy
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .cloned()
        .expect("allocated sphere");
    assert_eq!(
        economy
            .live_arena_cursor_row(slot)
            .map(|row| (row.kind, row.generation)),
        Some((ArenaObjectKind::ManaSphere, generation))
    );
    assert_matches_census(&economy);

    let normal_hash = economy.reset_hash();
    assert_eq!(original_sphere.action, 41);
    assert!(economy.set_mana_sphere_action(slot, 205));
    assert_eq!(
        economy.live_arena_class_action(slot, ArenaObjectKind::ManaSphere),
        Some((10, 205)),
        "the next visit reads the current replacement's selector"
    );
    assert_ne!(economy.reset_hash(), normal_hash);
    assert!(economy.set_mana_sphere_action(slot, 41));
    assert_eq!(economy.reset_hash(), normal_hash);
    assert!(economy.set_mana_sphere_action(slot, 205));
    let phase = original_sphere.phase;
    assert!(economy.hide_dynamic_invalid_selector(slot));
    let hidden = economy
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .unwrap();
    assert_eq!(hidden.phase, phase);
    assert!(hidden.pending_delete);
    assert_ne!(hidden.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(
        economy
            .live_arena_cursor_row(slot)
            .map(|row| row.generation),
        Some(generation),
        "hidden active rows retain their identity until source cleanup"
    );
    assert_matches_census(&economy);
    let prior_free = economy.slots.free_slots.clone();
    economy.rebuild_free_arena(&prior_free);
    assert!(economy.live_arena_cursor_row(slot).is_some());
    assert!(!economy.slots.free_slots.contains(&slot));
    economy.reclaim_inactive_slots_at_source_boundary();
    assert_eq!(economy.live_arena_cursor_row(slot), None);
    assert!(!economy.set_mana_sphere_action(slot, 205));
    assert!(economy.slots.free_slots.contains(&slot));
    assert!(!economy.map_chains().is_linked(slot));
    assert_matches_census(&economy);

    let replacement = economy
        .allocate_spell_replacement(11, 38, Position::default())
        .expect("ordinary replacement allocation reuses reclaimed LIFO slot");
    assert_eq!(replacement.source_entity_index, slot);
    let next_generation = economy.slot_generation(slot);
    assert_eq!(next_generation, generation.wrapping_add(1));
    assert_eq!(
        economy
            .live_arena_cursor_row(slot)
            .map(|row| (row.kind, row.generation)),
        Some((ArenaObjectKind::SpellReplacement, next_generation))
    );
    assert_matches_census(&economy);

    // Deliberately overlap typed carriers only in this census comparison:
    // the old BTreeMap overwrites the earlier sphere with the later spell
    // replacement. A direct lookup must not return its first match.
    let mut overlap = economy.clone();
    overlap.spheres.push(original_sphere);
    assert_eq!(
        overlap.live_arena_cursor_row(slot).map(|row| row.kind),
        Some(ArenaObjectKind::SpellReplacement)
    );
    assert_matches_census(&overlap);
    overlap
        .spell_replacements
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .expect("overlapping replacement")
        .active = false;
    assert_eq!(
        overlap
            .live_arena_cursor_row(slot)
            .map(|row| (row.kind, row.generation)),
        Some((ArenaObjectKind::ManaSphere, next_generation)),
        "inactive later carriers cannot overwrite the surviving active row"
    );
    assert_matches_census(&overlap);

    // Exercise the actual selector resolver and scheduler cleanup, rather
    // than treating the direct carrier operation above as dispatch proof.
    let mut scheduled = inspection.level2_reset_session().unwrap();
    let scheduled_slot = scheduled
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, Position::default(), 0, 0x1234, 500, 111)
        .unwrap() as u16;
    assert!(
        scheduled
            .fixture_world_objects_mut()
            .set_mana_sphere_action(scheduled_slot, 205)
    );
    scheduled.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !scheduled
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
        "{:?}",
        scheduled.dispatch_events()
    );
    let receipts = scheduled.cf10_production_schedule_receipts();
    assert!(receipts.iter().any(|receipt| matches!(
        receipt,
        crate::campaign::schedule::ScheduleReceipt::CleanupCompleted { slot, .. }
            if *slot == scheduled_slot
    )));
    assert!(!receipts.iter().any(|receipt| matches!(
        receipt,
        crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot, .. }
            | crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted { slot, .. }
            if *slot == scheduled_slot
    )));
    let hidden = scheduled
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == scheduled_slot)
        .expect("the terminal class10 visit retains its hidden row through this pass");
    assert!(hidden.pending_delete);
    assert_ne!(hidden.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(
        hidden.phase, scheduled_slot as u8,
        "invalid selector has no phase tail"
    );
    let hidden_generation = scheduled.world_objects().slot_generation(scheduled_slot);
    scheduled.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !scheduled.world_objects().spheres().iter().any(|sphere| {
            sphere.source_entity_index == scheduled_slot
                && scheduled.world_objects().slot_generation(scheduled_slot) == hidden_generation
        }),
        "the following class10 boundary reclaims this generation; later births may reuse its address"
    );
}

#[test]
fn level_two_economy_sound_receipts_pin_source_owner_channel_and_negatives() {
    // The row214 -> group20 births require the descriptor's semantic
    // creature bindings, as in the owning group20 production-chain test.
    let mut session = crate::native_world::tests::level_two_campaign_session();

    // AUD-L2-036: the qualified Quickfair callback latches sound before
    // its three shape-cell RNG branches. Drive the real row-214 ->
    // group-20 source chain; no allocator or narrative helper is used.
    let authored_features = session.mission.authored_features().to_vec();
    let feature_position = |index: u16| {
        authored_features
            .iter()
            .copied()
            .find(|feature| feature.index == index)
            .expect("qualified Quickfair source-chain row")
            .world_position(0)
    };
    let player = session.state.entity_index;
    session.set_entity_position(player, feature_position(11)).unwrap();
    session.runtime.objectives[0].stage_selectors[1] = 2;
    session.runtime.objectives[0].stage_selectors[2] = 2;
    session.step_outer_turn(PlayerCommand::default(), 0);
    session.runtime.objectives[0].stage_selectors[3] = 2;
    // A group-17 or group-18 birth below the running cursor first fires on
    // the following pass. Keep the source chain intact through row 214.
    for _ in 0..3 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.world_objects().authored_switch_producers().iter().any(|s| s.authored_index == 214) {
            break;
        }
    }
    assert!(
        session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .any(|source| source.authored_index == 214)
    );
    let first_sequence = session.effect_journal().cursor(0).next_sequence;
    session.set_entity_position(player, feature_position(214)).unwrap();
    let expected_group20 = [
        216_u16, 217, 218, 219, 220, 221, 222, 223, 232, 233, 234, 235,
    ];
    let mut activated = false;
    for _ in 0..8 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 20,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == expected_group20
            )
        }) {
            activated = true;
            break;
        }
    }
    assert!(activated, "row 214 must activate group 20 in production");
    // The descriptor constructs RadialExplosion in the source arena. Its
    // callback publishes sound directly to Flight at the actual slot.
    let position = feature_position(216);
    let quickfair = session.entities().iter().find(|row| {
        row.active && (row.class, row.model, row.action) == (10, 1, 1)
            && (row.position.x, row.position.y) == (position.x, position.y)
    }).expect("authored row 216 produced its Quickfair");
    let slot = quickfair.index;
    if quickfair.control_flags & 2 == 0 {
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let sounds_since = |simulation: &Mc2Simulation, first: u64| {
        simulation.effect_journal().records().iter().filter(|record| {
            record.sequence >= first && matches!(record.effect,
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::AmbientFireStart,
                    entity_index, player_index: -1, sound_id: 3,
                }) if entity_index == slot)
        }).count()
    };
    assert_eq!(sounds_since(&session, first_sequence), 1,
        "the production Quickfair callback emits one sound-3 receipt");

    // A following callback does not duplicate the latch. A negative-life
    // visit hides the row before either the latch or its three RNG branches.
    let next = session.effect_journal().cursor(0).next_sequence;
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(sounds_since(&session, next), 0);
    let row = &mut session.session.state.live.arena.entities[usize::from(slot)];
    assert_eq!((row.class, row.model, row.action), (10, 1, 1));
    let rng = row.entity_rng;
    row.set_life(-1);
    row.set_control_flags(row.control_flags & !2);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let row = &session.entities()[usize::from(slot)];
    assert!(row.drawing_disabled());
    assert_eq!(row.entity_rng, rng);
    assert_eq!(sounds_since(&session, next), 0);

    // AUD-L2-056/057: both accepted possession branches carry the house
    // source as the handler slot and v7/v8 as the exact owner argument.
    session.reset();
    let blocked_house = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|house| house.parameter.possession_blocked())
        .expect("pinned BLDGPRM possession negative");
    let blocked_owner = session.state.entity_index;
    assert!(
        session
            .fixture_ordinary_mut()
            .submit_house_possession(blocked_house.entity_index, blocked_owner, 1)
            .is_err()
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Economy {
                event: EconomyEvent::PreparedSound { sound_id: 4, .. },
                ..
            }
        )
    }));
    session.reset();
    let house = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|house| house.parameter.produces_villagers())
        .expect("qualified Level 2 possession house");
    let owner = session.state.entity_index;
    session
        .fixture_ordinary_mut()
        .submit_house_possession(house.entity_index, owner, 1)
        .expect("payload-one house possession mailbox");
    let sound_start = session.effect_journal().records().len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Economy {
                source_slot,
                event: EconomyEvent::PreparedSound {
                    source_entity_index,
                    entity_index,
                    player_index: -1,
                    sound_id: 4,
                },
                ..
            } if *source_slot == house.entity_index
                && *source_entity_index == house.entity_index
                && *entity_index == owner
        )
    }));
    crate::campaign::journal::assert_unmuted_economy_sound_bridge(
        &session.effect_journal().records()[sound_start..], 4,
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Economy {
                source_slot,
                event: EconomyEvent::PreparedSound { sound_id: 4, .. },
                ..
            } if *source_slot == house.entity_index
        )
    }));
    session.reset();
    session
        .fixture_ordinary_mut()
        .submit_house_possession(house.entity_index, owner, 0)
        .expect("payload-zero house possession mailbox");
    let sound_start = session.effect_journal().records().len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Economy {
                source_slot,
                event: EconomyEvent::PreparedSound {
                    source_entity_index,
                    entity_index,
                    player_index: -1,
                    sound_id: 4,
                },
                ..
            } if *source_slot == house.entity_index
                && *source_entity_index == house.entity_index
                && *entity_index == owner
        )
    }));
    crate::campaign::journal::assert_unmuted_economy_sound_bridge(
        &session.effect_journal().records()[sound_start..], 4,
    );
    session.reset();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Economy {
                event: EconomyEvent::PreparedSound { sound_id: 4, .. },
                ..
            }
        )
    }));
}
