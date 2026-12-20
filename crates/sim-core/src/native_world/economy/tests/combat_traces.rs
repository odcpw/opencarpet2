//! Controlled combat observations. Coordinates and angles are simulation units.
//! The projectile fixture fixes the launch pose and one eligible stationary target.
//! Test the actual update, then check the first overlap separately from the impact effect.

use super::*;
use crate::combat::{
    actors::{DamageMailboxMut, DamageWriter},
    collision::source_entities_overlap,
};
use crate::native_world::economy::fireball::FireballProjectileLaunchPayload;
use crate::spell_activation::{
    SHIELD_INVULNERABLE_STATUS_BIT, SHIELD_MANA_STATUS_BIT, ShieldState,
};

type Pose = (u16, u16, i16, i16, i16);

fn check_shot(model: u8, z: i16, pitch: i16, expected: &[Pose]) {
    let mut session = level_two_possession_lifecycle_session();
    let mut terrain = session.terrain.clone();
    terrain.planes.ground_heights.fill(0);
    let mut entities = session.entities()[..3].to_vec();
    let target = Position {
        x: 16512,
        y: 14080,
        z,
    };
    entities[2].position = target;
    entities[2].model = model;
    entities[2].record[86..88].copy_from_slice(&160_i16.to_le_bytes());
    let candidates = [FireballGuidanceTarget {
        source_slot: 2,
        source_id: 2,
        class: 5,
        model,
        stage_mode: 0,
        parent_entity_index: 0,
        top_position: Position {
            z: z + 160,
            ..target
        },
    }];
    let mut world = session.fixture_world_objects_mut();
    let slot = world.allocate_slot().unwrap();
    let payload = FireballProjectileLaunchPayload {
        origin: FireballProjectileOrigin::PlayerSpell,
        position: Position {
            x: 16384,
            y: 16384,
            z: 2048,
        },
        yaw: 0,
        pitch,
        axis_position: target,
        source_id_entity_index: 1,
        holder_entity_index: 4,
        source_subspell_index: 0,
        source_mana: 50,
        source_dword_0x10: 0,
        target_source_entity_index: 0,
        target_class: 0,
        target_model: 0,
    };
    world
        .initialize_fireball_projectile(slot, payload, 0)
        .unwrap();
    for (i, pose) in expected.iter().enumerate() {
        let update = world
            .evaluate_fireball(slot, &terrain, &entities, None, i == 0, Some(&candidates))
            .unwrap();
        update.apply(&mut world);
        let shot = world
            .fireball_projectiles
            .iter()
            .find(|p| p.source_entity_index == slot)
            .unwrap();
        let p = shot.position;
        assert_eq!(
            shot.target_source_entity_index,
            2,
            "target on tick {}",
            i + 1
        );
        assert_eq!(shot.actual_speed, 384);
        assert_eq!(
            (p.x, p.y, p.z, shot.yaw, shot.pitch),
            *pose,
            "pose on tick {}",
            i + 1
        );
        let shape = shot.collision_shape();
        let contact = source_entities_overlap(
            p,
            shape.half_width,
            shape.vertical_offset,
            shape.half_height,
            target,
            140,
            160,
            160,
        );
        assert_eq!(
            contact,
            i + 1 == expected.len(),
            "contact on tick {}",
            i + 1
        );
    }
}

#[test]
fn upward_dragon_shot() {
    check_shot(
        0,
        3936,
        1820,
        &[
            (16398, 16098, 2303, 17, 1812),
            (16412, 15812, 2558, 17, 1812),
            (16426, 15526, 2813, 17, 1812),
            (16442, 15239, 3067, 19, 1813),
            (16458, 14952, 3321, 19, 1813),
            (16474, 14666, 3576, 19, 1812),
            (16491, 14379, 3830, 20, 1813),
            (16509, 14093, 4085, 21, 1812),
        ],
    );
}

#[test]
fn downward_archer_shot() {
    check_shot(
        4,
        128,
        190,
        &[
            (16399, 16080, 1816, 17, 212),
            (16414, 15776, 1584, 17, 212),
            (16429, 15472, 1352, 17, 212),
            (16446, 15168, 1120, 19, 212),
            (16463, 14864, 888, 19, 212),
            (16481, 14560, 656, 20, 212),
            (16499, 14256, 424, 20, 212),
        ],
    );
}

#[test]
fn castle_hits_low_ceiling() {
    use crate::{
        combat::area::Shape,
        spells::castle::{CastleFlight, terrain_contact},
    };
    let mut shot = CastleFlight {
        position: Position {
            x: 16384,
            y: 16384,
            z: 2048,
        },
        yaw: 0,
        pitch: 1840,
        speed: 276,
        minimum_speed: 256,
    };
    shot.advance(Position {
        x: 16384,
        y: 12288,
        z: 0,
    });
    let shape = Shape {
        half_height: 50,
        half_width: 48,
        half_depth: 48,
        vertical_offset: 50,
    };
    assert_eq!((shot.yaw, shot.pitch, shot.speed), (0, 1862, 274));
    let p = shot.position;
    assert_eq!(
        (p.x, p.y, terrain_contact(p, 0, Some(2176), shape)),
        (16384, 16154, Some(2126))
    );
}

#[test]
fn two_impacts_before_player_visit() {
    for (status, life, mana, after) in [
        (0, 9571, 1000, 0),
        (SHIELD_MANA_STATUS_BIT, 9893, 893, 0),
        (
            SHIELD_INVULNERABLE_STATUS_BIT,
            10000,
            1000,
            SHIELD_MANA_STATUS_BIT,
        ),
    ] {
        let (mut damage, mut attacker) = (0, 0);
        let mut pending = DamageMailboxMut::new(&mut damage, &mut attacker);
        pending.submit(251, 2, DamageWriter::Ordinary);
        pending.submit(178, 3, DamageWriter::Ordinary);
        assert_eq!((damage, attacker), (429, 3));
        let mut shield = ShieldState::new(0, 4, 1, 1000, 10000).unwrap();
        shield.parent_status_flags = status;
        shield.absorb_damage(damage);
        assert_eq!(
            (
                shield.parent_life,
                shield.parent_mana,
                shield.parent_status_flags
            ),
            (life, mana, after)
        );
    }
}

// Advance a moving actor before each projectile callback. Exercise the live
// map chain, target reader and impact constructor together. A geometric
// overlap on its own cannot tell us where the explosion will appear.
fn moving_shot(
    model: u8,
    pitch: i16,
    mut target: Position,
    motion: (i16, i16, i16),
    poses: &[Pose],
    hit: bool,
) {
    let session = level_two_possession_lifecycle_session();
    let mut terrain = session.canonical_terrain().clone();
    terrain.planes.ground_heights.fill(0);
    let mut arena = session.source_arena().clone();
    let owner = session.state.entity_index;
    let actor = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    let mut row = crate::world::terrain::cave_features::new_event(actor, 0, target);
    row.class = 5;
    row.model = model;
    row.source_id = actor;
    row.record[67..69].copy_from_slice(&[5, model]);
    row.record[61] = 1;
    row.set_life(1000);
    row.set_control_flags(8);
    row.record[86..88].copy_from_slice(&160_i16.to_le_bytes());
    row.set_source_overlap_half_extents(140, 140);
    row.record[92..94].copy_from_slice(&160_i16.to_le_bytes());
    arena.entities[usize::from(actor)] = row;
    let mut classes: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
    classes[usize::from(model)].push(actor);
    let slot = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .unwrap();
    arena
        .objects
        .initialize_fireball_projectile(
            slot,
            FireballProjectileLaunchPayload {
                origin: FireballProjectileOrigin::PlayerSpell,
                position: Position {
                    x: 16384,
                    y: 16384,
                    z: 2048,
                },
                yaw: 0,
                pitch,
                axis_position: target,
                source_id_entity_index: owner,
                holder_entity_index: 0,
                source_subspell_index: 250,
                source_mana: 20,
                source_dword_0x10: 0,
                target_source_entity_index: 0,
                target_class: 0,
                target_model: 0,
            },
            0,
        )
        .unwrap();
    for (i, &pose) in poses.iter().enumerate() {
        if i > 0 {
            target.x = target.x.wrapping_add_signed(motion.0);
            target.y = target.y.wrapping_add_signed(motion.1);
            target.z += motion.2;
        }
        arena.entities[usize::from(actor)].position = target;
        crate::world::effects::sync_position(&mut arena, &mut terrain, actor, target, true, true)
            .unwrap();
        let step = crate::native_world::effects::step_projectile(
            &mut arena,
            &mut terrain,
            &session.session.definition.presentation.particles,
            slot,
            Default::default(),
            &[],
            5120,
            Some((&[], &classes)),
        )
        .unwrap();
        let shot = arena
            .objects
            .fireball_projectiles
            .iter()
            .find(|p| p.source_entity_index == slot)
            .unwrap();
        let p = shot.position;
        let tick = i + 1;
        assert_eq!(
            shot.target_source_entity_index, actor,
            "target at tick {tick}"
        );
        assert_eq!(
            (p.x, p.y, p.z, shot.yaw, shot.pitch),
            pose,
            "pose at tick {tick}"
        );
        let impact = hit && tick == poses.len();
        assert_eq!(
            step.collision_target,
            impact.then_some(actor),
            "contact at tick {tick}"
        );
        assert_eq!(step.impact_slot.is_some(), impact);
        if let Some(id) = step.impact_slot {
            let effect = &arena.entities[usize::from(id)];
            assert_eq!(effect.position, p);
            assert_eq!((effect.class, effect.model, effect.life), (10, 0, 8));
            assert_eq!((effect.source_id, effect.subspell_index), (owner, 250));
        }
    }
}

#[test]
fn moving_dragon_outruns_guidance() {
    moving_shot(
        0,
        1820,
        Position {
            x: 16512,
            y: 14080,
            z: 3936,
        },
        (60, 12, -16),
        &[
            (16398, 16098, 2303, 17, 1812),
            (16417, 15811, 2557, 22, 1813),
            (16440, 15523, 2810, 27, 1814),
            (16468, 15235, 3061, 32, 1816),
            (16501, 14944, 3310, 37, 1819),
            (16539, 14650, 3553, 42, 1825),
            (16583, 14346, 3782, 47, 1840),
            (16634, 14028, 3990, 52, 1862),
            (16692, 13698, 4176, 57, 1884),
            (16757, 13357, 4339, 62, 1906),
            (16830, 13007, 4478, 67, 1928),
            (16910, 12650, 4592, 72, 1950),
            (16997, 12288, 4681, 77, 1972),
        ],
        false,
    );
}

#[test]
fn moving_archer_crosses_yaw_zero_and_takes_impact() {
    moving_shot(
        4,
        190,
        Position {
            x: 16512,
            y: 14080,
            z: 128,
        },
        (-45, -20, 24),
        &[
            (16399, 16080, 1816, 17, 212),
            (16410, 15773, 1588, 12, 208),
            (16416, 15463, 1365, 7, 203),
            (16417, 15149, 1146, 2, 198),
            (16414, 14830, 935, 2045, 190),
            (16405, 14504, 735, 2040, 179),
            (16391, 14166, 556, 2035, 159),
            (16197, 13940, 456, 2030, 137),
        ],
        true,
    );
}

#[test]
fn cast_cost_is_pending_once_even_when_allocation_fails() {
    for (mana, rate, full, expected) in [
        (100, 100, false, -100),
        (99, 100, false, 100),
        (100, -250, false, -350),
        (100, 100, true, -100),
    ] {
        let mut session = level_two_possession_lifecycle_session();
        session.select_campaign_entry_stage();
        let player = session.state.entity_index;
        let holder = session.shared_spells().local_player().enabled_spell_holders[0];
        {
            let mut spells = session.fixture_shared_spells_mut();
            let row = spells
                .dynamic_pickups
                .iter_mut()
                .find(|h| h.index == holder)
                .unwrap();
            assert_eq!((row.max_mana, row.activation_value), (100, 5));
            row.active_value = 5;
            row.record[50..52].copy_from_slice(&5_i16.to_le_bytes());
        }
        if full {
            session.arena.objects.slots.free_slots.clear();
            session.arena.finish_source_group();
        }
        for tick in 1..=5 {
            let before = if tick == 1 { rate } else { 100 };
            let parent = &mut session.arena.entities[usize::from(player)];
            parent.set_mana(mana);
            parent.set_mana_regen(before);
            let spawned = session.step_fireball_holder_source_slot(holder);
            assert_eq!(spawned.is_some(), tick == 1 && mana >= 100 && !full);
            let parent = &session.arena.entities[usize::from(player)];
            assert_eq!(parent.mana, mana);
            assert_eq!(
                parent.mana_regen,
                if tick == 1 {
                    expected
                } else if mana == 99 {
                    100
                } else {
                    0
                },
                "rate on visit {tick}"
            );
            assert_eq!(
                session.shared_spells().pickup(holder).unwrap().active_value,
                if mana == 99 { 0 } else { 5 - tick }
            );
        }
    }
}
