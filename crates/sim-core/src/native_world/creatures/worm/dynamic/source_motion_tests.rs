use super::*;

#[test]
fn constructor_reads_live_particle_geometry_and_preflights_before_allocation() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut particles = session.session.definition.presentation.particles.clone();
    particles[88].speed = 1000; particles[88].rotation_speed = 200;
    particles[89].speed = 333; particles[89].rotation_speed = 777;
    let mut changed = crate::level_definition::WORM_PROPERTIES;
    changed.body_scale_percent = 50;
    let changed_geometry = model3_geometry_with_properties(&particles, changed).unwrap();
    assert_eq!((changed_geometry.children[0].axis, changed_geometry.children[0].fov), (166, 388),
        "the real geometry rule consumes the supplied typed scale");
    let before = (arena.objects.free_slot_count(), arena.objects.source_list_epoch(),
        arena.objects.authored_class5_model3.len());
    assert!(construct_authored(&mut arena, &mut terrain, 238, session.state.position, 9000,
        &particles[..104]).is_none());
    assert_eq!((arena.objects.free_slot_count(), arena.objects.source_list_epoch(),
        arena.objects.authored_class5_model3.len()), before);
    let root = construct_authored(&mut arena, &mut terrain, 238, session.state.position, 9000,
        &particles).unwrap();
    let state = arena.objects.authored_class5_model3.iter()
        .find(|row| row.source_entity_index == root.source_entity_index).unwrap();
    assert_eq!((state.render_yaw, state.render_pitch, state.render_roll, state.render_fov),
        (100, 600, 600, 120));
    let child = arena.objects.authored_class5_model3_children.iter()
        .find(|row| row.source_entity_index == state.word_0x34).unwrap();
    assert_eq!((child.particle_index, child.render_yaw, child.render_pitch,
        child.render_roll, child.render_fov, child.word_0x36), (89, 388, 216, 216, 505, 270));
}

#[test]
fn movement_preserves_collision_flag_and_publishes_only_real_proposals() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let position = Position { x: 0x4080, y: 0x5080, z: 0 };
    let mut source = construct_authored(&mut arena, &mut terrain, 238, position, 9000, &session.session.definition.presentation.particles).unwrap();
    let mut state = *arena.objects.authored_class5_model3.iter()
        .find(|state| state.source_entity_index == source.source_entity_index).unwrap();
    source.position.z = terrain.ground_height(source.position);
    source.yaw = 0;
    source.roll = 200;
    source.actual_speed = 30;
    state.control_flags = 8;
    let mut expected = source.position;
    crate::move_entity(&mut expected, 0, 0, 30);
    let old_scratch = Position { x: 1, y: 2, z: 3 };
    terrain.set_source_predicted_position(old_scratch);
    assert_eq!(arena.objects.model3_step_source_movement(&mut source, &mut state, &terrain), 1);
    assert_eq!((source.position, source.yaw), (expected, 34));
    assert_eq!(state.control_flags & 8, 8, "map collision remains enabled");
    assert_eq!(terrain.source_predicted_position(), expected);

    let before = source.position;
    state.control_flags |= 0x800;
    terrain.set_source_predicted_position(old_scratch);
    assert_eq!(arena.objects.model3_step_source_movement(&mut source, &mut state, &terrain), 4);
    assert_eq!(source.position, before);
    assert_eq!(state.control_flags & 0x808, 8);
    assert_eq!(terrain.source_predicted_position(), old_scratch);
}

#[test]
fn stationary_callback_consumes_damage_and_settles_without_moving() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let position = Position { x: 0x4080, y: 0x5080, z: 0 };
    let mut source = construct_authored(&mut arena, &mut terrain, 238, position, 9000, &session.session.definition.presentation.particles).unwrap();
    let mut state = *arena.objects.authored_class5_model3.iter()
        .find(|state| state.source_entity_index == source.source_entity_index).unwrap();
    let ground = terrain.ground_height(position);
    source.position.z = ground.wrapping_add(128);
    source.life = 100;
    source.action = 24;
    source.pending_word_0x62 = 2;
    state.damage_dword_0x5e_94 = 7;
    let old_scratch = Position { x: 1, y: 2, z: 3 };
    terrain.set_source_predicted_position(old_scratch);
    arena.objects.step_model3_action24(&mut source, &mut state, &terrain);
    assert_eq!((source.life, source.action, source.word_0x96_150), (93, 26, 2));
    assert_eq!(source.position, Position { z: ground.wrapping_add(64), ..position });
    assert_eq!(terrain.source_predicted_position(), old_scratch);
}

#[test]
fn scheduled_stationary_peer_scan_reads_current_worm_word32() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let here = Position { x: 0x4080, y: 0x5080, z: 0 };
    let there = Position { x: 0x4180, ..here };
    let first = construct_authored(&mut arena, &mut terrain, 238, here, 9000, &session.session.definition.presentation.particles).unwrap();
    let peer = construct_authored(&mut arena, &mut terrain, 239, there, 9000, &session.session.definition.presentation.particles).unwrap();
    let root = arena.objects.authored_class5.iter_mut()
        .find(|source| source.source_entity_index == first.source_entity_index).unwrap();
    root.action = 24;
    root.source_byte_3e = 0;
    root.yaw = heading_for_positions(there, here) as i16;
    // The dormant raw packet is not the current typed Worm's peer link.
    arena.entities[usize::from(peer.source_entity_index)].record[54..56]
        .copy_from_slice(&7_u16.to_le_bytes());
    step_action24_slot(&mut arena, &mut terrain, first.source_entity_index,
        &[first.source_entity_index, peer.source_entity_index], Default::default()).unwrap();
    let root = arena.objects.authored_class5.iter()
        .find(|source| source.source_entity_index == first.source_entity_index).unwrap();
    let state = arena.objects.authored_class5_model3.iter()
        .find(|state| state.source_entity_index == first.source_entity_index).unwrap();
    assert_eq!((root.action, state.word_0x32), (27, peer.source_entity_index));
    assert_eq!(u16::from_le_bytes(arena.entities[usize::from(peer.source_entity_index)].record[54..56]
        .try_into().unwrap()), 7);
}

#[test]
fn scheduled_roam_settles_once_and_draws_rng_when_scan_is_disabled() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let position = Position { x: 0x4080, y: 0x5080, z: 0 };
    let first = construct_authored(&mut arena, &mut terrain, 238, position, 9000, &session.session.definition.presentation.particles).unwrap();
    let ground = terrain.ground_height(position);
    let root = arena.objects.authored_class5.iter_mut()
        .find(|source| source.source_entity_index == first.source_entity_index).unwrap();
    root.action = 25; root.source_byte_3e = 0; root.source_byte_39 = 0;
    root.yaw = 0; root.roll = 0; root.actual_speed = 30;
    root.position.z = ground.wrapping_add(128);
    let initial_rng = root.entity_rng;
    let expected_rng = next_rng16(next_rng16(initial_rng));
    step_action25_slot(&mut arena, &mut terrain, first.source_entity_index,
        &[], &[], Default::default(), Default::default()).unwrap();
    let root = arena.objects.authored_class5.iter()
        .find(|source| source.source_entity_index == first.source_entity_index).unwrap();
    assert_eq!(root.action, 25);
    assert_eq!(root.entity_rng, expected_rng);
    assert_eq!(root.position.z, ground.wrapping_add(64), "movement performs the only settle");
    assert_eq!(terrain.source_predicted_position(), root.position);
}

#[test]
fn scheduled_peer_follow_uses_current_speed_and_zero_link_returns_before_damage() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let here = Position { x: 0x4080, y: 0x5080, z: 0 };
    let there = Position { x: 0x4280, ..here };
    let first = construct_authored(&mut arena, &mut terrain, 238, here, 9000, &session.session.definition.presentation.particles).unwrap();
    let peer = construct_authored(&mut arena, &mut terrain, 239, there, 9000, &session.session.definition.presentation.particles).unwrap();
    let slot = first.source_entity_index;
    let root = arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    root.action = 27; root.pending_word_0x62 = 2; root.life = 100;
    arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap()
        .damage_dword_0x5e_94 = 7;
    step_action27_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap();
    let root = arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    assert_eq!((root.action, root.life, root.pending_word_0x62), (25, 100, 2));
    root.action = 27; root.pending_word_0x62 = 0; root.source_byte_3e = 0;
    let state = arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    state.word_0x32 = peer.source_entity_index; state.control_flags |= 0x800;
    let current_peer = arena.objects.authored_class5.iter_mut()
        .find(|row| row.source_entity_index == peer.source_entity_index).unwrap();
    current_peer.action = 25; current_peer.maximum_speed = 90; current_peer.actual_speed = 30;
    arena.entities[usize::from(peer.source_entity_index)].record[138..140]
        .copy_from_slice(&1_i16.to_le_bytes());
    step_action27_slot(&mut arena, &mut terrain, slot, &[slot, peer.source_entity_index], Default::default(), Default::default()).unwrap();
    let root = arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap();
    assert_eq!((root.action, root.actual_speed), (27, 120));

    let root = arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    root.pending_word_0x62 = 2;
    let state = arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    state.damage_dword_0x5e_94 = 7;
    let peer_state = arena.objects.authored_class5_model3.iter_mut()
        .find(|row| row.source_entity_index == peer.source_entity_index).unwrap();
    peer_state.word_0x32 = 91;
    step_action27_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap();
    let root = arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap();
    let target = arena.objects.authored_class5.iter()
        .find(|row| row.source_entity_index == peer.source_entity_index).unwrap();
    let peer_state = arena.objects.authored_class5_model3.iter()
        .find(|row| row.source_entity_index == peer.source_entity_index).unwrap();
    assert_eq!((root.action, root.life, root.word_0x96_150), (26, 93, 2));
    assert_eq!((target.action, target.word_0x96_150, peer_state.word_0x32), (26, 2, 0));
}

#[test]
fn scheduled_attack_checks_range_only_on_source_cadence() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let here = Position { x: 0x4080, y: 0x5080, z: 0 };
    let first = construct_authored(&mut arena, &mut terrain, 238, here, 9000, &session.session.definition.presentation.particles).unwrap();
    let slot = first.source_entity_index;
    let target = arena.allocate_source_slot_with_terrain(&mut terrain).unwrap();
    let mut packet = crate::native_world::cave_features::new_event(target, 5,
        Position { x: here.x.wrapping_add(10_000), ..here });
    packet.class = 3; packet.model = 0; packet.record[67] = 3; packet.record[68] = 0;
    packet.set_life(1_000);
    arena.entities[usize::from(target)] = packet;
    let root = arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    root.action = 26; root.source_byte_3e = 1; root.word_0x96_150 = target;
    arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap()
        .control_flags |= 0x800;
    assert_eq!(step_action26_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap(), None);
    assert_eq!(arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap().action, 26);
    arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap().source_byte_3e = 0;
    arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap()
        .control_flags |= 0x800;
    assert_eq!(step_action26_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap(), None);
    assert_eq!(arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap().action, 25);
    arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap().action = 26;
    arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap()
        .control_flags |= 0x800;
    arena.entities[usize::from(target)].set_position(here);
    assert_eq!(step_action26_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap(), Some((slot, target)));
}

#[test]
fn allied_attack_decrements_before_current_parent_target_filter() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let here = Position { x: 0x4080, y: 0x5080, z: 0 };
    let root = construct_authored(&mut arena, &mut terrain, 238, here, 9000, &session.session.definition.presentation.particles).unwrap();
    let slot = root.source_entity_index;
    let parent = arena.allocate_source_slot_with_terrain(&mut terrain).unwrap();
    let target = arena.allocate_source_slot_with_terrain(&mut terrain).unwrap();
    let mut parent_row = crate::native_world::cave_features::new_event(parent, 5, here);
    parent_row.class = 5; parent_row.model = 21; parent_row.record[67] = 5; parent_row.record[68] = 21;
    parent_row.record[154..156].copy_from_slice(&target.to_le_bytes());
    arena.entities[usize::from(parent)] = parent_row;
    let mut target_row = crate::native_world::cave_features::new_event(target, 5, here);
    target_row.class = 3; target_row.model = 0; target_row.record[67] = 3; target_row.record[68] = 0;
    target_row.set_life(1_000);
    arena.entities[usize::from(target)] = target_row;
    let actor = arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    actor.action = 26; actor.source_byte_3e = 1; actor.word_0x96_150 = target;
    let state = arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    state.stage_var2 = 14; state.parent_entity_index = parent;
    state.stage_remaining = 2; state.alliance_duration = 40; state.control_flags |= 0x800;
    assert_eq!(step_action26_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap(), None);
    let actor = arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap();
    let state = arena.objects.authored_class5_model3.iter().find(|row| row.source_entity_index == slot).unwrap();
    assert_eq!((actor.action, state.stage_remaining), (26, 1));
    arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == slot).unwrap()
        .control_flags |= 0x800;
    assert_eq!(step_action26_slot(&mut arena, &mut terrain, slot, &[], Default::default(), Default::default()).unwrap(), None);
    let actor = arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap();
    let state = arena.objects.authored_class5_model3.iter().find(|row| row.source_entity_index == slot).unwrap();
    assert_eq!((actor.action, state.stage_remaining, actor.word_0x96_150), (25, 0, target));
}

#[test]
fn prekill_uses_current_child_killer_and_updates_the_whole_chain() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let root = construct_authored(&mut arena, &mut terrain, 238, session.state.position, 9000,
        &session.session.definition.presentation.particles).unwrap();
    let slot = root.source_entity_index;
    let first = arena.objects.authored_class5_model3.iter()
        .find(|state| state.source_entity_index == slot).unwrap().word_0x34;
    let second = arena.objects.authored_class5_model3_children.iter()
        .find(|row| row.source_entity_index == first).unwrap().word_0x34;
    let actor = arena.objects.authored_class5.iter_mut().find(|row| row.source_entity_index == slot).unwrap();
    actor.action = 28; actor.word_0x24 = 2;
    arena.objects.authored_class5_model3_children.iter_mut()
        .find(|row| row.source_entity_index == first).unwrap().word_0x24 = 3;
    arena.objects.authored_class5_model3_children.iter_mut()
        .find(|row| row.source_entity_index == second).unwrap().word_0x24 = 4;
    arena.entities[usize::from(second)].record[40..42].copy_from_slice(&99_u16.to_le_bytes());
    assert_eq!(step_action28_slot(&mut arena, slot, Default::default()).unwrap(), (slot, 4));
    let actor = arena.objects.authored_class5.iter().find(|row| row.source_entity_index == slot).unwrap();
    assert_eq!((actor.action, actor.word_0x24), (29, 4));
    assert!(arena.objects.authored_class5_model3_children.iter()
        .filter(|row| row.parent_entity_index == slot).all(|row| row.action == 29));
    assert_eq!(u16::from_le_bytes(arena.entities[usize::from(second)].record[40..42]
        .try_into().unwrap()), 99);
}

#[test]
fn zero_mana_kill_keeps_the_source_owner_on_root_and_body() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut root = construct_authored(&mut arena, &mut terrain, 238, session.state.position, 9000,
        &session.session.definition.presentation.particles).unwrap();
    let mut state = *arena.objects.authored_class5_model3.iter()
        .find(|row| row.source_entity_index == root.source_entity_index).unwrap();
    let child_slot = state.word_0x34;
    root.mana = 0; root.source_byte_3e = 0; state.control_flags |= 0x0010_0000;
    arena.objects.source_owner.insert(root.source_entity_index, 42);
    arena.objects.step_model3_action29(&mut root, &mut state, &terrain);
    assert_eq!(arena.objects.source_owner(root.source_entity_index), 42);
    assert!(!root.drawing_enabled);
    let child = arena.objects.authored_class5_model3_children.iter_mut()
        .find(|row| row.source_entity_index == child_slot).unwrap();
    child.action = 29; child.source_byte_3e = 0; child.mana = 0;
    child.player_owner_entity_index = 42; child.control_flags |= 0x0010_0000;
    assert!(arena.objects.step_authored_class5_model3_child_slot(child_slot, None, &terrain));
    let child = arena.objects.authored_class5_model3_children.iter()
        .find(|row| row.source_entity_index == child_slot).unwrap();
    assert_eq!(child.player_owner_entity_index, 42);
    assert!(!child.drawing_enabled);
}
