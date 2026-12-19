//! Authored cave passages, rooms, shaped obstructions, and ground features.
//!
//! The source row is the only controller state. The arena owns allocation,
//! map links, common cadence and reclaim; this owner borrows just that row
//! and the live terrain. Terrain topology uses the existing source rebuild
//! and its independent RNG, so collision and presentation see the same writes.

use crate::{Position, native_world::{EntityAuthority, EntitySnapshot, EntitySpecialRelation, terrain_index}};

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

#[cfg(feature = "mc2")]
use crate::level_definition::CaveFeatureDefinition;
#[cfg(feature = "mc2")]
use crate::native_world::{
    MapType, ParticleParameter,
    SessionTerrain, TerrainPlanes, add_building_to_terrain, building_topology_rebuild_required,
    rebuild_building_topology,
};
#[cfg(feature = "mc2")]
use crate::{
    FlightWorld, SIN_16_16,
    campaign::source_arena::SourceArena,
    heading_for_positions, legacy_sqrt,
    mc2_terrain::{cave_perimeter_extrema, perturb_cave_ceiling},
    mission_content::authored_feature::AuthoredFeature,
    move_entity,
    renderable_map_chain::RenderableMapSeed,
};

#[cfg(feature = "mc2")]
pub(crate) mod startup;

pub(crate) fn new_event(slot: u16, rng: u16, position: Position) -> EntitySnapshot {
    let mut record = vec![0; 176].into_boxed_slice();
    record[0..2].copy_from_slice(&slot.to_le_bytes());
    record[2] = 1;
    record[30..32].copy_from_slice(&slot.to_le_bytes());
    record[61] = 250; // byte39: -6
    record[66] = slot as u8;
    record[69] = 255; // xtype
    record[70] = 255; // xsubtype
    record[71] = 10;
    record[164..168].copy_from_slice(&60_u32.to_le_bytes()); // str_D7BD6[59]
    record[168] = 2;
    record[172..176].copy_from_slice(&1_u32.to_le_bytes()); // unk_F42B0x
    let mut source = EntitySnapshot {
        index: slot,
        source_id: slot,
        authority: EntityAuthority::FrozenObserved,
        active: true,
        max_life: 300,
        life: 0,
        next_relation: None,
        class: 0,
        model: 0,
        control_flags: 8,
        entity_rng: rng,
        action: 0,
        action_marker: 0,
        level_gate: 0,
        position,
        yaw: 0,
        pitch: 0,
        fov: 0,
        phase: slot as u8,
        subspell_index: 100,
        byte_3b: 0,
        byte_3c: 0,
        font_type_index: 0,
        active_value: 0,
        activation_value: 0,
        mana_regen: 0,
        actual_speed: 16,
        max_mana: 0,
        mana_cost: 0,
        mana: 0,
        particle_parameter_index: Some(0),
        parameter_relation: Some(59),
        special_relation: EntitySpecialRelation::GlobalSpecialState,
        record,
    };
    source.set_max_life(300);
    source.set_control_flags(8);
    source.set_entity_rng(rng);
    source.set_actual_speed(16);
    source.set_subspell_index(100);
    source.set_position(position);
    source
}

fn index(position: Position) -> usize {
    terrain_index((position.x >> 8) as u8, (position.y >> 8) as u8)
}

#[cfg(all(test, feature = "mc2"))]
mod tests {
    use super::*;
    use crate::native_world::WorldObjectState;

    fn terrain() -> SessionTerrain {
        SessionTerrain::from_planes(
            MapType::Cave,
            TerrainPlanes {
                terrain_types: vec![1; 65_536].into_boxed_slice(),
                ground_heights: vec![40; 65_536].into_boxed_slice(),
                shading: vec![32; 65_536].into_boxed_slice(),
                angles: vec![0; 65_536].into_boxed_slice(),
                secondary_heights: vec![80; 65_536].into_boxed_slice(),
                entity_indices: vec![0; 65_536].into_boxed_slice(),
            },
            12_345,
        )
    }

    fn arena(terrain: &SessionTerrain) -> SourceArena {
        let entities = (0..1_000)
            .map(|slot| {
                let mut source = new_event(slot, 0, Position::default());
                source.reclaim_source_row();
                source
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let economy =
            WorldObjectState::from_parts(terrain.clone(), &entities, 0, 0, 0, 0, 12_345)
                .expect("empty source arena");
        SourceArena::new(entities, economy)
    }

    #[test]
    fn full_arena_cave_replacement_publishes_the_old_cell_before_unlinked_construction() {
        let mut terrain = terrain();
        let mut arena = arena(&terrain);
        let old_position = Position {
            x: 10 << 8,
            y: 10 << 8,
            z: 0,
        };
        let new_position = Position {
            x: 30 << 8,
            y: 30 << 8,
            z: 0,
        };
        let vent = allocate(&mut arena, &mut terrain, 86, old_position)
            .expect("ordinary mapped vent")
            .expect("first free source slot");
        assert_eq!(vent.source_slot, 1);
        assert_eq!(terrain.planes().entity_indices[index(old_position)], 1);
        while arena.objects.free_slot_count() != 0 {
            allocate(&mut arena, &mut terrain, 82, new_position)
                .expect("ordinary room allocation")
                .expect("remaining free source slot");
        }
        // Source49F90 freezes replacement addresses before a group starts;
        // NewEvent consumes that snapshot rather than rescanning newborns.
        arena.rebuild_source_free_arena();
        let replacement = allocate(&mut arena, &mut terrain, 83, new_position)
            .expect("ordinary source fallback")
            .expect("mapped replaceable vent is reused");
        assert_eq!(replacement.source_slot, vent.source_slot);
        assert_eq!(arena.entities[1].model, 83);
        assert!(!arena.objects.map_chains.is_linked(1));
        assert_eq!(
            arena
                .objects
                .map_chains
                .tile_head(index(old_position) as u16),
            0
        );
        assert_eq!(terrain.planes().entity_indices[index(old_position)], 0);
        assert_eq!(terrain.planes().entity_indices[index(new_position)], 0);
        let rng = arena.objects.global_rng;
        assert!(
            allocate(&mut arena, &mut terrain, 86, old_position)
                .expect("no replaceable source row remains")
                .is_none()
        );
        assert_eq!(arena.objects.global_rng, rng);
    }

    #[test]
    fn cave_constructor_defaults_and_immediate_failed_ground_feature_reclaim() {
        let mut terrain = terrain();
        let mut arena = arena(&terrain);
        let position = Position {
            x: 10 << 8,
            y: 10 << 8,
            z: 700,
        };
        let mut row = new_event(3, 99, position);
        assert_eq!(
            construct(&mut row, &terrain, 82),
            Construction::Retain {
                map_linked: false,
                particle_index: None
            }
        );
        assert_eq!(
            (row.class, row.model, row.action, row.life, row.max_life),
            (10, 82, 89, 0, 0)
        );
        assert_eq!(
            (
                row.control_flags,
                row.record[71],
                row.record[72],
                row.record[74]
            ),
            (8, 3, 3, 2)
        );
        terrain = SessionTerrain::from_planes(
            MapType::Day,
            terrain.planes().clone(),
            terrain.terrain_rng(),
        );
        let free = arena.objects.free_slot_count();
        assert!(
            allocate(&mut arena, &mut terrain, 82, position)
                .expect("outdoor rejection")
                .is_none()
        );
        assert_eq!(arena.objects.free_slot_count(), free);
        terrain.disaster_parts().0.angles[index(position)] = 8;
        let allocation = allocate(&mut arena, &mut terrain, 86, position)
            .expect("ground feature")
            .expect("allocated before eligibility");
        assert!(allocation.reclaim);
        assert!((332..=334).contains(&allocation.particle_index.expect("particle before reclaim")));
        assert!(arena.objects.map_chains.is_linked(allocation.source_slot));
        reclaim(&mut arena, &mut terrain, allocation.source_slot);
        assert!(!arena.entities[usize::from(allocation.source_slot)].active);
        assert_eq!(arena.objects.free_slot_count(), free);
        assert_eq!(terrain.planes().entity_indices[index(position)], 0);
    }

    #[test]
    fn published_cave_features_keep_group_defaults_and_source_coordinate_overrides() {
        let mut terrain = terrain();
        let mut arena = arena(&terrain);
        let feature = |model| AuthoredFeature {
            index: 1,
            kind: 10,
            subtype: model,
            tile_x: 10,
            tile_y: 12,
            activation_group: 51,
            word_10: 7,
            stage_tag: 51,
            parameter_1: 15,
            parameter_2: 10,
            parameter_3: 2,
        };
        let marker = prepare_group(&mut arena, &mut terrain, feature(80), &[], None)
            .expect("published marker")
            .expect("marker row");
        assert_eq!(
            arena.entities[usize::from(marker)].model,
            80,
            "group publication never walks the startup linked path"
        );
        let room = prepare_group(&mut arena, &mut terrain, feature(82), &[], None)
            .expect("published room")
            .expect("room row");
        let room = &arena.entities[usize::from(room)];
        assert_eq!(
            (room.record[71], room.record[72], room.record[74]),
            (3, 3, 2),
            "sub4A310 does not copy room parameters"
        );
        assert_eq!(
            (room.position.x, room.position.y),
            ((10 << 8) + 128, (12 << 8) + 128)
        );
        for model in 83..=85 {
            let slot = prepare_group(&mut arena, &mut terrain, feature(model), &[], None)
                .expect("published shaped feature")
                .expect("shape row");
            let row = &arena.entities[usize::from(slot)];
            assert_eq!(axis(row, 0), 7);
            let offset = if model == 83 { 128 } else { 0 };
            assert_eq!(
                (row.position.x, row.position.y),
                ((10 << 8) + offset, (12 << 8) + offset)
            );
            assert_eq!(row.position.z, if model == 83 { 0 } else { 2 });
        }
        let mut barrel = feature(80);
        barrel.kind = 2;
        barrel.subtype = 7;
        let free = arena.objects.free_slot_count();
        assert!(
            prepare_group(&mut arena, &mut terrain, barrel, &[], None)
                .expect("source cave barrel no-op")
                .is_none()
        );
        assert_eq!(arena.objects.free_slot_count(), free);
        let configured = prepare_group(
            &mut arena,
            &mut terrain,
            feature(82),
            &[],
            Some(CaveFeatureDefinition::Room {
                half_width_tiles: 6,
                half_depth_tiles: 7,
                clearance_steps: 8,
            }),
        )
        .expect("typed room producer")
        .expect("typed room birth");
        let configured = &arena.entities[usize::from(configured)];
        assert_eq!(
            (
                configured.record[71],
                configured.record[72],
                configured.record[74]
            ),
            (6, 7, 8),
            "retained semantic properties reach the actual controller consumed by room geometry"
        );
    }

    #[test]
    fn ground_feature_birth_draws_smoke_then_sound_and_retains_its_particle_consumer() {
        let mut terrain = terrain();
        let mut arena = arena(&terrain);
        let particle = ParticleParameter {
            base_tmap: 10,
            word_2: 0,
            word_4: 0,
            speed: 200,
            rotation_speed: 800,
            byte_10: 0,
            byte_11: 0,
            render_mode: 4,
            byte_13: 0,
        };
        let particles = vec![particle; 347];
        let allocation = allocate(
            &mut arena,
            &mut terrain,
            86,
            Position {
                x: 10 << 8,
                y: 10 << 8,
                z: 0,
            },
        )
        .expect("ground feature allocation")
        .expect("eligible open tile");
        assert!(!allocation.reclaim);
        let source_slot = allocation.source_slot;
        let particle_index = allocation
            .particle_index
            .expect("retained ground feature particle");
        bind_particle(
            &mut arena.entities[usize::from(source_slot)],
            particle_index,
            particle,
        )
        .expect("particle producer");
        let global = arena.objects.global_rng;
        for _ in 0..5 {
            let visit = visit_source(&mut arena, &mut terrain, source_slot, &particles)
                .expect("ground feature callback");
            assert!(!visit.spawn_model87);
            assert!(visit.sound_id.is_none());
        }
        let visit = visit_source(&mut arena, &mut terrain, source_slot, &particles)
            .expect("ground feature birth callback");
        assert!(visit.spawn_model87);
        let smoke_rng = global.wrapping_mul(9_377).wrapping_add(9_439);
        let sound_rng = smoke_rng.wrapping_mul(9_377).wrapping_add(9_439);
        assert_eq!(arena.objects.global_rng, sound_rng);
        assert_eq!(
            visit.sound_id,
            (sound_rng & 1 == 0).then_some(particle_index - 282)
        );
        let child = arena
            .entities
            .iter()
            .find(|source| source.active && source.model == 87)
            .expect("real smoke child source row");
        let child_slot = child.index;
        let child_rng = child_slot
            .wrapping_add(smoke_rng as u16)
            .wrapping_mul(9_377)
            .wrapping_add(9_439);
        assert_eq!(child.entity_rng, child_rng);
        assert_eq!(child.max_life, (smoke_rng % 23 + 17) as i32);
        assert_eq!(child.particle_parameter_index, Some(67));
        assert_eq!(child.array_yaw(), 400);
        assert_eq!(child.array_pitch(), 100);
        let z = child.position.z;
        assert!(
            !visit_source(&mut arena, &mut terrain, child_slot, &particles)
                .expect("smoke callback")
                .hide
        );
        assert!(arena.entities[usize::from(child_slot)].position.z > z);
        assert!(arena.objects.map_chains.is_linked(child_slot));
    }

    #[test]
    fn linked_authored_path_constructs_real_passage_and_dynamic80_only_hides() {
        let mut terrain = terrain();
        terrain.disaster_parts().0.secondary_heights.fill(39);
        terrain.disaster_parts().0.angles.fill(8);
        let mut arena = arena(&terrain);
        let feature = |index, x, previous, next, width| AuthoredFeature {
            index,
            kind: 10,
            subtype: 80,
            tile_x: x,
            tile_y: 10,
            activation_group: -1,
            word_10: 0,
            stage_tag: 1,
            parameter_1: previous,
            parameter_2: next,
            parameter_3: width,
        };
        let mut features = vec![
            feature(0, 0, 0, 0, 0),
            feature(1, 10, 0, 2, 1),
            feature(2, 16, 1, 0, 3),
        ];
        let allocations = prepare_authored(&mut arena, &mut terrain, &mut features, 1)
            .expect("linked construction");
        assert_eq!(allocations.len(), 1);
        let slot = allocations[0].source_slot;
        let row = &arena.entities[usize::from(slot)];
        assert_eq!(
            (row.model, row.action, row.record[74], axis(row, 0)),
            (81, 88, 0x13, 16 << 8)
        );
        assert_eq!(features[1].stage_tag, 0);
        assert_eq!(features[2].stage_tag, 0);
        assert!(apply_generation_pass(&mut arena, &mut terrain));
        assert!(!apply_generation_pass(&mut arena, &mut terrain));
        let center = terrain_index(12, 10);
        assert!(terrain.planes().ground_heights[center] < 40);
        assert!(terrain.planes().secondary_heights[center] > 39);
        assert_eq!(terrain.planes().angles[center] & 8, 0);
        let content = terrain.deterministic_hash();
        let mut dynamic = new_event(
            3,
            99,
            Position {
                x: 12 << 8,
                y: 10 << 8,
                z: 0,
            },
        );
        construct(&mut dynamic, &terrain, 80);
        assert!(step(&mut terrain, &mut dynamic).hide);
        assert_eq!(terrain.deterministic_hash(), content);
    }

    #[test]
    fn shaped_floor_and_ceiling_use_separate_source_phases_and_retained_rng() {
        for model in 83..=85 {
            let mut terrain = terrain();
            let mut source = new_event(
                1,
                99,
                Position {
                    x: 10 << 8,
                    y: 10 << 8,
                    z: 0,
                },
            );
            construct(&mut source, &terrain, model);
            bind_authored(&mut source, [0, 0, 2], 2);
            let initial = terrain.deterministic_hash();
            assert!(!step(&mut terrain, &mut source).terrain_mutated);
            assert_eq!(
                terrain.deterministic_hash(),
                initial,
                "initialization only stores controller bounds"
            );
            let rng = source.entity_rng;
            for _ in 0..15 {
                step(&mut terrain, &mut source);
            }
            assert_eq!(
                source.entity_rng, rng,
                "shape interpolation draws no random numbers"
            );
            assert!(step(&mut terrain, &mut source).hide);
            let center = terrain_index(10, 10);
            if model != 84 {
                assert!(terrain.planes().ground_heights[center] > 40);
            }
            if model != 85 {
                assert!(terrain.planes().secondary_heights[center] < 80);
            }
        }
    }

    #[test]
    fn mission_four_authored_room_builds_both_planes_for_live_flight_sampling() {
        let package = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-iol7n-campaign-census-b-final/level4");
        let bytes = std::fs::read(package.join("terrain-pre-features.bin"))
            .expect("real Mission4 prefeature owner terrain");
        let authored = std::fs::read(package.join("authored-level.bin"))
            .expect("real Mission4 authored records");
        let mut features = crate::mission_content::authored_feature::parse_authored_features(&authored)
            .expect("owner authored table");
        let mut terrain = terrain();
        let planes = terrain.disaster_parts().0;
        planes.terrain_types.copy_from_slice(&bytes[..0x10000]);
        planes
            .ground_heights
            .copy_from_slice(&bytes[0x10000..0x20000]);
        planes.shading.copy_from_slice(&bytes[0x20000..0x30000]);
        planes.angles.copy_from_slice(&bytes[0x30000..0x40000]);
        planes
            .secondary_heights
            .copy_from_slice(&bytes[0x40000..0x50000]);
        let mut arena = arena(&terrain);
        let feature = features[13];
        assert_eq!((feature.kind, feature.subtype), (10, 82));
        let before = terrain.clone();
        let allocations = prepare_authored(&mut arena, &mut terrain, &mut features, 13)
            .expect("ordinary authored room producer");
        assert_eq!(allocations.len(), 1);
        assert!(apply_generation_pass(&mut arena, &mut terrain));
        assert!(!apply_generation_pass(&mut arena, &mut terrain));
        let position = feature.world_position(0);
        let ground = terrain.ground_height(position);
        let ceiling = terrain.ceiling_height(position).expect("live Cave ceiling");
        assert!(
            ground < ceiling,
            "constructed room must admit flight between its two planes"
        );
        assert_ne!(
            terrain.planes().ground_heights,
            before.planes().ground_heights
        );
        assert_ne!(
            terrain.planes().secondary_heights,
            before.planes().secondary_heights
        );
        assert_eq!(terrain.planes().angles[index(position)] & 8, 0);
        assert!(
            arena.entities.iter().all(|source| !source.active),
            "generation temporary was reclaimed"
        );
        println!(
            "Mission4 authored room13: ground={ground}, ceiling={ceiling}, live terrain mutation_sequence={}",
            terrain.mutation_sequence()
        );
    }
}
