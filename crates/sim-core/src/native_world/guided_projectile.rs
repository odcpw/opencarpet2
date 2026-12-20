//! Shared MC2 guided-flyer construction and sub_65820 movement/impact.
//! SourceArena owns fixed addresses; the scheduler owns phase and reclaim.

use crate::{Position, renderable_map_chain::search::source_search_offsets};

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

#[cfg(feature = "mc2")]
pub(crate) mod boss;

#[cfg(feature = "mc2")]
use super::{EntitySnapshot, ParticleParameter, SessionTerrain, area_damage};
#[cfg(feature = "mc2")]
use crate::campaign::source_arena::SourceArena;
#[cfg(feature = "mc2")]
use crate::level_definition::{EffectKind, FieldKind, TilePosition};
#[cfg(feature = "mc2")]
use crate::{
    combat::projectile::projectile_guidance_angles,
    renderable_map_chain::search::source_map_search_slots,
};
#[cfg(feature = "mc2")]
use crate::spells::support::{ReboundProjectile, ReboundSpread, ReboundTarget, reflect_projectile};
#[cfg(feature = "mc2")]
use crate::{FlightWorld, SIN_16_16, angle_distance, move_entity, turn_toward};

pub(crate) fn centre(position: Position, model: u8, vertical_offset: i16) -> Position {
    Position {
        z: if model == 2 {
            position.z
        } else {
            position.z.wrapping_add(vertical_offset)
        },
        ..position
    }
}

/// sub_10780 consumes sub_10130 only while it returns 1. Its final call
/// supplies a coordinate but returns 2, so the last cell of the final search
/// class is not visited. A negative limit still starts with class zero.
pub(super) fn collision_search_offsets(pitch: i16) -> Vec<(i8, i8)> {
    let width = i32::from(pitch) + 255;
    // my_sign32 is -1 for negative inputs and zero otherwise.
    let limit = ((width + if width < 0 { 255 } else { 0 }) >> 8).max(0) as u8;
    let mut offsets = source_search_offsets(limit);
    offsets.pop();
    offsets
}

#[cfg(all(test, feature = "mc2"))]
mod tests {
    use super::*;

    #[test]
    fn retained_guidance_uses_live_possession_height_and_death_burst_origin() {
        let session = super::super::tests::level_two_campaign_session();
        let mut arena = session.source_arena().clone();
        let position = session.state.position;
        let player = session.state.entity_index;
        let flyer = arena.objects.spawn_possession_projectile(
            position, player, 116, 0, 0, 0, position,
        ).unwrap();
        let context = super::super::source_target::Context::default();
        assert_eq!(
            target_position(&arena, flyer, context).unwrap(),
            Position { z: position.z.wrapping_add(75), ..position }
        );
        let burst = arena.objects.spawn_death_burst_from_death(player, position).unwrap();
        assert_eq!(target_position(&arena, burst, context).unwrap(), position);
    }

    #[test]
    fn source_collision_search_excludes_final_cell_and_keeps_negative_limit_bounded() {
        let ordinary = collision_search_offsets(48);
        assert!(ordinary.contains(&(-1, 0)));
        assert!(!ordinary.contains(&(2, 2)));
        assert_eq!(ordinary.len(), 15);
        assert_eq!(collision_search_offsets(-512), vec![(0, 0), (1, 0), (0, 1)]);
    }

    #[test]
    fn accepted_mine_collision_without_holder_hides_flyer_without_capturing_zero() {
        let mut simulation = super::super::tests::level_two_campaign_session();
        let particles = simulation.session.definition.presentation.particles.clone();
        let live = &mut simulation.session.state.live;
        let owner = live.core.state.entity_index;
        let search_offsets = source_search_offsets(1);
        let tile = (0..65_536_u32)
            .map(|tile| Position {
                x: (((tile & 255) << 8) | 128) as u16,
                y: (((tile >> 8) << 8) | 128) as u16,
                z: 0,
            })
            .find(|position| {
                source_map_search_slots(&live.arena.map_chains, *position, &search_offsets)
                    .is_empty()
            })
            .expect("Level2 fixture has an empty collision cell");
        let position = Position {
            z: live.terrain.ground_height(tile),
            ..tile
        };
        let mine_slot = crate::world::fields::magic_mine::construct(
            &mut live.arena,
            &mut live.terrain,
            position,
            *particles
                .get(66)
                .expect("Level2 fixture retains Magic Mine particle66"),
        )
        .unwrap()
        .expect("Magic Mine source slot available");
        assert_ne!(owner, 0);
        assert_ne!(mine_slot, owner);
        {
            let mine = &mut live.arena.entities[usize::from(mine_slot)];
            mine.record[54..56].copy_from_slice(&owner.to_le_bytes());
            mine.record[88..90].copy_from_slice(&256_i16.to_le_bytes());
            mine.record[90..92].copy_from_slice(&256_i16.to_le_bytes());
            mine.record[92..94].copy_from_slice(&256_i16.to_le_bytes());
        }

        let flyer_slot = live
            .arena
            .allocate_source_slot_with_terrain(&mut live.terrain)
            .expect("guided flyer source slot available");
        let mut flyer = crate::world::terrain::cave_features::new_event(
            flyer_slot,
            live.arena.new_event_rng(flyer_slot),
            position,
        );
        flyer.class = 9;
        flyer.model = 3;
        flyer.record[67] = 9;
        flyer.record[68] = 3;
        flyer.set_source_action(3);
        flyer.source_id = owner;
        flyer.record[30..32].copy_from_slice(&owner.to_le_bytes());
        flyer.record[42..44].fill(0);
        flyer.record[69] = 10;
        flyer.record[70] = 78;
        flyer.record[88..90].copy_from_slice(&256_i16.to_le_bytes());
        flyer.record[90..92].copy_from_slice(&256_i16.to_le_bytes());
        flyer.record[92..94].copy_from_slice(&256_i16.to_le_bytes());
        flyer.set_actual_speed(0);
        flyer.record[136..138].copy_from_slice(&0_i16.to_le_bytes());
        flyer.set_life(100);
        live.arena.source_rng.insert(flyer_slot, flyer.entity_rng);
        live.arena.entities[usize::from(flyer_slot)] = flyer;
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            flyer_slot,
            position,
            true,
            false,
        )
        .unwrap();

        let zero_before = live.arena.entities[0].clone();
        let outcome = step(
            &mut live.arena,
            &mut live.terrain,
            &particles,
            flyer_slot,
            Guidance {
                yaw_turn: 0,
                pitch_turn: 0,
            },
            None,
            super::super::source_target::Context {
                spells: Some(&live.shared_spells),
                ..super::super::source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            },
        )
        .expect("accepted model78 collision is absorbed");

        assert_eq!(outcome.captured_holder, None);
        assert_eq!(outcome.sounds.as_slice(), &[(flyer_slot, 26)]);
        assert!(live.arena.entities[usize::from(flyer_slot)].drawing_disabled());
        assert_eq!(
            u16::from_le_bytes(
                live.arena.entities[usize::from(mine_slot)].record[58..60]
                    .try_into()
                    .unwrap()
            ),
            u16::MAX
        );
        assert_eq!(
            live.arena.entities[0].active_value,
            zero_before.active_value
        );
        assert_eq!(
            &live.arena.entities[0].record[50..52],
            &zero_before.record[50..52]
        );
    }
}
