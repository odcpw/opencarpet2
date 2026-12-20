use super::*;

#[test]
fn castle_construction_uses_each_owners_generation_bound_coefficients() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).expect("Level 2 package");
    let mut session = inspection.level2_reset_session().expect("Level 2 session");
    let owner_a = inspection.players()[0].entity_index;
    let owner_b = inspection.players()[1].entity_index;
    let a = session.fixture_world_objects_mut().build_castle(Position::default(), owner_a).unwrap();
    let b = session.fixture_world_objects_mut().build_castle(Position { x: 0x5000, y: 0x5000, z: 0 }, owner_b).unwrap();
    assert!(session.fixture_world_objects_mut().set_castle_stage_coefficient_for_owner(owner_a, 1, 128));
    assert!(session.fixture_world_objects_mut().set_castle_stage_coefficient_for_owner(owner_b, 1, 512));
    assert!(session.fixture_world_objects_mut().set_castle_controller_coefficient_for_owner(owner_a, 1, 3));
    assert!(session.fixture_world_objects_mut().set_castle_controller_coefficient_for_owner(owner_b, 1, 7));
    assert!(session.fixture_world_objects_mut().start_castle_construction(a));
    assert!(session.fixture_world_objects_mut().start_castle_construction(b));
    assert!(session.fixture_world_objects_mut().step_castle_action(a));
    assert!(session.fixture_world_objects_mut().step_castle_action(b));
    assert_eq!(session.world_objects().castle_at(a).unwrap().max_life, 10_000);
    assert_eq!(session.world_objects().castle_at(b).unwrap().max_life, 40_000);
    for (owner, expected) in [(owner_a, 3), (owner_b, 7)] {
        let controller = session.world_objects().castle_children().iter()
            .find(|row| row.active && row.model == 79 && row.owner_entity_index == owner)
            .expect("owner's stage controller");
        assert_eq!(controller.source_byte_43, expected);
    }
    let generation = session.world_objects().slot_generation(owner_b);
    session.fixture_world_objects_mut().slots.slot_generations.insert(owner_b, generation.wrapping_add(1));
    assert_eq!(session.world_objects().castle_stage_coefficient_for_owner(owner_b, 1), 256);
    assert_eq!(session.world_objects().castle_controller_coefficients_for_owner(owner_b)[1], 1);
    assert_eq!(session.world_objects().castle_stage_coefficient_for_owner(owner_a, 1), 128);
}

#[test]
fn ordinary_level_23_materializes_source_house_27_and_runs_construction() {
    let package = std::env::var_os("MC_LEVEL23_PACKAGE").map_or_else(
        || crate::campaign::test_fixtures::installed_ordinary_package(23),
        PathBuf::from,
    );
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::ordinary(23).unwrap(),
    ).expect("ordinary Level 23 owner package");
    let house = campaign.simulation().ordinary().houses().iter()
        .find(|house| house.entity_index == 1)
        .copied().expect("actual reset house at source slot 1");
    assert_eq!((house.building_index, house.action), (27, crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION));
    assert_eq!((house.parameter.life_mana_scalar, house.parameter.flags, house.parameter.destruction_successor), (138, 8, 41));
    for selector in [27, 41, 49] {
        assert!(campaign.simulation().ordinary().house_build_footprints.contains_key(&selector), "real BUILD closure lacks {selector}");
    }
    let empty = &campaign.simulation().ordinary().house_build_footprints[&16];
    assert_eq!((empty.width, empty.height, empty.cells()), (1, 1, &[[0xff, 0xff]][..]), "source BUILD loader doubles dimensions before VGA halves them");
    campaign.step(PlayerCommand::default(), 0);
    let dispatch_errors = campaign.simulation().dispatch_events().iter().filter(|event| matches!(event,
        Mc2DispatchEvent::Error { .. }
    )).collect::<Vec<_>>();
    assert!(!dispatch_errors.iter().any(|event| matches!(event,
        Mc2DispatchEvent::Error { source_slot: 1, .. }
    )), "house 27 dispatch errors: {dispatch_errors:?}");
    assert!(campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::House { source_slot: 1, events, .. }
            if events.iter().any(|event| matches!(event,
                HouseStepEvent::ConstructionPass { .. } | HouseStepEvent::ConstructionCompleted { .. }
            ))
    )), "ordinary source scheduler must run house 27's real BUILD consumer; errors: {dispatch_errors:?}; house: {:?}", campaign.simulation().ordinary().houses().iter().find(|house| house.entity_index == 1));
    assert!(!campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::Error { source_slot: 1, .. }
    )));
}

#[test]
fn ordinary_level_23_imports_linked_castles_and_construction_children() {
    let package = std::env::var_os("MC_LEVEL23_PACKAGE").map_or_else(
        || {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/creatures-20261104-integration/current-owner-package/level23")
        },
        PathBuf::from,
    );
    let campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::ordinary(23).unwrap(),
    )
    .expect("ordinary Level 23 owner package");
    let session = campaign.simulation();
    let economy = session.world_objects();
    let expected = [
        (425, 450, 1, 8_500, 0),
        (451, 476, 1, 5_000, 612),
        (477, 503, 5, 78_600, 613),
        (504, 530, 5, 78_600, 614),
        (531, 557, 5, 78_600, 615),
        (558, 584, 6, 158_200, 616),
        (585, 611, 7, 317_400, 617),
    ];
    for (owner, slot, level, mana, child) in expected {
        let root = economy
            .castle_for_owner(owner)
            .expect("imported owner Castle");
        assert_eq!(
            (
                root.source_entity_index,
                root.level,
                root.mana,
                root.construction_slot
            ),
            (slot, level, mana, child)
        );
        assert_eq!(root.player_entity_index, 0, "retain the actual source action-5 mana relation");
        assert!(!session.source_arena().entities[usize::from(slot)].active);
        if child != 0 {
            assert!(economy.castle_children().iter().any(|row| row.active
                && row.source_entity_index == child
                && row.parent_entity_index == slot
                && (row.source_class, row.model, row.action) == (10, 42, 44)));
            assert!(!session.source_arena().entities[usize::from(child)].active);
        }
    }
    assert_eq!(economy.live_castles().count(), expected.len());
}

#[test]
fn castle_build_source_cells_preserve_stage_axes_and_zero_delta_clearance() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut terrain = SessionTerrain::from_inspection(&inspection);
    terrain.map_type = MapType::Day;
    terrain.planes.ground_heights.fill(100);
    terrain.planes.terrain_types.fill(1);
    let position = Position { x: 20 << 8, y: 30 << 8, z: 100 << 5 };
    let prior = CastleBuildFootprint::from_owner_cells(1, 2, 4, &[0xff, 1].repeat(8)).unwrap();
    let current = CastleBuildFootprint::from_owner_cells(2, 8, 8, &[0xff, 0xff].repeat(64)).unwrap();
    let mut visits = Vec::new();
    terrain.apply_castle_construction(position, 1, &[prior, current.clone()], |stage, x, y| {
        visits.push((stage, x, y));
        Ok(())
    }).unwrap();
    let expected = (0..2).flat_map(|row| (0..4).map(move |column| (1, 18 + column, 29 + row)))
        .chain((0..8).flat_map(|row| (0..8).map(move |column| (2, 16 + column, 26 + row))))
        .collect::<Vec<_>>();
    assert_eq!(visits, expected, "all prior ff-material cells are still visited in source axes/order");
    for y in 26..34 {
        for x in 16..24 {
            assert_eq!(terrain.planes.ground_heights[terrain_index(x, y)],
                if (18..22).contains(&x) && (29..31).contains(&y) { 101 } else { 100 });
        }
    }
    let mut cave = terrain.clone();
    cave.map_type = MapType::Cave;
    cave.planes.ground_heights.fill(20);
    cave.planes.secondary_heights.fill(100);
    cave.planes.angles.fill(8);
    let rng = cave.terrain_rng;
    cave.apply_castle_construction(Position { z: 50 << 5, ..position }, 1,
        std::slice::from_ref(&current), |_, _, _| Ok(())).unwrap();
    for y in 26..34 {
        for x in 16..24 {
            let index = terrain_index(x, y);
            assert_eq!(cave.planes.ground_heights[index], 20);
            assert_eq!(cave.planes.secondary_heights[index], 150, "Cave ff cell uses construction base");
            assert_eq!(cave.planes.angles[index] & 8, 0);
        }
    }
    assert_eq!(cave.terrain_rng, rng, "zero deltas do not run topology RNG");
    terrain.planes.angles.fill(8);
    terrain.apply_castle_construction(position, 2, std::slice::from_ref(&current), |_, _, _| Ok(())).unwrap();
    assert!((26..34).all(|y| (16..24).all(|x| terrain.planes.angles[terrain_index(x, y)] & 8 == 0)));
    let before = terrain.clone();
    let oversized = CastleBuildFootprint::from_owner_cells(1, 10, 10, &[0xff, 0xff].repeat(100)).unwrap();
    let mut callbacks = 0;
    assert!(terrain.apply_castle_construction(position, 1, &[oversized, current], |_, _, _| {
        callbacks += 1; Ok(())
    }).is_err());
    assert_eq!(callbacks, 0, "invalid geometry is rejected before actor writes");
    assert_eq!(terrain, before);
    // Source scratch offsets are linear: a 4x6 current BUILD overlaps its
    // adjacent scratch rows while every address still lies inside 24 words.
    let narrow = CastleBuildFootprint::from_owner_cells(1, 4, 6, &[0xff, 1].repeat(24)).unwrap();
    terrain.planes.ground_heights.fill(100);
    let mut visits = Vec::new();
    terrain.apply_castle_construction(position, 1, &[narrow], |stage, x, y| {
        visits.push((stage, x, y)); Ok(())
    }).unwrap();
    assert_eq!(visits, (0..4).flat_map(|row| (0..6).map(move |column| (1, 17 + column, 28 + row))).collect::<Vec<_>>());
    for index in 0..24 {
        let tile = terrain_index(18 + (index % 4) as u8, 27 + (index / 4) as u8);
        assert_eq!(terrain.planes.ground_heights[tile], if (3..=20).contains(&index) { 101 } else { 100 });
    }
}

#[test]
fn level_two_castle_root_positions_follow_source_grid_and_anchor_vector() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let terrain = SessionTerrain::from_inspection(&inspection);
    let footprint = CastleBuildFootprint::from_owner_cells(1, 8, 8, &[0xff; 128])
        .expect("source 8x8 BUILD vector");
    let projectile = Position {
        x: 0x13_45,
        y: 0x56_78,
        z: 1_234,
    };
    // Make the selector error observable: every candidate 4x4 and 8x8
    // perimeter cell is high, except `(16,82)`, which belongs only to
    // the consumer-effective 8x8 boundary. A second VGA-halving pass
    // therefore reports 200*32 instead of the source 0*32 anchor.
    let mut boundary_terrain = terrain.clone();
    for (width, height) in [(8_u8, 8_u8), (4, 4)] {
        let center_x = 20_u8;
        let center_y = 86_u8;
        let start_x = center_x - width / 2;
        let start_y = center_y - height / 2;
        for offset in 0..width {
            boundary_terrain.planes.ground_heights[terrain_index(start_x + offset, start_y)] = 200;
            boundary_terrain.planes.ground_heights
                [terrain_index(start_x + offset, start_y + height)] = 200;
        }
        for offset in 0..height {
            boundary_terrain.planes.ground_heights[terrain_index(start_x, start_y + offset)] = 200;
            boundary_terrain.planes.ground_heights
                [terrain_index(start_x + width, start_y + offset)] = 200;
        }
    }
    boundary_terrain.planes.ground_heights[terrain_index(16, 82)] = 0;
    let (boundary_root, boundary_anchor) =
        castle_root_positions(&boundary_terrain, &footprint, projectile);
    assert_eq!((boundary_root.x, boundary_root.y), (0x14_00, 0x56_00));
    assert_eq!(boundary_anchor.z, 0);
    let (_, halved_anchor) = castle_root_positions_with_resolution(
        &boundary_terrain,
        &footprint,
        projectile,
        true,
    );
    assert_eq!(halved_anchor.z, 200 * 32);
    let (root, anchor) = castle_root_positions(&terrain, &footprint, projectile);
    assert_eq!((root.x, root.y), (0x14_00, 0x56_00));
    assert_eq!((anchor.x, anchor.y), (root.x, root.y));
    let center_x = (root.x >> 8) as u8;
    let center_y = (root.y >> 8) as u8;
    let width = footprint.width;
    let height = footprint.height;
    let start_x = center_x.wrapping_sub(width / 2);
    let start_y = center_y.wrapping_sub(height / 2);
    let mut minimum = 250_u8;
    for offset in 0..width {
        for (x, y) in [
            (start_x.wrapping_add(offset), start_y),
            (start_x.wrapping_add(offset), start_y.wrapping_add(height)),
        ] {
            minimum = minimum.min(
                (terrain.ground_height(Position {
                    x: u16::from(x) << 8,
                    y: u16::from(y) << 8,
                    z: 0,
                }) >> 5) as u8,
            );
        }
    }
    for offset in 0..height {
        for (x, y) in [
            (start_x.wrapping_add(width), start_y.wrapping_add(offset)),
            (start_x, start_y.wrapping_add(offset)),
        ] {
            minimum = minimum.min(
                (terrain.ground_height(Position {
                    x: u16::from(x) << 8,
                    y: u16::from(y) << 8,
                    z: 0,
                }) >> 5) as u8,
            );
        }
    }
    assert_eq!(anchor.z, i16::from(minimum) * 32);

    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 placement session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle_with_footprint(projectile, 111, &footprint)
        .expect("source-derived Castle placement");
    let castle = session.world_objects().castle().expect("Castle");
    assert_eq!(castle.source_entity_index, castle_slot);
    assert_eq!(castle.position, root);
    assert_eq!(castle.anchor_position, anchor);
    assert_eq!(
        (
            castle.action,
            castle.build_state,
            castle.level,
            castle.life,
            castle.max_life,
            castle.mana_capacity
        ),
        (5, 0, 0, 40_000, 40_000, 0)
    );
    assert_eq!(session.world_objects().player_castle_entity_index(), 0);
    assert!(session.world_objects().map_chains().is_linked(castle_slot));
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let stage_controller = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 79)
        .expect("stage-one model-79 controller");
    assert_eq!(
        (stage_controller.position.x, stage_controller.position.y),
        (root.x, root.y)
    );
    assert_eq!(stage_controller.chain_previous_slot, castle_slot);
}

#[test]
fn castle_reconstruction_keeps_surviving_stage_and_uses_source_child_hold() {
    struct HolderVisits(Vec<u16>);
    impl crate::native_world::player_spell_state::CastleSourceConsumer for HolderVisits {
        fn mana_rows(&self, _: &WorldObjectState) -> Vec<crate::campaign::source_arena::SourceManaRow> {
            Vec::new()
        }
        fn hide_mana_source(&mut self, _: &mut WorldObjectState, _: u16) {}
        fn final_loss(&mut self, _: &mut WorldObjectState, _: CastleState) {
            panic!("reconstruction cannot perform final loss");
        }
        fn holder_busy(&mut self, _: &mut WorldObjectState, castle: CastleState) {
            self.0.push(castle.source_id_entity_index);
        }
    }
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let mut session = inspection.level2_reset_session().expect("reconstruction session");
    let slot = session.fixture_world_objects_mut().build_castle(Position::default(), 111)
        .expect("Castle root");
    assert!(session.fixture_world_objects_mut().start_castle_construction(slot));
    assert!(session.fixture_world_objects_mut().step_castle_action(slot));
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("built Castle");
        castle.action = 5;
        castle.build_state = 3;
        castle.source_word_2e = 3;
    }
    let before = session.world_objects().castle().expect("surviving stage");
    let mut no_slots = session.world_objects().clone();
    no_slots.slots.free_slots.clear();
    let mut terrain = session.canonical_terrain().clone();
    let mut holder_visits = HolderVisits(Vec::new());
    assert!(!no_slots.step_castle_action_with_site(slot, &mut terrain, &[], true, &mut holder_visits));
    assert_eq!(holder_visits.0, vec![before.source_id_entity_index],
        "source marks the holder busy before a failed allocation");
    assert_eq!(no_slots.castle_at(slot).unwrap().build_state, 3);
    assert!(session.fixture_world_objects_mut().step_castle_action(slot));
    let after = session.world_objects().castle().expect("reconstructing stage");
    assert_eq!((after.action, after.build_state, after.source_word_2e), (5, 4, 4));
    assert_eq!((after.level, after.life, after.max_life, after.mana_capacity),
        (before.level, before.life, before.max_life, before.mana_capacity));
    assert_eq!((after.controller_chain_slots, after.controller_chain_count,
        after.controller_chain_head, after.controller_chain_tail),
        (before.controller_chain_slots, before.controller_chain_count,
        before.controller_chain_head, before.controller_chain_tail));
    let child_slot = after.construction_slot;
    let child = session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == child_slot).copied()
        .expect("reconstruction model 42");
    assert_eq!((child.model, child.action, child.source_byte_3b, child.cave_collision_cooldown),
        (42, 44, 1, before.level));
    assert_eq!((child.life, child.max_life, child.control_flags), (0, 0, 1));
    for _ in 0..19 {
        assert!(session.fixture_world_objects_mut().step_castle_child_terminal_slot(child_slot));
    }
    assert_eq!(session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == child_slot).unwrap().source_dword_10, -25);
    for _ in 0..25 {
        assert!(session.fixture_world_objects_mut().step_castle_child_terminal_slot(child_slot));
    }
    let completed = session.world_objects().castle().expect("completed reconstruction");
    assert_eq!((completed.level, completed.action, completed.build_state), (before.level, 5, 2));
    let child = session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == child_slot).unwrap();
    assert_ne!(child.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(session.fixture_world_objects_mut().step_castle_action(slot));
    assert_eq!((session.world_objects().castle().unwrap().level,
        session.world_objects().castle().unwrap().action), (before.level, 4));
}

#[test]
fn level_two_castle_model42_handler_preserves_clock_before_root_consumer() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let footprint = inspection
        .campaign_castle_stage_footprints
        .get(&1)
        .expect("stage-one BUILD footprint")
        .clone();
    let mut session = inspection
        .level2_reset_session()
        .expect("model-42 BUILD handler session");
    let baseline_hash = session.world_objects().reset_hash();
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("model-42 BUILD root");
    let anchor = Position {
        x: 3_072,
        y: 4_096,
        z: 0,
    };
    assert!(session.fixture_world_objects_mut().set_castle_anchor(castle_slot, anchor));
    assert!(session.fixture_world_objects_mut().start_castle_construction(castle_slot));
    let expected_terrain = {
        let mut expected = session.canonical_terrain().clone();
        expected
            .apply_castle_update(
                CastleTerrainUpdate::ConstructionPass {
                    position: anchor,
                    remaining: 18,
                },
                &footprint,
            )
            .expect("stage-one BUILD pass");
        expected
    };
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let child_slot = session
        .world_objects()
        .castle()
        .expect("BUILD root")
        .construction_slot;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(child_slot)
    );
    let initialized = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == child_slot)
        .copied()
        .expect("first model-42 BUILD callback");
    assert_eq!(initialized.source_word_2e, 0);
    assert_eq!(initialized.construction_target_height, 0);
    assert_eq!(initialized.source_dword_10, 18);
    assert_eq!(
        initialized.source_byte_3e,
        (child_slot as u8).wrapping_add(1),
        "BUILD callback epilogue advances byte_0x3E exactly once"
    );
    assert_eq!(initialized.source_byte_3b, 0);
    assert_eq!(
        initialized.control_flags & CASTLE_CONSTRUCTION_INITIALIZED_BIT,
        CASTLE_CONSTRUCTION_INITIALIZED_BIT
    );
    assert_ne!(initialized.control_flags & 1, 0);
    assert_eq!(
        session.canonical_terrain().planes,
        expected_terrain.planes,
        "37BC0 applies the canonical BUILD payload on its first callback"
    );

    for _ in 0..17 {
        assert!(
            session
                .fixture_world_objects_mut()
                .step_castle_child_terminal_slot(child_slot)
        );
    }
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == child_slot)
            .expect("positive BUILD clock")
            .source_dword_10,
        1
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(child_slot)
    );
    let timer_one = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == child_slot)
        .copied()
        .expect("BUILD timer-one transition");
    assert_eq!(timer_one.source_dword_10, -1);
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == child_slot)
            .expect("negative BUILD clock")
            .source_dword_10,
        -1
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(child_slot)
    );
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == child_slot)
            .expect("completed BUILD clock")
            .source_dword_10,
        0
    );
    let state_two = session.world_objects().castle().expect("completed BUILD root");
    assert_eq!((state_two.action, state_two.build_state), (5, 2));
    assert_eq!(state_two.source_word_2e, 2);
    assert!(!state_two.construction_child_active);
    let hidden_child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == child_slot)
        .copied()
        .expect("hidden model-42 BUILD child remains allocated");
    let hidden_generation = session.world_objects().slot_generation(child_slot);
    assert!(hidden_child.active);
    assert_ne!(hidden_child.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(!session.world_objects().map_chains().is_linked(child_slot));

    // `UpdateEntities_57730` owns this reclaim, not the Castle root. A
    // destroyed root must not strand its already-hidden BUILD child;
    // after the generic prepass the old identity is gone, and the lowest
    // freed slot may be reused by the same ordinary turn.
    let mut root_destroyed = session.clone();
    let root_destroyed_generation = root_destroyed.world_objects().slot_generation(child_slot);
    root_destroyed
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("root-gone Castle")
        .active = false;
    root_destroyed.select_campaign_entry_stage();
    root_destroyed.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        root_destroyed
            .world_objects()
            .castle_children()
            .iter()
            .all(|child| {
                !(child.active
                    && child.source_entity_index == child_slot
                    && child.source_class == hidden_child.source_class
                    && child.model == hidden_child.model
                    && child.action == hidden_child.action
                    && child.id_entity_index == hidden_child.id_entity_index
                    && child.owner_entity_index == hidden_child.owner_entity_index
                    && child.parent_entity_index == hidden_child.parent_entity_index)
            })
    );
    match root_destroyed
        .world_objects()
        .live_arena_cursor_rows()
        .into_iter()
        .find(|row| row.source_slot == child_slot)
    {
        None => {
            assert!(!root_destroyed.world_objects().map_chains().is_linked(child_slot));
            assert!(root_destroyed.world_objects().slots.free_slots.contains(&child_slot));
        }
        Some(row) => {
            assert_ne!(row.generation, root_destroyed_generation);
            assert_eq!(row.kind, ArenaObjectKind::BeeCreature);
            assert!(!root_destroyed.world_objects().slots.free_slots.contains(&child_slot));
            assert!(root_destroyed.world_objects().map_chains().is_linked(child_slot));
        }
    }

    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session.world_objects().castle_children().iter().all(|child| {
            !(child.active
                && child.source_entity_index == child_slot
                && child.source_class == hidden_child.source_class
                && child.model == hidden_child.model
                && child.action == hidden_child.action
                && child.id_entity_index == hidden_child.id_entity_index
                && child.owner_entity_index == hidden_child.owner_entity_index
                && child.parent_entity_index == hidden_child.parent_entity_index)
        }),
        "following UpdateEntities prologue reclaims the old model-42 BUILD row"
    );
    let slot_owner = session
        .world_objects()
        .live_arena_cursor_rows()
        .into_iter()
        .find(|row| row.source_slot == child_slot);
    match slot_owner {
        None => {
            assert!(!session.world_objects().map_chains().is_linked(child_slot));
            assert!(session.world_objects().slots.free_slots.contains(&child_slot));
        }
        Some(row) => {
            // The source cursor may reuse the reclaimed lowest slot in
            // the same ordinary turn. Keep this assertion at the cursor
            // layer: the exact owner is the new source generation, not
            // necessarily another Castle-child struct.
            assert_ne!(row.generation, hidden_generation);
            assert_eq!(row.kind, ArenaObjectKind::BeeCreature);
            assert!(!session.world_objects().slots.free_slots.contains(&child_slot));
            assert!(session.world_objects().map_chains().is_linked(child_slot));
        }
    }
    let consumed = session.world_objects().castle().expect("consumed root");
    assert_eq!((consumed.action, consumed.build_state), (4, 0));
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
}

#[test]
fn level_two_castle_model42_stage_two_composes_prior_build_cells() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("stage-two composite session");

    let mut stage_one_payload = vec![0xff_u8; 8 * 8 * 2];
    stage_one_payload[(4 * 8 + 4) * 2..(4 * 8 + 4) * 2 + 2].copy_from_slice(&[7, 4]);
    let stage_one = CastleBuildFootprint::from_owner_cells(1, 8, 8, &stage_one_payload)
        .expect("synthetic stage-one BUILD");

    let mut stage_two_payload = vec![0xff_u8; 21 * 21 * 2];
    stage_two_payload[..2].copy_from_slice(&[9, 6]);
    let stage_two = CastleBuildFootprint::from_owner_cells(2, 21, 21, &stage_two_payload)
        .expect("synthetic stage-two BUILD");
    assert_eq!(stage_two.cells()[10 * 21 + 10], [0xff, 0xff]);
    let stage_three =
        CastleBuildFootprint::from_owner_cells(3, 21, 21, &vec![0xff_u8; 21 * 21 * 2])
            .expect("synthetic stage-three BUILD");
    let stage_four = CastleBuildFootprint::from_owner_cells(4, 35, 35, &vec![0xff_u8; 35 * 35 * 2])
        .expect("synthetic stage-four BUILD");
    let mut stage_five_payload = vec![0xff_u8; 35 * 35 * 2];
    stage_five_payload[..2].copy_from_slice(&[0x11, 0x0c]);
    let stage_five = CastleBuildFootprint::from_owner_cells(5, 35, 35, &stage_five_payload)
        .expect("synthetic odd stage-five BUILD");
    let stage_six_payload = vec![0xff_u8; 48 * 48 * 2];
    let stage_six = CastleBuildFootprint::from_owner_cells(6, 48, 48, &stage_six_payload)
        .expect("synthetic stage-six BUILD");
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(1, stage_one)
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(2, stage_two)
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(3, stage_three)
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(4, stage_four)
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(5, stage_five)
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(6, stage_six)
    );
    session.session.rebase();
    session.reset();

    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("stage-two composite Castle");
    let anchor = Position {
        x: 3_072,
        y: 4_096,
        z: 0,
    };
    assert!(session.fixture_world_objects_mut().set_castle_anchor(castle_slot, anchor));
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("stage-two Castle");
        castle.action = 5;
        castle.build_state = 0;
        castle.level = 1;
        castle.source_word_2e = 2;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let child_slot = session
        .world_objects()
        .castle()
        .expect("stage-two Castle root")
        .construction_slot;

    let composite = session
        .world_objects()
        .composite_castle_construction_footprint(2)
        .expect("composite stage-two BUILD");
    assert_eq!(composite.cells()[10 * 21 + 10], [7, 4]);
    assert_eq!(composite.cells()[0], [9, 6]);

    let expected_footprint = CastleBuildFootprint::from_owner_cells(2, 21, 21, &{
        let mut payload = vec![0xff_u8; 21 * 21 * 2];
        payload[(10 * 21 + 10) * 2..(10 * 21 + 10) * 2 + 2].copy_from_slice(&[7, 4]);
        payload[..2].copy_from_slice(&[9, 6]);
        payload
    })
    .expect("expected composite stage-two BUILD");
    let mut expected_terrain = session.canonical_terrain().clone();
    expected_terrain
        .apply_castle_update(
            CastleTerrainUpdate::ConstructionPass {
                position: anchor,
                remaining: 18,
            },
            &expected_footprint,
        )
        .expect("expected composite BUILD pass");

    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(child_slot)
    );
    assert_eq!(
        session.canonical_terrain().planes,
        expected_terrain.planes,
        "37BC0 must preserve BUILD1 data inside the stage-two ff hole"
    );
    let center_x = anchor.x.wrapping_add(128).to_be_bytes()[0];
    let center_y = anchor.y.wrapping_add(128).to_be_bytes()[0];
    let inner_index = terrain_index(center_x, center_y);
    let outer_index = terrain_index(center_x.wrapping_sub(10), center_y.wrapping_sub(10));
    assert_eq!(
        session.canonical_terrain().planes.ground_heights[inner_index],
        expected_terrain.planes.ground_heights[inner_index]
    );
    assert_eq!(
        session.canonical_terrain().planes.terrain_types[outer_index],
        expected_terrain.planes.terrain_types[outer_index]
    );

    let odd_composite = session
        .world_objects()
        .composite_castle_construction_footprint(6)
        .expect("composite odd stage-six BUILD");
    assert_eq!(
        odd_composite.cells()[7 * 48 + 7],
        [0x11, 0x0c],
        "source centers stage-five origin at 24>>1 - 35>>1 = 7"
    );
    assert_ne!(
        odd_composite.cells()[6 * 48 + 6],
        [0x11, 0x0c],
        "midpoint subtraction would incorrectly place the marker at 6"
    );
}

#[test]
fn level_two_castle_material_11_uses_source_corner_table() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("material-11 Castle session");
    let position = Position {
        x: 3_072,
        y: 4_096,
        z: 0,
    };
    let x = position.x.wrapping_add(128).to_be_bytes()[0];
    let y = position.y.wrapping_add(128).to_be_bytes()[0];
    let index = terrain_index(x, y);
    let before = session.canonical_terrain().clone();
    let corner = classify_castle_corner(&before.planes, x, y, 7);
    let table_offset = 0x40 + 2 * corner;
    let footprint = CastleBuildFootprint::from_owner_cells(3, 1, 1, &[0x11, 0xff])
        .expect("material-11 BUILD cell");

    assert!(
        session
            .canonical_terrain_mut()
            .apply_castle_update(
                CastleTerrainUpdate::ConstructionPass {
                    position,
                    remaining: 1,
                },
                &footprint,
            )
            .is_ok()
    );

    let after = &session.canonical_terrain().planes;
    assert_eq!(
        after.terrain_types[index], TERRAIN_GENERATION_TABLE_PREFIX[table_offset],
        "material 0x11 must select the source 0x40 corner table"
    );
    assert_eq!(
        after.angles[index],
        ((before.planes.angles[index] & 0x8f)
            | TERRAIN_GENERATION_TABLE_PREFIX[table_offset + 1]
            | 0x80)
            & !0x08
    );
    for (corner_x, corner_y) in [
        (x, y),
        (x.wrapping_add(1), y),
        (x.wrapping_add(1), y.wrapping_add(1)),
        (x, y.wrapping_add(1)),
    ] {
        assert_eq!(
            after.angles[terrain_index(corner_x, corner_y)] & 0x08,
            0,
            "material 0x11 keeps the existing Day neighbor-angle handling"
        );
    }
}

#[test]
fn level_two_castle_model41_msprd_is_separate_from_model42_build() {
    assert_eq!(
        CASTLE_MODEL41_MSPRD_RECTS,
        [
            (0, 0),
            (16, 11),
            (16, 11),
            (16, 9),
            (16, 9),
            (16, 11),
            (1, 0),
            (1, 0)
        ]
    );
    assert_eq!(castle_model41_msprd_rect(6), Some((1, 0)));

    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let mut session = inspection
        .level2_reset_session()
        .expect("model-41 discriminator session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("discriminator Castle");
    let anchor = Position {
        x: 3_072,
        y: 4_096,
        z: 0,
    };
    assert!(session.fixture_world_objects_mut().set_castle_anchor(castle_slot, anchor));
    assert!(session.fixture_world_objects_mut().start_castle_construction(castle_slot));
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    session
        .canonical_terrain_mut()
        .planes
        .ground_heights
        .fill(20);
    assert!(
        session
            .fixture_world_objects_mut()
            .start_castle_defense_child(castle_slot)
    );
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let defense_slot = session
        .world_objects()
        .castle()
        .expect("defense root")
        .defense_slot;
    let before = session.canonical_terrain().planes.clone();
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(defense_slot)
    );
    let defense = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defense_slot)
        .copied()
        .expect("model-41/MSPRD child");
    assert_eq!((defense.model, defense.action), (41, 43));
    assert_eq!(defense.cave_collision_cooldown, 1);
    assert_eq!(defense.source_word_2e, 0);
    assert_eq!(defense.source_dword_10, 10);
    assert_eq!(defense.construction_target_height, 20);
    assert_eq!(
        defense.source_byte_3e,
        (defense_slot as u8).wrapping_add(1),
        "MSPRD callback epilogue advances byte_0x3E exactly once"
    );
    assert_eq!(session.canonical_terrain().planes, before);
}

#[test]
fn castle_upgrade_site_probe_preserves_source_strips_and_late_refusal() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/creatures-20261104-integration/current-owner-package/level23");
    let mut campaign = crate::campaign::CampaignSession::open(
        package, crate::campaign::spec::CampaignSelection::ordinary(23).unwrap(),
    ).expect("actual source22 owner package");
    // Keep the actual initial terrain: stepping unrelated Castle BUILD
    // callbacks changes its flags before this isolated refusal control.
    let live = &mut campaign.simulation_mut().session.state.live;
    let mut economy = live.arena.objects.clone();
    let mut terrain = live.terrain.clone();
    let entities = &live.arena.entities;
    let original = *economy.castle_at(450).expect("actual rival root");
    let other = *economy.castle_at(476).expect("other actual rival root");
    assert_eq!((original.level, original.owner_entity_index), (1, 425));
    let slots = [450, 476];
    assert!(!economy.castle_upgrade_site_clear(450, &terrain, &slots, entities), "actual source22 Castle border is blocked");
    // Controlled helper terrain isolates the exact strip/refusal semantics
    // below. This is not upgrade production evidence: the scheduled Level5
    // check owns that positive path on its actual unmodified owner terrain.
    let root = original;
    assert_eq!((root.shift_pitch, root.shift_roll), castle_shift_axes(1));
    let (next_pitch, next_roll) = castle_shift_axes(2);
    let start_x = ((root.position.x.wrapping_add(128) >> 8) as u8).wrapping_sub((next_pitch >> 8) as u8);
    let start_y = ((root.position.y.wrapping_add(128) >> 8) as u8).wrapping_sub((next_roll >> 8) as u8);
    for row in 0..26_u8 {
        for column in 0..26_u8 {
            terrain.planes.angles[terrain_index(start_x.wrapping_add(column), start_y.wrapping_add(row))] &= 0x7f;
        }
    }
    assert!(economy.castle_upgrade_site_clear(450, &terrain, &slots, entities), "controlled helper aperture");
    let sampled = terrain_index(start_x, start_y);
    let old_angle = terrain.planes.angles[sampled];
    terrain.planes.angles[sampled] = 0x80;
    assert!(!economy.castle_upgrade_site_clear(450, &terrain, &slots, entities));
    terrain.planes.angles[sampled] = 8;
    terrain.map_type = MapType::Cave;
    assert!(!economy.castle_upgrade_site_clear(450, &terrain, &slots, entities));
    terrain.map_type = MapType::Day;
    assert!(economy.castle_upgrade_site_clear(450, &terrain, &slots, entities), "bit8 alone is allowed outside caves");
    terrain.planes.angles[sampled] = old_angle;
    // Literal source side strips cover dy rows, rather than the whole inner
    // height; this unvisited cell must not be rejected by a rectangular ring.
    let dy = (next_roll >> 8) - (root.shift_roll >> 8);
    let omitted = terrain_index(start_x, start_y.wrapping_add((2 * dy) as u8));
    let omitted_angle = terrain.planes.angles[omitted];
    terrain.planes.angles[omitted] = 0x80;
    assert!(economy.castle_upgrade_site_clear(450, &terrain, &slots, entities));
    terrain.planes.angles[omitted] = omitted_angle;
    let right_first = terrain_index(start_x.wrapping_add(7), start_y.wrapping_add(7));
    let right_later = terrain_index(start_x.wrapping_add(7), start_y.wrapping_add(8));
    let first_angle = terrain.planes.angles[right_first];
    let later_angle = terrain.planes.angles[right_later];
    terrain.planes.angles[right_later] = 0x80;
    assert!(economy.castle_upgrade_site_clear(450, &terrain, &slots, entities), "right-strip later rows reset to left x");
    terrain.planes.angles[right_first] = 0x80;
    assert!(!economy.castle_upgrade_site_clear(450, &terrain, &slots, entities), "first right row keeps its shifted x");
    terrain.planes.angles[right_first] = first_angle;
    terrain.planes.angles[right_later] = later_angle;
    // Refusal controls move an existing source root; they do not stand in for
    // an ordinary upgrade producer. Membership, including later-hidden rows,
    // is fixed independently of this current pointed-to geometry.
    economy.castle_at_mut(476).unwrap().position = root.position;
    assert!(!economy.castle_upgrade_site_clear(450, &terrain, &slots, entities));
    economy.castle_at_mut(476).unwrap().active = false;
    assert!(!economy.castle_upgrade_site_clear(450, &terrain, &slots, entities));
    assert!(economy.castle_upgrade_site_clear(450, &terrain, &[450], entities));
    *economy.castle_entry_mut(476).unwrap() = other;
    // Source11960 resets current shifts before the construction11A10 call.
    // Invalid terrain at that later call cancels without allocating children.
    terrain.planes.angles[sampled] = 0x80;
    let children = economy.castle_children().len();
    let reset = live.arena.objects.slots.free_slots.clone();
    let castle = economy.castle_at_mut(450).unwrap();
    castle.action = 5;
    castle.build_state = 0;
    castle.source_word_2e = 0;
    castle.control_flags |= 0x40;
    assert!(economy.step_castle_action(450, &mut terrain, &reset));
    let denied = *economy.castle_at(450).unwrap();
    assert_eq!((denied.level, denied.action, denied.build_state, denied.source_word_2e), (1, 5, 2, 2));
    assert_eq!(denied.control_flags & 0x40, 0);
    assert_eq!((denied.shift_pitch, denied.shift_roll, denied.shift_yaw, denied.shift_fov),
        (root.shift_pitch, root.shift_roll, 0, 256));
    assert_eq!(economy.castle_children().len(), children);
    assert!(economy.step_castle_action(450, &mut terrain, &reset));
    assert_eq!((economy.castle_at(450).unwrap().action, economy.castle_at(450).unwrap().build_state), (4, 0));
    assert_eq!(economy.castle_for_owner(451).unwrap().source_entity_index, 476);
    // Imported/source timers are full words; the countdown and AI projection
    // must observe the same value after each actual action4 visit.
    let castle = economy.castle_at_mut(450).unwrap();
    castle.timer = 300;
    castle.source_word_30 = 300;
    assert!(economy.step_castle_action(450, &mut terrain, &reset));
    assert_eq!((economy.castle_at(450).unwrap().timer, economy.castle_at(450).unwrap().source_word_30), (299, 299));
    let mut ordinary = live.ordinary.clone();
    let mut arena = live.arena.clone();
    let house = ordinary.houses.house_mut(1).expect("actual source22 house27");
    house.position = root.position;
    let old_life = house.life;
    let castle = arena.objects.castle_at_mut(450).unwrap();
    castle.position = root.position;
    castle.action = 5;
    castle.build_state = 0;
    assert_eq!(begin_construction(&mut ordinary.houses, &mut arena, 450, &[]).unwrap(), 0);
    assert_eq!(ordinary.houses.house_mut(1).unwrap().life, old_life, "new membership is not admitted mid-pass");
    assert_eq!(begin_construction(&mut ordinary.houses, &mut arena, 450, &[1]).unwrap(), 1);
    let house = ordinary.houses.house_mut(1).unwrap();
    assert_eq!((house.life, house.parameter.destruction_successor), (-1, 0));
    assert!(house.source_retained(), "constructor marks death; ordinary callback owns consequences/reclaim");
}
