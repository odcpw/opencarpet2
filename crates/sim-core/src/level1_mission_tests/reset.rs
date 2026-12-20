fn reset_comparator_fixture() -> (Vec<u8>, Vec<SourceSlot>, Vec<u8>) {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let package = private_root.join("generated/level1-export-m");
    let closure = private_root.join("generated/level1-asset-closure.json");
    let matrix =
        private_root.join("remc2-sim-rs/level1-conformance/level1-conformance-matrix.json");
    let world = crate::native_world::NativeWorld::load(&package, closure)
        .expect("validated Level 1 owner package");
    let observed = world
        .entities()
        .iter()
        .filter(|entity| entity.active)
        .map(|entity| SourceSlot {
            index: entity.index,
            active: entity.active,
            class: entity.class,
            model: entity.model,
            action: entity.action,
            phase: entity.phase,
            entity_rng: entity.entity_rng,
            control_flags: entity.control_flags,
        })
        .collect();
    (
        std::fs::read(package.join("authored-level.bin")).expect("Level 1 authored table"),
        observed,
        std::fs::read(matrix).expect("canonical Level 1 conformance matrix"),
    )
}

fn assert_reset_from_authored_comparator_contract() {
    reset_from_authored_matches_implemented_fields_and_closed_matrix();
    reset_source_slot_lossless_bytes_cover_every_typed_field();
    reset_from_authored_one_field_corruption_reports_exact_first_mismatch();
    reset_from_authored_detects_missing_entity();
    reset_from_authored_detects_extra_entity();
    reset_from_authored_detects_duplicate_entity();
    reset_from_authored_detects_source_reordering();
    reset_from_authored_census_is_exactly_177_in_fourteen_families();
    reset_from_authored_has_no_matrix_or_reset_gaps();
    reset_from_authored_is_deterministic_and_session_isolated();
    reset_from_authored_fails_closed_on_absent_matrix_link();
    ambient_plan18_source_contract();
    switch_plan11_source_contract();
    authored_groups_plan12_source_contract();
    level1_load_features_plan24_source_contract();
}

fn level1_load_features_plan24_source_contract() {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let fixture = private_root.join("generated/plan24-o-final3-20260730");
    let read = |name| {
        std::fs::read(fixture.join(name))
            .unwrap_or_else(|error| panic!("read PLAN24 {name}: {error}"))
    };
    let oracle_authored = read("authored-level.bin");
    let pre_terrain = read("terrain-pre-features.bin");
    let feature_start = read("feature-start.bin");
    let construction = read("feature-construction-inputs.bin");
    let post_terrain = read("terrain-post-features.bin");
    let feature_end = read("feature-end.bin");
    let entities = read("entities-post-features.bin");
    let allocator = read("feature-allocator.bin");
    let oracle_bytes = Level1FeatureOracleBytes {
        authored: &oracle_authored,
        pre_terrain: &pre_terrain,
        feature_start: &feature_start,
        construction: &construction,
        post_terrain: &post_terrain,
        feature_end: &feature_end,
        entities: &entities,
        allocator: &allocator,
    };
    let (authored, observed, matrix) = reset_comparator_fixture();
    let production = compare_level1_reset_from_authored_with_feature_oracle(
        &authored,
        &observed,
        &matrix,
        oracle_bytes,
    )
    .expect("production reset-from-authored feature comparator");
    assert!(production.usable());
    assert!(production.reset.usable());
    assert!(production.feature_generation.exact);
    assert_eq!(production.feature_generation.path_tiles, 61);
    assert_eq!(production.feature_generation.house_entities, 47);
    let generated = &production.feature_generation.generated;

    let inputs = decode_level1_feature_inputs(
        oracle_authored.clone(),
        pre_terrain.clone(),
        &feature_start,
        &construction,
    )
    .expect("independent PLAN24 inputs");
    assert_eq!(
        (inputs.start_terrain_rng, inputs.start_global_rng),
        (9_775, LEVEL1_FEATURE_START_GLOBAL_RNG)
    );
    assert_eq!(
        (
            production.feature_generation.end_terrain_rng,
            production.feature_generation.end_global_rng,
        ),
        (44_470, LEVEL1_FEATURE_END_GLOBAL_RNG)
    );

    assert_level1_load_feature_plan_contract(&inputs, generated);
    assert_level1_load_feature_terrain_contract(&inputs, generated);
    assert_level1_load_feature_tamper_contract(
        &authored,
        &observed,
        &matrix,
        oracle_bytes,
        generated,
    );
}

fn assert_level1_load_feature_plan_contract(
    inputs: &Level1FeatureInputs,
    generated: &Level1FeatureGenerated,
) {
    assert_eq!(generated.path_tiles.len(), 61);
    assert_eq!(generated.path_tiles.first(), Some(&(174, 212)));
    assert_eq!(generated.path_tiles.last(), Some(&(114, 212)));
    assert!(!generated.path_tiles.contains(&(113, 212)));
    assert_eq!(
        generated
            .plan
            .houses
            .iter()
            .map(|house| house.source_slot)
            .collect::<Vec<_>>(),
        (1_u16..=47).collect::<Vec<_>>()
    );
    assert_eq!(
        generated
            .plan
            .houses
            .iter()
            .find(|house| house.authored_index == 3)
            .map(|house| {
                (
                    house.source_slot,
                    house.isolated_phase,
                    house.frame_zero_phase,
                    house.entity_rng,
                )
            }),
        Some((2, 64, 65, 35_111))
    );
    assert_eq!(
        generated
            .plan
            .houses
            .iter()
            .find(|house| house.authored_index == 7)
            .map(|house| {
                (
                    house.source_slot,
                    house.isolated_phase,
                    house.frame_zero_phase,
                    house.entity_rng,
                )
            }),
        Some((1, 32, 33, 39_205))
    );
    let mut global_rng = LEVEL1_FEATURE_START_GLOBAL_RNG;
    for expected in LEVEL1_FEATURE_GLOBAL_RNG_BARRIERS {
        global_rng = next_load_global_rng(global_rng);
        assert_eq!(global_rng, expected);
    }
    assert_eq!(generated.end_terrain_rng, 44_470);

    assert_eq!(
        generated
            .plan
            .houses
            .iter()
            .map(|house| house.building_index)
            .collect::<BTreeSet<_>>(),
        inputs.construction.keys().copied().collect::<BTreeSet<_>>()
    );
    let mut synthetic_inputs = inputs.clone();
    let par2 = AUTHORED_FEATURE_OFFSET + 3 * AUTHORED_FEATURE_BYTES + 16;
    synthetic_inputs.authored[par2..par2 + 2].copy_from_slice(&7_u16.to_le_bytes());
    let synthetic =
        generate_level1_load_features(&synthetic_inputs).expect("synthetic nonzero par2");
    assert_eq!(
        synthetic.entities[12 + 2 * LEVEL1_FEATURE_ENTITY_RECORD_BYTES + 69],
        0,
        "sub_49A30 forces xtype zero rather than copying authored par2"
    );
}

fn assert_level1_load_feature_terrain_contract(
    inputs: &Level1FeatureInputs,
    generated: &Level1FeatureGenerated,
) {
    let pre = decode_level1_feature_terrain(&inputs.pre_terrain).expect("pre terrain");
    let mut path_only = pre.clone();
    let mut path_rng = inputs.start_terrain_rng;
    for &(x, y) in &generated.path_tiles {
        apply_level1_load_path_point(&mut path_only, x, y, &mut path_rng);
    }
    assert_eq!(path_only.ground_heights, pre.ground_heights);
    assert_eq!(path_only.secondary_heights, pre.secondary_heights);
    assert_eq!(path_only.entity_indices, pre.entity_indices);

    let mut signed_guard = pre.clone();
    let guard_x = 20_u8;
    let guard_y = 21_u8;
    for (x, y, angle) in [
        (guard_x, guard_y, 0x80),
        (guard_x.wrapping_sub(1), guard_y, 0x81),
        (guard_x.wrapping_sub(1), guard_y.wrapping_sub(1), 0x82),
        (guard_x, guard_y.wrapping_sub(1), 0x83),
    ] {
        let index = usize::from(x) + usize::from(y) * 256;
        signed_guard.terrain_types[index] = 42;
        signed_guard.angles[index] = angle;
    }
    apply_level1_load_path_point(&mut signed_guard, guard_x, guard_y, &mut path_rng);
    for (x, y) in [
        (guard_x.wrapping_sub(1), guard_y),
        (guard_x.wrapping_sub(1), guard_y.wrapping_sub(1)),
        (guard_x, guard_y.wrapping_sub(1)),
    ] {
        assert_eq!(
            signed_guard.terrain_types[usize::from(x) + usize::from(y) * 256],
            42,
            "bit-0x80 topology cell ({x},{y})"
        );
    }
}

fn assert_level1_load_feature_tamper_contract(
    authored: &[u8],
    observed: &[SourceSlot],
    matrix: &[u8],
    oracle: Level1FeatureOracleBytes<'_>,
    generated: &Level1FeatureGenerated,
) {
    let unchanged = generated.clone();
    let mut terrain_tamper = oracle.post_terrain.to_vec();
    let terrain_offset = 0x20_000 + usize::from(212_u8) * 256 + usize::from(174_u8);
    terrain_tamper[terrain_offset] ^= 1;
    let terrain_oracle = Level1FeatureOracleBytes {
        post_terrain: &terrain_tamper,
        ..oracle
    };
    assert!(
        compare_level1_reset_from_authored_with_feature_oracle(
            authored,
            observed,
            matrix,
            terrain_oracle,
        )
        .unwrap_err()
        .contains("shade tile (174,212)")
    );
    let mut entity_tamper = oracle.entities.to_vec();
    entity_tamper[12 + 2 * LEVEL1_FEATURE_ENTITY_RECORD_BYTES + 69] = 1;
    let entity_oracle = Level1FeatureOracleBytes {
        entities: &entity_tamper,
        ..oracle
    };
    assert!(
        compare_level1_reset_from_authored_with_feature_oracle(
            authored,
            observed,
            matrix,
            entity_oracle,
        )
        .unwrap_err()
        .contains("entity slot 2 xtype")
    );
    let mut allocator_tamper = oracle.allocator.to_vec();
    allocator_tamper[32] ^= 1;
    let allocator_oracle = Level1FeatureOracleBytes {
        allocator: &allocator_tamper,
        ..oracle
    };
    assert!(
        compare_level1_reset_from_authored_with_feature_oracle(
            authored,
            observed,
            matrix,
            allocator_oracle,
        )
        .unwrap_err()
        .contains("allocator byte 32")
    );
    assert_eq!(
        generated, &unchanged,
        "oracle tampering cannot affect generation"
    );
}

fn reset_from_authored_matches_implemented_fields_and_closed_matrix() {
    let (authored, observed, matrix) = reset_comparator_fixture();
    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();

    assert!(report.structural_ok);
    assert!(
        report.implemented_families_equal,
        "implemented reset mismatches: {:?}",
        report
            .divergences
            .iter()
            .filter(|divergence| { divergence.kind == Level1ResetDivergenceKind::FieldMismatch })
            .take(12)
            .collect::<Vec<_>>()
    );
    assert!(report.usable());
    assert!(report.complete);
    assert_eq!(report.expected_active_entities, 177);
    assert_eq!(report.observed_active_entities, 177);
    assert_eq!(report.implemented_entities, 177);
    assert_eq!(report.implemented_field_comparisons, 1_416);
    assert_eq!(report.implemented_source_byte_comparisons, 2_301);
    assert_eq!(report.reset_gap_entities, 0);
    assert_eq!(report.canonical_matrix_gaps, 0);
    assert_eq!(
        report.field_coverage,
        LEVEL1_RESET_COMPARATOR_FIELD_COVERAGE
    );
    assert_eq!(report.expected_family_census, report.observed_family_census);
    assert_eq!(report.expected_family_census.len(), 14);
    assert!(report.divergences.is_empty());
    assert_eq!(
        report
            .divergences
            .iter()
            .filter(|divergence| {
                divergence.kind == Level1ResetDivergenceKind::KnownResetImplementationGap
            })
            .count(),
        0
    );
    assert!(report.first_mismatch().is_none());
}

fn reset_source_slot_lossless_bytes_cover_every_typed_field() {
    let slot = SourceSlot {
        index: 0x1234,
        active: true,
        class: 0x56,
        model: 0x78,
        action: 0x9a,
        phase: 0xbc,
        entity_rng: 0xdef0,
        control_flags: 0x1357_9bdf,
    };
    assert_eq!(
        slot.lossless_source_bytes(),
        [
            0x34, 0x12, 1, 0x56, 0x78, 0x9a, 0xbc, 0xf0, 0xde, 0xdf, 0x9b, 0x57, 0x13,
        ]
    );
    assert_eq!(
        LEVEL1_RESET_COMPARATOR_FIELD_LAYOUT
            .iter()
            .map(|field| usize::from(field.byte_width))
            .sum::<usize>(),
        crate::campaign::source_record::SourceSlot::RECORD_BYTES
    );
    assert_eq!(
        LEVEL1_RESET_COMPARATOR_FIELD_LAYOUT.map(|field| field.name),
        LEVEL1_RESET_COMPARATOR_FIELD_COVERAGE
    );
}

fn reset_from_authored_one_field_corruption_reports_exact_first_mismatch() {
    let (authored, mut observed, matrix) = reset_comparator_fixture();
    let switch = observed
        .iter_mut()
        .find(|entity| entity.index == 48)
        .unwrap();
    switch.action = 2;

    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let mismatch = report.first_mismatch().unwrap();
    assert!(!report.usable());
    assert_eq!(mismatch.kind, Level1ResetDivergenceKind::FieldMismatch);
    assert_eq!(mismatch.matrix_rows, ["AUT-G0-SWITCHES"]);
    assert_eq!(mismatch.authored_row, Some(2));
    assert_eq!(mismatch.entity_index, Some(48));
    assert_eq!(mismatch.field, "action");
    assert_eq!(mismatch.expected, "1");
    assert_eq!(mismatch.actual, "2");
}

fn reset_from_authored_detects_missing_entity() {
    let (authored, mut observed, matrix) = reset_comparator_fixture();
    observed.retain(|entity| entity.index != 50);

    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let mismatch = report.first_mismatch().unwrap();
    assert!(!report.structural_ok);
    assert_eq!(mismatch.kind, Level1ResetDivergenceKind::MissingEntity);
    assert_eq!(mismatch.authored_row, Some(18));
    assert_eq!(mismatch.entity_index, Some(50));
}

fn reset_from_authored_detects_extra_entity() {
    let (authored, mut observed, matrix) = reset_comparator_fixture();
    let mut extra = observed.last().copied().unwrap();
    extra.index = 999;
    observed.push(extra);

    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let mismatch = report.first_mismatch().unwrap();
    assert!(!report.structural_ok);
    assert_eq!(mismatch.kind, Level1ResetDivergenceKind::ExtraEntity);
    assert_eq!(mismatch.authored_row, None);
    assert_eq!(mismatch.entity_index, Some(999));
}

fn reset_from_authored_detects_duplicate_entity() {
    let (authored, mut observed, matrix) = reset_comparator_fixture();
    let duplicate = observed
        .iter()
        .find(|entity| entity.index == 50)
        .copied()
        .unwrap();
    observed.insert(50, duplicate);

    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let mismatch = report.first_mismatch().unwrap();
    assert!(!report.structural_ok);
    assert_eq!(mismatch.kind, Level1ResetDivergenceKind::DuplicateEntity);
    assert_eq!(mismatch.authored_row, Some(18));
    assert_eq!(mismatch.entity_index, Some(50));
    assert_eq!(mismatch.expected, "one entity");
    assert_eq!(mismatch.actual, "2 entities");
}

fn reset_from_authored_detects_source_reordering() {
    let (authored, mut observed, matrix) = reset_comparator_fixture();
    observed.swap(48, 49);

    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let mismatch = report.first_mismatch().unwrap();
    assert!(!report.structural_ok);
    assert_eq!(mismatch.kind, Level1ResetDivergenceKind::ReorderedEntity);
    assert_eq!(mismatch.authored_row, Some(4));
    assert_eq!(mismatch.entity_index, Some(50));
    assert_eq!(mismatch.expected, "entity 49 at ordinal 48");
    assert_eq!(mismatch.actual, "entity 50 at ordinal 48");
}

fn reset_from_authored_census_is_exactly_177_in_fourteen_families() {
    let (authored, observed, matrix) = reset_comparator_fixture();
    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    assert_eq!(
        report.expected_family_census,
        BTreeMap::from([
            ("02/02/006".to_owned(), 3),
            ("03/00/000".to_owned(), 1),
            ("05/01/015".to_owned(), 33),
            ("05/13/111".to_owned(), 28),
            ("10/00/000".to_owned(), 14),
            ("10/01/001".to_owned(), 8),
            ("10/14/014".to_owned(), 9),
            ("10/45/052".to_owned(), 47),
            ("10/60/065".to_owned(), 9),
            ("11/00/000".to_owned(), 21),
            ("11/01/001".to_owned(), 1),
            ("11/04/004".to_owned(), 1),
            ("15/00/000".to_owned(), 1),
            ("15/01/003".to_owned(), 1),
        ])
    );
    assert_eq!(
        report.expected_family_census.values().sum::<usize>(),
        LEVEL1_FRAME_ZERO_ACTIVE_ENTITY_COUNT
    );
}

fn reset_from_authored_has_no_matrix_or_reset_gaps() {
    let (authored, observed, matrix) = reset_comparator_fixture();
    let report = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let reset_gaps = report.divergences.iter().filter(|divergence| {
        divergence.kind == Level1ResetDivergenceKind::KnownResetImplementationGap
    });
    assert_eq!(reset_gaps.count(), 0);
    assert_eq!(report.canonical_matrix_gaps, 0);
    assert!(report.divergences.iter().all(|divergence| {
        divergence.kind != Level1ResetDivergenceKind::KnownMatrixImplementationGap
    }));
}

fn reset_from_authored_is_deterministic_and_session_isolated() {
    let (authored, observed, matrix) = reset_comparator_fixture();
    let first = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    let second = compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap();
    assert_eq!(first, second);

    let mut corrupted = observed.clone();
    corrupted[47].control_flags ^= 1;
    let corrupted_report =
        compare_level1_reset_from_authored(&authored, &corrupted, &matrix).unwrap();
    assert_ne!(corrupted_report, first);
    assert_eq!(
        compare_level1_reset_from_authored(&authored, &observed, &matrix).unwrap(),
        first
    );
}

fn reset_from_authored_fails_closed_on_absent_matrix_link() {
    let (authored, observed, matrix) = reset_comparator_fixture();
    let mut matrix: serde_json::Value = serde_json::from_slice(&matrix).unwrap();
    matrix["rows"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["id"] != "AUT-G-1-HOUSES");
    let error = compare_level1_reset_from_authored(
        &authored,
        &observed,
        &serde_json::to_vec(&matrix).unwrap(),
    )
    .unwrap_err();
    assert!(error.contains("absent matrix row AUT-G-1-HOUSES"));
}
