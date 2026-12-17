use super::*;

#[test]
fn level_two_free_arena_rebuild_keeps_hidden_castle_flyer_reserved_until_reclaim() {
    let mut session = level_two_possession_lifecycle_session();
    let reserved_slot = session
        .world_objects()
        .slots.free_slots
        .last()
        .copied()
        .expect("qualified reset exposes an ordinary free slot");
    session.fixture_world_objects_mut().slots.free_slots = vec![reserved_slot];
    let position = session.state.position;
    let owner = session.state.entity_index;
    let flyer_slot = session
        .fixture_world_objects_mut()
        .spawn_castle_projectile(position, owner, 0, 0, 0, 0)
        .expect("ordinary Castle flyer allocation");
    assert_eq!(flyer_slot, reserved_slot);
    session
        .fixture_world_objects_mut()
        .disable_castle_projectile(flyer_slot, false);

    session.fixture_world_objects_mut().rebuild_free_arena(&[reserved_slot]);
    assert!(
        !session.world_objects().slots.free_slots.contains(&reserved_slot),
        "sub_49F90 must not publish the hidden-but-reserved fixed Castle row as class zero"
    );

    session
        .fixture_world_objects_mut()
        .reclaim_hidden_castle_rows_at_source_boundary();
    assert!(
        session.world_objects().slots.free_slots.contains(&reserved_slot),
        "the following-pass hidden-row sweep owns the Castle flyer release"
    );
}
#[test]
fn level_two_castle_spawn_carrier_accepts_source_launch_payload_and_hashes_relation() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Castle source-payload session");
    session.select_campaign_entry_stage();
    let baseline_hash = session.campaign_state_hash();
    let payload = CastleProjectileLaunchPayload {
        position: Position {
            x: 8_192,
            y: 8_448,
            z: 256,
        },
        axis_position: Position {
            x: 6_144,
            y: 11_520,
            z: 320,
        },
        yaw: 1_792,
        pitch: -321,
        source_id_entity_index: 111,
        source_subspell_index: 2,
        source_mana: 2_400,
        source_a4_byte_154: 7,
    };
    let flyer_slot = session
        .fixture_world_objects_mut()
        .spawn_castle_projectile_with_payload(payload, 0, 37)
        .expect("source-payload Castle allocation");
    let flyer = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == flyer_slot)
        .copied()
        .expect("source-payload Castle carrier");
    assert_eq!(flyer.position, payload.position);
    assert_eq!(flyer.axis_position, payload.axis_position);
    assert_eq!(flyer.yaw, payload.yaw);
    assert_eq!(flyer.pitch, payload.pitch);
    assert_eq!(flyer.owner_entity_index, payload.source_id_entity_index);
    assert_eq!(flyer.actual_speed, 384_i16.wrapping_add(37));
    assert_eq!(flyer.minimum_speed, 384);
    assert_eq!(
        session.world_objects().source_owner(flyer_slot),
        payload.source_id_entity_index,
        "the source id relation is carried by the hashed economy owner map"
    );
    assert!(session.world_objects().map_chains().is_linked(flyer_slot));
    assert_ne!(session.campaign_state_hash(), baseline_hash);

    session
        .fixture_world_objects_mut()
        .disable_castle_projectile(flyer_slot, true);
    session
        .fixture_world_objects_mut()
        .reclaim_hidden_castle_rows_at_source_boundary();
    assert_eq!(session.world_objects().source_owner(flyer_slot), 0);
    assert!(!session.world_objects().map_chains().is_linked(flyer_slot));
}

#[test]
fn level_two_castle_flyer_lands_on_post_move_terrain_intercept() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 terrain-intercept session");
    session.select_campaign_entry_stage();
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 2,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let flyer = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.active)
        .copied()
        .expect("new-Castle flyer remains live after its same-pass gate-only callback");
    let ground = session.canonical_terrain().ground_height(flyer.position);
    let blocker_index = session
        .arena
        .entities
        .iter()
        .position(|entity| !entity.active && entity.index != 0)
        .expect("free source row for prior-landing gate blocker");
    let blocker = &mut session.arena.entities[blocker_index];
    blocker.active = true;
    blocker.life = -1;
    blocker.class = 10;
    blocker.model = 45;
    blocker.record[88..90].copy_from_slice(&0_i16.to_le_bytes());
    blocker.record[90..92].copy_from_slice(&0_i16.to_le_bytes());
    blocker.set_position(flyer.position);
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let projectile = economy_view
            .castle_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == flyer.source_entity_index)
            .expect("live flyer row");
        projectile.position.z = ground + 1;
        projectile.axis_position = Position {
            x: projectile.position.x,
            y: projectile.position.y,
            z: ground - 1,
        };
        projectile.life = projectile.max_life;
    }
    let before_landing_yaw = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == flyer.source_entity_index)
        .expect("terrain-intercept flyer")
        .yaw;
    let entities = session.arena.entities.clone();
    assert!(
        !session
            .fixture_world_objects_mut()
            .step_castle_projectile_slot(flyer.source_entity_index, &entities),
        "post-move ground interception lands the flyer before life expiry"
    );
    let root = session
        .world_objects()
        .castle()
        .expect("terrain landing allocates the selected class-3/model-2 root");
    assert_eq!((root.source_class, root.source_model), (3, 2));
    assert!(
        session
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| !projectile.active),
        "terrain landing consumes the flyer after 4A190 succeeds"
    );
    let consumed_flyer = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == flyer.source_entity_index)
        .expect("consumed terrain-intercept flyer");
    assert_eq!(
        consumed_flyer.yaw, before_landing_yaw,
        "prior terrain landing does not enter the later 11CB0 bounce branch"
    );
}

#[test]
fn level_two_castle_flyer_later_site_gate_bounces_and_retries_root() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 later-gate session");
    session.canonical_terrain_mut().planes.angles.fill(0);
    let initial = Position {
        x: 8_192,
        y: 8_192,
        z: 10_000,
    };
    let flyer_slot = session
        .fixture_world_objects_mut()
        .spawn_castle_projectile(initial, 111, 0, 0, 0, 0)
        .expect("new-Castle flyer");
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_projectile_slot(flyer_slot, &[])
    );
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let projectile = economy_view
            .castle_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == flyer_slot)
            .expect("gate-initialized flyer");
        projectile.position = initial;
        projectile.axis_position = Position {
            x: 8_400,
            y: initial.y,
            z: initial.z,
        };
        projectile.yaw = 512;
        projectile.life = projectile.max_life;
    }
    let blocker_index = session
        .arena
        .entities
        .iter()
        .position(|entity| !entity.active && entity.index != 0)
        .expect("free source row for later gate blocker");
    let blocker = &mut session.arena.entities[blocker_index];
    blocker.active = true;
    blocker.life = -1;
    blocker.class = 10;
    blocker.model = 45;
    blocker.record[88..90].copy_from_slice(&0_i16.to_le_bytes());
    blocker.record[90..92].copy_from_slice(&0_i16.to_le_bytes());
    blocker.set_position(initial);
    let entities = session.arena.entities.clone();
    let free_slots = session.world_objects().slots.free_slots.clone();
    session.fixture_world_objects_mut().slots.free_slots.clear();
    let before_failed_retry = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == flyer_slot)
        .copied()
        .expect("live flyer before pure gate failure");
    assert!(before_failed_retry.position.z > session.canonical_terrain().ground_height(initial));
    assert_eq!(before_failed_retry.life, before_failed_retry.max_life);
    let mut expected_flight = crate::spells::castle::CastleFlight {
        position: before_failed_retry.position,
        yaw: before_failed_retry.yaw,
        pitch: before_failed_retry.pitch,
        speed: before_failed_retry.actual_speed,
        minimum_speed: before_failed_retry.minimum_speed,
    };
    expected_flight.advance(before_failed_retry.axis_position);
    let mut expected_bounce = expected_flight.position;
    crate::move_entity(&mut expected_bounce,
        expected_flight.yaw.wrapping_add(0x400) & 0x07ff,
        expected_flight.pitch, expected_flight.speed);
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_projectile_slot(flyer_slot, &entities)
    );
    let bounced = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == flyer_slot)
        .copied()
        .expect("allocation failure leaves bounced flyer live");
    assert!(bounced.active);
    assert_eq!(bounced.position, expected_bounce,
        "66D00 applies a second MoveEntity using only the local reverse yaw");
    assert_eq!(bounced.yaw, expected_flight.yaw,
        "the bounce does not overwrite the post-steer source heading");
    assert_eq!(bounced.pitch, expected_flight.pitch);
    assert_eq!(bounced.life, bounced.max_life - 1);
    assert!(session.world_objects().castle().is_none());

    session.fixture_world_objects_mut().slots.free_slots = free_slots;
    assert!(
        !session
            .fixture_world_objects_mut()
            .step_castle_projectile_slot(flyer_slot, &entities)
    );
    let root = session
        .world_objects()
        .castle()
        .expect("later gate retry allocates the Castle root");
    assert_eq!((root.source_class, root.source_model), (3, 2));
    assert_ne!(root.position, initial);
    assert!(
        session
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| !projectile.active)
    );
}

#[test]
fn level_two_castle_new_flyer_preserves_changed_owner_relation_until_child() {
    let mut session = level_two_possession_lifecycle_session();
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand {
        opcode: 6, argument_1: 2, flags: 0x40, ..PlayerCommand::default()
    }, 0);
    let flyer = session.world_objects().castle_projectiles().iter()
        .find(|row| row.active && row.source_word_96 == 0)
        .copied().expect("ordinary public cast launches a new-Castle flyer");
    let owner = flyer.owner_entity_index;
    // Controlled interleaving: another already-owned root appears while the
    // original new-Castle flyer is in flight. It is deliberately far from
    // the flyer so that 11CB0's placement admission is not the variable.
    let old_position = Position {
        x: flyer.position.x.wrapping_add(0x4000),
        y: flyer.position.y.wrapping_add(0x4000),
        z: flyer.position.z,
    };
    let old_root = session.fixture_world_objects_mut().build_castle(old_position, owner)
        .expect("controlled existing owner Castle");
    assert_eq!(session.world_objects().player_castle_entity_index(), old_root);
    let free = session.world_objects().slots.free_slots.clone();
    assert!(free.len() >= 2);
    let _ = session.fixture_world_objects_mut().exhaust_new_event_capacity_for_test();
    session.fixture_world_objects_mut().slots.free_slots = vec![free[free.len() - 1]];
    for _ in 0..64 {
        if !session.fixture_world_objects_mut().step_castle_projectile_slot(flyer.source_entity_index, &[]) {
            break;
        }
    }
    let seed = session.world_objects().live_castles()
        .find(|root| root.owner_entity_index == owner && root.source_entity_index != old_root)
        .copied().expect("66D00 allocates the source seed even after owner relation changes");
    assert_eq!((seed.level, seed.action, seed.build_state), (0, 5, 0));
    assert_eq!(session.world_objects().player_castle_entity_index(), old_root,
        "the constructor alone must not erase the earlier owner relation");
    assert!(!session.fixture_world_objects_mut().step_castle_action(seed.source_entity_index),
        "the source seed retries when model42 cannot be allocated");
    assert_eq!(session.world_objects().player_castle_entity_index(), old_root);
    session.fixture_world_objects_mut().slots.free_slots.push(free[free.len() - 2]);
    assert!(session.fixture_world_objects_mut().step_castle_action(seed.source_entity_index));
    assert_eq!(session.world_objects().player_castle_entity_index(), seed.source_entity_index,
        "60480 publishes the new owner relation only after model42 succeeds");
    assert!(session.world_objects().castle_at(old_root).is_some());
    assert!(session.world_objects().castle_at(seed.source_entity_index).is_some());
}

#[test]
fn level_two_castle_flyer_tracks_current_diagonal_target_with_source_steps() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 owner data");
    let shape = inspection.presentation().collision_shapes().get(18).expect("owner particle 18");
    let mut session = inspection.level2_reset_session().unwrap();
    let owner = session.state.entity_index;
    let initial = Position { x: 0x4000, y: 0x4000, z: 12_000 };
    let root = session.fixture_world_objects_mut().build_castle(initial, owner).unwrap();
    let flyer = session.fixture_world_objects_mut().spawn_castle_projectile(initial, owner, 0, 0, 0, 0).unwrap();
    assert!(session.fixture_world_objects_mut().set_castle_projectile_shape(flyer, shape));
    let target_shape = crate::combat::area::Shape {
        half_width: 1, half_depth: 1, vertical_offset: 0, half_height: 1,
    };
    for target in [
        Position { x: 0x5000, y: 0x5000, z: 13_000 },
        Position { x: 0x3000, y: 0x5000, z: 11_000 },
    ] {
        let before = *session.world_objects().castle_projectiles().iter()
            .find(|row| row.source_entity_index == flyer).unwrap();
        assert_eq!(before.source_word_96, root);
        let (desired_yaw, desired_pitch) =
            crate::combat::projectile::projectile_guidance_angles(before.position, target);
        let yaw = before.yaw.wrapping_add(crate::turn_toward(before.yaw, desired_yaw, 22)) & 0x07ff;
        let pitch = before.pitch.wrapping_add(crate::turn_toward(before.pitch, desired_pitch, 22)) & 0x07ff;
        let speed = before.actual_speed.wrapping_add(2 * before.minimum_speed.cmp(&before.actual_speed) as i16);
        let mut expected = before.position;
        crate::move_entity(&mut expected, yaw, pitch, speed);
        let visit = {
            let live = &mut session.session.state.live;
            live.arena.objects.step_castle_projectile_slot_with_target(
                flyer, &live.arena.entities, &live.terrain, Some((target, target_shape)),
            )
        };
        assert!(visit.live && visit.clear_holder_owner.is_none());
        let after = session.world_objects().castle_projectiles().iter()
            .find(|row| row.source_entity_index == flyer).unwrap();
        assert_eq!((after.position, after.yaw, after.pitch, after.actual_speed), (expected, yaw, pitch, speed));
        assert_eq!((after.source_roll, after.source_fov), (desired_yaw, desired_pitch));
        assert_eq!(after.collision_shape, shape);
        assert_ne!(after.position, target, "flight does not snap to a current target");
    }
}

#[test]
fn level_two_castle_upgrade_product_current_record_and_visit_gates() {
    let mut base = level_two_possession_lifecycle_session();
    let owner = base.state.entity_index;
    let position = Position { x: 0, y: 0, z: -1 };
    let sentinel_position = Position { z: 0, ..position };
    let slot = base.fixture_world_objects_mut().allocate_castle_upgrade_product(position, owner)
        .expect("controlled source model43 product");
    let target_shape = crate::combat::area::Shape {
        vertical_offset: 0, half_width: 0, half_depth: 0, half_height: 0,
    };
    for (life, initialized, hidden, target, hit, clear) in [
        (8, false, false, sentinel_position, true, false),
        (8, false, false, Position { x: 8192, ..sentinel_position }, false, true),
        (-1, false, false, sentinel_position, false, false),
        (8, true, false, sentinel_position, false, false),
        (8, false, true, sentinel_position, true, false),
    ] {
        let mut session = base.clone();
        {
            let mut economy = session.fixture_world_objects_mut();
            let child = economy.castle_children.iter_mut()
                .find(|child| child.source_entity_index == slot).unwrap();
            child.life = life;
            if initialized { child.control_flags |= 2; }
            if hidden { child.control_flags |= ENTITY_DRAW_DISABLED_BIT; }
        }
        let prior = *session.world_objects().castle_children().iter()
            .find(|child| child.source_entity_index == slot).unwrap();
        let visit = session.fixture_world_objects_mut().step_castle_upgrade_product_with_target(
            slot, Some((target, target_shape)),
        );
        assert!(visit.live);
        assert_eq!(visit.hit_owner, hit.then_some(owner));
        assert_eq!(visit.clear_holder_owner, clear.then_some(owner));
        let after = session.world_objects().castle_children().iter()
            .find(|child| child.source_entity_index == slot).unwrap();
        assert_eq!(after.life, life - 1);
        assert_eq!(after.source_dword_10, prior.source_dword_10 + 1);
        assert_eq!(after.source_byte_3e, prior.source_byte_3e.wrapping_add(1));
        assert_ne!(after.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
        assert_eq!(after.control_flags & 2 != 0, initialized || life >= 0);
    }
    let mut rebound = base.clone();
    let particle = ParticleParameter {
        base_tmap: 0, word_2: 0, word_4: 0, speed: 0, rotation_speed: 2048,
        byte_10: 0, byte_11: 0, render_mode: 0, byte_13: 0,
    };
    assert!(rebound.fixture_world_objects_mut().bind_castle_upgrade_particle(slot, &particle));
    let child = rebound.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == slot).unwrap();
    assert_eq!((child.visual_index, child.yaw, child.roll), (41, 1024, 512));
    let visit = rebound.fixture_world_objects_mut().step_castle_upgrade_product_with_target(
        slot, Some((sentinel_position, target_shape)),
    );
    assert_eq!((visit.hit_owner, visit.clear_holder_owner), (None, Some(owner)),
        "particle41 vertical offset reaches the actual contact test");
}

#[test]
fn level_two_castle_flyer_cave_site_flags_and_initial_life() {
    let mut base = level_two_possession_lifecycle_session();
    {
        let terrain = base.canonical_terrain_mut();
        terrain.planes.angles.fill(8);
        terrain.planes.ground_heights.fill(0);
        terrain.planes.secondary_heights.fill(255);
        terrain.map_type = MapType::Day;
    }
    let site = Position { x: 8192, y: 8192, z: 4000 };
    let flyer = base.fixture_world_objects_mut().spawn_castle_projectile(site, 111, 0, 0, 0, 0)
        .expect("controlled new-Castle flyer");
    base.fixture_world_objects_mut().castle_projectiles.iter_mut()
        .find(|row| row.source_entity_index == flyer).unwrap().life = 7;

    let mut cave = base.clone();
    cave.canonical_terrain_mut().map_type = MapType::Cave;
    assert!(!cave.fixture_world_objects_mut().step_castle_projectile_slot(flyer, &[]),
        "bit8 rejects the initial cave placement");
    let rejected = cave.world_objects().castle_projectiles().iter()
        .find(|row| row.source_entity_index == flyer).unwrap();
    assert!(rejected.site_rejected && rejected.drawing_disabled);
    assert_ne!(rejected.control_flags & CASTLE_CONSTRUCTION_INITIALIZED_BIT, 0,
        "66D00 sets the initialized bit before rejecting the site");
    assert_eq!(rejected.life, 7, "the initial visit does not reset life");

    assert!(base.fixture_world_objects_mut().step_castle_projectile_slot(flyer, &[]),
        "bit8 alone permits the same site on Day terrain");
    assert_eq!(base.world_objects().castle_projectiles().iter()
        .find(|row| row.source_entity_index == flyer).unwrap().life, 7);
    base.canonical_terrain_mut().map_type = MapType::Cave;
    base.fixture_world_objects_mut().slots.free_slots.clear();
    assert!(base.fixture_world_objects_mut().step_castle_projectile_slot(flyer, &[]),
        "later cave gate attempts allocation and retains the flyer when full");
    let bounced = base.world_objects().castle_projectiles().iter()
        .find(|row| row.source_entity_index == flyer).unwrap();
    assert_eq!(bounced.life, 6);
    assert!(bounced.active && !bounced.site_rejected);
    assert!(base.world_objects().castle().is_none());

    let terrain = base.canonical_terrain_mut();
    terrain.map_type = MapType::Day;
    terrain.planes.angles.fill(0x80);
    let live = &base.session.state.live;
    assert!(live.arena.objects.castle_projectile_site_blocked_with_rows(
        site, &live.arena.entities, &live.terrain, Some(&CastleSiteRows::default()),
    ), "a negative flag still rejects Day placement");
}

#[test]
fn level_two_castle_site_gate_uses_current_rows_from_frozen_heads() {
    let mut session = level_two_possession_lifecycle_session();
    let site = (1_u16..32).flat_map(|y| (1_u16..32).map(move |x| Position {
        x: x * 2048, y: y * 2048, z: 0,
    })).find(|position| {
        let live = &session.session.state.live;
        !live.arena.objects.castle_projectile_site_blocked_with_rows(
            *position, &live.arena.entities, &live.terrain, Some(&CastleSiteRows::default()),
        )
    }).expect("source terrain has an admissible site");
    let owner = session.state.entity_index;
    session.fixture_world_objects_mut().build_castle(site, owner).expect("controlled same-pass birth");
    let blocked = |rows: &CastleSiteRows| {
        let live = &session.session.state.live;
        live.arena.objects.castle_projectile_site_blocked_with_rows(
            site, &live.arena.entities, &live.terrain, Some(rows),
        )
    };
    assert!(!blocked(&CastleSiteRows::default()), "a birth outside the frozen heads is not scanned");
    let row = CastleSiteRow { model: 1, position: site, pitch: 0, roll: 0 };
    assert!(!blocked(&CastleSiteRows { class3: vec![row], model45: vec![] }));
    assert!(blocked(&CastleSiteRows { class3: vec![CastleSiteRow { model: 2, ..row }], model45: vec![] }),
        "class3 head checks the current record's model only");
    assert!(blocked(&CastleSiteRows { class3: vec![], model45: vec![row] }),
        "model45 head checks current geometry even if its record model changed");
    let edge = CastleSiteRow { model: 2, position: Position { x: site.x.wrapping_add(2560), ..site }, ..row };
    assert!(blocked(&CastleSiteRows { class3: vec![edge], model45: vec![] }));
    let outside = CastleSiteRow { position: Position { x: site.x.wrapping_add(2561), ..site }, ..edge };
    assert!(!blocked(&CastleSiteRows { class3: vec![outside], model45: vec![] }));
}

#[test]
fn level_two_castle_site_gate_scans_live_castles_and_model45_rows() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let request = PlayerCommand {
        opcode: 6,
        argument_1: 2,
        flags: 0x40,
        ..PlayerCommand::default()
    };
    for (class, model) in [(3_u8, 2_u8), (10_u8, 45_u8)] {
        let mut session = inspection.level2_reset_session().expect("Level 2 site-gate session");
        session.select_campaign_entry_stage();
        let player_position = session.state.position;
        // Controlled geometry uses actual owner carriers. A fabricated raw
        // row can alias an existing actor sidecar and abort before the cast.
        let blocker_slot = if class == 3 {
            let live = &session.session.state.live;
            let existing = live.arena.objects.live_castles()
                .find(|root| root.owner_entity_index != session.state.entity_index)
                .map(|root| root.source_entity_index);
            let other = live.core.players.iter()
                .find(|player| player.entity_index != session.state.entity_index)
                .map(|player| player.entity_index).expect("other source owner");
            if let Some(slot) = existing {
                session.fixture_world_objects_mut().castle_at_mut(slot).unwrap().position = player_position;
                slot
            } else {
                session.fixture_world_objects_mut().build_castle(player_position, other)
                    .expect("controlled real Castle blocker")
            }
        } else {
            let live = &mut session.session.state.live;
            let slot = live.ordinary.houses.houses().iter()
                .find(|house| house.source_retained())
                .map(|house| house.entity_index).expect("actual owner House blocker");
            let house = live.ordinary.houses.house_mut(slot).unwrap();
            house.position = player_position;
            house.life = -1;
            let house = *house;
            house.publish_source(&mut live.arena.entities[usize::from(slot)]);
            slot
        };
        let blocker_index = usize::from(blocker_slot);
        let (class3_head, model45_head) = {
            let mut probe = session.clone();
            let arena = &mut probe.session.state.live.arena;
            let lists = crate::native_world::area_damage::capture_effect_lists(arena, None);
            (lists.class3_slots(arena).to_vec(), lists.model45_slots(arena).to_vec())
        };
        let head = if class == 3 { &class3_head } else { &model45_head };
        assert!(head.contains(&blocker_slot),
            "controlled blocker must be in frozen source head: class={class} model={model} slot={blocker_slot}, class3={class3_head:?}, model45={model45_head:?}");

        // The source cursor visits the newly allocated flyer after the
        // holder in this same request pass. Install the live blocker
        // before that request so the first 11CB0 gate rejects the flyer;
        // inserting it after the request would probe the later landing
        // branch and incorrectly permit a Castle root.
        session.step_outer_turn(request, 0);
        assert!(session.world_objects().castle().is_none());
        let flyer = session
            .world_objects()
            .castle_projectiles()
            .iter()
            .find(|projectile| projectile.site_rejected && !projectile.active)
            .copied()
            .unwrap_or_else(|| panic!(
                "same-pass site gate hides the blocked Castle flyer: class={class} model={model} slot={blocker_slot}, blocker={:?}, player={:?}, flyers={:?}, dispatch={:?}",
                session.arena.entities[blocker_index], session.state.position,
                session.world_objects().castle_projectiles(), session.dispatch_events(),
            ));
        assert_eq!((flyer.source_class, flyer.source_model), (9, 10));
        let flyer_generation = session.world_objects().slot_generation(flyer.source_entity_index);
        assert!(flyer.drawing_disabled);
        assert!(
            session
                .world_objects()
                .map_chains()
                .is_linked(flyer.source_entity_index)
        );
        assert!(
            !session
                .world_objects()
                .slots.free_slots
                .contains(&flyer.source_entity_index)
        );
        assert!(!session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                kind: ArenaObjectKind::CastleProjectile,
                ..
            }
        )));

        // DisableEntityDrawing keeps the row linked and reserved until
        // the next generic hidden-row prepass, where the source frees it.
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            !session
                .world_objects()
                .castle_projectiles()
                .iter()
                .any(|projectile| projectile.source_entity_index == flyer.source_entity_index)
        );
        let slot = flyer.source_entity_index;
        let generation = session.world_objects().slot_generation(slot);
        let free = session.world_objects().slots.free_slots.contains(&slot);
        let linked = session.world_objects().map_chains().is_linked(slot);
        let current = session.world_objects().live_arena_cursor_rows().into_iter()
            .find(|row| row.source_slot == slot);
        if free {
            assert!(!linked, "a free reclaimed flyer slot cannot stay mapped");
            assert_eq!(generation, flyer_generation);
        } else {
            // A later NewEvent in this pass may consume the reclaimed
            // address. Require its actual new generation and live mapping.
            assert_ne!(generation, flyer_generation,
                "a reserved slot must not retain the old flyer generation: current={current:?}");
            assert!(current.is_some() || session.arena.entities[usize::from(slot)].active,
                "a reused slot must have an actual current occupant");
            assert!(linked, "the current reused occupant must have its map membership");
        }
    }
}
