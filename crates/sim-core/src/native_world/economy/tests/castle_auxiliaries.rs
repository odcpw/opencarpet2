use super::*;

#[test]
fn level_two_outer_turn_dispatches_model15_auxiliary_through_update_entities() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("model-15 outer-dispatch session");
    // Materialise the authored group-8 constructor before allocating a
    // test Castle, so the test's free-stack assertions isolate the
    // Castle lifecycle rather than same-turn authored construction.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("model-15 source Castle");
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("model-15 Castle")
        .level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session
        .world_objects()
        .castle()
        .expect("model-15 Castle state")
        .auxiliary_slots[0];
    assert_ne!(auxiliary_slot, 0);
    let free_before = session.world_objects().slots.free_slots.len();
    let phase_before = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("live auxiliary before ordinary callback")
        .source_byte_3e;

    // The ordinary frame is UpdateEntities, where class5/action121 calls
    // sub_23C40. ApplyEvents' class-5 no-call hide/reclaim is a separate
    // event-generation schedule and must not be projected onto this walk.
    session.step_outer_turn(PlayerCommand::default(), 0);

    let auxiliary = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("ordinary action121 callback retains the auxiliary");
    assert!(auxiliary.active);
    assert_eq!(auxiliary.source_byte_3e, phase_before.wrapping_add(1));
    assert_eq!(session.world_objects().slots.free_slots.len(), free_before);
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&auxiliary_slot)
    );
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::CastleAuxiliary,
                ..
            } if *source_slot == auxiliary_slot
        )
    }));
}

#[test]
fn level_two_castle_auxiliary_creation_sets_source_relation_and_cooldown() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary creation session");
    let baseline_hash = session.world_objects().reset_hash();
    let root_position = Position {
        x: 0x20_00,
        y: 0x30_00,
        z: 0,
    };
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(root_position, 111)
        .expect("auxiliary creation Castle");
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("auxiliary creation Castle")
        .level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);

    let castle = session.world_objects().castle().expect("auxiliary Castle");
    assert_eq!(castle.auxiliary_count, 4);
    assert_eq!(castle.auxiliary_cooldown, 16);
    let auxiliary_slot = castle.auxiliary_slots[0];
    assert_ne!(auxiliary_slot, 0);
    assert_eq!(&castle.auxiliary_slots[1..4], &[0, 0, 0]);
    let child = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("created model-15 auxiliary child");
    assert_eq!(
        (
            child.target_view().class,
            child.target_view().model,
            child.action,
            child.id_entity_index,
            child.player_entity_index,
            child.yaw,
            child.roll
        ),
        (
            5,
            15,
            121,
            castle.source_id_entity_index,
            castle.source_id_entity_index,
            512,
            512
        )
    );
    assert_eq!(
        (
            child.life,
            child.max_life,
            child.speed,
            child.source_subspell_index,
            child.source_dword_10,
            child.source_byte_3e,
            child.source_byte_39,
            child.control_flags,
            child.visual_index,
        ),
        (
            CASTLE_AUXILIARY_MAX_LIFE,
            CASTLE_AUXILIARY_MAX_LIFE,
            CASTLE_AUXILIARY_MINIMUM_SPEED,
            500,
            i32::from(auxiliary_slot % 100),
            0,
            CASTLE_AUXILIARY_CADENCE + 4,
            SOURCE_REPLACEABLE_FLAG | 0x8,
            0,
        ),
        "sub_4C1E0 constructor fields remain distinct from the Castle root"
    );
    assert_eq!(
        child.position,
        Position {
            x: root_position.x.wrapping_add(128),
            y: root_position.y.wrapping_add(640),
            z: session.canonical_terrain().ground_height(Position {
                x: root_position.x.wrapping_add(128),
                y: root_position.y.wrapping_add(640),
                z: 0,
            }),
        }
    );

    for _ in 0..2 {
        session
            .fixture_world_objects_mut()
            .castle
            .first_mut()
            .expect("auxiliary Castle")
            .auxiliary_cooldown = 0;
        session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    }
    let created_hash = session.world_objects().reset_hash();
    let constructor_fields = session
        .world_objects()
        .castle()
        .expect("three-auxiliary Castle")
        .auxiliary_slots[..3]
        .iter()
        .map(|slot| {
            let child = session
                .world_objects()
                .castle_defenders()
                .iter()
                .find(|child| child.source_entity_index == *slot)
                .expect("constructor-counter auxiliary");
            (child.source_byte_3e, child.source_byte_39)
        })
        .collect::<Vec<_>>();
    assert_eq!(constructor_fields, vec![(0, 19), (1, 18), (2, 17)]);

    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
    let replay_castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(root_position, 111)
        .expect("replayed auxiliary Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    for ordinal in 0..3 {
        if ordinal != 0 {
            session
                .fixture_world_objects_mut()
                .castle
                .first_mut()
                .expect("replayed Castle")
                .auxiliary_cooldown = 0;
        }
        session
            .fixture_world_objects_mut()
            .maintain_castle_defenders(replay_castle_slot);
    }
    assert_eq!(session.world_objects().reset_hash(), created_hash);
}

#[test]
fn level_two_castle_auxiliary_uses_pass_start_membership_with_live_target_fields() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary membership session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("membership Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let auxiliary_id = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("auxiliary")
        .id_entity_index;
    let target_slot = 50_u16;
    let auxiliary_position = Position {
        x: 0x3000,
        y: 0x3000,
        z: 0,
    };
    let target_position = Position {
        x: auxiliary_position.x.wrapping_add(256),
        y: auxiliary_position.y,
        z: 0,
    };
    let tied_target_slot = 51_u16;
    let same_pass_birth_slot = 49_u16;
    for entity in &mut session.arena.entities {
        if entity.class == 3 {
            entity.source_id = auxiliary_id;
        }
    }
    let target = &mut session.arena.entities[usize::from(target_slot)];
    target.index = target_slot;
    target.active = true;
    target.class = 3;
    target.model = 0;
    target.life = 100;
    target.source_id = auxiliary_id.wrapping_add(1);
    target.control_flags = 0;
    target.position = target_position;
    let tied_target = &mut session.arena.entities[usize::from(tied_target_slot)];
    tied_target.index = tied_target_slot;
    tied_target.active = true;
    tied_target.class = 3;
    tied_target.model = 0;
    tied_target.life = 100;
    tied_target.source_id = auxiliary_id.wrapping_add(2);
    tied_target.control_flags = 0;
    tied_target.position = target_position;
    let same_pass_birth = &mut session.arena.entities[usize::from(same_pass_birth_slot)];
    same_pass_birth.index = same_pass_birth_slot;
    same_pass_birth.active = true;
    same_pass_birth.class = 2;
    same_pass_birth.model = 0;
    same_pass_birth.life = 100;
    same_pass_birth.source_id = auxiliary_id.wrapping_add(3);
    same_pass_birth.control_flags = 0;
    same_pass_birth.position = Position {
        x: auxiliary_position.x.wrapping_add(64),
        y: auxiliary_position.y,
        z: 0,
    };
    let membership = session
        .arena
        .objects
        .castle_auxiliary_membership(&session.arena.entities);

    // These fields change after the source list is built. sub_23C40 does
    // not requalify class/life/draw state while traversing that list.
    let target = &mut session.arena.entities[usize::from(target_slot)];
    target.active = false;
    target.life = -1;
    target.control_flags |= ENTITY_DRAW_DISABLED_BIT;
    // A nearer row that changes into class 3 after the source list was
    // built is not eligible until the next UpdateEntities pass.
    session.arena.entities[usize::from(same_pass_birth_slot)].class = 3;
    {
        let child = session
            .arena
            .objects
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("mutable auxiliary");
        child.action = 121;
        child.position = auxiliary_position;
        child.yaw = u16::try_from(heading_for_positions(auxiliary_position, target_position))
            .expect("target heading");
        child.roll = child.yaw;
        child.speed = 0;
        child.source_byte_3e = CASTLE_AUXILIARY_CADENCE;
        child.source_byte_39 = 1;
    }
    session.arena.objects.begin_turn();
    {
        let live = &mut session.session.state.live;
        assert!(live.arena.objects.step_castle_child_terminal_slot(
            auxiliary_slot,
            &mut live.arena.entities,
            &membership,
            &mut live.terrain,
        ));
    }
    let child = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("retained auxiliary");
    assert_eq!((child.action, child.target_sphere_slot), (122, target_slot));
    assert_eq!(
        child.source_byte_3e,
        CASTLE_AUXILIARY_CADENCE.wrapping_add(1)
    );
    assert!(session.world_objects().events().is_empty());
    // The equal-distance slot 51 was in the same pass-start list, but the
    // source scan retains the first (lower) slot on a strict-distance tie.
    session.arena.entities[usize::from(tied_target_slot)].control_flags |= 0x20;

    // Reusing the same numeric slot after the rebuild must not alias the
    // captured member identity.
    let mut stale = session.clone();
    stale
        .arena
        .objects
        .slots.slot_generations
        .insert(target_slot, 1);
    let child = stale
        .arena
        .objects
        .castle_defenders
        .iter_mut()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("stale-generation auxiliary");
    child.action = 121;
    child.target_sphere_slot = 0;
    child.source_byte_3e = CASTLE_AUXILIARY_CADENCE;
    let live = &mut stale.session.state.live;
    assert!(live.arena.objects.step_castle_child_terminal_slot(
        auxiliary_slot,
        &mut live.arena.entities,
        &membership,
        &mut live.terrain,
    ));
    assert_eq!(
        stale
            .world_objects()
            .castle_defenders()
            .iter()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("stale-generation auxiliary retained")
            .action,
        121
    );
}

#[test]
fn level_two_castle_auxiliary_action122_aims_before_rejecting_hidden_target() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary hidden-target session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("hidden-target Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let target_slot = 50_u16;
    let auxiliary_position = Position {
        x: 0x1800,
        y: 0x2000,
        z: 128,
    };
    let target_position = Position {
        x: 0x1a00,
        y: 0x2100,
        z: 96,
    };
    {
        let target = &mut session.arena.entities[usize::from(target_slot)];
        target.index = target_slot;
        target.active = false;
        target.class = 3;
        target.model = 0;
        target.life = -1;
        target.source_id = 0x7777;
        target.control_flags = ENTITY_DRAW_DISABLED_BIT;
        target.position = target_position;
    }
    {
        let child = session
            .arena
            .objects
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("mutable auxiliary");
        child.action = 122;
        child.target_sphere_slot = target_slot;
        child.position = auxiliary_position;
        child.roll = 0;
        child.speed = 0;
        child.source_byte_3e = 4;
    }

    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    let auxiliary = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("rejected-target auxiliary");
    assert_eq!(
        auxiliary.roll,
        u16::try_from(heading_for_positions(auxiliary_position, target_position))
            .expect("hidden-target heading")
    );
    assert_eq!(
        (auxiliary.action, auxiliary.speed, auxiliary.source_byte_3e),
        (121, CASTLE_AUXILIARY_MINIMUM_SPEED, 5)
    );
}

#[test]
fn level_two_castle_auxiliary_replacement_clears_later_pass_memberships() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary replacement-list session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("replacement-list Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("Castle")
        .auxiliary_cooldown = 0;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slots = session
        .world_objects()
        .castle()
        .expect("Castle")
        .auxiliary_slots
        .iter()
        .copied()
        .filter(|slot| *slot != 0)
        .collect::<Vec<_>>();
    assert!(auxiliary_slots.len() >= 2);
    let earlier_slot = auxiliary_slots[0];
    let later_slot = auxiliary_slots[1];
    assert!(earlier_slot < later_slot);
    let target_slot = 50_u16;
    let target_position = Position {
        x: 768,
        y: 256,
        z: 64,
    };
    {
        let target = &mut session.arena.entities[usize::from(target_slot)];
        target.index = target_slot;
        target.active = true;
        target.class = 3;
        target.model = 0;
        target.life = 100;
        target.source_id = 0x7777;
        target.control_flags = 0;
        target.position = target_position;
    }
    let auxiliary_position = Position {
        x: 512,
        y: 256,
        z: 64,
    };
    {
        let economy = &mut session.arena.objects;
        let earlier = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == earlier_slot)
            .expect("earlier auxiliary");
        earlier.action = 122;
        earlier.target_sphere_slot = target_slot;
        earlier.position = auxiliary_position;
        earlier.source_byte_3e = 0;
        let later = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == later_slot)
            .expect("later auxiliary");
        later.action = 121;
        later.target_sphere_slot = 0;
        later.position = auxiliary_position;
        later.yaw = u16::try_from(heading_for_positions(auxiliary_position, target_position))
            .expect("target heading");
        later.roll = later.yaw;
        later.source_byte_3e = CASTLE_AUXILIARY_CADENCE;
        later.source_byte_39 = 1;
    }
    let mut ordinary = session.clone();
    let ordinary_membership = ordinary
        .arena
        .objects
        .castle_auxiliary_membership(&ordinary.arena.entities);
    {
        let live = &mut ordinary.session.state.live;
        assert!(live.arena.objects.step_castle_child_terminal_slot(
            earlier_slot,
            &mut live.arena.entities,
            &ordinary_membership,
            &mut live.terrain,
        ));
        assert!(live.arena.objects.step_castle_child_terminal_slot(
            later_slot,
            &mut live.arena.entities,
            &ordinary_membership,
            &mut live.terrain,
        ));
    }
    let ordinary_later = ordinary
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == later_slot)
        .expect("later auxiliary after ordinary allocation");
    assert_eq!(
        (ordinary_later.action, ordinary_later.target_sphere_slot),
        (122, target_slot),
        "ordinary free-slot allocation preserves the rebuilt list heads"
    );

    session.arena.objects.slots.free_slots.clear();
    session.arena.objects.replacement_cursor_exclusions = (1_u16..1_000)
        .filter(|slot| *slot != earlier_slot)
        .collect();
    let membership = session
        .arena
        .objects
        .castle_auxiliary_membership(&session.arena.entities);
    {
        let live = &mut session.session.state.live;
        assert!(live.arena.objects.step_castle_child_terminal_slot(
            earlier_slot,
            &mut live.arena.entities,
            &membership,
            &mut live.terrain,
        ));
        assert!(live.arena.objects.step_castle_child_terminal_slot(
            later_slot,
            &mut live.arena.entities,
            &membership,
            &mut live.terrain,
        ));
    }
    let later = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == later_slot)
        .expect("later auxiliary retained");
    assert_eq!((later.action, later.target_sphere_slot), (121, 0));

    let rebuilt_membership = session
        .arena
        .objects
        .castle_auxiliary_membership(&session.arena.entities);
    {
        let later = session
            .arena
            .objects
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == later_slot)
            .expect("later auxiliary for rebuilt list");
        later.action = 121;
        later.target_sphere_slot = 0;
        later.position = auxiliary_position;
        later.yaw = u16::try_from(heading_for_positions(auxiliary_position, target_position))
            .expect("rebuilt target heading");
        later.roll = later.yaw;
        later.source_byte_3e = CASTLE_AUXILIARY_CADENCE;
        later.source_byte_39 = 1;
    }
    let live = &mut session.session.state.live;
    assert!(live.arena.objects.step_castle_child_terminal_slot(
        later_slot,
        &mut live.arena.entities,
        &rebuilt_membership,
        &mut live.terrain,
    ));
    let later = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == later_slot)
        .expect("later auxiliary after rebuilt list");
    assert_eq!((later.action, later.target_sphere_slot), (122, target_slot));
}

#[test]
fn level_two_castle_auxiliary_damage_chain_and_lethal_transition_are_source_ordered() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary damage session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("damage Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("Castle")
        .auxiliary_cooldown = 0;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slots = session
        .world_objects()
        .castle()
        .expect("Castle")
        .auxiliary_slots
        .iter()
        .copied()
        .filter(|slot| *slot != 0)
        .collect::<Vec<_>>();
    let source_slot = auxiliary_slots[0];
    let linked_slot = auxiliary_slots[1];
    let attacker_slot = 50_u16;
    {
        let attacker = &mut session.arena.entities[usize::from(attacker_slot)];
        attacker.index = attacker_slot;
        attacker.active = true;
        attacker.class = 3;
        attacker.model = 0;
        attacker.life = 100;
        attacker.source_id = 0x7777;
        attacker.control_flags = 0;
    }
    {
        let child = session
            .arena
            .objects
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == source_slot)
            .expect("damage auxiliary");
        child.action = 121;
        child.source_byte_3e = 1;
        child.chain_next_slot = 0;
    }
    let mut lethal = session.clone();

    assert!(session.fixture_world_objects_mut().submit_damage(source_slot, 100, 49));
    assert!(
        session
            .fixture_world_objects_mut()
            .submit_damage(source_slot, 150, attacker_slot)
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(source_slot)
    );
    let child = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == source_slot)
        .expect("nonlethal auxiliary");
    assert_eq!(
        (
            child.life,
            child.pending_damage,
            child.pending_attacker_entity_index,
            child.damage_attacker_entity_index,
            child.action,
            child.target_sphere_slot,
            child.killer_entity_index,
            child.source_byte_3e,
        ),
        (750, 250, 0, attacker_slot, 122, attacker_slot, 0, 2)
    );

    {
        let economy = &mut lethal.arena.objects;
        let source = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == source_slot)
            .expect("chain source auxiliary");
        source.life = 1_000;
        source.pending_damage = 0;
        source.pending_attacker_entity_index = 0;
        source.damage_attacker_entity_index = 0;
        source.killer_entity_index = 0;
        source.action = 121;
        source.source_byte_3e = 1;
        source.chain_next_slot = linked_slot;
        let linked = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == linked_slot)
            .expect("lethal linked auxiliary");
        linked.life = -1;
        linked.damage_attacker_entity_index = attacker_slot;
    }
    assert!(
        lethal
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(source_slot)
    );
    let child = lethal
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == source_slot)
        .expect("lethal auxiliary retained for action124");
    assert_eq!(
        (
            child.life,
            child.damage_attacker_entity_index,
            child.killer_entity_index,
            child.action,
            child.source_byte_3e,
        ),
        (-1, attacker_slot, attacker_slot, 124, 2)
    );
}

#[test]
fn level_two_castle_auxiliary_roam_rng_peer_and_cave_probe_are_exact() {
    let roam = |actor: &mut creatures::creature_15::CastleDefenderState,
                peers: &[creatures::creature_15::DefenderTarget],
                terrain: &SessionTerrain| {
        let slots = peers.iter().map(|peer| peer.slot).collect::<Vec<_>>();
        creatures::creature_15::roam(
            actor,
            &creatures::creature_15::DefenderContext {
                terrain,
                targets: peers,
                class3: &[],
                model15: &slots,
                class5: &[],
                stage_runtime: None,
            },
        );
    };
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary roam session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("roam Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let mut child = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .copied()
        .expect("roaming auxiliary");
    let mut terrain = session.canonical_terrain().clone();
    terrain.planes.terrain_types.fill(0);
    terrain.planes.ground_heights.fill(0);
    let position = Position {
        x: 0x2080,
        y: 0x2080,
        z: 0,
    };
    terrain.planes.terrain_types[terrain_index(0x20, 0x20)] = 21;
    child.position = position;
    child.action = 121;
    child.yaw = 0;
    child.roll = 0;
    child.speed = CASTLE_AUXILIARY_MINIMUM_SPEED;
    child.source_byte_3e = 8;
    child.entity_rng = 0x1234;
    let mut expected_rng = child.entity_rng;
    for _ in 0..4 {
        expected_rng = next_rng16(expected_rng);
    }
    roam(&mut child, &[], &terrain);
    assert_eq!(child.entity_rng, expected_rng);
    assert_eq!((child.action, child.yaw), (121, 0));
    assert_ne!(child.position, position);

    let mut material_rejected = child;
    material_rejected.position = position;
    material_rejected.action = 121;
    material_rejected.source_byte_3e = 8;
    let rng_before = material_rejected.entity_rng;
    terrain.planes.terrain_types[terrain_index(0x20, 0x20)] = 0;
    roam(&mut material_rejected, &[], &terrain);
    assert_eq!(
        (material_rejected.action, material_rejected.entity_rng),
        (124, rng_before)
    );

    let mut cave = session.canonical_terrain().clone();
    cave.map_type = MapType::Cave;
    cave.planes.terrain_types.fill(21);
    cave.planes.ground_heights.fill(0);
    cave.planes.secondary_heights.fill(4);
    cave.planes.angles.fill(0);
    assert!(!creatures::creature_15::probe_blocked(&cave, position, 125));
    cave.planes.secondary_heights.fill(3);
    assert!(creatures::creature_15::probe_blocked(&cave, position, 125));
    cave.planes.secondary_heights.fill(255);
    cave.planes.angles[terrain_index(0x20, 0x20)] = 8;
    assert!(creatures::creature_15::probe_blocked(&cave, position, 125));
    cave.planes.angles[terrain_index(0x20, 0x20)] = 0;
    cave.planes.terrain_types[terrain_index(0x20, 0x20)] = 0;
    assert!(creatures::creature_15::probe_blocked(&cave, position, 125));

    let peer = creatures::creature_15::DefenderTarget {
        slot: auxiliary_slot.wrapping_add(1),
        source_id: child.id_entity_index.wrapping_add(1),
        class: 5,
        model: 15,
        life: 100,
        control_flags: 0,
        position: Position {
            x: position.x.wrapping_add(100),
            ..position
        },
        ..Default::default()
    };
    let expected_roll = u16::try_from(heading_for_positions(peer.position, position))
        .expect("peer avoidance heading");
    assert_ne!(expected_roll, 0, "peer must force roll away from yaw");

    // sub_24190 takes exactly one additional RNG draw when peer
    // avoidance makes roll differ from yaw. A remainder <= 10 admits
    // movement; a larger remainder retains the original position.
    let mut peer_moves = child;
    peer_moves.position = position;
    peer_moves.source_byte_3e = 1;
    peer_moves.yaw = 0;
    peer_moves.roll = 0x0600;
    peer_moves.entity_rng = 3;
    let moving_rng = next_rng16(peer_moves.entity_rng);
    assert!(moving_rng % 20 <= 10);
    roam(&mut peer_moves, &[peer], session.canonical_terrain());
    assert_eq!(
        (peer_moves.roll, peer_moves.entity_rng),
        (expected_roll, moving_rng)
    );
    assert_ne!(peer_moves.position, position);

    let mut peer_stays = peer_moves;
    peer_stays.position = position;
    peer_stays.roll = 0x0600;
    peer_stays.entity_rng = 0;
    let staying_rng = next_rng16(peer_stays.entity_rng);
    assert!(staying_rng % 20 > 10);
    roam(&mut peer_stays, &[peer], session.canonical_terrain());
    assert_eq!(
        (peer_stays.roll, peer_stays.entity_rng),
        (expected_roll, staying_rng)
    );
    assert_eq!(peer_stays.position, position);
}

#[test]
fn level_two_castle_auxiliary_action124_reaches_hidden_following_boundary_cleanup() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary action124 session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("action124 Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let generation = session.world_objects().slot_generation(auxiliary_slot);
    {
        let child = session
            .arena
            .objects
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("action124 auxiliary");
        child.action = 124;
        child.source_byte_3e = 7;
        child.control_flags |= 0x0010_0000;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    let child = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("action125 auxiliary");
    assert_eq!((child.action, child.source_byte_3e), (125, 8));
    assert_eq!(child.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);

    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    let child = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("hidden action125 auxiliary");
    assert_eq!(child.source_byte_3e, 9);
    assert_ne!(child.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(session.world_objects().map_chains().is_linked(auxiliary_slot));
    assert!(!session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::DeathBurstSpawned { source_entity_index, .. }
            if *source_entity_index == auxiliary_slot
    )));

    session.step_outer_turn(PlayerCommand::default(), 0);
    let retained_generation = session
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .map(|_| session.world_objects().slot_generation(auxiliary_slot));
    assert!(retained_generation.is_none_or(|current| current > generation));
    assert!(
        session.world_objects().slots.free_slots.contains(&auxiliary_slot)
            || session.world_objects().slot_generation(auxiliary_slot) > generation
    );
}

#[test]
fn level_two_castle_auxiliary_self_replacement_updates_the_current_fixed_row() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary self-replacement session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("self-replacement Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let target_slot = 50_u16;
    let target_position = Position {
        x: 512,
        y: 256,
        z: 80,
    };
    {
        let target = &mut session.arena.entities[usize::from(target_slot)];
        target.index = target_slot;
        target.active = true;
        target.class = 3;
        target.model = 0;
        target.life = 100;
        target.source_id = 0x7777;
        target.control_flags = 0;
        target.position = target_position;
    }
    {
        let economy = &mut session.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("mutable auxiliary");
        child.action = 122;
        child.target_sphere_slot = target_slot;
        child.position = Position {
            x: 1_024,
            y: 512,
            z: 300,
        };
        child.source_byte_3e = 0;
        economy.slots.free_slots.clear();
        economy.replacement_cursor_exclusions = (1_u16..1_000)
            .filter(|slot| *slot != auxiliary_slot)
            .collect();
    }
    let generation_before = session.world_objects().slot_generation(auxiliary_slot);
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );

    assert_eq!(
        session.world_objects().slot_generation(auxiliary_slot),
        generation_before.wrapping_add(1)
    );
    assert!(
        session
            .world_objects()
            .castle_defenders()
            .iter()
            .all(|child| child.source_entity_index != auxiliary_slot)
    );
    let projectile = session
        .world_objects()
        .authored_class5_archer_children()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("self-replaced class9/model13 row");
    let ground = session
        .canonical_terrain()
        .ground_height(Position::default());
    let expected_z = if 30_i16 > ground {
        26_i16.max(ground)
    } else {
        ground
    };
    assert_eq!(
        projectile.position,
        Position {
            x: 0,
            y: 0,
            z: expected_z
        }
    );
    assert_eq!(
        projectile.yaw,
        i16::try_from(heading_for_positions(Position::default(), target_position))
            .expect("zero-origin target heading")
    );
    let horizontal = crate::legacy_sqrt(wrapping_xy_distance(
        Position::default(),
        target_position,
    ));
    assert_eq!(
        projectile.pitch,
        crate::pitch_for_delta(
            i32::try_from(horizontal).expect("horizontal distance"),
            i32::from(target_position.z),
        )
    );
    assert_eq!(
        (
            projectile.entity_id,
            projectile.parent_entity_id,
            projectile.word_0x96,
            projectile.xtype,
            projectile.xsubtype,
            projectile.actual_speed,
            projectile.particle_index,
            projectile.shift_rot_x,
            projectile.shift_rot_y,
            projectile.fov,
            projectile.source_byte_3e,
            projectile.phase,
        ),
        (
            auxiliary_slot,
            auxiliary_slot,
            0,
            u8::MAX,
            u8::MAX,
            creatures::archer::mc2::ARCHER_CHILD_SPEED,
            0,
            0,
            0,
            125,
            (auxiliary_slot as u8).wrapping_add(1),
            0,
        )
    );
    assert_eq!(
        (projectile.collision_half_width, projectile.collision_vertical_offset, projectile.collision_half_height),
        (0, 125, 125)
    );
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&auxiliary_slot)
    );
}

#[test]
fn level_two_production_scheduler_advances_the_action122_self_replacement() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("production action122 replacement session");
    assert!(
        !session
            .step_outer_turn(PlayerCommand::default(), 0)
            .is_empty(),
        "prime the qualified one-shot authored activations before forcing the replacement arena"
    );
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("production action122 Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let target_slot = 50_u16;
    {
        let target = &mut session.arena.entities[usize::from(target_slot)];
        target.index = target_slot;
        target.active = true;
        target.class = 3;
        target.model = 0;
        target.life = 100;
        target.source_id = 0x7777;
        target.control_flags = 0;
        target.position = Position {
            x: 512,
            y: 256,
            z: 80,
        };
    }
    {
        let economy = &mut session.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("production action122 auxiliary");
        child.action = 122;
        child.target_sphere_slot = target_slot;
        child.position = Position {
            x: 1_024,
            y: 512,
            z: 300,
        };
        child.source_byte_3e = 0;
        economy.slots.free_slots.clear();
        economy.replacement_cursor_exclusions = (1_u16..1_000)
            .filter(|slot| *slot != auxiliary_slot)
            .collect();
    }
    let generation_before = session.world_objects().slot_generation(auxiliary_slot);

    let evidence = session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !evidence.is_empty(),
        "production action122 pass failed: {:?}",
        session.dispatch_events()
    );
    assert_eq!(
        session.world_objects().slot_generation(auxiliary_slot),
        generation_before.wrapping_add(1)
    );
    assert!(
        session
            .world_objects()
            .castle_defenders()
            .iter()
            .all(|child| child.source_entity_index != auxiliary_slot)
    );
    let replacement = session
        .world_objects()
        .authored_class5_archer_children()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("production scheduler retains the action122 replacement");
    assert_eq!(
        replacement.source_byte_3e,
        (auxiliary_slot as u8).wrapping_add(1),
        "the common epilogue advances the NewEvent replacement, not the retired Castle auxiliary"
    );
    assert!(
        session
            .cf10_production_schedule_receipts()
            .iter()
            .any(|receipt| matches!(
                receipt,
                crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                    slot,
                    original,
                    current:
                        crate::campaign::schedule::CurrentOccupant::Known { selector, .. },
                    ..
                } if *slot == auxiliary_slot
                    && original.registry_key().selector
                        == crate::campaign::spec::BehaviorSelector::ClassAction {
                            class: 5,
                            action: 122,
                        }
                    && selector.registry_key().selector
                        == crate::campaign::spec::BehaviorSelector::ClassAction {
                            class: 9,
                            action: 13,
                        }
                    && selector.observed_phase()
                        == Some((auxiliary_slot as u8).wrapping_add(1))
            ))
    );
}

#[test]
fn level_two_castle_auxiliary_self_replaced_burst_reclaims_on_following_boundary() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary death self-replacement session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("self-replacement Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    {
        let economy = &mut session.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("mutable auxiliary");
        child.action = 125;
        child.source_byte_3e = 0;
        child.position = Position {
            x: 0x4000,
            y: 0x5000,
            z: 300,
        };
        economy.slots.free_slots.clear();
        economy.replacement_cursor_exclusions = (1_u16..1_000)
            .filter(|slot| *slot != auxiliary_slot)
            .collect();
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    let burst = session
        .world_objects()
        .death_bursts()
        .iter()
        .find(|burst| burst.source_entity_index == auxiliary_slot)
        .expect("self-replaced death burst");
    assert_eq!(burst.position, Position::default());
    assert_eq!(burst.id_entity_index, auxiliary_slot);
    assert!(!burst.active);
    assert_ne!(burst.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(burst.source_byte_3e, (auxiliary_slot as u8).wrapping_add(1));
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&auxiliary_slot)
    );
    assert!(!session.world_objects().slots.free_slots.contains(&auxiliary_slot));
    assert!(session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::DeathBurstSpawned {
            source_entity_index,
            id_entity_index,
            ..
        } if *source_entity_index == auxiliary_slot && *id_entity_index == auxiliary_slot
    )));
    assert!(!session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::DeathBurstExpired { source_entity_index, .. }
            if *source_entity_index == auxiliary_slot
    )));

    let replacement_generation = session.world_objects().slot_generation(auxiliary_slot);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .death_bursts()
            .iter()
            .all(|burst| burst.source_entity_index != auxiliary_slot)
    );
    assert!(
        session.world_objects().slots.free_slots.contains(&auxiliary_slot)
            || session.world_objects().slot_generation(auxiliary_slot) > replacement_generation,
        "the following boundary either leaves the reclaimed slot free or a later source callback reuses it"
    );
    assert!(!session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::DeathBurstExpired { source_entity_index, .. }
            if *source_entity_index == auxiliary_slot
    )));
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            source_slot,
            kind: ArenaObjectKind::DeathBurst,
            ..
        } if *source_slot == auxiliary_slot
    )));
}

#[test]
fn level_two_production_scheduler_advances_the_inactive_action125_replacement() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("production action125 replacement session");
    assert!(
        !session
            .step_outer_turn(PlayerCommand::default(), 0)
            .is_empty(),
        "prime the qualified one-shot authored activations before forcing the replacement arena"
    );
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("production action125 Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    {
        let economy = &mut session.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("production action125 auxiliary");
        child.action = 125;
        child.source_byte_3e = 0;
        child.position = Position {
            x: 0x4000,
            y: 0x5000,
            z: 300,
        };
        economy.slots.free_slots.clear();
        economy.replacement_cursor_exclusions = (1_u16..1_000)
            .filter(|slot| *slot != auxiliary_slot)
            .collect();
    }
    let generation_before = session.world_objects().slot_generation(auxiliary_slot);

    let evidence = session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !evidence.is_empty(),
        "production action125 pass failed: {:?}",
        session.dispatch_events()
    );
    assert_eq!(
        session.world_objects().slot_generation(auxiliary_slot),
        generation_before.wrapping_add(1)
    );
    let burst = session
        .world_objects()
        .death_bursts()
        .iter()
        .find(|burst| burst.source_entity_index == auxiliary_slot)
        .expect("inactive self-replaced death burst remains until the following boundary");
    assert!(!burst.active);
    assert_eq!(
        burst.source_byte_3e,
        (auxiliary_slot as u8).wrapping_add(1),
        "the common epilogue advances the inactive NewEvent replacement through its raw carrier"
    );
    assert!(
        session
            .cf10_production_schedule_receipts()
            .iter()
            .any(|receipt| matches!(
                receipt,
                crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                    slot,
                    original,
                    current: crate::campaign::schedule::CurrentOccupant::Inactive,
                    ..
                } if *slot == auxiliary_slot
                    && original.registry_key().selector
                        == crate::campaign::spec::BehaviorSelector::ClassAction {
                            class: 5,
                            action: 125,
                        }
            ))
    );

    let replacement_generation = session.world_objects().slot_generation(auxiliary_slot);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .death_bursts()
            .iter()
            .all(|burst| burst.source_entity_index != auxiliary_slot)
    );
    assert!(
        session.world_objects().slots.free_slots.contains(&auxiliary_slot)
            || session.world_objects().slot_generation(auxiliary_slot) > replacement_generation
    );
}

#[test]
fn level_two_castle_auxiliary_non_alias_and_allocator_failure_stay_distinct() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary allocation discriminator session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("allocation discriminator Castle");
    session.fixture_world_objects_mut().castle.first_mut().expect("Castle").level = 3;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let auxiliary_slot = session.world_objects().castle().expect("Castle").auxiliary_slots[0];
    let target_slot = 50_u16;
    let target_position = Position {
        x: 1_280,
        y: 512,
        z: 80,
    };
    {
        let target = &mut session.arena.entities[usize::from(target_slot)];
        target.index = target_slot;
        target.active = true;
        target.class = 3;
        target.model = 0;
        target.life = 100;
        target.source_id = 0x7777;
        target.control_flags = 0;
        target.position = target_position;
    }
    let auxiliary_position = Position {
        x: 1_024,
        y: 512,
        z: 300,
    };
    let launch_fov = {
        let economy = &mut session.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("mutable auxiliary");
        child.action = 122;
        child.target_sphere_slot = target_slot;
        child.position = auxiliary_position;
        child.source_byte_3e = 0;
        economy.slots.free_slots = vec![900];
        economy.replacement_cursor_exclusions.clear();
        child.fov
    };
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    let projectile = session
        .world_objects()
        .authored_class5_archer_children()
        .iter()
        .find(|child| child.source_entity_index == 900)
        .expect("ordinary-free projectile");
    assert_eq!(
        projectile.position,
        Position {
            x: auxiliary_position.x,
            y: auxiliary_position.y,
            // sub_23E60 raises the newborn Arrow by half of the shooter's array fov.
            z: auxiliary_position.z.wrapping_add(launch_fov / 2),
        }
    );
    assert_eq!(
        (
            projectile.entity_id,
            projectile.word_0x96,
            projectile.xtype,
            projectile.xsubtype,
            projectile.particle_index,
            projectile.shift_rot_x,
            projectile.shift_rot_y,
            projectile.source_byte_3e,
            projectile.phase,
        ),
        (
            session
                .world_objects()
                .castle()
                .expect("Castle")
                .source_id_entity_index,
            target_slot,
            3,
            u8::MAX,
            creatures::archer::mc2::ARCHER_CHILD_PARTICLE_INDEX,
            0,
            0,
            900_u16 as u8,
            0,
        )
    );
    assert_eq!(
        i16::from_le_bytes(
            session.arena.entities[usize::from(target_slot)].record_bytes()[58..60]
                .try_into()
                .expect("target timer bytes"),
        ),
        100
    );

    let mut exhausted = session.clone();
    exhausted
        .arena
        .objects
        .authored_class5_archer_children
        .clear();
    exhausted.arena.entities[usize::from(target_slot)].record[58..60]
        .copy_from_slice(&7_i16.to_le_bytes());
    let generation_before = exhausted.world_objects().slot_generation(auxiliary_slot);
    let target_record_before = exhausted.arena.entities[usize::from(target_slot)]
        .record_bytes()
        .to_vec();
    {
        let economy = &mut exhausted.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("failure-path auxiliary");
        child.action = 122;
        child.target_sphere_slot = target_slot;
        child.position = auxiliary_position;
        child.source_byte_3e = 0;
        economy.slots.free_slots.clear();
        economy.replacement_cursor_exclusions = (1_u16..1_000).collect();
    }
    assert!(
        exhausted
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    assert_eq!(
        exhausted.world_objects().slot_generation(auxiliary_slot),
        generation_before
    );
    assert!(
        exhausted
            .world_objects()
            .authored_class5_archer_children()
            .is_empty()
    );
    let auxiliary = exhausted
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("allocator failure retains auxiliary");
    assert_eq!((auxiliary.action, auxiliary.source_byte_3e), (122, 1));
    assert_eq!(
        exhausted.arena.entities[usize::from(target_slot)].record_bytes(),
        target_record_before,
        "sub_5EF70 feedback is conditional on successful allocation"
    );

    let mut death_failure = exhausted.clone();
    let generation_before = death_failure.world_objects().slot_generation(auxiliary_slot);
    let events_before = death_failure.world_objects().events().len();
    let burst_count_before = death_failure.world_objects().death_bursts().len();
    {
        let economy = &mut death_failure.arena.objects;
        let child = economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == auxiliary_slot)
            .expect("death failure-path auxiliary");
        child.action = 125;
        child.source_byte_3e = 0;
        child.control_flags &= !ENTITY_DRAW_DISABLED_BIT;
        economy.slots.free_slots.clear();
        economy.replacement_cursor_exclusions = (1_u16..1_000).collect();
    }
    assert!(
        death_failure
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(auxiliary_slot)
    );
    assert_eq!(
        death_failure.world_objects().slot_generation(auxiliary_slot),
        generation_before
    );
    assert_eq!(
        death_failure.world_objects().death_bursts().len(),
        burst_count_before
    );
    assert_eq!(death_failure.world_objects().events().len(), events_before);
    let auxiliary = death_failure
        .world_objects()
        .castle_defenders()
        .iter()
        .find(|child| child.source_entity_index == auxiliary_slot)
        .expect("failed burst retains source row until the next boundary");
    assert_ne!(auxiliary.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!((auxiliary.action, auxiliary.source_byte_3e), (125, 1));
    assert!(!death_failure.world_objects().slots.free_slots.contains(&auxiliary_slot));
    assert!(
        death_failure
            .world_objects()
            .map_chains()
            .is_linked(auxiliary_slot)
    );

    death_failure.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        death_failure
            .world_objects()
            .castle_defenders()
            .iter()
            .all(|child| child.source_entity_index != auxiliary_slot)
    );
    assert!(
        death_failure.world_objects().slots.free_slots.contains(&auxiliary_slot)
            || death_failure.world_objects().slot_generation(auxiliary_slot) > generation_before,
        "the following source boundary reclaims the hidden original before any later same-pass reuse"
    );
}

#[test]
fn level_two_castle_auxiliary_invalid_relation_clears_slot_and_restarts_cooldown() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary invalidation session");
    let baseline_hash = session.world_objects().reset_hash();
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("auxiliary invalidation Castle");
    let invalid_slot;
    {
        let mut economy = session.fixture_world_objects_mut();
        economy
            .castle
            .first_mut()
            .expect("auxiliary invalidation Castle")
            .level = 3;
        economy.maintain_castle_defenders(castle_slot);
        invalid_slot = economy
            .castle_at(castle_slot)
            .expect("created auxiliary Castle")
            .auxiliary_slots[0];
        economy
            .castle_defenders
            .iter_mut()
            .find(|child| child.source_entity_index == invalid_slot)
            .expect("created auxiliary child")
            .action = 125;
        economy
            .castle
            .first_mut()
            .expect("auxiliary invalidation Castle")
            .auxiliary_cooldown = 0;
        economy.maintain_castle_defenders(castle_slot);
    }
    let castle = session.world_objects().castle().expect("invalidated Castle");
    assert_eq!(castle.auxiliary_slots[0], 0);
    assert_eq!(castle.auxiliary_count, 4);
    assert_eq!(castle.auxiliary_cooldown, 16);
    // `sub_5FF50` clears only the stale relation/cooldown. The wrong
    // action row remains live and is not returned to the free arena by
    // this maintenance walk.
    assert!(!session.world_objects().slots.free_slots.contains(&invalid_slot));
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&invalid_slot)
    );
    assert!(
        session
            .world_objects()
            .castle_defenders()
            .iter()
            .find(|child| child.source_entity_index == invalid_slot)
            .is_some_and(|child| child.active && child.action == 125)
    );
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
}

#[test]
fn level_two_castle_auxiliary_walk_respects_authored_tail_bound() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("auxiliary tail-bound session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("auxiliary tail-bound Castle");
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy
            .castle
            .first_mut()
            .expect("auxiliary tail-bound Castle");
        castle.level = 3;
        castle.auxiliary_slots[4] = 0xbeef;
        castle.auxiliary_count = 0;
        castle.auxiliary_cooldown = 16;
        economy.maintain_castle_defenders(castle_slot);
    }
    let castle = session.world_objects().castle().expect("tail-bound Castle");
    assert_eq!(castle.auxiliary_cooldown, 15);
    assert_eq!(castle.auxiliary_slots[4], 0xbeef);
}

#[test]
fn level_two_quickfair_child_replacement_compaction_preserves_source_identity() {
    fn assert_child(
        economy: &WorldObjectState,
        parent: AuthoredModel1Source,
        slot: u16,
        previous_generation: u32,
    ) {
        let children = economy
            .model17_spawned_children()
            .iter()
            .filter(|child| child.active && child.parent_entity_index == parent.source_entity_index)
            .collect::<Vec<_>>();
        assert_eq!(
            children.len(),
            1,
            "seed 10 emits only the first shape-cell child"
        );
        let child = children[0];
        assert_eq!(child.source_entity_index, slot);
        assert_eq!(child.parent_entity_id, parent.source_entity_index);
        assert_eq!((child.source_class, child.model, child.action), (10, 0, 0));
        assert_eq!(
            (child.subspell_index, child.max_life, child.life),
            (400, 8, 8)
        );
        assert_eq!(
            (child.control_flags, child.shift_rot_x, child.shift_rot_y),
            (0x0002_0080, 128, 128)
        );
        assert_eq!(
            child.position,
            Position {
                x: parent.position.x.wrapping_sub(97),
                y: parent.position.y.wrapping_sub(157),
                z: parent.position.z,
            }
        );
        assert_eq!(child.phase, slot as u8);
        assert_eq!(
            child.entity_rng,
            slot.wrapping_add(economy.global_rng as u16)
        );
        assert_eq!(economy.source_rng.get(&slot), Some(&child.entity_rng));
        assert_eq!(
            economy.slot_generation(slot),
            previous_generation.wrapping_add(1)
        );
        assert!(economy.map_chains().is_linked(slot));
    }

    let session = level_two_possession_lifecycle_session();
    let terrain = session.canonical_terrain().clone();
    let mut baseline = session.world_objects().clone();
    let mut roots = Vec::new();
    for authored_index in [216_u16, 217, 218] {
        let feature = session
            .mission
            .authored_features()
            .iter()
            .find(|feature| feature.index == authored_index)
            .copied()
            .expect("qualified group-20 Quickfair feature");
        assert_eq!(
            (feature.kind, feature.subtype, feature.activation_group),
            (10, 1, 20)
        );
        roots.push(
            baseline
                .allocate_authored_model1(authored_index, feature.world_position(0), &terrain)
                .expect("ordinary NewAdd0A01 Quickfair constructor"),
        );
    }
    let [victim, neighbor, selected] = roots.as_slice() else {
        panic!("three qualified Quickfairs");
    };
    let (victim_slot, neighbor_slot, selected_slot) = (
        victim.source_entity_index,
        neighbor.source_entity_index,
        selected.source_entity_index,
    );
    assert_eq!(
        baseline
            .authored_model1()
            .last()
            .map(|row| row.source_entity_index),
        Some(selected_slot)
    );

    // Exhaust only the ordinary capacity fixture, then admit one real
    // constructor's replaceable carrier below the callback's last row.
    baseline.exhaust_new_event_capacity_for_test();
    let selected_row = baseline
        .authored_model1
        .iter_mut()
        .find(|row| row.source_entity_index == selected_slot)
        .expect("selected root");
    selected_row.entity_rng = 10;
    selected_row.life = 1;
    selected_row.control_flags &= !0x02;
    baseline.source_rng.insert(selected_slot, 10);
    let selected_before = *baseline
        .authored_model1()
        .iter()
        .find(|row| row.source_entity_index == selected_slot)
        .expect("selected root");
    let neighbor_before = *baseline
        .authored_model1()
        .iter()
        .find(|row| row.source_entity_index == neighbor_slot)
        .expect("nearest surviving neighbor");
    let selected_generation = baseline.slot_generation(selected_slot);
    let neighbor_generation = baseline.slot_generation(neighbor_slot);
    let victim_generation = baseline.slot_generation(victim_slot);
    let root_count = baseline.authored_model1().len();
    let child_count = baseline.model17_spawned_children().len();

    let mut earlier_replaced = baseline.clone();
    earlier_replaced
        .authored_model1
        .iter_mut()
        .find(|row| row.source_entity_index == victim_slot)
        .expect("earlier active victim")
        .control_flags |= SOURCE_REPLACEABLE_FLAG;
    assert!(earlier_replaced.step_authored_model1_slot(selected_slot));
    assert_eq!(earlier_replaced.authored_model1().len(), root_count - 1);
    assert!(
        !earlier_replaced
            .authored_model1()
            .iter()
            .any(|row| row.source_entity_index == victim_slot)
    );
    let mut expected = selected_before;
    expected.life = 0;
    expected.entity_rng = 37_221;
    expected.phase = expected.phase.wrapping_add(1);
    expected.control_flags |= 0x02;
    expected.last_sound_id = 3;
    assert_eq!(
        earlier_replaced
            .authored_model1()
            .iter()
            .find(|row| row.source_entity_index == selected_slot),
        Some(&expected)
    );
    assert_eq!(
        earlier_replaced.source_rng.get(&selected_slot),
        Some(&37_221)
    );
    assert_eq!(
        earlier_replaced.slot_generation(selected_slot),
        selected_generation
    );
    assert_eq!(
        earlier_replaced
            .authored_model1()
            .iter()
            .find(|row| row.source_entity_index == neighbor_slot),
        Some(&neighbor_before)
    );
    assert_eq!(
        earlier_replaced.slot_generation(neighbor_slot),
        neighbor_generation
    );
    assert_eq!(
        earlier_replaced.model17_spawned_children().len(),
        child_count + 1
    );
    assert_child(
        &earlier_replaced,
        selected_before,
        victim_slot,
        victim_generation,
    );

    // The selected root can itself be the only remaining replaceable row.
    // Its newly constructed child must survive without resurrecting the
    // old root or overwriting the child's constructor RNG sidecar.
    let mut self_replaced = baseline;
    self_replaced
        .authored_model1
        .iter_mut()
        .find(|row| row.source_entity_index == selected_slot)
        .expect("self-replaceable root")
        .control_flags |= SOURCE_REPLACEABLE_FLAG;
    assert!(!self_replaced.step_authored_model1_slot(selected_slot));
    assert_eq!(self_replaced.authored_model1().len(), root_count - 1);
    assert!(
        !self_replaced
            .authored_model1()
            .iter()
            .any(|row| row.source_entity_index == selected_slot)
    );
    assert_eq!(
        self_replaced
            .authored_model1()
            .iter()
            .find(|row| row.source_entity_index == neighbor_slot),
        Some(&neighbor_before)
    );
    assert_eq!(
        self_replaced.slot_generation(neighbor_slot),
        neighbor_generation
    );
    assert_eq!(
        self_replaced.model17_spawned_children().len(),
        child_count + 1
    );
    assert_child(
        &self_replaced,
        selected_before,
        selected_slot,
        selected_generation,
    );
}
