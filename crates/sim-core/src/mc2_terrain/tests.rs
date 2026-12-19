use super::*;

fn terrain(
    ground: Vec<u8>,
    cave: Option<Vec<u8>>,
    terrain_types: Vec<u8>,
    angles: Vec<u8>,
) -> Mc2Terrain {
    Mc2Terrain::new(terrain_types, ground, cave, angles).expect("valid fixture arrays")
}

#[test]
fn constructor_locks_all_four_array_denominators() {
    let result = Mc2Terrain::new(vec![], vec![0; MC2_MAP_CELLS], None, vec![0; 1]);
    assert_eq!(
        result,
        Err("terrain types must contain 65536 bytes, got 0".to_owned())
    );
}

#[test]
fn material_switch_and_tile_byte_order_match_the_source() {
    let mut types = vec![13; MC2_MAP_CELLS];
    types[tile_index(Tile { x: 0x12, y: 0x34 })] = 8;
    let mut angles = vec![0; MC2_MAP_CELLS];
    angles[tile_index(Tile { x: 0x12, y: 0x34 })] = 0xa5;
    let world = terrain(vec![0; MC2_MAP_CELLS], None, types, angles);
    let position = Position {
        x: 0x12ff,
        y: 0x3401,
        z: 0,
    };
    assert_eq!(world.material_mask(position), 0x100);
    assert_eq!(world.angle_flags(Tile { x: 0x12, y: 0x34 }), 0xa5);
}

#[test]
fn ground_interpolation_uses_source_triangles_and_wraps_map_edges() {
    let mut heights = vec![0; MC2_MAP_CELLS];
    heights[tile_index(Tile { x: 10, y: 10 })] = 10;
    heights[tile_index(Tile { x: 11, y: 10 })] = 20;
    heights[tile_index(Tile { x: 10, y: 11 })] = 30;
    heights[tile_index(Tile { x: 11, y: 11 })] = 40;
    heights[tile_index(Tile { x: 255, y: 255 })] = 7;
    let world = terrain(
        heights,
        None,
        vec![0; MC2_MAP_CELLS],
        vec![0; MC2_MAP_CELLS],
    );
    assert_eq!(
        world.ground_height(Position {
            x: 10 << 8,
            y: 10 << 8,
            z: 0
        }),
        320
    );
    assert_eq!(
        world.ground_height(Position {
            x: (10 << 8) | 0x80,
            y: (10 << 8) | 0x80,
            z: 0
        }),
        800
    );
    assert_eq!(
        world.ground_height(Position {
            x: 0xffff,
            y: 0xffff,
            z: 0
        }),
        0
    );
}

#[test]
fn cave_even_lower_triangle_uses_the_adjacent_source_roof() {
    // Original Arachnium post-feature terrain near group-6 Spider row 725.
    // These are the six height samples at tiles (27..29, 91..92), not a
    // player save or a generated geometry approximation.
    let mut ground = vec![0; MC2_MAP_CELLS];
    let mut cave = vec![0; MC2_MAP_CELLS];
    for (x, y, floor, roof) in [
        (27, 91, 65, 134), (28, 91, 75, 125), (29, 91, 95, 94),
        (27, 92, 60, 135), (28, 92, 71, 126), (29, 92, 91, 90),
    ] {
        let index = tile_index(Tile { x, y });
        ground[index] = floor;
        cave[index] = roof;
    }
    let mut angles = vec![0; MC2_MAP_CELLS];
    angles[tile_index(Tile { x: 27, y: 91 })] = 65;
    let world = terrain(
        ground,
        Some(cave.clone()),
        vec![0; MC2_MAP_CELLS],
        angles,
    );
    let position = Position {
        x: (27 << 8) | 240,
        y: (91 << 8) | 16,
        z: 2_628,
    };
    assert_eq!(world.ground_height(position), 2_372);
    assert_eq!(world.ceiling_height(position), Some(4_020));
    assert_eq!(interpolate_cave_legacy(&cave, position.x, position.y), 3_080);

    let mut player = crate::FlightState { entity_fov: 100, ..Default::default() };
    assert!(!crate::cave_overlap(&world, position, crate::FlightProfile::CAVE, &player));
    assert!(2_372 + 256 + 100 > 3_080 - 384,
        "the historical sample incorrectly rejects this same source clearance");
    let from = Position { x: position.x - 1, ..position };
    assert_eq!(crate::resolve_legacy_movement(&mut player, from, position,
        crate::FlightProfile::CAVE, &world), crate::MovementResolution::Accept(position));
}

#[cfg(feature = "mc2")]
#[test]
fn owned_level_one_regression_frame_loads_real_original_arrays() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../private/remc2/remc2-regression-test/memimages/regressions/level1/sequence-002285FF-002DC4E0.bin",
    );
    let sequence = std::fs::read(path).expect("read preserved level-one terrain sequence");
    assert_eq!(sequence.len(), 21 * REGRESSION_TERRAIN_FRAME_BYTES);
    let terrain =
        Mc2Terrain::from_regression_sequence(&sequence, 0, true).expect("decode frame zero");

    let sum_and_nonzero = |bytes: &[u8]| {
        (
            bytes.iter().map(|value| u64::from(*value)).sum::<u64>(),
            bytes.iter().filter(|value| **value != 0).count(),
        )
    };
    assert_eq!(sum_and_nonzero(terrain.terrain_types()), (910_755, 22_753));
    assert_eq!(
        sum_and_nonzero(terrain.ground_heights()),
        (1_191_099, 16_321)
    );
    assert_eq!(sum_and_nonzero(terrain.angle_map()), (3_957_726, 64_972));
    assert_eq!(
        sum_and_nonzero(terrain.cave_heights().expect("cave surface projected")),
        (4_043_664, 65_536)
    );
}

#[test]
fn cave_extrema_exclude_interior_and_ceiling_noise_restarts_local_rng() {
    let mut floor = vec![40; MC2_MAP_CELLS];
    floor[10 + 256 * 10] = 0;
    let (minimum, maximum) = cave_perimeter_extrema(&floor, 8, 8, 4, 4);
    assert_eq!((minimum, maximum), (40, 40));
    let mut first = vec![60; MC2_MAP_CELLS];
    let mut second = first.clone();
    let mut first_angles = vec![0; MC2_MAP_CELLS];
    let mut second_angles = first_angles.clone();
    first_angles[8 + 256 * 8] = 8;
    second_angles[8 + 256 * 8] = 8;
    perturb_cave_ceiling(&floor, &mut first, &mut first_angles, 8, 8, 4, 4);
    perturb_cave_ceiling(&floor, &mut second, &mut second_angles, 8, 8, 4, 4);
    assert_eq!(
        (first.as_slice(), first_angles.as_slice()),
        (second.as_slice(), second_angles.as_slice())
    );
    assert_eq!(
        first[8 + 256 * 8],
        60,
        "closed cells consume no perturbation draw"
    );
    let first_rng = 37_487_429_u32.wrapping_mul(9_377).wrapping_add(9_439);
    assert_eq!(
        first[9 + 256 * 8],
        60_u8.wrapping_add((first_rng % 7) as u8).wrapping_sub(3)
    );
    assert_eq!(
        first_angles[8 + 256 * 8] & 8,
        0,
        "closure is recomputed even for previously closed cells"
    );
}
