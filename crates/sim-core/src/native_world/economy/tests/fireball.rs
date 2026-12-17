use super::*;

#[test]
fn level_two_fireball_guidance_uses_source_dragon_list_and_collision_keeps_parts() {
    let mut session = level_two_possession_lifecycle_session();
    let terrain = session.terrain.clone();
    let mut position = Position {
        x: 80_u16 << 8,
        y: 80_u16 << 8,
        z: 0,
    };
    position.z = terrain.ground_height(position);
    let root = session
        .fixture_world_objects_mut()
        .allocate_authored_dragon(141, position, 4_000, &terrain)
        .expect("source arena admits one typed Dragon chain");
    let root_slot = root.source_entity_index;
    let part_slots = session
        .world_objects()
        .authored_dragon_parts()
        .iter()
        .filter(|part| part.entity_id == root_slot)
        .map(|part| part.source_entity_index)
        .collect::<Vec<_>>();
    assert_eq!(part_slots.len(), 16);
    let expected = std::iter::once(root_slot)
        .chain(part_slots.iter().copied())
        .collect::<BTreeSet<_>>();
    let imported = session.arena.entities.to_vec();
    let guidance_targets = session
        .world_objects()
        .fireball_guidance_targets(&imported)
        .unwrap();
    let collision_targets = session.world_objects().fireball_collision_targets(&imported);
    let guidance = guidance_targets
        .iter()
        .filter(|target| expected.contains(&target.source_slot))
        .map(|target| target.source_slot)
        .collect::<BTreeSet<_>>();
    let collision = collision_targets
        .iter()
        .filter(|target| expected.contains(&target.source_slot))
        .map(|target| target.source_slot)
        .collect::<BTreeSet<_>>();
    // Source's class-5 list excludes action232 body parts; collision still
    // follows every live map-linked part independently.
    assert_eq!(guidance, BTreeSet::from([root_slot]));
    assert_eq!(collision, expected);
    let root_render = session
        .world_objects()
        .authored_dragons()
        .iter()
        .find(|render| render.source_entity_index == root_slot)
        .copied()
        .unwrap();
    assert_eq!(
        guidance_targets
            .iter()
            .find(|target| target.source_slot == root_slot)
            .copied(),
        Some(FireballGuidanceTarget {
            source_slot: root_slot,
            source_id: root_slot,
            class: 5,
            model: root.model,
            stage_mode: root_render.stage_var2,
            parent_entity_index: root_render.parent_entity_index,
            top_position: Position {
                z: root.position.z.wrapping_add(root_render.render_yaw),
                ..root.position
            },
        })
    );
    assert_eq!(
        collision_targets
            .iter()
            .find(|target| target.source_slot == root_slot)
            .copied(),
        Some(FireballCollisionTarget {
            source_slot: root_slot,
            source_id: root_slot,
            class: 5,
            model: root.model,
            position: root.position,
            half_width: root_render.render_pitch,
            vertical_offset: root_render.render_yaw,
            half_height: root_render.render_fov,
        })
    );
    let first_part = session
        .world_objects()
        .authored_dragon_parts()
        .iter()
        .find(|part| part.source_entity_index == part_slots[0])
        .copied()
        .unwrap();
    assert_eq!(
        collision_targets
            .iter()
            .find(|target| target.source_slot == first_part.source_entity_index)
            .copied(),
        Some(FireballCollisionTarget {
            source_slot: first_part.source_entity_index,
            source_id: root_slot,
            class: 5,
            model: first_part.model,
            position: first_part.position,
            half_width: first_part.render_pitch,
            vertical_offset: first_part.render_yaw,
            half_height: first_part.render_fov,
        })
    );

    let inactive_part = part_slots[0];
    let unlinked_part = part_slots[1];
    let hidden_part = part_slots[2];
    {
        let mut economy = session.fixture_world_objects_mut();
        economy.authored_class5.iter_mut()
            .find(|row| row.source_entity_index == root_slot)
            .expect("Dragon root")
            .action = 180;
        economy
            .authored_dragon_parts
            .iter_mut()
            .find(|part| part.source_entity_index == inactive_part)
            .expect("first Dragon part")
            .active = false;
        economy
            .authored_dragon_parts
            .iter_mut()
            .find(|part| part.source_entity_index == hidden_part)
            .expect("third Dragon part")
            .drawing_enabled = false;
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: unlinked_part,
                active: false,
                x: position.x,
                y: position.y,
            })
            .expect("second Dragon part unlinks from the source map");
    }
    let guidance = session
        .world_objects()
        .fireball_guidance_targets(&imported)
        .unwrap()
        .into_iter()
        .map(|target| target.source_slot)
        .collect::<BTreeSet<_>>();
    let collision = session
        .world_objects()
        .fireball_collision_targets(&imported)
        .into_iter()
        .map(|target| target.source_slot)
        .collect::<BTreeSet<_>>();
    assert!(!guidance.contains(&inactive_part));
    assert!(!guidance.contains(&unlinked_part));
    assert!(!guidance.contains(&hidden_part));
    assert!(!guidance.contains(&root_slot), "action180 is excluded from the source model list");
    assert!(collision.contains(&root_slot), "the separate collision path still sees the root");
    assert!(!collision.contains(&inactive_part));
    assert!(!collision.contains(&unlinked_part));
    assert!(!collision.contains(&hidden_part));
}

#[test]
fn fireball_definition_speed_changes_launch_without_replacing_holder_payload() {
    use crate::native_world::economy::fireball::FireballProjectileLaunchPayload;

    let mut session = level_two_possession_lifecycle_session();
    let mut world = session.fixture_world_objects_mut();
    let payload = FireballProjectileLaunchPayload {
        origin: FireballProjectileOrigin::PlayerSpell,
        position: Position { x: 20_000, y: 20_000, z: 1_000 },
        yaw: 0,
        pitch: 0,
        axis_position: Position { x: 20_000, y: 18_000, z: 1_000 },
        source_id_entity_index: 1,
        holder_entity_index: 2,
        source_subspell_index: 713,
        source_mana: 19,
        source_dword_0x10: 0,
        target_source_entity_index: 0,
        target_class: 0,
        target_model: 0,
    };
    let original = crate::level_definition::FIREBALL_PROPERTIES;
    let mut modified = original;
    modified.projectile_speed = 224;
    modified.projectile_lifetime = 37;
    let first = world.allocate_slot().expect("original projectile slot");
    world.initialize_fireball_projectile_with_properties(first, payload, 0, 0, original)
        .expect("original projectile");
    let second = world.allocate_slot().expect("modified projectile slot");
    world.initialize_fireball_projectile_with_properties(second, payload, 0, 0, modified)
        .expect("modified projectile");
    let first = world.fireball_projectiles.iter().find(|row| row.source_entity_index == first).unwrap();
    let second = world.fireball_projectiles.iter().find(|row| row.source_entity_index == second).unwrap();
    assert_eq!((first.actual_speed, first.life), (original.projectile_speed, original.projectile_lifetime));
    assert_eq!((second.actual_speed, second.minimum_speed, second.life), (384, 224, 37));
    assert_eq!((first.payload, first.source_mana), (713, 19));
    assert_eq!((second.payload, second.source_mana), (713, 19));

    // The source applies its upper bound after the lower bound, even if a
    // caller supplies a constructor speed above that bound.
    modified.projectile_speed = 9_000;
    let fast = world.allocate_slot().expect("fast projectile slot");
    world.initialize_fireball_projectile_with_properties(fast, payload, 0, 0, modified)
        .expect("fast projectile");
    let fast = world.fireball_projectiles.iter().find(|row| row.source_entity_index == fast).unwrap();
    assert_eq!((fast.actual_speed, fast.minimum_speed), (0x2000, 9_000));
}
