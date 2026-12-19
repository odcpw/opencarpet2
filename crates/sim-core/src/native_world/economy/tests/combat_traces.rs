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
