use super::*;
use crate::campaign::{CampaignSession, spec::CampaignSelection};
use crate::native_world::Mc2DispatchEvent;
use std::path::PathBuf;

#[test]
fn ordinary_source_constructor_preserves_supplied_altitude() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut position = session.state.position;
    position.z = terrain.ground_height(position).wrapping_add(512);
    let handle = allocate_source_default(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        position,
    )
    .unwrap()
    .expect("ordinary Firefly constructor has source capacity");
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == handle.source_slot)
        .unwrap();
    assert_eq!(source.position, position);
    assert_eq!(source.action, FIREFLY_ROAM_ACTION);
    assert_eq!(
        (source.life, source.mana),
        (
            FIREFLY_CLASS_PROPERTIES.max_life,
            FIREFLY_CLASS_PROPERTIES.max_life >> 1
        )
    );
    assert!(arena.objects.map_chains.is_linked(handle.source_slot));
}

#[test]
fn configured_firefly_attack_default_returns_after_movement_prelude() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let source = arena
        .objects
        .allocate_authored_firefly_unbound(
            686,
            session.state.position,
            FIREFLY_CLASS_PROPERTIES.max_life as u32,
            &terrain,
        )
        .expect("configured Firefly constructor has source capacity");
    let slot = source.source_entity_index;
    let player = session.state.entity_index;
    let row = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    row.action = FIREFLY_ATTACK_ACTION;
    row.byte_0x46_70 = u8::MAX;
    row.word_0x96_150 = player;
    let before_rng = row.entity_rng;
    move_charge_in_arena(&mut arena, &mut terrain, slot).unwrap();
    let result = WorldObjectState::step_authored_firefly_charge_slot(
        &mut arena,
        slot,
        Some(FireflyAttackTarget {
            entity_index: player,
            class: 3,
            model: 0,
            position: session.state.position,
            yaw: 0,
            live: true,
        }),
        &[slot],
        Default::default(),
    )
    .expect("source default substate returns without a dispatch error");
    assert!(result.live);
    assert!(result.contact.is_none() && result.fireball.is_none() && result.sound_id.is_none());
    let after = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (after.action, after.byte_0x46_70, after.entity_rng),
        (FIREFLY_ATTACK_ACTION, u8::MAX, before_rng)
    );
}

#[test]
fn configured_firefly_projectile_uses_current_source_height() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let particles = &session.session.definition.presentation.particles;
    let handle =
        allocate_source_default(&mut arena, &mut terrain, particles, session.state.position)
            .unwrap()
            .unwrap();
    let target_slot = session.state.entity_index;
    let target_position = session.state.position;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == handle.source_slot)
        .unwrap();
    source.action = FIREFLY_ATTACK_ACTION;
    source.byte_0x46_70 = 5;
    source.source_byte_3e = 35;
    source.word_0x96_150 = target_slot;
    source.shift_rot_y = 222;
    let expected_z = source.position.z.wrapping_add(source.shift_rot_y);
    let step = WorldObjectState::step_authored_firefly_charge_slot(
        &mut arena,
        handle.source_slot,
        Some(FireflyAttackTarget {
            entity_index: target_slot,
            class: 3,
            model: 0,
            position: target_position,
            yaw: 0,
            live: true,
        }),
        &[],
        Default::default(),
    )
    .unwrap();
    let launch = step
        .fireball
        .expect("configured source firing cadence emits a projectile");
    assert_eq!(launch.position.z, expected_z);
    let projectile = crate::native_world::guided_projectile::boss::construct_creature_fireball(
        &mut arena,
        &mut terrain,
        particles,
        Default::default(),
        handle.source_slot,
        target_slot,
        crate::native_world::FireballProjectileOrigin::Firefly,
        launch.payload,
    )
    .unwrap()
    .expect("configured actual source projectile allocates");
    assert_eq!(
        arena
            .objects
            .fireball_projectiles
            .iter()
            .find(|row| row.source_entity_index == projectile)
            .unwrap()
            .position
            .z,
        expected_z,
        "the actual post-allocation producer reads the current actor fov"
    );
}

#[test]
fn configured_firefly_unlinked_action_preserves_pending_damage() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let player = session.state.entity_index;
    let mut runtime = session.session.state.live.core.runtime.clone();
    let slot = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut terrain,
        particles,
        session.state.position,
        player,
        player,
        player,
    )
    .unwrap()
    .unwrap()
    .source_slot;
    let source_index = arena
        .objects
        .authored_class5
        .iter()
        .position(|row| row.source_entity_index == slot)
        .unwrap();
    arena.objects.authored_class5[source_index].action = FIREFLY_LINKED_ACTION;
    assert!(
        arena
            .objects
            .submit_authored_firefly_damage(slot, 100, player)
    );
    let before = arena.objects.authored_class5[source_index];
    assert!(
        !step_lifecycle_in_arena(&mut arena, &mut terrain, particles, slot, &[])
            .unwrap()
            .handled
    );
    assert!(
        step_linked_in_arena(&mut arena, &mut terrain, slot, &[slot], Default::default()).unwrap()
    );
    let after = arena.objects.authored_class5[source_index];
    assert_eq!(
        (
            after.action,
            after.life,
            after.pending_word_0x62,
            after.position
        ),
        (FIREFLY_ROAM_ACTION, before.life, player, before.position)
    );
    assert_eq!(
        arena
            .objects
            .authored_class5_runtime
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .pending_damage,
        100
    );
    assert!(
        step_lifecycle_in_arena(&mut arena, &mut terrain, particles, slot, &[])
            .unwrap()
            .handled
    );
    assert_eq!(
        crate::native_world::area_damage::source_bounty(&arena, None, slot).unwrap(),
        (100, 0),
        "consumption retains ownerless source damage"
    );
    crate::native_world::area_damage::contact(&mut arena, None, slot, 25, player).unwrap();
    assert_eq!(
        crate::native_world::area_damage::source_bounty(&arena, None, slot).unwrap(),
        (125, player),
        "source11900 adds to the retained residue"
    );
    assert!(
        step_lifecycle_in_arena(&mut arena, &mut terrain, particles, slot, &[])
            .unwrap()
            .handled
    );
    let after_contact = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        after_contact.life,
        before.life.wrapping_sub(100).wrapping_sub(125)
    );
    assert_eq!(
        crate::native_world::area_damage::source_bounty(&arena, None, slot).unwrap(),
        (125, 0)
    );
}

#[test]
fn configured_firefly_lifecycle_consumes_current_child_damage() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut original = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut world = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let player = session.state.entity_index;
    let actor = allocate_summoned(
        &mut original,
        &mut runtime,
        &mut world,
        particles,
        session.state.position,
        player,
        player,
        player,
    )
    .unwrap()
    .unwrap();
    let child = allocate_summoned(
        &mut original,
        &mut runtime,
        &mut world,
        particles,
        session.state.position,
        player,
        player,
        player,
    )
    .unwrap()
    .unwrap();
    for action in [
        FIREFLY_ROAM_ACTION,
        FIREFLY_ATTACK_ACTION,
        FIREFLY_LINKED_ACTION,
        FIREFLY_STAGE_ACTION,
    ] {
        let mut arena = original.clone();
        let mut terrain = world.clone();
        let row = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        row.action = action;
        row.pending_word_0x62 = 0;
        let state = arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        state.stage_var2 = if action == FIREFLY_STAGE_ACTION { 2 } else { 0 };
        state.linked_entity_index = if action == FIREFLY_LINKED_ACTION {
            child.source_slot
        } else {
            0
        };
        arena
            .objects
            .authored_class5_runtime
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap()
            .linked_head = child.source_slot;
        let child_row = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        child_row.life = FIREFLY_CLASS_PROPERTIES.max_life - 100;
        child_row.word_0x26 = player;
        let events_before = arena.objects.events.len();
        let result =
            step_lifecycle_in_arena(&mut arena, &mut terrain, particles, actor.source_slot, &[])
                .unwrap();
        assert!(result.handled);
        let after = arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        assert_eq!(
            (
                after.life,
                after.word_0x26,
                after.word_0x96_150,
                after.action
            ),
            (
                FIREFLY_CLASS_PROPERTIES.max_life - 100,
                player,
                player,
                FIREFLY_ATTACK_ACTION
            )
        );
        assert_eq!(
            after.byte_0x46_70,
            if action == FIREFLY_ATTACK_ACTION {
                7
            } else {
                0
            }
        );
        assert_eq!(
            arena.objects.events.len(),
            events_before,
            "inherited child life does not fabricate a direct damage writer"
        );
    }
}

#[test]
fn configured_firefly_retained_inactive_child_still_propagates_life() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut original = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut world = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let player = session.state.entity_index;
    let actor = allocate_summoned(
        &mut original,
        &mut runtime,
        &mut world,
        particles,
        session.state.position,
        player,
        player,
        player,
    )
    .unwrap()
    .unwrap();
    let child = original
        .allocate_source_slot_with_terrain(&mut world)
        .unwrap();
    let raw = &mut original.entities[usize::from(child)];
    raw.active = false;
    raw.class = 0;
    raw.set_life(FIREFLY_CLASS_PROPERTIES.max_life - 100);
    raw.set_damage_result_words(0, player);
    raw.record[56..58].copy_from_slice(&0_u16.to_le_bytes());
    for (action, stage) in [
        (FIREFLY_IDLE_ACTION, 0),
        (FIREFLY_ROAM_ACTION, 0),
        (FIREFLY_STAGE_ACTION, 13),
    ] {
        let mut arena = original.clone();
        let mut terrain = world.clone();
        let source = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        source.action = action;
        source.pending_word_0x62 = 0;
        source.source_byte_3e = 1;
        let state = arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        state.stage_var2 = stage;
        arena
            .objects
            .authored_class5_runtime
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap()
            .linked_head = child;
        if stage == 13 {
            step_summoned_stage_slot(
                &mut arena,
                actor.source_slot,
                &[],
                &[],
                &[],
                &mut terrain,
                particles,
                Default::default(),
            )
            .unwrap();
        } else {
            assert!(
                step_lifecycle_in_arena(
                    &mut arena,
                    &mut terrain,
                    particles,
                    actor.source_slot,
                    &[],
                )
                .unwrap()
                .handled
            );
        }
        let after = arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        assert_eq!(
            (after.life, after.word_0x26),
            (FIREFLY_CLASS_PROPERTIES.max_life - 100, player)
        );
    }
}

#[test]
fn configured_linked_firefly_reacts_parent_before_lethal_and_nonlethal_hit() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut original = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut world = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let player = session.state.entity_index;
    let actor = allocate_summoned(
        &mut original,
        &mut runtime,
        &mut world,
        particles,
        session.state.position,
        player,
        player,
        player,
    )
    .unwrap()
    .unwrap();
    let peer = allocate_summoned(
        &mut original,
        &mut runtime,
        &mut world,
        particles,
        session.state.position,
        player,
        player,
        player,
    )
    .unwrap()
    .unwrap();
    for (self_link, damage) in [(false, 10), (false, 601), (true, 10), (true, 601)] {
        let mut arena = original.clone();
        let mut terrain = world.clone();
        let linked = if self_link {
            actor.source_slot
        } else {
            peer.source_slot
        };
        let source = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        source.action = FIREFLY_LINKED_ACTION;
        source.pending_word_0x62 = player;
        arena
            .objects
            .authored_class5_runtime
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap()
            .pending_damage = damage;
        arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == actor.source_slot)
            .unwrap()
            .linked_entity_index = linked;
        if !self_link {
            arena
                .objects
                .authored_class5
                .iter_mut()
                .find(|row| row.source_entity_index == linked)
                .unwrap()
                .byte_0x46_70 = 42;
            arena
                .objects
                .authored_fireflies
                .iter_mut()
                .find(|state| state.source_entity_index == linked)
                .unwrap()
                .linked_entity_index = actor.source_slot;
        }
        assert!(
            step_lifecycle_in_arena(&mut arena, &mut terrain, particles, actor.source_slot, &[],)
                .unwrap()
                .handled
        );
        let source = arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        assert_eq!(
            (source.life, source.word_0x96_150, source.action),
            (
                FIREFLY_CLASS_PROPERTIES.max_life - damage,
                if damage > FIREFLY_CLASS_PROPERTIES.max_life && !self_link {
                    0
                } else {
                    player
                },
                if damage > FIREFLY_CLASS_PROPERTIES.max_life {
                    FIREFLY_PRE_KILL_ACTION
                } else {
                    FIREFLY_ATTACK_ACTION
                }
            )
        );
        assert_eq!(
            arena
                .objects
                .authored_fireflies
                .iter()
                .find(|state| state.source_entity_index == actor.source_slot)
                .unwrap()
                .linked_entity_index,
            0
        );
        if !self_link {
            let parent = arena
                .objects
                .authored_class5
                .iter()
                .find(|row| row.source_entity_index == linked)
                .unwrap();
            assert_eq!(
                (parent.action, parent.word_0x96_150, parent.byte_0x46_70),
                (FIREFLY_ATTACK_ACTION, player, 42)
            );
            assert_eq!(
                arena
                    .objects
                    .authored_fireflies
                    .iter()
                    .find(|state| state.source_entity_index == linked)
                    .unwrap()
                    .linked_entity_index,
                0
            );
        }
    }
}

#[test]
fn configured_summoned_firefly_reads_current_raw_attacker_class() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let child = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut terrain,
        particles,
        session.state.position,
        parent,
        parent,
        parent,
    )
    .unwrap()
    .unwrap();
    let attacker = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    {
        let raw = &mut arena.entities[usize::from(attacker)];
        raw.active = true;
        raw.class = 5;
        raw.model = FIREFLY_MODEL;
        raw.source_id = attacker;
    }
    for model in [FIREFLY_MODEL, 4] {
        let mut candidate = arena.clone();
        let mut world = terrain.clone();
        candidate.entities[usize::from(attacker)].model = model;
        let source = candidate
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        source.source_byte_3e = 1;
        source.word_0x96_150 = parent;
        source.pending_word_0x62 = attacker;
        candidate
            .objects
            .authored_class5_runtime
            .iter_mut()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .pending_damage = 10;
        let outcome = step_summoned_stage_slot(
            &mut candidate,
            child.source_slot,
            &[],
            &[],
            &[],
            &mut world,
            particles,
            Default::default(),
        )
        .unwrap();
        let source = candidate
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        assert_eq!(source.life, FIREFLY_CLASS_PROPERTIES.max_life - 10);
        if model == FIREFLY_MODEL {
            assert_eq!(source.action, FIREFLY_STAGE_ACTION);
            assert_eq!(outcome.spell_feedback, None);
        } else {
            assert_eq!(source.action, FIREFLY_ATTACK_ACTION);
            assert_eq!(outcome.spell_feedback, Some((parent, 19)));
        }
    }
}

#[test]
fn configured_summoned_firefly_reads_frozen_peer_current_address() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let child = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut terrain,
        particles,
        session.state.position,
        parent,
        parent,
        parent,
    )
    .unwrap()
    .unwrap();
    let peer = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let source_position = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap()
        .position;
    {
        // Configured frozen membership with a changed current occupant:
        // source1E700 still reads its ID and position at this address.
        let raw = &mut arena.entities[usize::from(peer)];
        raw.active = false;
        raw.class = 0;
        raw.model = 0;
        raw.source_id = parent.wrapping_add(1);
        raw.set_position(source_position);
    }
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    source.source_byte_3e = 8;
    source.word_0x96_150 = 0;
    let result = step_summoned_stage_slot(
        &mut arena,
        child.source_slot,
        &[],
        &[],
        &[peer],
        &mut terrain,
        particles,
        Default::default(),
    )
    .unwrap();
    assert!(result.retained_for_epilogue);
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    assert_eq!(
        i32::from(source.roll),
        crate::heading_for_positions(source_position, source.position)
    );
    assert_ne!(
        (source.position.x, source.position.y),
        (source_position.x, source_position.y)
    );
}

#[test]
fn configured_firefly_attack_separation_reads_current_frozen_peer() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let actor = allocate_source_default(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        session.state.position,
    )
    .unwrap()
    .unwrap();
    let peer = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let mut source = *arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    let source_id = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap()
        .entity_id;
    let mut peer_position = source.position;
    peer_position.x = peer_position.x.wrapping_add(1);
    let raw = &mut arena.entities[usize::from(peer)];
    raw.active = false;
    raw.class = 0;
    raw.model = 0;
    raw.source_id = source_id.wrapping_add(1);
    raw.set_position(peer_position);
    source.roll = 0;
    apply_firefly_separation(
        &mut source,
        &[peer],
        &arena,
        Default::default(),
        source_id,
        false,
    )
    .unwrap();
    assert_eq!(
        i32::from(source.roll),
        crate::heading_for_positions(peer_position, source.position)
    );
    arena.entities[usize::from(peer)].source_id = source_id;
    source.roll = 123;
    apply_firefly_separation(
        &mut source,
        &[peer],
        &arena,
        Default::default(),
        source_id,
        false,
    )
    .unwrap();
    assert_eq!(source.roll, 123);
}

#[test]
fn configured_idle_and_roam_read_frozen_current_peers_and_class3() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut position = session.state.position;
    position.x = 20_000;
    position.y = 20_000;
    position.z = terrain.ground_height(position);
    let actor = allocate_source_default(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        position,
    )
    .unwrap()
    .unwrap();
    let typed_linked = allocate_source_default(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        position,
    )
    .unwrap()
    .unwrap();
    let raw_linked = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let first = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let second = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let actor_id = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap()
        .entity_id;
    let peer_position = Position {
        x: position.x + 256,
        ..position
    };
    {
        let row = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == typed_linked.source_slot)
            .unwrap();
        row.position = peer_position;
        arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == typed_linked.source_slot)
            .unwrap()
            .linked_entity_index = actor.source_slot;
    }
    for (slot, active, class, model, link) in [
        (raw_linked, true, 5, FIREFLY_MODEL, actor.source_slot),
        (first, false, 0, 0, 0),
        (second, true, 5, FIREFLY_MODEL, 0),
    ] {
        let row = &mut arena.entities[usize::from(slot)];
        row.active = active;
        row.class = class;
        row.model = model;
        row.source_id = actor_id;
        row.set_position(peer_position);
        row.record[54..56].copy_from_slice(&link.to_le_bytes());
    }
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.action = FIREFLY_IDLE_ACTION;
    source.source_byte_3e = 35;
    source.yaw = crate::heading_for_positions(peer_position, position) as i16;
    step_idle_in_arena(
        &mut arena,
        &terrain,
        actor.source_slot,
        &[
            actor.source_slot,
            typed_linked.source_slot,
            raw_linked,
            first,
            second,
        ],
        Default::default(),
    )
    .unwrap();
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        (source.action, state.linked_entity_index),
        (FIREFLY_LINKED_ACTION, first),
        "current word32 rejects linked peers; retained same-ID first tie is eligible"
    );

    let hidden = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let rival = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let tie = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    position.x = 65_520;
    position.z = terrain.ground_height(position);
    let target_position = Position { x: 16, ..position };
    for (slot, model, flags) in [(hidden, 0, 0x20), (rival, 1, 0), (tie, 0, 0)] {
        let row = &mut arena.entities[usize::from(slot)];
        row.active = false;
        row.class = 3;
        row.model = model;
        row.set_life(-1);
        row.set_control_flags(flags);
        row.set_position(target_position);
    }
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.position = position;
    source.action = FIREFLY_ROAM_ACTION;
    source.actual_speed = 0;
    source.source_byte_3e = 35;
    source.source_byte_39 = 1;
    source.yaw = crate::heading_for_positions(position, target_position) as i16;
    source.roll = source.yaw;
    arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap()
        .linked_entity_index = 99;
    step_roam_in_arena(
        &mut arena,
        &terrain,
        actor.source_slot,
        &[],
        &[hidden, rival, tie],
        Default::default(),
    )
    .unwrap();
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        (
            source.action,
            source.word_0x96_150,
            state.linked_entity_index
        ),
        (FIREFLY_ATTACK_ACTION, rival, 99),
        "wrapped current class3 scan skips hidden, admits model1, preserves first tie and actor word32"
    );
}

#[test]
fn configured_allied_firefly_reads_current_peer_and_sentinel_attacker() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut original = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let actor = allocate_source_default(
        &mut original,
        &mut terrain,
        &session.session.definition.presentation.particles,
        session.state.position,
    )
    .unwrap()
    .unwrap();
    let parent = session.state.entity_index;
    {
        let player = &mut original.entities[usize::from(parent)];
        player.set_life(10_000);
        player.set_source_word_96(0);
        player.set_damage_result_words(0, 0);
    }
    let source = original
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.action = FIREFLY_STAGE_ACTION;
    source.source_byte_3e = 8;
    source.shift_rot_x = 500;
    source.word_0x96_150 = 0;
    let position = source.position;
    let state = original
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    state.stage_var2 = 14;
    state.parent_entity_index = parent;
    state.word_0x2e = 250;
    state.alliance_duration = 250;
    let actor_id = state.entity_id;
    let peer = original
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let mut peer_position = position;
    peer_position.x = peer_position.x.wrapping_add(200);
    {
        let row = &mut original.entities[usize::from(peer)];
        row.active = false;
        row.class = 5;
        row.model = FIREFLY_MODEL;
        row.source_id = actor_id.wrapping_add(1);
        row.set_position(peer_position);
    }
    for active in [true, false] {
        let mut moved = original.clone();
        moved.entities[usize::from(peer)].active = active;
        let mut moved_terrain = terrain.clone();
        step_alliance_stage_slot(
            &mut moved,
            actor.source_slot,
            &[peer],
            &mut moved_terrain,
            Default::default(),
        )
        .unwrap();
        let after = moved
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        assert_eq!(
            i32::from(after.roll),
            crate::heading_for_positions(peer_position, after.position),
            "the frozen address supplies its current occupant and the actor's current width"
        );
    }

    let child = original
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    {
        let row = &mut original.entities[usize::from(child)];
        row.active = false;
        row.set_life(FIREFLY_CLASS_PROPERTIES.max_life - 100);
        row.set_damage_result_words(0, 0);
        row.record[56..58].copy_from_slice(&0_u16.to_le_bytes());
    }
    original.entities[0].class = 5;
    original.entities[0].model = FIREFLY_MODEL;
    original
        .objects
        .authored_class5_runtime
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap()
        .linked_head = child;
    let result = step_alliance_stage_slot(
        &mut original,
        actor.source_slot,
        &[],
        &mut terrain,
        Default::default(),
    )
    .unwrap();
    let after = original
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        (after.life, after.word_0x26, after.action),
        (
            FIREFLY_CLASS_PROPERTIES.max_life - 100,
            0,
            FIREFLY_STAGE_ACTION
        )
    );
    assert!(
        result.spell_feedback.is_empty(),
        "a same-family current sentinel is not an enemy hit"
    );
}

#[test]
fn configured_point_stage_reads_current_peers_and_class3_guard_targets() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut position = session.state.position;
    position.x = 20_000;
    position.y = 20_000;
    position.z = terrain.ground_height(position);
    let actor = allocate_source_default(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        position,
    )
    .unwrap()
    .unwrap();
    let same = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let peer = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap();
    state.stage_var2 = 1;
    state.stage_target = Position {
        y: position.y + 4096,
        ..position
    };
    let id = state.entity_id;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.action = FIREFLY_STAGE_ACTION;
    source.actual_speed = 0;
    source.source_byte_3e = 8;
    source.shift_rot_x = 500;
    let same_position = Position {
        y: position.y + 10,
        ..position
    };
    let peer_position = Position {
        x: position.x + 200,
        ..position
    };
    for (slot, source_id, point) in [
        (same, id, same_position),
        (peer, id.wrapping_add(1), peer_position),
    ] {
        let raw = &mut arena.entities[usize::from(slot)];
        raw.active = false;
        raw.class = 0;
        raw.model = 0;
        raw.source_id = source_id;
        raw.set_position(point);
    }
    let mut same_only = arena.clone();
    step_stage_in_arena(
        &mut same_only,
        &terrain,
        actor.source_slot,
        &[same],
        &[],
        Default::default(),
    )
    .unwrap();
    let unrepelled = same_only
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        i32::from(unrepelled.roll),
        crate::heading_for_positions(
            unrepelled.position,
            Position {
                y: position.y + 4096,
                ..position
            }
        )
    );
    step_stage_in_arena(
        &mut arena,
        &terrain,
        actor.source_slot,
        &[same, peer],
        &[],
        Default::default(),
    )
    .unwrap();
    let after = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        i32::from(after.roll),
        crate::heading_for_positions(peer_position, after.position)
    );

    let hidden = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let rival = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let target_position = Position {
        x: position.x + 100,
        ..position
    };
    for (slot, model, flags) in [(hidden, 0, 0x20), (rival, 1, 0)] {
        let row = &mut arena.entities[usize::from(slot)];
        row.active = false;
        row.class = 3;
        row.model = model;
        row.set_position(target_position);
        row.set_control_flags(flags);
        row.set_life(-1);
    }
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.source_byte_3e = 35;
    source.source_byte_39 = 1;
    source.yaw = crate::heading_for_positions(source.position, target_position) as i16;
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap();
    state.stage_var2 = 2;
    state.stage_target = position;
    step_stage_in_arena(
        &mut arena,
        &terrain,
        actor.source_slot,
        &[],
        &[hidden, rival],
        Default::default(),
    )
    .unwrap();
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        (source.action, source.word_0x96_150),
        (FIREFLY_ATTACK_ACTION, rival),
        "the ordered class3 scan reads current flags and admits model1 without a life filter"
    );

    // sub_1DBF0 also runs the class3 tail after a same-family hit that
    // leaves the actor in mode2; it must use the very same current list.
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.action = FIREFLY_STAGE_ACTION;
    source.word_0x96_150 = 0;
    source.pending_word_0x62 = peer;
    arena
        .objects
        .authored_class5_runtime
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap()
        .pending_damage = 1;
    arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap()
        .stage_var2 = 2;
    arena.entities[usize::from(peer)].class = 5;
    arena.entities[usize::from(peer)].model = FIREFLY_MODEL;
    let result = step_lifecycle_in_arena(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        actor.source_slot,
        &[],
    )
    .unwrap();
    assert_eq!(result.post_stage_scan, Some(2));
    finish_stage_hit_in_arena(
        &mut arena,
        session.runtime(),
        actor.source_slot,
        2,
        &[hidden, rival],
        Default::default(),
    )
    .unwrap();
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        (source.action, source.word_0x96_150),
        (FIREFLY_ATTACK_ACTION, rival)
    );
}

#[test]
fn configured_actor_stage_reads_current_peer_relation_and_actor_width() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut runtime = session.runtime().clone();
    let mut position = session.state.position;
    position.x = 20_000;
    position.y = 20_000;
    position.z = terrain.ground_height(position);
    let actor = allocate_source_default(
        &mut arena,
        &mut terrain,
        &session.session.definition.presentation.particles,
        position,
    )
    .unwrap()
    .unwrap();
    let peer = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let target = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap();
    state.stage_var1 = 1;
    state.stage_var2 = 5;
    state.stage_relation = 0;
    let id = state.entity_id;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    source.action = FIREFLY_STAGE_ACTION;
    source.actual_speed = 0;
    source.source_byte_3e = 8;
    source.shift_rot_x = 500;
    runtime.stage_variables[1].flags = 3;
    runtime.stage_variables[1].relation = RuntimeRelation::AxisScalar(0);
    let peer_row = &mut arena.entities[usize::from(peer)];
    peer_row.active = false;
    peer_row.source_id = id;
    peer_row.record[76] = 1;
    peer_row.record[78..80].copy_from_slice(&target.to_le_bytes());
    let target_position = Position {
        x: position.x + 200,
        y: position.y + 100,
        ..position
    };
    let target_row = &mut arena.entities[usize::from(target)];
    target_row.set_position(target_position);
    target_row.set_source_overlap_half_extents(0, 0);
    let mut frozen: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
    frozen[usize::from(FIREFLY_MODEL)].push(peer);
    step_actor_stage_in_arena(
        &mut arena,
        &runtime,
        &mut terrain,
        actor.source_slot,
        &frozen,
        Default::default(),
    )
    .unwrap();
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|state| state.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        state.stage_relation, target,
        "current frozen peer supplies its stage relation"
    );
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == actor.source_slot)
        .unwrap();
    assert_eq!(
        i32::from(source.roll),
        crate::heading_for_positions(target_position, source.position),
        "overlap uses the actor's current width rather than the asset default"
    );
}

#[test]
fn configured_wander_stage_modes_do_not_require_a_descriptor() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut original = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let actor = allocate_source_default(
        &mut original,
        &mut terrain,
        &session.session.definition.presentation.particles,
        session.state.position,
    )
    .unwrap()
    .unwrap();
    let runtime = session.runtime().clone();
    let frozen: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
    for mode in 6..=9 {
        let mut arena = original.clone();
        let mut world = terrain.clone();
        let source = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        source.action = FIREFLY_STAGE_ACTION;
        source.source_byte_3e = 16;
        source.actual_speed = 0;
        source.entity_rng = 1234;
        let state = arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == actor.source_slot)
            .unwrap();
        state.stage_var1 = 0;
        state.stage_var2 = mode;
        assert!(
            step_actor_stage_in_arena(
                &mut arena,
                &runtime,
                &mut world,
                actor.source_slot,
                &frozen,
                Default::default()
            )
            .unwrap()
        );
        let state = arena
            .objects
            .authored_fireflies
            .iter()
            .find(|state| state.source_entity_index == actor.source_slot)
            .unwrap();
        let source = arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == actor.source_slot)
            .unwrap();
        assert_eq!(
            (state.stage_var1, state.stage_var2, source.action),
            (0, mode, FIREFLY_STAGE_ACTION)
        );
        if !state.movement_blocked {
            assert_eq!(source.entity_rng, next_rng16(1234));
        }
    }
}

#[test]
fn ordinary_unbound_firefly_constructs_and_runs_source_roam() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut economy = session.world_objects().clone();
    let terrain = session.canonical_terrain();
    let source = economy
        .allocate_authored_firefly_unbound(
            683,
            session.state.position,
            FIREFLY_CLASS_PROPERTIES.max_life as u32,
            terrain,
        )
        .expect("ordinary Firefly constructor has source capacity");
    let slot = source.source_entity_index;
    assert_eq!(
        (
            source.max_life,
            source.life,
            source.mana,
            source.subspell_index
        ),
        (
            FIREFLY_CLASS_PROPERTIES.max_life,
            FIREFLY_CLASS_PROPERTIES.max_life,
            FIREFLY_CLASS_PROPERTIES.max_life >> 1,
            FIREFLY_CLASS_PROPERTIES.contact_damage
        )
    );
    assert_eq!(
        (
            source.minimum_speed,
            source.maximum_speed,
            source.particle_index,
            source.shift_rot_x,
            source.shift_rot_y
        ),
        (
            FIREFLY_CLASS_PROPERTIES.minimum_speed,
            FIREFLY_CLASS_PROPERTIES.maximum_speed,
            MC2_FIREFLY_ASSETS.particle,
            MC2_FIREFLY_ASSETS.shift_x,
            MC2_FIREFLY_ASSETS.shift_y
        )
    );
    let mut override_economy = session.world_objects().clone();
    let override_life = FIREFLY_CLASS_PROPERTIES.max_life + 137;
    let overridden = override_economy
        .allocate_authored_firefly_unbound(
            685,
            session.state.position,
            override_life as u32,
            terrain,
        )
        .expect("authored Firefly override has source capacity");
    assert_eq!(
        (overridden.max_life, overridden.life, overridden.mana),
        (
            override_life,
            override_life,
            FIREFLY_CLASS_PROPERTIES.max_life >> 1
        ),
        "SetEvent144 uses constructor life before the authored health override"
    );
    let state = economy
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (source.action, state.stage_var1, state.stage_var2),
        (FIREFLY_ROAM_ACTION, 0, 0)
    );
    let mut skipped_source = source;
    let mut skipped_state = *state;
    skipped_state.control_flags |= 0x800;
    let before = skipped_source.position;
    assert!(!step_firefly_motion(
        &mut skipped_source,
        &mut skipped_state,
        terrain
    ));
    assert_eq!(skipped_source.position, before);
    assert_eq!(
        skipped_state.control_flags & 0x800,
        0,
        "the source skip flag is consumed for exactly this visit"
    );
    let mut current = session.source_arena().clone();
    current.objects = economy;
    assert!(step_roam_in_arena(&mut current, terrain, slot, &[], &[], Default::default()).unwrap());
    economy = current.objects;
    assert!(
        economy
            .authored_class5
            .iter()
            .any(|row| row.active && row.source_entity_index == slot)
    );

    let peer_position = Position {
        x: source.position.x.wrapping_add(256),
        ..source.position
    };
    let peer = economy
        .allocate_authored_firefly_unbound(
            684,
            peer_position,
            FIREFLY_CLASS_PROPERTIES.max_life as u32,
            terrain,
        )
        .expect("second ordinary Firefly constructor has capacity");
    let source_index = economy
        .authored_class5
        .iter()
        .position(|row| row.source_entity_index == slot)
        .unwrap();
    let state_index = economy
        .authored_fireflies
        .iter()
        .position(|row| row.source_entity_index == slot)
        .unwrap();
    let source_position = economy.authored_class5[source_index].position;
    let slots = [slot, peer.source_entity_index];
    economy.authored_class5[source_index].action = FIREFLY_IDLE_ACTION;
    economy.authored_class5[source_index].source_byte_3e = 0;
    economy.authored_class5[source_index].yaw =
        crate::heading_for_positions(source_position, peer.position) as i16;
    let mut current = session.source_arena().clone();
    current.objects = economy;
    assert!(step_idle_in_arena(&mut current, terrain, slot, &slots, Default::default()).unwrap());
    economy = current.objects;
    assert_eq!(
        economy.authored_class5[source_index].action, FIREFLY_IDLE_ACTION,
        "idle's peer-to-source cone rejects the opposite heading"
    );
    assert_eq!(
        economy.authored_fireflies[state_index].linked_entity_index,
        0
    );
    assert_eq!(
        (
            economy.authored_class5[source_index].position.x,
            economy.authored_class5[source_index].position.y
        ),
        (source_position.x, source_position.y)
    );
    economy.authored_class5[source_index].yaw =
        crate::heading_for_positions(peer.position, source_position) as i16;
    // The frozen source model list is built before callbacks. A peer
    // damaged during this pass remains on that list until the next pass.
    economy
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == peer.source_entity_index)
        .unwrap()
        .life = -1;
    let mut current = session.source_arena().clone();
    current.objects = economy;
    assert!(step_idle_in_arena(&mut current, terrain, slot, &slots, Default::default()).unwrap());
    economy = current.objects;
    assert_eq!(
        economy.authored_class5[source_index].action,
        FIREFLY_LINKED_ACTION
    );
    assert_eq!(
        economy.authored_fireflies[state_index].linked_entity_index,
        peer.source_entity_index
    );

    let mut arena = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut world = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let child = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut world,
        particles,
        session.state.position,
        parent,
        parent,
        parent,
    )
    .unwrap()
    .unwrap();
    let root = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    root.action = FIREFLY_IDLE_ACTION;
    for damage in [0, 1, FIREFLY_CLASS_PROPERTIES.max_life + 1] {
        let mut candidate = arena.clone();
        let mut candidate_world = world.clone();
        if damage != 0 {
            assert!(candidate.objects.submit_authored_firefly_damage(
                child.source_slot,
                damage,
                parent
            ));
        }
        let outcome = step_lifecycle_in_arena(
            &mut candidate,
            &mut candidate_world,
            particles,
            child.source_slot,
            &[],
        )
        .unwrap();
        let root = candidate
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        assert_eq!(root.life, FIREFLY_CLASS_PROPERTIES.max_life - damage);
        assert_eq!(outcome.handled, damage != 0);
        assert_eq!(
            root.action,
            if damage > FIREFLY_CLASS_PROPERTIES.max_life {
                FIREFLY_PRE_KILL_ACTION
            } else if damage != 0 {
                FIREFLY_ATTACK_ACTION
            } else {
                FIREFLY_IDLE_ACTION
            }
        );
        if damage != 0 && damage <= FIREFLY_CLASS_PROPERTIES.max_life {
            assert_eq!((root.word_0x96_150, root.byte_0x46_70), (parent, 0));
        }
    }
}

#[test]
fn real_alliance_impact_controls_a_typed_firefly_until_parent_loss_or_expiry() {
    let package = std::env::var_os("MC_LEVEL7_HOUSE_PACKAGE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7"),
        PathBuf::from,
    );
    let mut session = CampaignSession::open(package, CampaignSelection::ordinary(7).unwrap())
        .expect("real Night7 owner package opens")
        .simulation()
        .clone();
    // Direct entry has no Fireball holder. Exercise the ordinary campaign
    // carry constructor with a previously learned Fireball before play.
    session.apply_carried_spell_families(&[0], Some(0)).unwrap();
    // The ordinary source pass adopts the package's real Fireflies and
    // retains their source identities before the impact visits one.
    session.step_outer_turn(crate::PlayerCommand::default(), 0);
    assert!(
        !session
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
        "Night7 Firefly producer: {:?}",
        session.dispatch_events()
    );
    let mut arena = session.source_arena().clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let parent = session.state.entity_index;
    let parent_handle = arena
        .handle(parent)
        .expect("real player has a source handle");
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| {
            row.active
                && row.drawing_enabled
                && row.model == FIREFLY_MODEL
                && row.action == FIREFLY_ROAM_ACTION
                && arena.objects.authored_fireflies.iter().any(|state| {
                    state.source_entity_index == row.source_entity_index
                        && state.stage_var1 == 0
                        && !matches!(state.stage_var2, 13 | 14 | 16 | 17)
                })
        })
        .copied()
        .expect("ordinary Night7 producer has an unbound Firefly");
    let slot = source.source_entity_index;
    let position = source.position;
    arena.entities[usize::from(slot)].record[78..80].copy_from_slice(&987_u16.to_le_bytes());
    let child = arena
        .handle(slot)
        .expect("typed Firefly is the current occupant");
    let impact_slot =
        crate::native_world::alliance_spell::construct_impact(&mut arena, &mut terrain)
            .expect("real Alliance terminal constructor");
    {
        let effect = &mut arena.entities[usize::from(impact_slot)];
        effect.source_id = parent;
        effect.record[30..32].copy_from_slice(&parent.to_le_bytes());
        effect.record[154..156].copy_from_slice(&slot.to_le_bytes());
        effect.record[74] = 1;
        effect.subspell_index = 3;
    }
    let order = arena
        .objects
        .map_chains
        .entity_chain((position.x >> 8) as u8, (position.y >> 8) as u8);
    assert!(
        order.contains(&slot),
        "the real map chain contains the Firefly"
    );

    // Observe the same real terminal through the source scheduler and
    // presentation, independently of the direct impact controls below.
    let mut boundary = session.clone();
    *boundary.source_arena_mut() = arena.clone();
    *boundary.canonical_terrain_mut() = terrain.clone();
    boundary.source_arena_mut().entities[usize::from(impact_slot)].subspell_index =
        crate::spells::late::alliance::SOURCE_RULES[0].damage;
    let effect_handle = boundary.source_arena().handle(impact_slot).unwrap();
    assert!(
        !boundary
            .source_arena()
            .objects
            .map_chains
            .is_linked(impact_slot)
    );
    boundary.step_level2_source_pass(0);
    assert!(
        !boundary
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
        "scheduled Alliance terminal: {:?}",
        boundary.dispatch_events()
    );
    assert!(boundary.source_arena().resolve(effect_handle).is_some());
    assert!(boundary.source_arena().entities[usize::from(impact_slot)].drawing_disabled());
    assert!(
        !boundary
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == impact_slot),
        "the hidden Alliance terminal is absent from the real presentation consumer"
    );
    assert_eq!(
        boundary.source_arena().creature_parent_binding(child),
        Some(parent_handle)
    );
    boundary.step_level2_source_pass(1);
    assert!(
        !boundary
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
        "Alliance terminal reclaim: {:?}",
        boundary.dispatch_events()
    );
    assert!(
        boundary.source_arena().resolve(effect_handle).is_none(),
        "the following source boundary reclaims the original terminal generation"
    );
    if boundary.source_arena().handle(impact_slot).is_none() {
        assert!(
            !boundary
                .source_arena()
                .objects
                .map_chains
                .is_linked(impact_slot)
        );
    }
    assert!(
        boundary.source_arena().resolve(child).is_some(),
        "terminal reclaim must not reclaim the allied Firefly"
    );
    let mut saw_blink = false;
    for pass in 2..6 {
        let state = boundary
            .source_arena()
            .objects
            .authored_fireflies
            .iter()
            .find(|state| state.source_entity_index == slot)
            .unwrap();
        assert_eq!(state.stage_var2, 14);
        let flags = state.control_flags;
        let presentation = boundary
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|row| row.entity_index == slot)
            .expect("the allied Firefly reaches actual presentation");
        assert_eq!(
            presentation.control_flags, flags,
            "presentation must use the current typed Firefly flags"
        );
        assert_eq!(
            flags & 0x0080_0000,
            0,
            "this owner Firefly has no source mode gate"
        );
        if flags & 0x0600_0000 != 0 {
            assert_eq!(
                crate::campaign::sprite_render::source_sprite_pixel_mode(
                    presentation.pixel_mode,
                    flags,
                    0,
                ),
                presentation.pixel_mode,
                "without the source gate Alliance blink bits retain the base pixel mode"
            );
            saw_blink = true;
            break;
        }
        boundary.step_level2_source_pass(pass);
        assert!(
            !boundary
                .dispatch_events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
            "Alliance Firefly presentation visit: {:?}",
            boundary.dispatch_events()
        );
    }
    assert!(
        saw_blink,
        "the actual allied Firefly must reach a blink phase"
    );

    // The exact same impact must reject Army and boss parent-bound modes.
    for mode in [13, 16, 17] {
        let mut excluded = arena.clone();
        excluded
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .stage_var2 = mode;
        let denied =
            crate::native_world::alliance_spell::step_impact(&mut excluded, impact_slot, &order)
                .unwrap();
        assert!(!denied.affected_entities.contains(&slot));
        assert_eq!(
            excluded
                .objects
                .authored_fireflies
                .iter()
                .find(|row| row.source_entity_index == slot)
                .unwrap()
                .stage_var2,
            mode
        );
    }

    let before_impact = arena.clone();
    let impact =
        crate::native_world::alliance_spell::step_impact(&mut arena, impact_slot, &order).unwrap();
    assert!(
        impact.affected_entities.contains(&slot),
        "the scheduled impact takes over the actual typed Firefly"
    );
    assert_eq!(arena.creature_parent_binding(child), Some(parent_handle));
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (state.stage_var2, state.word_0x2e, state.alliance_duration),
        (14, 3, 3)
    );
    assert_eq!(
        crate::native_world::source_target::read(&arena, Default::default(), slot)
            .unwrap()
            .unwrap()
            .relations
            .stage_relation,
        Some(0),
        "current Firefly stage relation overrides the stale source shadow"
    );
    assert_eq!(
        arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .action,
        FIREFLY_STAGE_ACTION
    );

    // On this actual Night7 owner package, the parent's current target is
    // the real opposing wizard; the Alliance filter admits that target
    // and rejects the parent with otherwise identical state.
    let rival = arena
        .entities
        .iter()
        .find(|row| row.active && row.class == 3 && row.model == 1 && row.life > 0)
        .expect("ordinary Night7 package has a live opposing wizard")
        .index;

    // Run real player Fireball acquisition against the same owner-data
    // Firefly after the real Alliance terminal binds either player.
    for allied_owner in [parent, rival] {
        let mut controlled = before_impact.clone();
        let effect = &mut controlled.entities[usize::from(impact_slot)];
        effect.source_id = allied_owner;
        effect.record[30..32].copy_from_slice(&allied_owner.to_le_bytes());
        effect.subspell_index = crate::spells::late::alliance::SOURCE_RULES[0].damage;
        let control_impact =
            crate::native_world::alliance_spell::step_impact(&mut controlled, impact_slot, &order)
                .unwrap();
        assert!(control_impact.affected_entities.contains(&slot));
        let expected_parent = controlled.handle(allied_owner).unwrap();
        assert_eq!(
            controlled.creature_parent_binding(child),
            Some(expected_parent)
        );

        let mut firing = session.clone();
        *firing.source_arena_mut() = controlled;
        *firing.canonical_terrain_mut() = terrain.clone();
        assert_ne!(
            firing.shared_spells().local_player.enabled_spell_holders[0],
            0,
            "the owner player must have a real Fireball holder"
        );
        let targets = firing
            .world_objects()
            .fireball_guidance_targets(&firing.source_arena().entities)
            .expect("live Fireball target census");
        let firefly = targets
            .iter()
            .find(|target| target.source_slot == slot)
            .copied()
            .expect("the actual Firefly is in the source target list");
        assert_ne!(firefly.source_id, parent);
        assert_eq!(
            (firefly.stage_mode, firefly.parent_entity_index),
            (14, allied_owner)
        );
        assert_eq!(firefly.can_be_acquired_by(parent), allied_owner != parent);

        let mut player_position = firefly.top_position;
        player_position.x = player_position.x.wrapping_sub(4096);
        player_position.z = firing.canonical_terrain().ground_height(player_position);
        firing
            .set_entity_position(parent, player_position)
            .unwrap();
        let mut launch = player_position;
        let direction = firing.shared_spells().player_entity.control_flags & 0x0300;
        let hand_yaw = if direction & 0x0100 != 0 {
            Some(firing.state.yaw.wrapping_sub(512))
        } else if direction & 0x0200 != 0 {
            Some(firing.state.yaw.wrapping_add(512))
        } else {
            None
        };
        if let Some(yaw) = hand_yaw {
            crate::move_entity(&mut launch, yaw, 0, 256);
            if firing.canonical_terrain().ground_height(launch) > launch.z {
                launch = player_position;
            }
        }
        launch.z = launch.z.wrapping_add(firing.state.entity_fov);
        let (yaw, pitch) =
            crate::combat::projectile::projectile_guidance_angles(launch, firefly.top_position);
        let command = crate::PlayerCommand {
            opcode: 6,
            argument_1: 0,
            flags: 0x40,
            argument_6: yaw.wrapping_sub(firing.state.yaw).cast_unsigned(),
            argument_8: pitch
                .wrapping_sub(firing.state.display_pitch)
                .cast_unsigned(),
            ..crate::PlayerCommand::default()
        };
        let mut observed = None;
        for visit in 0..4 {
            firing.step_outer_turn(
                if visit == 0 {
                    command
                } else {
                    crate::PlayerCommand::default()
                },
                0,
            );
            assert!(
                !firing.dispatch_events().iter().any(|event| matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::Error { .. }
                )),
                "real player Fireball source pass: {:?}",
                firing.dispatch_events()
            );
            observed = firing
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|shot| {
                    shot.active
                        && shot.owner_entity_index == parent
                        && shot.origin == crate::native_world::FireballProjectileOrigin::PlayerSpell
                        && shot.acquisition_attempted
                })
                .copied();
            if observed.is_some() {
                break;
            }
        }
        let shot = observed.expect("ordinary player holder creates and schedules a Fireball");
        if allied_owner == parent {
            assert_ne!(
                shot.target_source_entity_index, slot,
                "a player Fireball must not acquire that player's allied Firefly"
            );
        } else {
            assert_eq!(
                shot.target_source_entity_index, slot,
                "the same real Firefly allied to the rival remains an eligible target"
            );
        }
    }
    let mut aiming = arena.clone();
    aiming.entities[usize::from(parent)].record[154..156].copy_from_slice(&rival.to_le_bytes());
    let mut accepted = aiming.clone();
    assert!(
        alliance_attack_target_allowed(&mut accepted, slot, rival, Default::default()).unwrap()
    );
    let mut rejected = aiming;
    assert!(
        !alliance_attack_target_allowed(&mut rejected, slot, parent, Default::default()).unwrap()
    );
    for result in [&accepted, &rejected] {
        assert_eq!(
            result
                .objects
                .authored_fireflies
                .iter()
                .find(|row| row.source_entity_index == slot)
                .unwrap()
                .word_0x2e,
            2
        );
    }

    let mut hash_session = session.clone();
    *hash_session.source_arena_mut() = arena.clone();
    let baseline_hash = hash_session.campaign_state_hash();
    for change_duration in [false, true] {
        let mut changed = hash_session.clone();
        let state = changed
            .source_arena_mut()
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        if change_duration {
            state.alliance_duration ^= 1;
        } else {
            state.stage_relation ^= 1;
        }
        assert_ne!(
            changed.campaign_state_hash(),
            baseline_hash,
            "each authoritative Alliance field contributes to the current state hash"
        );
        let state = changed
            .source_arena_mut()
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        if change_duration {
            state.alliance_duration ^= 1;
        } else {
            state.stage_relation ^= 1;
        }
        assert_eq!(
            changed.campaign_state_hash(),
            baseline_hash,
            "restoring the source field restores the same state hash"
        );
    }

    // Leave the real parent live without a current combat target so this
    // branch observes the natural Alliance countdown, not action154.
    arena.entities[usize::from(parent)].record[154..156].fill(0);
    arena.entities[usize::from(parent)].record[42..44].fill(0);

    // Exercise the real scheduler's action154 path: motion runs once,
    // then the Alliance filter decrements its timer and rejects the
    // parent's own address as the attack target.
    let mut scheduled = session.clone();
    let mut attack_arena = arena.clone();
    let mut expected_source = *attack_arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    expected_source.action = FIREFLY_ATTACK_ACTION;
    expected_source.word_0x96_150 = parent;
    let mut expected_state = *attack_arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    *attack_arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap() = expected_source;
    step_firefly_motion(&mut expected_source, &mut expected_state, &terrain);
    *scheduled.source_arena_mut() = attack_arena;
    *scheduled.canonical_terrain_mut() = terrain.clone();
    scheduled.step_outer_turn(crate::PlayerCommand::default(), 0);
    assert!(
        !scheduled
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
        "scheduled Alliance Firefly action154: {:?}",
        scheduled.dispatch_events()
    );
    let current = scheduled
        .source_arena()
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    let current_state = scheduled
        .source_arena()
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        current.position, expected_source.position,
        "action154 moves exactly once before target filtering"
    );
    assert_eq!(
        (current.action, current_state.word_0x2e),
        (FIREFLY_ROAM_ACTION, 2),
        "a living Alliance parent is rejected as its Firefly's attack target"
    );
    for _ in 0..2 {
        scheduled.step_outer_turn(crate::PlayerCommand::default(), 0);
        assert!(
            !scheduled
                .dispatch_events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
            "scheduled Alliance countdown: {:?}",
            scheduled.dispatch_events()
        );
    }
    let scheduled_arena = scheduled.source_arena();
    let current_state = scheduled_arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (current_state.stage_var2, current_state.parent_entity_index),
        (10, 0),
        "the ordinary source scheduler expires Alliance on the original Firefly"
    );
    assert!(scheduled_arena.resolve(child).is_some());

    for parent_case in ["free", "reused", "dead"] {
        let mut controlled = arena.clone();
        let mut controlled_terrain = terrain.clone();
        if parent_case != "dead" {
            controlled.entities[usize::from(parent)].reclaim_source_row();
            controlled.objects.release_slot(parent, None);
            if parent_case == "reused" {
                assert_eq!(
                    controlled.allocate_source_slot_with_terrain(&mut controlled_terrain),
                    Some(parent)
                );
                let mut replacement =
                    crate::native_world::cave_features::new_event(parent, 5, position);
                replacement.class = 3;
                replacement.model = 0;
                replacement.record[67] = 3;
                replacement.set_life(1_000);
                controlled.entities[usize::from(parent)] = replacement;
                assert_ne!(controlled.handle(parent), Some(parent_handle));
            }
        } else {
            controlled.entities[usize::from(parent)].set_life(0);
        }
        assert!(
            step_alliance_stage_slot(
                &mut controlled,
                slot,
                &[],
                &mut controlled_terrain,
                Default::default()
            )
            .unwrap()
            .retained_for_epilogue
        );
        let state = controlled
            .objects
            .authored_fireflies
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        let expected = if parent_case == "dead" {
            (10, 0)
        } else {
            (14, parent)
        };
        assert_eq!(
            (state.stage_var2, state.parent_entity_index),
            expected,
            "{parent_case}"
        );
        assert!(controlled.resolve(child).is_some());
    }

    // A real typed linked child receives both the blink and its clear.
    let linked_slot = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    arena
        .objects
        .initialize_authored_firefly_at_slot(
            linked_slot,
            None,
            position,
            None,
            FIREFLY_CLASS_PROPERTIES.max_life,
            &terrain,
        )
        .unwrap();
    arena
        .objects
        .authored_class5_runtime
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap()
        .linked_head = linked_slot;
    arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap()
        .source_byte_3e = 0;
    step_alliance_stage_slot(&mut arena, slot, &[], &mut terrain, Default::default()).unwrap();
    assert_eq!(
        arena
            .objects
            .authored_fireflies
            .iter()
            .find(|row| row.source_entity_index == linked_slot)
            .unwrap()
            .control_flags
            & 0x0600_0000,
        0x0400_0000
    );

    // Keep the actual parent alive and let the source timer run out.
    for _ in 0..2 {
        step_alliance_stage_slot(&mut arena, slot, &[], &mut terrain, Default::default()).unwrap();
    }
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!((state.stage_var2, state.parent_entity_index), (10, 0));
    assert_eq!(
        arena
            .objects
            .authored_fireflies
            .iter()
            .find(|row| row.source_entity_index == linked_slot)
            .unwrap()
            .control_flags
            & 0x0600_0000,
        0
    );
    assert!(arena.resolve(child).is_some());
    assert!(step_stage_in_arena(&mut arena, &terrain, slot, &[], &[], Default::default()).unwrap());
    assert_eq!(
        arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .action,
        FIREFLY_ATTACK_ACTION,
        "source stage10 selects the real attack action"
    );
}

#[test]
fn parent_stage_prepass_resumes_after_attack_without_interrupting_attack() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut economy = session.world_objects().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let source = economy
        .allocate_authored_firefly_unbound(
            683,
            session.state.position,
            FIREFLY_CLASS_PROPERTIES.max_life as u32,
            session.canonical_terrain(),
        )
        .unwrap();
    let slot = source.source_entity_index;
    let state = economy
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == slot)
        .unwrap();
    state.stage_var2 = 13;
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    let root = economy
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(root.action, FIREFLY_STAGE_ACTION);
    root.action = FIREFLY_ATTACK_ACTION;
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    assert_eq!(
        economy
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .action,
        FIREFLY_ATTACK_ACTION
    );
}

#[test]
fn mode16_negative_countdown_expires_on_next_visit() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let handle = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut terrain,
        particles,
        session.state.position,
        parent,
        parent,
        parent,
    )
    .unwrap()
    .unwrap();
    let slot = handle.source_slot;
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    state.stage_var2 = 16;
    state.word_0x2e = 2;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    source.source_byte_3e = 1;
    assert!(
        step_summoned_stage_slot(
            &mut arena,
            slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(state.word_0x2e.cast_signed(), -2);
    assert!(
        arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .drawing_enabled
    );
    assert!(
        step_summoned_stage_slot(
            &mut arena,
            slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    assert!(
        !arena
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .drawing_enabled
    );
}

#[test]
fn summoned_firefly_follows_reused_parent_until_it_dies() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let child = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut terrain,
        particles,
        session.state.position,
        parent,
        parent,
        parent,
    )
    .unwrap()
    .unwrap();
    let state = arena
        .objects
        .authored_fireflies()
        .iter()
        .find(|state| state.source_entity_index == child.source_slot)
        .unwrap();
    assert_eq!(state.entity_id, parent);
    assert_eq!(arena.objects.source_owner(child.source_slot), 0);
    let current = crate::native_world::source_target::read(
        &arena,
        crate::native_world::source_target::Context::default(),
        child.source_slot,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        current.source_id, parent,
        "the actual target reader sees the summon ID"
    );
    let mut other_id = arena.clone();
    other_id
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == child.source_slot)
        .unwrap()
        .entity_id ^= 1;
    assert_ne!(
        arena.reset_hash_with_terrain(&terrain),
        other_id.reset_hash_with_terrain(&terrain)
    );

    // A prepass player snapshot may point in the opposite direction from
    // the parent's current record by the time this child is visited.
    let mut current_parent = arena.clone();
    let mut current_terrain = terrain.clone();
    let mut current_position = session.state.position;
    current_position.x = current_position.x.wrapping_add(4096);
    current_parent.entities[usize::from(parent)].set_position(current_position);
    let mut stale_position = session.state.position;
    stale_position.x = stale_position.x.wrapping_sub(4096);
    let stale_players = [GoatPlayerTarget {
        entity_index: parent,
        position: stale_position,
        control_flags: 0,
    }];
    current_parent
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap()
        .source_byte_3e = 8;
    step_summoned_stage_slot(
        &mut current_parent,
        child.source_slot,
        &stale_players,
        &[],
        &[],
        &mut current_terrain,
        particles,
        Default::default(),
    )
    .unwrap();
    let followed = current_parent
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    assert_eq!(
        i32::from(followed.roll),
        crate::heading_for_positions(followed.position, current_position)
    );
    assert_ne!(
        i32::from(followed.roll),
        crate::heading_for_positions(followed.position, stale_position)
    );

    // Use the actual summoned carrier and scheduled stage entry: hostile
    // and parent hits differ only in the attacker, and fatal damage must
    // expire through StageVar 13 rather than the ordinary death action.
    for (attacker, damage, hostile) in [
        (parent, 5, false),
        (112, 5, true),
        (112, FIREFLY_CLASS_PROPERTIES.max_life + 1, true),
    ] {
        let mut hit = arena.clone();
        let mut world = terrain.clone();
        let slot = child.source_slot;
        let row = hit
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        row.source_byte_3e = 1;
        row.pending_word_0x62 = attacker;
        hit.objects
            .authored_class5_runtime
            .iter_mut()
            .find(|runtime| runtime.source_entity_index == slot)
            .unwrap()
            .pending_damage = damage;
        let lifecycle =
            step_lifecycle_in_arena(&mut hit, &mut world, particles, slot, &[]).unwrap();
        assert!(
            !lifecycle.handled,
            "StageVar consumes its own mailbox after its timer"
        );
        let outcome = step_summoned_stage_slot(
            &mut hit,
            slot,
            &[],
            &[],
            &[],
            &mut world,
            particles,
            Default::default(),
        )
        .unwrap();
        assert!(outcome.retained_for_epilogue);
        let row = hit
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(row.pending_word_0x62, 0);
        assert_eq!(row.life, FIREFLY_CLASS_PROPERTIES.max_life - damage);
        assert!(row.active && row.drawing_enabled && hit.resolve(child).is_some());
        if damage > FIREFLY_CLASS_PROPERTIES.max_life {
            assert_eq!(row.action, FIREFLY_STAGE_ACTION);
            assert_eq!(outcome.spell_feedback, None);
            let state = hit
                .objects
                .authored_fireflies
                .iter()
                .find(|state| state.source_entity_index == slot)
                .unwrap();
            assert!((state.word_0x2e as i16) <= 0);
            let expiry = step_summoned_stage_slot(
                &mut hit,
                slot,
                &[],
                &[],
                &[],
                &mut world,
                particles,
                Default::default(),
            )
            .unwrap();
            assert!(expiry.retained_for_epilogue && hit.resolve(child).is_some());
            assert!(
                !hit.objects
                    .authored_class5
                    .iter()
                    .find(|row| row.source_entity_index == slot)
                    .unwrap()
                    .drawing_enabled
            );
            retire_hidden_summoned_stage_at_source_boundary(&mut hit, &mut world).unwrap();
            hit.objects.reclaim_inactive_slots_at_source_boundary();
            assert!(hit.resolve(child).is_none());
        } else if hostile {
            assert_eq!(row.action, FIREFLY_ATTACK_ACTION);
            assert_eq!(outcome.spell_feedback, Some((parent, 19)));
        } else {
            assert_eq!(row.action, FIREFLY_STAGE_ACTION);
            assert_eq!(outcome.spell_feedback, None);
        }
    }
    for child_life in [
        FIREFLY_CLASS_PROPERTIES.max_life - 1,
        FIREFLY_CLASS_PROPERTIES.max_life,
    ] {
        let mut linked = arena.clone();
        let mut world = terrain.clone();
        let mut child_runtime = runtime.clone();
        let sibling = allocate_summoned(
            &mut linked,
            &mut child_runtime,
            &mut world,
            particles,
            session.state.position,
            parent,
            parent,
            parent,
        )
        .unwrap()
        .unwrap();
        let row = linked
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == sibling.source_slot)
            .unwrap();
        row.life = child_life;
        row.word_0x26 = 112;
        linked
            .objects
            .authored_class5_runtime
            .iter_mut()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .linked_head = sibling.source_slot;
        linked
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .source_byte_3e = 1;
        let outcome = step_summoned_stage_slot(
            &mut linked,
            child.source_slot,
            &[],
            &[],
            &[],
            &mut world,
            particles,
            Default::default(),
        )
        .unwrap();
        let root = linked
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        assert_eq!(root.life, child_life);
        assert_eq!(
            outcome.spell_feedback,
            (child_life < FIREFLY_CLASS_PROPERTIES.max_life).then_some((parent, 19))
        );
    }
    let mut separation_rolls = Vec::new();
    for other_id in [parent, parent.wrapping_add(1)] {
        let mut nearby = arena.clone();
        let mut world = terrain.clone();
        let mut peer_runtime = runtime.clone();
        let peer_position = Position {
            x: session.state.position.x.wrapping_add(40),
            y: session.state.position.y.wrapping_add(60),
            z: session.state.position.z,
        };
        let peer = allocate_summoned(
            &mut nearby,
            &mut peer_runtime,
            &mut world,
            particles,
            peer_position,
            parent,
            other_id,
            parent,
        )
        .unwrap()
        .unwrap();
        let peer_row = nearby
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == peer.source_slot)
            .unwrap();
        peer_row.drawing_enabled = false;
        peer_row.life = -1;
        let root = nearby
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        root.source_byte_3e = 8;
        // Keep this separation control inside the source's strict 85-unit
        // envelope after the movement callback, for both source IDs.
        root.actual_speed = 0;
        let outcome = step_summoned_stage_slot(
            &mut nearby,
            child.source_slot,
            &[],
            &[],
            &[peer.source_slot],
            &mut world,
            particles,
            Default::default(),
        )
        .unwrap();
        assert!(outcome.retained_for_epilogue);
        let root = nearby
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        assert!(
            i32::from(peer_position.x.wrapping_sub(root.position.x).cast_signed()).abs()
                < i32::from(MC2_FIREFLY_ASSETS.shift_x)
        );
        assert!(
            i32::from(peer_position.y.wrapping_sub(root.position.y).cast_signed()).abs()
                < i32::from(MC2_FIREFLY_ASSETS.shift_x)
        );
        if other_id != parent {
            assert_eq!(
                i32::from(root.roll),
                crate::heading_for_positions(peer_position, root.position)
            );
        }
        separation_rolls.push(root.roll);
    }
    assert_ne!(
        separation_rolls[0], separation_rolls[1],
        "a hidden same-pass peer repels only a different source ID"
    );

    // Exercise the actual phase-zero death consumer, with and without
    // source burst suppression. This is a bounded death-state control;
    // the public cast regression covers ordinary production separately.
    for suppressed in [false, true] {
        let mut dying = arena.clone();
        let mut world = terrain.clone();
        let slot = child.source_slot;
        let row = dying
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        row.action = FIREFLY_KILL_ACTION;
        row.source_byte_3e = 0;
        row.life = -1;
        row.pending_word_0x62 = parent;
        let position = row.position;
        let state = dying
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == slot)
            .unwrap();
        if suppressed {
            state.control_flags |= 0x10_0000;
        }
        let death = step_lifecycle_in_arena(&mut dying, &mut world, particles, slot, &[]).unwrap();
        assert!(death.handled && death.retained_for_epilogue);
        let root = dying
            .objects
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert!(root.active && !root.drawing_enabled && dying.resolve(child).is_some());
        assert_eq!(
            root.pending_word_0x62, parent,
            "KillEntity does not consume a later mailbox"
        );
        let burst = dying.objects.events().iter().find_map(|event| match event {
            crate::native_world::EconomyEvent::DeathBurstSpawned {
                source_entity_index,
                parent_entity_index,
                id_entity_index,
            } if *parent_entity_index == slot => Some((*source_entity_index, *id_entity_index)),
            _ => None,
        });
        if suppressed {
            assert!(burst.is_none());
        } else {
            let (burst_slot, burst_id) =
                burst.expect("ordinary Firefly death publishes its actual burst");
            assert_eq!(burst_id, parent);
            let row = &dying.entities[usize::from(burst_slot)];
            assert_eq!((row.class, row.model, row.action), (10, 1, 1));
        }
        let tile = ((position.y >> 8) << 8) | (position.x >> 8);
        retire_hidden_summoned_stage_at_source_boundary(&mut dying, &mut world).unwrap();
        dying.objects.reclaim_inactive_slots_at_source_boundary();
        assert!(dying.resolve(child).is_none());
        assert!(
            !dying
                .objects
                .map_chains
                .entity_chain(tile as u8, (tile >> 8) as u8)
                .contains(&slot)
        );
        assert_eq!(
            world.planes().entity_indices[usize::from(tile)],
            dying.objects.map_chains.tile_head(tile) as i16
        );
    }
    // sub_1E580 follows the selected fixed record even after it is freed;
    // its positive life keeps the target, so the no-target penalty does not run.
    let mut targeted = arena.clone();
    let mut target_terrain = terrain.clone();
    let nearer_parent = FireflyStageTarget {
        source_id: parent,
        position: session.state.position,
    };
    let mut candidates = Vec::new();
    for (dx, dy) in [(2, 1), (2, 0)] {
        let candidate_slot = targeted
            .allocate_source_slot_with_terrain(&mut target_terrain)
            .unwrap();
        let mut position = session.state.position;
        position.x = position.x.wrapping_add(dx);
        position.y = position.y.wrapping_add(dy);
        let mut candidate =
            crate::native_world::cave_features::new_event(candidate_slot, 5, position);
        candidate.class = 3;
        candidate.model = 0;
        candidate.record[67] = 3;
        candidate.source_id = parent.wrapping_add(1);
        targeted.entities[usize::from(candidate_slot)] = candidate;
        candidates.push(candidate_slot);
    }
    let selected =
        nearest_firefly_stage_target(&targeted, nearer_parent, &candidates, Default::default())
            .unwrap()
            .unwrap()
            .0;
    assert_eq!(
        selected, candidates[1],
        "squared distances 5 and 4 must not tie"
    );
    let target_slot = targeted
        .allocate_source_slot_with_terrain(&mut target_terrain)
        .unwrap();
    let mut target =
        crate::native_world::cave_features::new_event(target_slot, 5, session.state.position);
    target.class = 3;
    target.record[67] = 3;
    target.set_life(1_000);
    targeted.entities[usize::from(target_slot)] = target;
    targeted.entities[usize::from(target_slot)].reclaim_source_row();
    targeted.objects.release_slot(target_slot, None);
    let source = targeted
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    source.source_byte_3e = 1;
    source.word_0x96_150 = target_slot;
    step_summoned_stage_slot(
        &mut targeted,
        child.source_slot,
        &[],
        &[],
        &[],
        &mut target_terrain,
        particles,
        Default::default(),
    )
    .unwrap();
    assert_eq!(
        targeted
            .objects
            .authored_fireflies
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .word_0x2e,
        249
    );
    assert_eq!(
        targeted
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .word_0x96_150,
        target_slot
    );
    let source = targeted
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    source.action = FIREFLY_ATTACK_ACTION;
    step_charge_in_arena(
        &mut targeted,
        &mut target_terrain,
        child.source_slot,
        &[],
        Default::default(),
    )
    .unwrap();
    assert_eq!(
        targeted
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .action,
        FIREFLY_ATTACK_ACTION,
        "source attack reads the retained positive-life target record"
    );

    let mut freed = arena.clone();
    let mut freed_terrain = terrain.clone();
    freed.entities[usize::from(parent)].set_life(0);
    freed.entities[usize::from(parent)].reclaim_source_row();
    freed.objects.release_slot(parent, None);
    step_summoned_stage_slot(
        &mut freed,
        child.source_slot,
        &[],
        &[],
        &[],
        &mut freed_terrain,
        particles,
        Default::default(),
    )
    .unwrap();
    assert!(
        freed
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap()
            .drawing_enabled
    );
    let old_parent = arena.handle(parent).unwrap();
    arena.objects.release_slot(parent, None);
    assert_eq!(
        arena.allocate_source_slot_with_terrain(&mut terrain),
        Some(parent)
    );
    let mut replacement =
        crate::native_world::cave_features::new_event(parent, 5, session.state.position);
    replacement.class = 3;
    replacement.model = 0;
    replacement.record[67] = 3;
    replacement.set_life(1000);
    arena.entities[usize::from(parent)] = replacement;
    assert_ne!(arena.handle(parent), Some(old_parent));
    assert!(
        step_summoned_stage_slot(
            &mut arena,
            child.source_slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    assert!(source.active && source.drawing_enabled);
    arena.entities[usize::from(parent)].set_life(-1);
    assert!(
        step_summoned_stage_slot(
            &mut arena,
            child.source_slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == child.source_slot)
        .unwrap();
    assert!(source.active && !source.drawing_enabled);
    let position = source.position;
    let tile = ((position.x >> 8) as u8, (position.y >> 8) as u8);
    assert!(
        arena
            .objects
            .map_chains
            .entity_chain(tile.0, tile.1)
            .contains(&child.source_slot)
    );
    retire_hidden_summoned_stage_at_source_boundary(&mut arena, &mut terrain).unwrap();
    arena.objects.reclaim_inactive_slots_at_source_boundary();
    assert!(arena.resolve(child).is_none());
    assert!(
        !arena
            .objects
            .map_chains
            .entity_chain(tile.0, tile.1)
            .contains(&child.source_slot)
    );
}

#[test]
fn parent_bound_launch_transitions_and_parent_loss_hides_the_real_firefly() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let handle = allocate_summoned(
        &mut arena,
        &mut runtime,
        &mut terrain,
        particles,
        session.state.position,
        parent,
        parent,
        parent,
    )
    .unwrap()
    .expect("real Firefly constructor has a free source slot");
    let slot = handle.source_slot;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    source.word_0x96_150 = parent;
    source.actual_speed = 24;
    source.source_byte_3e = 1;
    source.pending_word_0x62 = parent;
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    state.stage_var2 = 17;

    assert!(
        !step_lifecycle_in_arena(&mut arena, &mut terrain, particles, slot, &[])
            .unwrap()
            .handled,
        "launch mode leaves the mailbox for its later stage"
    );

    assert!(
        step_summoned_stage_slot(
            &mut arena,
            slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (state.stage_var2, state.word_0x2e, source.actual_speed),
        (16, 250, 76)
    );
    assert_eq!(source.pending_word_0x62, parent);

    // A boss-style parent can itself be a typed arena carrier. Its live
    // life/visibility, rather than the retained raw row at that address,
    // controls the child's scheduled parent-loss expiry.
    for parent_alive in [true, false] {
        let mut typed = arena.clone();
        let mut world = terrain.clone();
        let mut parent_runtime = runtime.clone();
        let live_parent = allocate_summoned(
            &mut typed,
            &mut parent_runtime,
            &mut world,
            particles,
            session.state.position,
            parent,
            parent,
            parent,
        )
        .unwrap()
        .unwrap();
        let row = typed
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == live_parent.source_slot)
            .unwrap();
        row.life = if parent_alive {
            FIREFLY_CLASS_PROPERTIES.max_life
        } else {
            -1
        };
        typed.entities[usize::from(live_parent.source_slot)].set_life(if parent_alive {
            -1
        } else {
            FIREFLY_CLASS_PROPERTIES.max_life
        });
        let state = typed
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == slot)
            .unwrap();
        state.parent_entity_index = live_parent.source_slot;
        state.parent_generation = live_parent.generation;
        state.stage_var2 = 16;
        let outcome = step_summoned_stage_slot(
            &mut typed,
            slot,
            &[],
            &[],
            &[],
            &mut world,
            particles,
            Default::default(),
        )
        .unwrap();
        assert!(outcome.retained_for_epilogue);
        let child = typed
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(child.drawing_enabled, parent_alive);
    }

    assert!(
        step_summoned_stage_slot(
            &mut arena,
            slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let state = arena
        .objects
        .authored_fireflies
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        state.word_0x2e, 250,
        "mode16 does not consume lifetime while pursuing a target"
    );

    arena.entities[usize::from(parent)].disable_drawing();
    assert!(
        step_summoned_stage_slot(
            &mut arena,
            slot,
            &[],
            &[],
            &[],
            &mut terrain,
            particles,
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert!(
        source.active && !source.drawing_enabled,
        "hidden row remains for its same-pass tail"
    );
    retire_hidden_summoned_stage_at_source_boundary(&mut arena, &mut terrain).unwrap();
    arena
        .rebuild_source_arena_with_terrain(&mut terrain, &[])
        .unwrap();
    assert!(
        arena.resolve(handle).is_none(),
        "following boundary reclaims the original generation"
    );
}

fn patrol_point(runtime: &RuntimeSnapshot, index: u8) -> Position {
    let row = runtime.stage_variables[usize::from(index)];
    assert_eq!(row.kind, 1);
    let RuntimeRelation::AxisScalar(point) = row.relation else {
        panic!("owner patrol row has no axis point");
    };
    Position {
        x: point as u16,
        y: (point >> 16) as u16,
        z: 0,
    }
}

fn level_one_patrol() -> (WorldObjectState, RuntimeSnapshot, u16) {
    let package = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
        || {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/mc-bhq8-level1-collision-v5-night")
        },
        PathBuf::from,
    );
    let campaign = CampaignSession::open(package, CampaignSelection::LEVEL1)
        .expect("real Level-1 patrol owner data");
    let session = campaign.simulation();
    let mut economy = session.world_objects().clone();
    let mut runtime = session.runtime().clone();
    let target = patrol_point(&runtime, 8);
    let source = economy
        .allocate_authored_firefly(
            156,
            target,
            FireflyStageRoute {
                stage_var1: 8,
                stage_var2: 1,
                target,
            },
            FIREFLY_CLASS_PROPERTIES.max_life as u32,
            session.canonical_terrain(),
        )
        .expect("production Firefly constructor");
    // Match the constructor's existing sub_12330 initial binding. The
    // regression below concerns later pre-dispatch arrivals only.
    assert!(runtime.advance_stage_variable_counter(8));
    (economy, runtime, source.source_entity_index)
}

#[test]
fn cave_guard_negative_life_runs_death_tail_and_next_pass_reclaim() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level4");
    let campaign = CampaignSession::open(package, CampaignSelection::ordinary(4).unwrap()).unwrap();
    let mut session = campaign.simulation().clone();
    let source = session
        .session
        .state
        .live
        .arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.active && row.model == FIREFLY_MODEL && row.action == FIREFLY_STAGE_ACTION)
        .expect("actual Cave guard begins in action159");
    let slot = source.source_entity_index;
    // Stage the direct life write produced by fatal movement; the normal
    // scheduler must consume it even though no fresh damage mailbox exists.
    source.life = -1;
    source.word_0x26 = 7;
    source.word_0x24 = 7;
    let original = session
        .source_arena()
        .handle(slot)
        .expect("original Cave Firefly generation");
    session.step_outer_turn(crate::PlayerCommand::default(), 0);
    let source = session
        .world_objects()
        .authored_class5()
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (source.action, source.word_0x26, source.word_0x24),
        (156, 0, 0)
    );
    session.step_outer_turn(crate::PlayerCommand::default(), 0);
    assert_eq!(
        session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .action,
        157
    );
    for _ in 0..8 {
        session.step_outer_turn(crate::PlayerCommand::default(), 0);
        if session
            .world_objects()
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .is_some_and(|row| !row.drawing_enabled)
        {
            break;
        }
    }
    assert!(
        session
            .world_objects()
            .authored_class5()
            .iter()
            .any(|row| row.source_entity_index == slot && !row.drawing_enabled)
    );
    let arena = session.source_arena();
    assert!(
        arena
            .effects
            .death_burst_origins()
            .iter()
            .any(|(&burst, &(generation, parent))| {
                parent == slot
                    && arena
                        .handle(burst)
                        .is_some_and(|handle| handle.generation == generation)
                    && (
                        arena.entities[usize::from(burst)].class,
                        arena.entities[usize::from(burst)].model,
                    ) == (10, 1)
            }),
        "the actual source10/1 birth retains its parent and generation"
    );
    session.step_outer_turn(crate::PlayerCommand::default(), 0);
    assert!(
        !session
            .world_objects()
            .authored_class5()
            .iter()
            .any(|row| row.source_entity_index == slot && row.active)
    );
    let arena = session.source_arena();
    let current = arena.handle(slot);
    let linked = arena.objects.map_chains.is_linked(slot);
    assert!(
        arena.resolve(original).is_none(),
        "original Firefly generation was not reclaimed: original={original:?} current={current:?} linked={linked}"
    );
    if let Some(current) = current {
        let carrier = arena
            .resolve(current)
            .expect("current handle resolves to its current carrier");
        let view = crate::native_world::source_target::read(arena, Default::default(), slot)
            .expect("current source address is readable")
            .expect("current source address exists");
        assert_ne!(
            current.generation, original.generation,
            "a current occupant cannot retain the original Firefly generation"
        );
        if linked {
            assert!(
                arena
                    .objects
                    .map_chains
                    .entity_chain((view.position.x >> 8) as u8, (view.position.y >> 8) as u8,)
                    .contains(&slot),
                "current linked occupant must belong to its actual position tile: {current:?} {carrier:?} {view:?}"
            );
        }
        eprintln!(
            "Cave Firefly reclaim: original={original:?} current={current:?} carrier={carrier:?} linked={linked} current_class_model=({},{})",
            view.class, view.model
        );
    } else {
        assert!(
            !linked,
            "an empty source address cannot retain the Firefly's map link: {original:?}"
        );
    }
}

#[test]
fn cave_imported_kind_two_firefly_adopts_guards_attacks_and_rebinds() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level4");
    let campaign = CampaignSession::open(package, CampaignSelection::ordinary(4).unwrap())
        .expect("actual Cave campaign package");
    let session = campaign.simulation();
    let live = &session.session.state.live;
    let feature = *live
        .mission
        .authored_features()
        .iter()
        .find(|feature| feature.index == 683)
        .expect("authored group0 Firefly row683");
    let binding = live
        .mission
        .authored_stage_variable_for(
            feature,
            live.core.runtime.active_stage_variable_count(),
        )
        .unwrap();
    assert_eq!(
        (binding.index, binding.kind),
        (1, 2),
        "first subtype match wins"
    );
    assert_eq!(
        campaign.inspection().presentation().entity_parameters[88][32],
        1
    );
    // The owner reset already constructed and stepped these roots. Its
    // source slots are authoritative; authored placement683 is not a
    // runtime origin field and must not be guessed from moved positions.
    let imported = campaign
        .inspection()
        .entities()
        .iter()
        .filter(|row| row.active && row.class == 5 && row.model == FIREFLY_MODEL)
        .collect::<Vec<_>>();
    assert_eq!(imported.len(), 34);
    assert_eq!(session.world_objects().authored_fireflies.len(), imported.len());
    // Exercise the same imported actor and real player through the two
    // source actor-route modes; mode 3 attacks, while 5 only follows.
    let controlled_slot = imported[0].index;
    let player = session.state.entity_index;
    let player_position = session.state.position;
    let context = crate::native_world::source_target::Context {
        player: Some((player, player_position, live.player_life)),
        ..Default::default()
    };
    for (phase, admitted) in [(0_u16, true), (3, false)] {
        let mut arena = session.source_arena().clone();
        let mut route_runtime = live.core.runtime.clone();
        route_runtime.stage_variables[1].kind = 6;
        route_runtime.stage_variables[1].flags = 0x20;
        route_runtime.stage_variables[1].word_2 = phase << 8;
        route_runtime.stage_variables[1].relation = RuntimeRelation::AxisScalar(7);
        bind_authored_stage_in_arena(&mut arena, &mut route_runtime, controlled_slot, 1).unwrap();
        let state = arena
            .objects
            .authored_fireflies
            .iter()
            .find(|state| state.source_entity_index == controlled_slot)
            .unwrap();
        let source = arena
            .objects
            .authored_class5
            .iter()
            .find(|source| source.source_entity_index == controlled_slot)
            .unwrap();
        assert_eq!(
            (
                state.stage_var1,
                state.stage_var2,
                state.stage_relation,
                source.action
            ),
            if admitted {
                (1, 6, 7, FIREFLY_STAGE_ACTION)
            } else {
                (0, 0, 0, FIREFLY_ROAM_ACTION)
            }
        );
        assert_eq!(
            route_runtime.stage_variables[1].word_2 >> 8,
            phase + 1,
            "source counter advances even when thinning rejects the already allocated actor"
        );
    }
    for mode in [3_u8, 5] {
        let mut arena = session.source_arena().clone();
        let mut route_runtime = live.core.runtime.clone();
        let mut world = live.terrain.clone();
        route_runtime.stage_variables[1].kind = mode as i8;
        route_runtime.stage_variables[1].flags = 0;
        route_runtime.stage_variables[1].relation = RuntimeRelation::LiveEntity(player);
        let position = Position {
            x: player_position.x.wrapping_add(1024),
            ..player_position
        };
        let source = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|source| source.source_entity_index == controlled_slot)
            .unwrap();
        source.position = position;
        source.actual_speed = 0;
        source.action = FIREFLY_STAGE_ACTION;
        source.source_byte_3e = 8;
        let state = arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == controlled_slot)
            .unwrap();
        state.stage_var1 = 1;
        state.stage_var2 = mode;
        state.stage_relation = 0;
        crate::world::effects::sync_position(
            &mut arena,
            &mut world,
            controlled_slot,
            position,
            true,
            false,
        )
        .unwrap();
        let mut models: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
        models[usize::from(FIREFLY_MODEL)].push(controlled_slot);
        prepare_stage_pass_in_arena(
            &mut arena,
            &mut route_runtime,
            &models[usize::from(FIREFLY_MODEL)],
            context,
        )
        .unwrap();
        assert!(
            step_actor_stage_in_arena(
                &mut arena,
                &route_runtime,
                &mut world,
                controlled_slot,
                &models,
                context
            )
            .unwrap()
        );
        let source = arena
            .objects
            .authored_class5
            .iter()
            .find(|source| source.source_entity_index == controlled_slot)
            .unwrap();
        assert_eq!(
            source.action,
            if mode == 3 {
                FIREFLY_ATTACK_ACTION
            } else {
                FIREFLY_STAGE_ACTION
            }
        );
        if mode == 3 {
            assert_eq!(source.word_0x96_150, player);
        }
    }
    for phase in [8_u8, 9] {
        let mut arena = session.source_arena().clone();
        let mut route_runtime = live.core.runtime.clone();
        let mut world = live.terrain.clone();
        route_runtime.stage_variables[1].kind = 3;
        route_runtime.stage_variables[1].flags = 0;
        route_runtime.stage_variables[1].relation = RuntimeRelation::LiveEntity(player);
        let position = Position {
            x: player_position.x.wrapping_add(1024),
            ..player_position
        };
        let source = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|source| source.source_entity_index == controlled_slot)
            .unwrap();
        source.position = position;
        source.action = FIREFLY_STAGE_ACTION;
        source.source_byte_3e = phase;
        let state = arena
            .objects
            .authored_fireflies
            .iter_mut()
            .find(|state| state.source_entity_index == controlled_slot)
            .unwrap();
        state.stage_var1 = 1;
        state.stage_var2 = 3;
        crate::world::effects::sync_position(
            &mut arena,
            &mut world,
            controlled_slot,
            position,
            true,
            false,
        )
        .unwrap();
        let peer = imported[1].index;
        assert!(
            arena
                .objects
                .submit_authored_firefly_damage(controlled_slot, 1, peer)
        );
        let hit = step_lifecycle_in_arena(
            &mut arena,
            &mut world,
            &session.session.definition.presentation.particles,
            controlled_slot,
            &[],
        )
        .unwrap();
        assert_eq!(hit.post_stage_scan, Some(3));
        finish_stage_hit_in_arena(
            &mut arena,
            &route_runtime,
            controlled_slot,
            hit.post_stage_scan.unwrap(),
            &[],
            context,
        )
        .unwrap();
        let source = arena
            .objects
            .authored_class5
            .iter()
            .find(|source| source.source_entity_index == controlled_slot)
            .unwrap();
        assert_eq!(
            source.action,
            if phase == 8 {
                FIREFLY_ATTACK_ACTION
            } else {
                FIREFLY_STAGE_ACTION
            },
            "same-family hit preserves the cadence-gated outer actor scan"
        );
        if phase == 8 {
            assert_eq!(source.word_0x96_150, player);
        }
    }
    let mut timer_arena = session.source_arena().clone();
    let mut timer_runtime = live.core.runtime.clone();
    timer_runtime.stage_variables[1].kind = 6;
    timer_runtime.stage_variables[1].flags = 0;
    timer_runtime.stage_variables[1].word_2 = 0;
    timer_runtime.stage_variables[1].relation = RuntimeRelation::AxisScalar(1);
    timer_arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|source| source.source_entity_index == controlled_slot)
        .unwrap()
        .action = FIREFLY_STAGE_ACTION;
    let state = timer_arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == controlled_slot)
        .unwrap();
    state.stage_var1 = 1;
    state.stage_var2 = 6;
    state.stage_relation = 1;
    prepare_stage_pass_in_arena(
        &mut timer_arena,
        &mut timer_runtime,
        &[controlled_slot],
        context,
    )
    .unwrap();
    let state = timer_arena
        .objects
        .authored_fireflies
        .iter()
        .find(|state| state.source_entity_index == controlled_slot)
        .unwrap();
    assert_eq!(
        (state.stage_var1, state.stage_var2, state.stage_relation),
        (0, 0, 0)
    );
    assert_eq!(
        timer_arena
            .objects
            .authored_class5
            .iter()
            .find(|source| source.source_entity_index == controlled_slot)
            .unwrap()
            .action,
        FIREFLY_ROAM_ACTION
    );
    for raw in &imported {
        let source = session
            .world_objects()
            .authored_class5
            .iter()
            .find(|source| source.active && source.source_entity_index == raw.index)
            .expect("every imported Firefly has a live typed owner at its original slot");
        assert_eq!(source.authored_index, IMPORTED_FIREFLY_AUTHORED_INDEX);
        assert_eq!(
            (source.position, source.entity_rng, source.life, source.mana),
            (raw.position, raw.entity_rng, raw.life, raw.mana)
        );
        assert_eq!(
            (source.action, source.source_byte_3e, source.actual_speed),
            (raw.action, raw.phase, raw.actual_speed)
        );
        let state = session
            .world_objects()
            .authored_fireflies
            .iter()
            .find(|state| state.source_entity_index == raw.index)
            .unwrap();
        assert_eq!(
            (state.stage_var1, state.stage_var2),
            (raw.record[76], raw.record[77])
        );
        assert_eq!(
            (state.control_flags, state.linked_entity_index),
            (raw.control_flags, raw.word_32())
        );
        let retained = &session.source_arena().entities[usize::from(raw.index)];
        assert!(
            !retained.active,
            "raw carrier cannot dispatch alongside its typed owner"
        );
        let mut expected_record = raw.record_bytes().to_vec();
        expected_record[2] = 0;
        assert_eq!(retained.record_bytes(), expected_record);
        let identity = session
            .source_arena()
            .creature_runtime_identity(
                raw.index,
                session.session.definition.initial_creature_bindings(),
                session.session.definition.authored_creature_bindings(),
            )
            .unwrap();
        assert_eq!(
            identity.kind,
            crate::level_definition::CreatureKind::Firefly
        );
        assert_eq!(
            identity.origin,
            crate::campaign::source_arena::CreatureRootOrigin::InitialPackage
        );
    }
    assert_eq!(
        session.runtime().stage_variables[1],
        campaign.inspection().runtime().stage_variables[1],
        "adoption cannot replay the source binding counter"
    );
    let mut adopted = session.source_arena().clone();
    let before = adopted.clone();
    adopt_imported_fireflies(&mut adopted, session.runtime()).unwrap();
    assert_eq!(
        adopted, before,
        "adoption is idempotent, without new slots or RNG"
    );
    let mut dispatched = campaign.clone();
    dispatched.step(crate::PlayerCommand::default(), 0);
    assert!(
        dispatched
            .events()
            .iter()
            .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
        "{:?}",
        dispatched.events()
    );
    assert!(
        dispatched.events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                source_slot: 132,
                kind: ArenaObjectKind::AuthoredClass5,
                ..
            }
        )),
        "ordinary scheduler dispatches the imported semantic Firefly owner"
    );
    let mut economy = session.world_objects().clone();
    let mut runtime = session.runtime().clone();
    let source_index = economy
        .authored_class5
        .iter()
        .position(|source| source.active && source.source_entity_index == 132)
        .expect("ordinary open must adopt actual reset source132");
    let slot = economy.authored_class5[source_index].source_entity_index;
    let state_index = economy
        .authored_fireflies
        .iter()
        .position(|state| state.source_entity_index == slot)
        .unwrap();
    let point = economy.authored_fireflies[state_index].stage_target;
    assert_eq!((point.x, point.y), (25088, 47872));
    assert_eq!(economy.authored_fireflies[state_index].stage_var2, 2);
    let initial_word = runtime.stage_variables[1].word_2;
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    assert_eq!(runtime.stage_variables[1].word_2, initial_word);
    assert_eq!(
        economy.authored_class5[source_index].action,
        FIREFLY_STAGE_ACTION
    );

    // Inside the guard box: sub_1E1C0's one-draw, sixteen-phase wander,
    // with no kind-1 arrival transition. This is a leaf diagnostic, not
    // an earned Cave entry or a mission-playthrough receipt.
    let terrain = session.canonical_terrain();
    let source = &mut economy.authored_class5[source_index];
    source.position = Position {
        z: terrain.ground_height(point),
        ..point
    };
    source.actual_speed = 0;
    source.roll = 77;
    source.yaw = 77;
    source.source_byte_3e = 16;
    source.entity_rng = 1234;
    let mut point_arena = session.source_arena().clone();
    point_arena.objects = economy;
    assert!(
        step_stage_in_arena(
            &mut point_arena,
            terrain,
            slot,
            &[],
            &[],
            Default::default()
        )
        .unwrap()
    );
    economy = point_arena.objects;
    assert!(!economy.authored_fireflies[state_index].movement_blocked);
    let rng = next_rng16(1234);
    assert_eq!(economy.authored_class5[source_index].entity_rng, rng);
    assert_eq!(
        economy.authored_class5[source_index].roll,
        (77 + i16::try_from(rng % 113 + 142).unwrap()) & 0x7ff
    );
    assert_eq!(economy.authored_fireflies[state_index].stage_var2, 2);

    // Outside the guard box, retain sub_1DDA0's point steering instead.
    let source = &mut economy.authored_class5[source_index];
    source.position.x = point.x + 4096;
    source.position.z = terrain.ground_height(source.position);
    source.source_byte_3e = 8;
    source.entity_rng = 1234;
    source.roll = 77;
    let mut point_arena = session.source_arena().clone();
    point_arena.objects = economy;
    assert!(
        step_stage_in_arena(
            &mut point_arena,
            terrain,
            slot,
            &[],
            &[],
            Default::default()
        )
        .unwrap()
    );
    economy = point_arena.objects;
    let source = economy.authored_class5[source_index];
    assert_eq!(source.entity_rng, 1234);
    if !economy.authored_fireflies[state_index].movement_blocked {
        assert_eq!(
            source.roll,
            i16::try_from(crate::heading_for_positions(source.position, point)).unwrap()
        );
    }

    let target = GoatPlayerTarget {
        entity_index: session.state.entity_index,
        position: Position {
            x: point.x + 1000,
            ..point
        },
        control_flags: 0,
    };
    let source = &mut economy.authored_class5[source_index];
    source.position = Position {
        z: terrain.ground_height(point),
        ..point
    };
    source.source_byte_3e = 35;
    source.source_byte_39 = 1;
    source.byte_0x46_70 = 9;
    source.roll = i16::try_from(crate::heading_for_positions(
        source.position,
        target.position,
    ))
    .unwrap();
    source.yaw = source.roll;
    let mut point_arena = session.source_arena().clone();
    point_arena.objects = economy;
    point_arena.entities[usize::from(target.entity_index)].set_position(target.position);
    let hidden = point_arena
        .entities
        .iter()
        .find(|row| {
            row.index != 0
                && !row.active
                && point_arena
                    .objects
                    .live_arena_cursor_row(row.index)
                    .is_none()
        })
        .expect("configured hidden candidate has an unused current address")
        .index;
    let row = &mut point_arena.entities[usize::from(hidden)];
    row.class = 3;
    row.model = 0;
    row.active = true;
    row.set_position(target.position);
    row.set_control_flags(0x20);
    assert!(
        step_stage_in_arena(
            &mut point_arena,
            terrain,
            slot,
            &[],
            &[hidden, target.entity_index],
            Default::default()
        )
        .unwrap()
    );
    economy = point_arena.objects;
    let source = economy.authored_class5[source_index];
    assert_eq!(
        (source.action, source.word_0x96_150, source.byte_0x46_70),
        (FIREFLY_ATTACK_ACTION, target.entity_index, 0)
    );
    assert_eq!(economy.authored_fireflies[state_index].stage_var2, 10);
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    assert_eq!(
        runtime.stage_variables[1].word_2, initial_word,
        "active attack is not rebound"
    );

    // The ordinary attack's return to roam admits sub_12500's same-stage
    // rebind, even though this guard row has a zero next link.
    economy.authored_class5[source_index].action = FIREFLY_ROAM_ACTION;
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    assert_eq!(
        economy.authored_class5[source_index].action,
        FIREFLY_STAGE_ACTION
    );
    let state = economy.authored_fireflies[state_index];
    assert_eq!(
        (state.stage_var1, state.stage_var2, state.stage_target),
        (1, 2, point)
    );
    assert_eq!(runtime.stage_variables[1].word_2 as u8, 0);
    assert_eq!(
        (runtime.stage_variables[1].word_2 >> 8) as u8,
        ((initial_word >> 8) as u8).wrapping_add(1)
    );
    let offset = 392 + 12 + 2;
    assert_eq!(
        runtime.bytes()[offset..offset + 2],
        runtime.stage_variables[1].word_2.to_le_bytes()
    );

    let peer = economy
        .authored_class5
        .iter()
        .find(|peer| peer.active && peer.model == FIREFLY_MODEL && peer.source_entity_index != slot)
        .expect("other source-authored Cave Firefly")
        .source_entity_index;
    let position = economy.authored_class5[source_index].position;
    assert!(economy.submit_authored_firefly_damage(slot, 1, peer));
    assert!(
        economy
            .step_authored_firefly_lifecycle_slot(slot, &[], terrain, None)
            .unwrap()
            .handled
    );
    assert_eq!(
        economy.authored_class5[source_index].action,
        FIREFLY_STAGE_ACTION
    );
    assert_eq!(economy.authored_fireflies[state_index].stage_var2, 2);
    assert_eq!(
        economy.authored_class5[source_index].position, position,
        "mailbox visit does not move"
    );
    // A same-family hit still admits the cadence-gated source player
    // scan. It selects the player, rather than retaliating at its peer.
    assert!(economy.submit_authored_firefly_damage(slot, 1, peer));
    let mut hit_arena = session.source_arena().clone();
    hit_arena.objects = economy;
    hit_arena.entities[usize::from(target.entity_index)].set_position(target.position);
    hit_arena.entities[usize::from(target.entity_index)].set_control_flags(target.control_flags);
    let mut hit_terrain = terrain.clone();
    let hit = step_lifecycle_in_arena(
        &mut hit_arena,
        &mut hit_terrain,
        &session.session.definition.presentation.particles,
        slot,
        &[],
    )
    .unwrap();
    assert!(hit.handled);
    assert_eq!(hit.post_stage_scan, Some(2));
    finish_stage_hit_in_arena(
        &mut hit_arena,
        &runtime,
        slot,
        2,
        &[target.entity_index],
        Default::default(),
    )
    .unwrap();
    economy = hit_arena.objects;
    assert_eq!(
        economy.authored_class5[source_index].word_0x96_150,
        target.entity_index
    );
    assert_eq!(
        economy.authored_class5[source_index].action,
        FIREFLY_ATTACK_ACTION
    );
    assert_eq!(economy.authored_fireflies[state_index].stage_var2, 10);
    assert_eq!(economy.authored_class5[source_index].position, position);
}

#[test]
fn level_one_firefly_patrol_follows_owner_cycle_and_updates_raw_binding_counters() {
    let (mut economy, mut runtime, slot) = level_one_patrol();
    let source_index = economy
        .authored_class5
        .iter()
        .position(|source| source.source_entity_index == slot)
        .unwrap();
    let state_index = economy
        .authored_fireflies
        .iter()
        .position(|state| state.source_entity_index == slot)
        .unwrap();

    let first = patrol_point(&runtime, 8);
    economy.authored_class5[source_index].position.x = first.x.wrapping_add(2_049);
    let before = runtime.clone();
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    assert_eq!(runtime, before, "outside the inclusive arrival box");
    assert_eq!(economy.authored_fireflies[state_index].stage_var1, 8);

    for (current, next) in [(8, 9), (9, 10), (10, 8), (8, 9)] {
        assert_eq!(
            runtime.stage_variables[usize::from(current)].word_2 as u8,
            next
        );
        let point = patrol_point(&runtime, current);
        economy.authored_class5[source_index].position = Position {
            x: point.x.wrapping_add(2_048),
            y: point.y.wrapping_sub(2_048),
            z: 0,
        };
        let rng = economy.authored_class5[source_index].entity_rng;
        let old_word = runtime.stage_variables[usize::from(next)].word_2;
        let mut expected = runtime.stage_variables.clone();
        expected[usize::from(next)].word_2 =
            (old_word & 0xff) | (u16::from(((old_word >> 8) as u8).wrapping_add(1)) << 8);
        economy
            .advance_authored_firefly_stage_rows(&mut runtime)
            .unwrap();

        let state = economy.authored_fireflies[state_index];
        assert_eq!((state.stage_var1, state.stage_var2), (next, 1));
        assert_eq!(state.stage_target, patrol_point(&runtime, next));
        assert_eq!(
            economy.authored_class5[source_index].action,
            FIREFLY_STAGE_ACTION
        );
        assert_eq!(economy.authored_class5[source_index].entity_rng, rng);
        assert_eq!(runtime.stage_variables, expected);
        let offset = 392 + usize::from(next) * 12 + 2;
        assert_eq!(
            runtime.bytes()[offset..offset + 2],
            expected[usize::from(next)].word_2.to_le_bytes()
        );
    }

    // sub_12500 skips death actions even when their stage bytes survive.
    for action in [FIREFLY_PRE_KILL_ACTION, FIREFLY_KILL_ACTION] {
        economy.authored_class5[source_index].action = action;
        economy.authored_class5[source_index].position = patrol_point(&runtime, 9);
        let state = economy.authored_fireflies[state_index];
        let before = runtime.clone();
        economy
            .advance_authored_firefly_stage_rows(&mut runtime)
            .unwrap();
        assert_eq!(economy.authored_fireflies[state_index], state);
        assert_eq!(runtime, before);
        assert_eq!(economy.authored_class5[source_index].action, action);
    }
}

#[test]
fn firefly_patrol_binding_thins_after_counter_increment_and_zero_link_roams() {
    let (economy, runtime, slot) = level_one_patrol();
    let source_index = economy
        .authored_class5
        .iter()
        .position(|source| source.source_entity_index == slot)
        .unwrap();
    let state_index = economy
        .authored_fireflies
        .iter()
        .position(|state| state.source_entity_index == slot)
        .unwrap();
    for flags in [0, 0x20, 0x40, 0x60] {
        for counter in [0_u8, 1, 2, 3, 255] {
            let mut economy = economy.clone();
            let mut runtime = runtime.clone();
            economy.authored_class5[source_index].position = patrol_point(&runtime, 8);
            // Source sub_12500 also processes a retained patrol binding
            // during ordinary attack actions, before action dispatch.
            economy.authored_class5[source_index].action = FIREFLY_ATTACK_ACTION;
            runtime.stage_variables[9].flags = flags as i8;
            runtime.stage_variables[9].word_2 =
                (runtime.stage_variables[9].word_2 & 0xff) | (u16::from(counter) << 8);
            let offset = 392 + 9 * 12;
            runtime.bytes[offset + 1] = flags;
            let word = runtime.stage_variables[9].word_2;
            runtime.bytes[offset + 2..offset + 4].copy_from_slice(&word.to_le_bytes());
            economy
                .advance_authored_firefly_stage_rows(&mut runtime)
                .unwrap();

            let rejected = match flags {
                0x20 => counter & 3 == 3,
                0x40 => counter & 1 != 0,
                0x60 => counter & 3 != 0,
                _ => false,
            };
            let state = economy.authored_fireflies[state_index];
            assert_eq!(
                (
                    state.stage_var1,
                    state.stage_var2,
                    economy.authored_class5[source_index].action
                ),
                if rejected {
                    (0, 0, FIREFLY_ROAM_ACTION)
                } else {
                    (9, 1, FIREFLY_STAGE_ACTION)
                },
                "flags={flags:#x}, counter={counter}"
            );
            assert_eq!(
                (runtime.stage_variables[9].word_2 >> 8) as u8,
                counter.wrapping_add(1)
            );
            assert_eq!(runtime.bytes[offset + 3], counter.wrapping_add(1));
            assert_eq!(runtime.stage_variables[9].word_2 as u8, 10);
        }
    }

    let mut economy = economy;
    let mut runtime = runtime;
    economy.authored_class5[source_index].position = patrol_point(&runtime, 8);
    runtime.stage_variables[8].word_2 &= 0xff00;
    let word = runtime.stage_variables[8].word_2;
    runtime.bytes[392 + 8 * 12 + 2..392 + 8 * 12 + 4].copy_from_slice(&word.to_le_bytes());
    let before = runtime.clone();
    economy
        .advance_authored_firefly_stage_rows(&mut runtime)
        .unwrap();
    assert_eq!(runtime, before, "zero next link binds no destination");
    let state = economy.authored_fireflies[state_index];
    assert_eq!((state.stage_var1, state.stage_var2), (0, 0));
    assert_eq!(
        economy.authored_class5[source_index].action,
        FIREFLY_ROAM_ACTION
    );
}
