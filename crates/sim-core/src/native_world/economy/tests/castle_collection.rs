use super::*;

#[test]
fn stage_four_collectors_exclude_the_other_holders_current_target() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let position = Position { x: 10_000, y: 10_000, z: 0 };
    let castle_slot = session.fixture_world_objects_mut().build_castle(position, 111).unwrap();
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(castle_slot).unwrap();
        castle.level = 4;
        castle.phase = 0;
        castle.mana = 0;
        castle.mana_capacity = 78_600;
        economy.maintain_castle_defenders(castle_slot);
    }
    let slots = session.world_objects().castle_at(castle_slot).unwrap().defender_slots;
    assert!(slots[0] != 0 && slots[1] != 0 && slots[0] != slots[1]);
    let sphere = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(
        77, Position { x: 11_000, ..position }, 0, 0x1234, 500, 111,
    ).unwrap() as u16;
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    {
        let mut economy = session.fixture_world_objects_mut();
        for slot in &slots[..2] {
            economy.castle_children.iter_mut().find(|child| child.source_entity_index == *slot)
                .unwrap().target_sphere_slot = 0;
        }
        // A previously collected sphere cleared the live holder's word96;
        // the Castle's observation cache still contains the old address.
        economy.castle_at_mut(castle_slot).unwrap().defender_target_spheres = [0, sphere, 0];
        economy.maintain_castle_defenders(castle_slot);
    }
    let economy = session.world_objects();
    let target = |slot| economy.castle_children().iter()
        .find(|child| child.source_entity_index == slot).unwrap().target_sphere_slot;
    assert_eq!(target(slots[0]), sphere, "the first holder may choose the now-unclaimed sphere");
    assert_eq!(target(slots[1]), castle_slot, "the second holder excludes the first holder's current target");
}

#[test]
fn level_two_economy_conformance_addballon_carrier_vectors() {
    // Pinned remc2 6806c72, EventsFunctions.cpp:61802-61904
    // (AddBallon_60AB0): model-39 collection requires matching owner,
    // wrapped attraction distance, and the strict source AABB before the
    // carrier receives the payload and clears word96 on the sphere.
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let carrier_position = Position::default();
    let mut session = inspection
        .level2_reset_session()
        .expect("carrier vector session");
    let carrier_slot = session
        .fixture_world_objects_mut()
        .spawn_mana_carrier(carrier_position, 111, 0)
        .expect("carrier allocation");
    let wrong_owner = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(47, carrier_position, 0, 0x3333, 1, 112)
        .expect("wrong-owner sphere");
    let far = session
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
    let near_but_outside_aabb = session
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
    let valid = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(50, carrier_position, 0, 0x6666, 321, 111)
        .expect("valid sphere");
    session.fixture_world_objects_mut().begin_turn();
    for rejected in [wrong_owner, far, near_but_outside_aabb] {
        assert!(!session.fixture_world_objects_mut().absorb_sphere_into_carrier(
            u16::try_from(rejected).expect("sphere slot"),
            carrier_slot,
        ));
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .absorb_sphere_into_carrier(u16::try_from(valid).expect("sphere slot"), carrier_slot,)
    );
    let carrier = session.world_objects().carrier().expect("active carrier");
    assert_eq!((carrier.carried_mana, carrier.target_sphere_id), (321, 0));
    assert_eq!(
        session.world_objects().events(),
        &[EconomyEvent::ManaSphereCollected {
            sphere_id: valid,
            carrier_id: u32::from(carrier_slot),
            mana: 321,
        }]
    );
    let collected = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.id == valid)
        .expect("valid sphere remains allocated through its callback");
    assert!(collected.active);
    assert!(collected.pending_delete);
    assert_ne!(collected.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(
        session
            .world_objects()
            .spheres()
            .iter()
            .filter(|sphere| sphere.active)
            .count(),
        4
    );
    let collected_slot = collected.source_entity_index;
    session
        .fixture_world_objects_mut()
        .reclaim_inactive_slots_at_source_boundary();
    assert!(
        !session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == collected_slot)
    );
    assert!(!session.world_objects().map_chains().is_linked(collected_slot));
    assert!(session.world_objects().slots.free_slots.contains(&collected_slot));
}

#[test]
fn final_castle_loss_retires_collector_after_allocator_reclaims_root() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified economy fixture");
    let mut session = inspection.level2_reset_session().expect("economy session");
    let root = session.fixture_world_objects_mut().build_castle(Position::default(), 111).expect("Castle");
    session.fixture_world_objects_mut().castle.first_mut().unwrap().phase = 0;
    assert!(session.fixture_world_objects_mut().step_castle_action(root));
    let collector = session.world_objects().castle_at(root).unwrap().defender_slots[0];
    assert_ne!(collector, 0, "an ordinary maintenance visit must produce the collector");
    let collector_generation = session.world_objects().slot_generation(collector);

    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_entry_mut(root).unwrap();
        assert_eq!(castle.controller_chain_count, 0);
        castle.action = 6;
        castle.life = -1;
        castle.mana_capacity = 1_000;
        castle.mana = 2_900;
        // One slot admits destruction. The first overflow consumes it,
        // leaving 900 mana to release after the root has been hidden.
        economy.slots.free_slots.truncate(1);
        assert_eq!(economy.slots.free_slots.len(), 1);
    }
    session.fixture_world_objects_mut().begin_turn();
    assert!(session.fixture_world_objects_mut().step_castle_action(root));
    let release = session.world_objects().events().iter().filter_map(|event| match event {
        EconomyEvent::ManaSphereSpawned { source_entity_index, mana, .. }
            if *source_entity_index == root => Some(*mana),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(release, [2_000, 900]);
    assert!(session.world_objects().castle_entry(root).is_none(),
        "the overflow allocation must actually reclaim the root before maintenance");
    assert_eq!(session.world_objects().slot_generation(collector), collector_generation);
    assert!(session.world_objects().castle_children().iter().any(|child|
        child.source_entity_index == collector && child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0),
        "the old collector must retire using its destroyed root's retained links");
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.world_objects().slots.free_slots.contains(&collector)
        || session.world_objects().slot_generation(collector) != collector_generation);
}

#[test]
fn level_two_castle_collection_uses_current_stage_footprint() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut base = inspection
        .level2_reset_session()
        .expect("Castle collection session");
    let position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    let castle_slot = base
        .fixture_world_objects_mut()
        .build_castle(position, 111)
        .expect("Castle root");

    // A sphere between the stage-1 and stage-2 envelopes must be collected
    // only by the larger root; the stage-2 edge itself remains exclusive.
    for (stage, offset, collected) in [(1, 2_200_u16, false), (2, 2_200, true), (2, 3_356, false)]
    {
        let mut session = base.clone();
        let sphere_slot = session
            .fixture_world_objects_mut()
            .spawn_mana_sphere_from_death(
                901,
                Position {
                    x: position.x.wrapping_add(offset),
                    ..position
                },
                0,
                0x4321,
                1_000,
                111,
            )
            .expect("owned source mana sphere") as u16;
        {
            let mut economy = session.fixture_world_objects_mut();
            let castle = economy.castle_at_mut(castle_slot).expect("Castle root");
            castle.level = stage;
            castle.phase = 0;
            castle.mana_capacity = 18_000;
        }
        assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
        let sphere = session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == sphere_slot)
            .expect("sphere remains until reclaim");
        assert_eq!(sphere.pending_delete, collected, "stage={stage}, offset={offset}");
        assert_eq!(
            session.world_objects().castle_at(castle_slot).unwrap().mana,
            if collected { 1_000 } else { 0 }
        );
    }
}

#[test]
fn level_two_castle_collection_uses_frozen_source_slot_order() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection.level2_reset_session().expect("Castle collection session");
    let position = Position { x: 10_000, y: 10_000, z: 0 };
    let castle_slot = session.fixture_world_objects_mut().build_castle(position, 111).expect("Castle root");
    session.fixture_world_objects_mut().castle_at_mut(castle_slot).unwrap().phase = 0;
    let first = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(901, position, 0, 1, 200, 111).unwrap() as u16;
    let second = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(902, position, 0, 2, 300, 111).unwrap() as u16;
    {
        let mut economy = session.fixture_world_objects_mut();
        let first_index = economy.spheres.iter().position(|sphere| sphere.source_entity_index == first).unwrap();
        let second_index = economy.spheres.iter().position(|sphere| sphere.source_entity_index == second).unwrap();
        if (first_index < second_index) == (first < second) {
            economy.spheres.swap(first_index, second_index);
        }
        economy.rebuild_possession_guidance_source_slots();
    }
    let born_after_prepass = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(903, position, 0, 3, 400, 111).unwrap() as u16;
    let reset_free_slots = session.session.baseline.arena.objects.slots.free_slots.clone();
    let step = |session: &mut Mc2Simulation| {
        let live = &mut session.session.state.live;
        assert!(live.arena.objects.step_castle_action_with_final_loss(
            castle_slot, &mut live.terrain, &reset_free_slots, &mut |_, _| {},
        ));
    };
    let is_hidden = |session: &Mc2Simulation, slot| {
        session.world_objects().spheres().iter().find(|sphere| sphere.source_entity_index == slot).unwrap().pending_delete
    };

    step(&mut session);
    assert!(is_hidden(&session, first.min(second)), "first source slot is collected first");
    assert!(!is_hidden(&session, first.max(second)));
    step(&mut session); // odd phase
    step(&mut session);
    // Deliberately invoke another even Castle visit within the same frozen
    // list. Source 5F8F0 does not test the hidden bit; the first record is
    // still in the list and is credited again before the next prologue.
    assert!(!is_hidden(&session, first.max(second)));
    assert!(!is_hidden(&session, born_after_prepass), "same-pass birth is not in the frozen list");
    let first_mana = if first < second { 200 } else { 300 };
    assert_eq!(session.world_objects().castle_at(castle_slot).unwrap().mana, first_mana * 2);
    session.fixture_world_objects_mut().reclaim_inactive_slots_at_source_boundary();
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    step(&mut session); // odd phase
    step(&mut session);
    assert!(is_hidden(&session, first.max(second)), "the next prepass reclaims the first and selects the second");
    assert!(!is_hidden(&session, born_after_prepass));
    session.fixture_world_objects_mut().reclaim_inactive_slots_at_source_boundary();
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    step(&mut session); // odd phase
    step(&mut session);
    assert!(is_hidden(&session, born_after_prepass), "the next prepass admits the new sphere");
}

#[test]
fn level_two_sub5f810_uses_xyz_suppression_relation_exclusion_and_source_order() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("sub5F810 target session");
    let terrain = session.canonical_terrain().clone();
    let mut economy = session.fixture_world_objects_mut();
    let holder_position = Position {
        x: 100,
        y: 200,
        z: 300,
    };
    let spawn = |economy: &mut WorldObjectState, position: Position, owner: u16| {
        economy
            .spawn_mana_sphere_from_death(901, position, 0, 0x1234, 1, owner, &terrain)
            .expect("target sphere") as u16
    };
    let suppressed = spawn(
        &mut *economy,
        Position {
            x: 100,
            y: 200,
            z: 301,
        },
        111,
    );
    let tied_first = spawn(
        &mut *economy,
        Position {
            x: 110,
            y: 200,
            z: 300,
        },
        111,
    );
    let tied_second = spawn(
        &mut *economy,
        Position {
            x: 90,
            y: 200,
            z: 300,
        },
        111,
    );
    let wrong_player = spawn(
        &mut *economy,
        Position {
            x: 101,
            y: 200,
            z: 300,
        },
        112,
    );
    let excluded = spawn(
        &mut *economy,
        Position {
            x: 100,
            y: 200,
            z: 300,
        },
        111,
    );
    economy
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == suppressed)
        .expect("suppressed sphere")
        .control_flags = MANA_SPHERE_TARGET_SUPPRESSION_BIT;
    economy
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == wrong_player)
        .expect("wrong-player sphere")
        .player_entity_index = 112;
    economy.spheres.reverse();
    economy.rebuild_possession_guidance_source_slots();
    let expected_tie = tied_first.min(tied_second);
    assert_eq!(
        economy.select_castle_defender_sphere(holder_position, 111, excluded, 0),
        Some(expected_tie)
    );
    assert_eq!(
        economy.select_castle_defender_sphere(holder_position, 111, expected_tie, 0),
        Some(excluded)
    );
    let other_tie = if expected_tie == tied_first {
        tied_second
    } else {
        tied_first
    };
    // Excluding both the first tie winner and the exact-position row
    // leaves the other equal-distance source-order candidate.
    assert_eq!(
        economy.select_castle_defender_sphere(holder_position, 111, expected_tie, excluded),
        Some(other_tie)
    );
}

#[test]
fn level_two_reset_projects_static_model39_rows_into_sub5f810_selector() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut entities = inspection.entities().to_vec();
    let source_relation = 111_u16;
    let static_position = entities[1].position;

    // The qualified fixture has no authored model-39 row yet. Reuse
    // active source slots so this test exercises the same from-parts
    // projection against lossless entity records, rather than inserting
    // a sphere directly into the typed economy vector.
    let mut static_entity = entities[1].clone();
    static_entity.class = 10;
    static_entity.model = 39;
    static_entity.entity_rng = 0x1357;
    static_entity.position = static_position;
    static_entity.yaw = -321;
    static_entity.mana = 321;
    static_entity.control_flags = 0;
    static_entity = static_entity
        .with_record_byte(152, source_relation as u8)
        .with_record_byte(153, (source_relation >> 8) as u8);
    entities[1] = static_entity;

    let player_entity = &entities[usize::from(inspection.players()[0].entity_index)];
    let player_baseline_max_mana = entities[usize::from(source_relation)].max_mana;
    let mut economy = WorldObjectState::from_parts(
        SessionTerrain::from_inspection(&inspection),
        &entities,
        player_entity.mana,
        player_entity.model,
        0,
        inspection.players()[0].enabled_spell_holders[2],
        inspection.runtime().random_state,
    )
    .expect("static model-39 economy projection");

    assert_eq!(economy.spheres().len(), 1);
    let sphere = economy.spheres()[0];
    assert_eq!(
        (
            sphere.id,
            sphere.source_entity_index,
            sphere.entity_rng,
            sphere.position,
            sphere.yaw,
            sphere.mana,
            sphere.control_flags,
            sphere.owner_entity_index,
            sphere.player_entity_index,
        ),
        (
            1,
            1,
            0x1357,
            static_position,
            -321,
            321,
            0,
            source_relation,
            source_relation,
        )
    );
    economy.rebuild_possession_guidance_source_slots();
    assert_eq!(
        economy.select_castle_defender_sphere(static_position, source_relation, 0, 0),
        Some(1)
    );
    assert_eq!(
        economy.owner_max_mana.get(&source_relation),
        Some(&(player_baseline_max_mana + 321)),
        "sub_61000 adds static model-39 mana to the linked player's maxMana"
    );

    let reset = economy.clone();
    let baseline_hash = economy.reset_hash();
    economy.spheres[0].mana = 999;
    assert_ne!(economy.reset_hash(), baseline_hash);
    economy.clone_from(&reset);
    assert_eq!(economy.spheres().len(), 1);
    assert_eq!(economy.spheres()[0].mana, 321);
    assert_eq!(economy.reset_hash(), baseline_hash);
}

#[test]
fn level_two_castle_collector_birth_enters_projectile_collision_frame() {
    use crate::native_world::{creatures::archer::ArcherChildRequest, source_target};

    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .unwrap();
    session.fixture_world_objects_mut().castle.first_mut().unwrap().level = 1;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let collector_slot = session.world_objects().castle().unwrap().defender_slots[0];
    let position = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == collector_slot)
        .unwrap()
        .position;
    let packet = session
        .fixture_world_objects_mut()
        .allocate_castle_auxiliary_projectile_packet(ArcherChildRequest {
            parent_entity_index: castle_slot,
            parent_entity_id: 222,
            parent_word_0x96: collector_slot,
            parent_roll: 0,
            parent_position: position,
            parent_fov: 0,
            target_entity_index: collector_slot,
            target_class: 3,
            target_model: 3,
            target_position: position,
        })
        .unwrap();
    let context = source_target::Context {
        collision_shapes: inspection.presentation().collision_shapes(),
        map_type: Some(MapType::Day),
        ..Default::default()
    };
    let admitted =
        source_target::arrow_collision_frame(&session.arena, packet.source_entity_index, context)
            .unwrap();
    assert!(
        admitted
            .targets
            .iter()
            .any(|row| row.target.source_slot == collector_slot)
    );

    // The old constructor omitted this source bit and silently removed the
    // otherwise linked live collector from the real projectile consumer.
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == collector_slot)
        .unwrap()
        .control_flags &= !8;
    let excluded =
        source_target::arrow_collision_frame(&session.arena, packet.source_entity_index, context)
            .unwrap();
    assert!(
        !excluded
            .targets
            .iter()
            .any(|row| row.target.source_slot == collector_slot)
    );
}

#[test]
fn level_two_castle_defender_cadence_uses_root_phase_with_fixed_source_v21() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("fixed-v21 defender cadence session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("fixed-v21 defender cadence Castle");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.level = 4; // sub_60400 returns fixed v21 = 2.
        castle.phase = 0;
        castle.mana = 0;
        castle.mana_capacity = 78_600;
    }
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let (dead_slot, live_slot) = {
        let castle = session.world_objects().castle().expect("Castle");
        (castle.defender_slots[0], castle.defender_slots[1])
    };
    assert_ne!(dead_slot, 0);
    assert_ne!(live_slot, 0);
    {
        let mut economy = session.fixture_world_objects_mut();
        economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == dead_slot)
            .expect("slot-0 defender")
            .life = -1;
        let live = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == live_slot)
            .expect("slot-1 defender");
        live.source_byte_3e = 1;
        live.target_sphere_slot = 0xdead;
    }

    // The dead source slot is cleared first, but v21 remains two. Source
    // gates every defender with the Castle root's phase, not the child
    // phase, so root phase zero retargets this odd-phase live defender.
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let live = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == live_slot)
        .copied()
        .expect("live slot-1 defender remains indexed");
    assert_eq!(live.source_byte_3e, 1);
    assert_eq!(live.target_sphere_slot, castle_slot);
    let castle = session.world_objects().castle().expect("Castle");
    assert_eq!(castle.defender_slots, [0, live_slot, 0]);
    assert_eq!(castle.defender_count, 1);
}

#[test]
fn level_two_stage_one_castle_uses_one_holder_for_collection_and_arrival() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("stage-one Castle holder session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("stage-one Castle");
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("stage-one Castle");
        castle.level = 1;
        castle.phase = 0;
        castle.mana = 0;
        castle.mana_capacity = 8_500;
    }

    // Pinned remc2 sub_5FF50 creates one class-3/model-3/action-9 holder
    // at stages one through three. AddBallon_60AB0 uses that same row for
    // both collection and deposit; there is no parallel stage-one carrier.
    session.fixture_world_objects_mut().begin_turn();
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    assert!(session.world_objects().carriers().is_empty());
    let castle = session.world_objects().castle().expect("stage-one Castle");
    let defender_slot = castle.defender_slots[0];
    assert_ne!(defender_slot, 0);
    assert_eq!(castle.defender_count, 1);
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .filter(|child| {
                child.active && child.source_class == 3 && child.model == 3 && child.action == 9
            })
            .count(),
        1
    );
    for level in [2, 3] {
        session
            .fixture_world_objects_mut()
            .castle
            .first_mut()
            .expect("Castle stage")
            .level = level;
        session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
        let castle = session.world_objects().castle().expect("Castle stage");
        assert_eq!(castle.defender_count, 1);
        assert_eq!(castle.defender_slots[0], defender_slot);
    }

    let holder_position = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("source Castle holder")
        .position;
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, holder_position, 0, 0x1234, 500, 111)
        .expect("single holder sphere");
    let sphere_slot = u16::try_from(sphere_id).expect("sphere slot fits");
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("stage-one Castle");
        castle.level = 1;
        castle.phase = 0;
        let holder = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("source Castle holder");
        holder.source_byte_3e = 0;
        economy.rebuild_possession_guidance_source_slots();
    }
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("sphere-targeted holder")
            .target_sphere_slot,
        sphere_slot
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    assert_eq!(
        session
            .world_objects()
            .events()
            .iter()
            .filter(|event| matches!(
                event,
                EconomyEvent::CastleDefenderCollectedSphere {
                    defender_slot: event_defender,
                    sphere_id: event_sphere,
                    mana: 500,
                } if *event_defender == defender_slot && *event_sphere == sphere_id
            ))
            .count(),
        1
    );
    assert!(session.world_objects().events().iter().all(|event| !matches!(
        event,
        EconomyEvent::ManaCarrierSpawned { .. }
            | EconomyEvent::ManaCarrierArrived { .. }
    )));

    {
        let mut economy = session.fixture_world_objects_mut();
        economy.reclaim_inactive_slots_at_source_boundary();
        economy.rebuild_possession_guidance_source_slots();
        economy.maintain_castle_defenders(castle_slot);
    }
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("returning holder")
            .target_sphere_slot,
        castle_slot
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    assert_eq!(
        session.world_objects().castle().expect("Castle deposit").mana,
        500
    );
    assert_eq!(
        session
            .world_objects()
            .events()
            .iter()
            .filter(|event| matches!(
                event,
                EconomyEvent::CastleDefenderArrived {
                    defender_slot: event_defender,
                    castle_id,
                    mana: 500,
                } if *event_defender == defender_slot
                    && *castle_id == castle_slot
            ))
            .count(),
        1
    );
    assert!(session.world_objects().carriers().is_empty());
}

#[test]
fn level_two_castle_defender_addballon_class3_threshold_terrain_and_life() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let setup = || {
        let mut session = inspection
            .level2_reset_session()
            .expect("Castle defender AddBallon session");
        let baseline_hash = session.world_objects().reset_hash();
        let castle_position = Position::default();
        let castle_slot = session
            .fixture_world_objects_mut()
            .build_castle(castle_position, 111)
            .expect("Castle defender AddBallon Castle");
        session
            .fixture_world_objects_mut()
            .castle
            .first_mut()
            .expect("Castle defender AddBallon Castle")
            .level = 1;
        session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
        let defender_slot = session
            .world_objects()
            .castle()
            .expect("Castle defender AddBallon Castle")
            .defender_slots[0];
        let holder_position = Position {
            x: castle_position.x.wrapping_add(16),
            y: castle_position.y,
            z: 0,
        };
        let holder_ground = session.canonical_terrain().ground_height(holder_position);
        (
            session,
            baseline_hash,
            castle_slot,
            defender_slot,
            castle_position,
            holder_position,
            holder_ground,
        )
    };

    // The source distance helper is XY-only. A holder below the local
    // terrain plane still transfers at exactly speed*target-dword10.
    let (
        mut session,
        baseline_hash,
        castle_slot,
        defender_slot,
        castle_position,
        mut holder_position,
        holder_ground,
    ) = setup();
    holder_position.z = holder_ground.saturating_sub(100);
    {
        let mut economy = session.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("model-3 defender");
        child.position = holder_position;
        child.target_sphere_slot = castle_slot;
        child.mana = 7;
        child.life = 1;
    }
    let map_before = session.world_objects().map_chains().linked_entity_indices();
    let free_before_transfer = session.world_objects().free_slot_count();
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let castle = session.world_objects().castle().expect("Castle target");
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("model-3 defender");
    assert_eq!(castle.position, castle_position);
    assert_eq!(castle.mana, 7);
    assert_eq!(
        (child.position.x, child.position.y),
        (castle_position.x, castle_position.y)
    );
    assert_eq!(child.mana, 0);
    assert_eq!(child.player_entity_index, child.id_entity_index);
    assert_eq!(child.life, child.max_life);
    assert_eq!(
        session
            .world_objects()
            .events()
            .iter()
            .filter(|event| matches!(event, EconomyEvent::CastleDefenderArrived { .. }))
            .count(),
        1
    );
    assert_eq!(
        session.world_objects().free_slot_count(),
        free_before_transfer,
        "the typed transfer does not allocate or reclaim a source row"
    );
    assert!(map_before.iter().all(|slot| {
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(slot)
    }));
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);

    // One unit beyond the pinned source speed range moves the holder and
    // leaves mana/life untouched.
    let (
        mut session,
        _baseline_hash,
        castle_slot,
        defender_slot,
        castle_position,
        mut holder_position,
        holder_ground,
    ) = setup();
    holder_position.x = holder_position.x.wrapping_add(49);
    holder_position.z = holder_ground;
    {
        let mut economy = session.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("model-3 defender");
        child.position = holder_position;
        child.target_sphere_slot = castle_slot;
        child.mana = 7;
        child.life = 1;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("model-3 defender");
    assert_eq!(child.mana, 7);
    assert_eq!(child.life, 1);
    assert_ne!(child.position.x, holder_position.x);
    assert_eq!(
        session.world_objects().castle().expect("Castle target").position,
        castle_position
    );

    // The model-3 constructor binds descriptor 68. On Day terrain its
    // -16 settle step clamps a holder at ground + 513 to ground + 512.
    let (
        mut session,
        _baseline_hash,
        castle_slot,
        defender_slot,
        _castle_position,
        mut holder_position,
        holder_ground,
    ) = setup();
    holder_position.z = holder_ground.saturating_add(513);
    {
        let mut economy = session.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("model-3 defender");
        child.position = holder_position;
        child.target_sphere_slot = castle_slot;
        child.mana = 7;
        child.life = 1;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("model-3 defender");
    assert_eq!(child.mana, 7);
    assert_eq!(child.life, 1);
    assert_eq!(child.position.x, holder_position.x);
    assert_eq!(child.position.z, holder_ground.saturating_add(512));
}

#[test]
fn level_two_castle_defender_null_target_still_runs_source_damage_tail() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let position = Position { x: 10_000, y: 10_000, z: 3_000 };
    let root = session.fixture_world_objects_mut().build_castle(position, 111).unwrap();
    session.fixture_world_objects_mut().castle_at_mut(root).unwrap().level = 1;
    session.fixture_world_objects_mut().maintain_castle_defenders(root);
    let holder = session.world_objects().castle_at(root).unwrap().defender_slots[0];
    {
        let mut economy = session.fixture_world_objects_mut();
        let row = economy.castle_children.iter_mut().find(|row| row.source_entity_index == holder).unwrap();
        row.target_sphere_slot = 0;
        row.position = position;
        row.life = 100;
        row.pending_damage = 40;
        row.pending_attacker_entity_index = 112;
    }
    let mut lethal = session.clone();
    assert!(session.fixture_world_objects_mut().step_castle_defender_slot(holder));
    let row = session.world_objects().castle_children().iter().find(|row| row.source_entity_index == holder).unwrap();
    assert_eq!((row.position, row.life, row.pending_damage, row.pending_attacker_entity_index), (position, 60, 40, 0),
        "the null target skips movement but not nonlethal 60EA0 damage");
    lethal.fixture_world_objects_mut().castle_children.iter_mut().find(|row| row.source_entity_index == holder).unwrap().pending_damage = 101;
    assert!(lethal.fixture_world_objects_mut().step_castle_defender_slot(holder));
    let row = lethal.world_objects().castle_children().iter().find(|row| row.source_entity_index == holder).unwrap();
    assert_eq!((row.position, row.life, row.killer_entity_index, row.pending_attacker_entity_index), (position, -1, 112, 112),
        "lethal 60EA0 retains the attacker mailbox and writes word24");
}

#[test]
fn level_two_castle_defender_cave_collision_matches_source_control_tail() {
    // The qualified Level 2 package is Day data; this deliberately
    // synthetic Cave-route test exercises the production defender method
    // after swapping only the terrain mode/planes. It is route coverage,
    // not owner-data Cave qualification.
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Castle defender Cave session");
    let baseline_hash = session.world_objects().reset_hash();
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("Cave defender Castle");
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("Cave defender Castle")
        .level = 1;
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let defender_slot = session
        .world_objects()
        .castle()
        .expect("Cave defender Castle")
        .defender_slots[0];
    let (holder_position, ground) = {
        let child = session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("Cave defender holder");
        (
            child.position,
            session.canonical_terrain().ground_height(child.position),
        )
    };
    let tile = crate::Tile {
        x: holder_position.x.to_be_bytes()[0],
        y: holder_position.y.to_be_bytes()[0],
    };
    let terrain_index = terrain_index(tile.x, tile.y);
    // A non-owned class-10 target takes 60AB0's no-movement branch but still
    // enters the cave tail. A zero target skips that entire branch in source.
    let target_slot = session.fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, holder_position, 0, 0x1234, 1, 0)
        .and_then(|slot| u16::try_from(slot).ok())
        .expect("controlled non-owner sphere target");

    // Angle bit 8 blocks the holder. The source toggles bit 0, selects
    // speed 48, emits sound 22 on the uncooldown transition, and applies
    // sub_580E0's ground+512 floor after the -16 step.
    {
        let terrain = session.canonical_terrain_mut();
        terrain.map_type = MapType::Cave;
        terrain.planes.angles.fill(0);
        terrain.planes.secondary_heights.fill(255);
        terrain.planes.angles[terrain_index] = 8;
    }
    {
        let mut economy = session.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("Cave defender holder");
        child.target_sphere_slot = target_slot;
        child.position = Position {
            z: ground.saturating_add(520),
            ..holder_position
        };
        child.control_flags = 0;
        child.cave_collision_cooldown = 0;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("blocked Cave defender holder");
    assert_ne!(child.control_flags & 1, 0);
    assert_eq!(child.speed, CASTLE_DEFENDER_CAVE_CLEAR_ENTRY_SPEED);
    assert_eq!(
        child.position.z,
        ground + CASTLE_DEFENDER_FLOOR_CLEARANCE
    );
    assert_eq!(
        child.cave_collision_cooldown,
        CASTLE_DEFENDER_CAVE_SOUND_COOLDOWN
    );
    assert!(session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::CastleDefenderCaveSound {
            defender_slot: event_slot,
            sound_id: CASTLE_DEFENDER_CAVE_SOUND,
        } if *event_slot == defender_slot
    )));

    // The next blocked visit uses the entry flag set above, so source selects
    // 96 rather than repeating the transition's 48.
    assert!(session.fixture_world_objects_mut().step_castle_defender_slot(defender_slot));
    let child = session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == defender_slot).unwrap();
    assert_ne!(child.control_flags & 1, 0);
    assert_eq!(child.speed, 96);

    // Clearing the angle and using a high ceiling opens the route. A
    // cooldown of one decrements to zero before the transition, so the
    // source emits the same sound and reloads 32 exactly once.
    session.fixture_world_objects_mut().events.clear();
    {
        session.canonical_terrain_mut().planes.angles[terrain_index] = 0;
        let mut economy = session.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("open Cave defender holder");
        child.position.z = ground.saturating_add(700);
        child.control_flags = 1;
        child.cave_collision_cooldown = 1;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("open Cave defender holder");
    assert_eq!(child.control_flags & 1, 0);
    assert_eq!(child.speed, CASTLE_DEFENDER_CAVE_OBSTRUCTED_ENTRY_SPEED);
    assert_eq!(child.position.z, ground + 700 - 16);
    assert_eq!(
        child.cave_collision_cooldown,
        CASTLE_DEFENDER_CAVE_SOUND_COOLDOWN
    );
    assert!(session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::CastleDefenderCaveSound {
            defender_slot: event_slot,
            sound_id: CASTLE_DEFENDER_CAVE_SOUND,
        } if *event_slot == defender_slot
    )));

    // Once the open flag is already clear the next speed is 48, not 96.
    assert!(session.fixture_world_objects_mut().step_castle_defender_slot(defender_slot));
    let child = session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == defender_slot).unwrap();
    assert_eq!(child.control_flags & 1, 0);
    assert_eq!(child.speed, 48);

    // The ceiling half of sub_11E70 independently blocks the route when
    // the angle flag is clear.
    session.fixture_world_objects_mut().events.clear();
    {
        session
            .canonical_terrain_mut()
            .planes
            .secondary_heights
            .fill(20);
        let mut economy = session.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("ceiling-blocked Cave defender holder");
        child.position.z = ground.saturating_add(520);
        child.control_flags = 0;
        child.cave_collision_cooldown = 0;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("ceiling-blocked Cave defender holder");
    assert_ne!(child.control_flags & 1, 0);
    assert_eq!(child.speed, CASTLE_DEFENDER_CAVE_CLEAR_ENTRY_SPEED);

    // Follow an owned sphere along a clear Cave corridor. Both real movement
    // visits must use the original constructor's 48 units per tick.
    {
        let terrain = session.canonical_terrain_mut();
        terrain.planes.angles.fill(0);
        terrain.planes.secondary_heights.fill(255);
        let mut economy = session.fixture_world_objects_mut();
        let child = economy.castle_children.iter_mut()
            .find(|child| child.source_entity_index == defender_slot).unwrap();
        child.position = Position { z: ground.saturating_add(512), ..holder_position };
        child.control_flags = 0;
        child.speed = 48;
        let owner = child.id_entity_index;
        let sphere = economy.spheres.iter_mut()
            .find(|sphere| sphere.source_entity_index == target_slot).unwrap();
        sphere.position = Position {
            x: holder_position.x.wrapping_add(4096),
            z: ground.saturating_add(512),
            ..holder_position
        };
        sphere.player_entity_index = owner;
    }
    for tick in 1..=2 {
        assert!(session.fixture_world_objects_mut().step_castle_defender_slot(defender_slot));
        let child = session.world_objects().castle_children().iter()
            .find(|child| child.source_entity_index == defender_slot).unwrap();
        assert_eq!(child.position.x, holder_position.x.wrapping_add(48 * tick));
        assert_eq!(child.position.y, holder_position.y);
        assert_eq!(child.speed, 48);
    }
    // A historical prefix uses the former post-flag choice. Crossing the
    // replay boundary leaves its already selected speed in place for the next
    // move, then the source rule selects 48 for subsequent moves.
    session.fixture_world_objects_mut().set_historical_collector_cave_speed(true);
    assert!(session.fixture_world_objects_mut().step_castle_defender_slot(defender_slot));
    let child = session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == defender_slot).unwrap();
    assert_eq!(child.position.x, holder_position.x.wrapping_add(144));
    assert_eq!(child.speed, 96);
    session.fixture_world_objects_mut().set_historical_collector_cave_speed(false);
    assert!(session.fixture_world_objects_mut().step_castle_defender_slot(defender_slot));
    let child = session.world_objects().castle_children().iter()
        .find(|child| child.source_entity_index == defender_slot).unwrap();
    assert_eq!(child.position.x, holder_position.x.wrapping_add(240));
    assert_eq!(child.speed, 48);

    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
}
