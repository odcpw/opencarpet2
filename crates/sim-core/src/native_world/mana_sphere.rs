//! Construct a dropped mana sphere using the same release motion in either world adapter.
use super::{mana_sphere_vertical_velocity, next_rng16};
use crate::{FlightWorld, Position, world::mana::ManaSphere};

pub(crate) fn from_death(
    sphere_slot: u16,
    sphere_seed: u16,
    position: Position,
    source_yaw: i16,
    mana: i32,
    owner_entity_index: u16,
    terrain: &impl FlightWorld,
) -> ManaSphere {
    let sphere_rng = next_rng16(sphere_seed);
    let yaw = i16::try_from((i32::from(sphere_rng % 0x71) + i32::from(source_yaw) - 56) & 0x07ff)
        .expect("Level 2 mana sphere yaw fits 11 bits");
    let speed_rng = next_rng16(sphere_rng);
    let speed = i16::try_from(speed_rng % 0x30 + 16).expect("mana sphere speed fits i16");
    let mut velocity = Position::default();
    crate::move_entity(&mut velocity, yaw, 0, speed);
    let ground = terrain.ground_height(position);
    let height_above_ground = i32::from(position.z) - i32::from(ground);
    let vertical_velocity = mana_sphere_vertical_velocity(height_above_ground);
    ManaSphere {
        velocity_x: velocity.x.cast_signed(),
        velocity_y: velocity.y.cast_signed(),
        vertical_velocity,
        yaw,
        actual_speed: speed,
        ..ManaSphere::at_rest(sphere_slot, speed_rng, position, mana, owner_entity_index)
    }
}

/// Return the first live overlapping sphere in the source terrain-cell and chain order.
pub(crate) fn first_overlap(
    map_chains: &crate::renderable_map_chain::RenderableMapChains,
    source_slot: u16,
    sphere: ManaSphere,
    mut lookup: impl FnMut(u16) -> Option<ManaSphere>,
) -> Option<u16> {
    let tile_x = ((u32::from(sphere.position.x) + 128) >> 8) as u8;
    let tile_y = ((u32::from(sphere.position.y) + 128) >> 8) as u8;
    for (delta_x, delta_y) in super::MANA_SPHERE_SEARCH_OFFSETS {
        let search_x = tile_x.wrapping_add_signed(delta_x);
        let search_y = tile_y.wrapping_add_signed(delta_y);
        for candidate_slot in map_chains.entity_chain(search_x, search_y) {
            if candidate_slot == source_slot {
                continue;
            }
            let Some(candidate) = lookup(candidate_slot) else {
                continue;
            };
            if sphere.overlaps_source_axes(
                candidate.position,
                candidate.collision_pitch,
                candidate.collision_roll,
                candidate.collision_yaw,
                candidate.collision_fov,
            ) {
                return Some(candidate_slot);
            }
        }
    }
    None
}

/// sub_36D50 arbitrates through the current player relation, copying the semantic
/// owner with it. Retired rows and source map links are owned by the caller.
pub(crate) fn absorb(
    target: &mut ManaSphere,
    source: ManaSphere,
    (target_class, target_max_mana): (u8, i32),
    (source_class, source_max_mana): (u8, i32),
) {
    let target_relation = target.player_entity_index;
    let source_relation = source.player_entity_index;
    let source_wins = if target_relation == 0 {
        source_relation != 0
    } else if source_relation == 0 || target_relation == source_relation || source_class == 10 {
        false
    } else {
        target_class == 10 || source_max_mana >= target_max_mana
    };
    target.mana = target.mana.wrapping_add(source.mana);
    if source_wins {
        target.owner_entity_index = source.owner_entity_index;
        target.player_entity_index = source_relation;
        if target_relation == 0 {
            target.control_flags |= source.control_flags & 0x0020_0000;
        }
    }
}
