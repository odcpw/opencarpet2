#[test]
fn minimap_classifier_preserves_night_filters_phases_and_anchors() {
    let mut player = FlightState {
        entity_index: 50,
        tick: 6,
        position: Position {
            x: 30_000,
            y: 40_000,
            z: 0,
        },
        ..FlightState::default()
    };
    let base = MinimapEntityInput {
        source_slot: 100,
        class: 5,
        model: 13,
        action: 0,
        source_id: 100,
        position: player.position,
        active: true,
        ..MinimapEntityInput::default()
    };
    let civilian = minimap_entity_command(&player, base).unwrap();
    assert_eq!(
        (
            civilian.kind,
            civilian.palette_index,
            civilian.size,
            civilian.anchor,
        ),
        (
            MINIMAP_COMMAND_DOT,
            23,
            1,
            MINIMAP_ANCHOR_TOP_LEFT,
        )
    );

    let castle = minimap_entity_command(
        &player,
        MinimapEntityInput {
            class: 3,
            model: 2,
            source_id: player.entity_index,
            source_id_is_player: true,
            source_id_is_local_player: true,
            ..base
        },
    )
    .unwrap();
    assert_eq!(
        (
            castle.kind,
            castle.selector,
            castle.anchor,
            castle.help_selector
        ),
        (
            MINIMAP_COMMAND_SPRITE,
            58,
            MINIMAP_ANCHOR_BOTTOM_LEFT,
            24,
        )
    );
    let carrier = minimap_entity_command(
        &player,
        MinimapEntityInput {
            class: 3,
            model: 3,
            source_id: player.entity_index,
            source_id_is_player: true,
            source_id_is_local_player: true,
            ..base
        },
    )
    .unwrap();
    assert_eq!(
        (carrier.selector, carrier.anchor),
        (66, MINIMAP_ANCHOR_BOTTOM_CENTER)
    );

    let sphere = MinimapEntityInput {
        class: 10,
        model: 39,
        player_link: player.entity_index,
        player_link_is_player: true,
        player_link_is_local_player: true,
        ..base
    };
    assert_eq!(
        minimap_entity_command(&player, sphere)
            .unwrap()
            .palette_index,
        170
    );
    player.tick = 3;
    assert_eq!(
        minimap_entity_command(&player, sphere)
            .unwrap()
            .palette_index,
        164
    );
    assert!(
        minimap_entity_command(
            &player,
            MinimapEntityInput {
                action: 232,
                ..base
            }
        )
        .is_none()
    );
    assert_eq!(
        minimap_entity_command(
            &player,
            MinimapEntityInput {
                class: 10,
                model: 34,
                ..base
            }
        )
        .unwrap()
        .size,
        2
    );
}

fn generated_source_sprite_census() -> serde_json::Value {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let package = private_root.join("generated/level1-export-m");
    let cache_builder = private_root.join("remc2-unity-asset-cache/build_cache.py");
    let python = std::process::Command::new("python3")
        .arg("-c")
        .arg(
            "import importlib.util,json,pathlib,sys\n\
             spec=importlib.util.spec_from_file_location('cp1_cache',sys.argv[1])\n\
             module=importlib.util.module_from_spec(spec)\n\
             spec.loader.exec_module(module)\n\
             census=module.build_source_tuple_spawn_census(\
             pathlib.Path(sys.argv[2]).read_bytes(),\
             pathlib.Path(sys.argv[3]).read_bytes())\n\
             print(json.dumps(census,sort_keys=True))",
        )
        .arg(&cache_builder)
        .arg(package.join("authored-level.bin"))
        .arg(package.join("entities.bin"))
        .output()
        .expect("run the production cache census generator");
    assert!(
        python.status.success(),
        "production cache census generator failed: {}",
        String::from_utf8_lossy(&python.stderr)
    );
    serde_json::from_slice(&python.stdout).expect("production cache census JSON")
}

#[test]
fn source_sprite_census_covers_raw_level1_chains_and_rejects_unknowns() {
    use crate::source_sprite_tmap::{
        CASTLE_DEFENSE_SHOT_PROFILES, IMPORTED_RESET_SPRITE_PROFILES, ImportedResetSpriteTuple,
        Level1AuthoredCensusRecord, Level1AuthoredCensusRow, SourceSpriteTemplateDisposition,
        authored_activation_spawn_kind, imported_reset_sprite_disposition,
    };

    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let package = private_root.join("generated/level1-export-m");
    let closure = private_root.join("generated/level1-asset-closure.json");
    let matrix_path =
        private_root.join("remc2-sim-rs/level1-conformance/level1-conformance-matrix.json");
    let owner_authored =
        std::fs::read(package.join("authored-level.bin")).expect("owner authored table");
    let matrix_bytes = std::fs::read(matrix_path).expect("canonical Level 1 matrix");
    let matrix: serde_json::Value =
        serde_json::from_slice(&matrix_bytes).expect("typed canonical matrix");
    let matrix_records = matrix["authored_census"]["records"]
        .as_object()
        .expect("typed authored records");
    let row_coverage = matrix["authored_census"]["row_coverage"]
        .as_object()
        .expect("typed authored row coverage");

    let mut row_for_index = BTreeMap::new();
    for (row_name, indices) in row_coverage {
        let row = Level1AuthoredCensusRow::parse(row_name)
            .unwrap_or_else(|error| panic!("{row_name}: {error}"));
        for value in indices.as_array().expect("row coverage is an array") {
            let index = u16::try_from(value.as_u64().expect("authored index is unsigned"))
                .expect("authored index fits u16");
            assert_eq!(
                row_for_index.insert(index, row),
                None,
                "authored index {index} appears in more than one census row"
            );
        }
    }
    assert_eq!(row_for_index.len(), 308);
    assert_eq!(matrix_records.len(), 308);
    let owner_features = parse_authored_features(&owner_authored).expect("owner authored rows");
    for (index, row) in &row_for_index {
        let feature = owner_features
            .iter()
            .find(|feature| feature.index == *index)
            .unwrap_or_else(|| panic!("owner authored row {index}"));
        let manifest = &matrix_records[&index.to_string()];
        let manifest_kind = u16::try_from(
            manifest["kind"]
                .as_u64()
                .expect("manifest kind is unsigned"),
        )
        .expect("manifest kind fits u16");
        let manifest_subtype = i16::try_from(
            manifest["subtype"]
                .as_i64()
                .expect("manifest subtype is signed"),
        )
        .expect("manifest subtype fits i16");
        let manifest_group = i16::try_from(
            manifest["activation_group"]
                .as_i64()
                .expect("manifest activation group is signed"),
        )
        .expect("manifest activation group fits i16");
        assert_eq!(
            (feature.kind, feature.subtype, feature.activation_group),
            (manifest_kind, manifest_subtype, manifest_group),
            "owner/matrix authored tuple mismatch at index {index}"
        );
        authored_activation_spawn_kind(Level1AuthoredCensusRecord {
            authored_index: *index,
            kind: manifest_kind,
            subtype: manifest_subtype,
            activation_group: manifest_group,
            row: *row,
        })
        .unwrap_or_else(|error| panic!("authored tuple {index}: {error}"));
    }
    let mut unclassified = Level1AuthoredCensusRecord {
        authored_index: 31,
        kind: 2,
        subtype: 0,
        activation_group: 1,
        row: Level1AuthoredCensusRow::Group1,
    };
    assert_eq!(
        authored_activation_spawn_kind(unclassified).unwrap(),
        Level1SourceSpawnKind::AuthoredActivationTuple
    );
    unclassified.subtype = 9;
    assert!(
        authored_activation_spawn_kind(unclassified)
            .unwrap_err()
            .contains("index=31"),
        "an in-range authored record with no concrete tuple rule must fail closed"
    );

    let world = crate::native_world::NativeWorld::load(&package, closure)
        .expect("validated Level 1 owner package");
    let observed_reset_tuples = world
        .entities()
        .iter()
        .filter(|entity| entity.active)
        .map(|entity| ImportedResetSpriteTuple {
            class: entity.class,
            model: entity.model,
            action: entity.action,
            entity_parameter_index: entity
                .parameter_relation
                .expect("active reset entity has a parameter relation"),
            particle_parameter_index: entity
                .particle_parameter_index
                .expect("active reset entity has a particle parameter"),
            animation_frame: entity.animation_frame(),
            control_flags: entity.control_flags,
        })
        .collect::<BTreeSet<_>>();
    let expected_reset_tuples = IMPORTED_RESET_SPRITE_PROFILES
        .iter()
        .map(|profile| profile.tuple)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        observed_reset_tuples, expected_reset_tuples,
        "all 177 imported rows must reduce to the exact 17-key presentation census"
    );
    for tuple in observed_reset_tuples {
        imported_reset_sprite_disposition(tuple)
            .unwrap_or_else(|error| panic!("imported reset tuple: {error}"));
    }
    let mut invalid_imported = IMPORTED_RESET_SPRITE_PROFILES[12].tuple;
    invalid_imported.particle_parameter_index = 45;
    assert!(
        imported_reset_sprite_disposition(invalid_imported)
            .unwrap_err()
            .contains("particle_parameter=45"),
        "ImportedLive must not be accepted without its exact presentation tuple"
    );

    let mission = world.level1_mission().session(10_000, 1_000);
    for (source_slot, occupant) in mission.arena.pool.occupants.iter().enumerate() {
        let Some(occupant) = occupant else {
            continue;
        };
        occupant
            .source_spawn_kind()
            .unwrap_or_else(|error| panic!("reset/activation census slot {source_slot}: {error}"));
    }

    let closed_spawns = [
        (SourceOccupant::Reserved, Level1SourceSpawnKind::Reserved),
        (
            SourceOccupant::PlayerFireball(1),
            Level1SourceSpawnKind::PlayerFireball,
        ),
        (
            SourceOccupant::ArcherArrow(1),
            Level1SourceSpawnKind::ArcherArrow,
        ),
        (
            SourceOccupant::FireflyFireball(1),
            Level1SourceSpawnKind::FireflyFireball,
        ),
        (
            SourceOccupant::CastleBuild(1),
            Level1SourceSpawnKind::CastleBuild,
        ),
        (
            SourceOccupant::CastleRoot(1),
            Level1SourceSpawnKind::CastleRoot,
        ),
        (
            SourceOccupant::CastleConstruction(1),
            Level1SourceSpawnKind::CastleConstruction,
        ),
        (
            SourceOccupant::CastleDefense(1),
            Level1SourceSpawnKind::CastleDefenseController,
        ),
        (
            SourceOccupant::CastleDefenseShot(1),
            Level1SourceSpawnKind::CastleDefenseShot,
        ),
        (
            SourceOccupant::CastleAssociation(1),
            Level1SourceSpawnKind::CastleAssociation,
        ),
        (
            SourceOccupant::Possession(1),
            Level1SourceSpawnKind::Possession,
        ),
        (
            SourceOccupant::PossessionImpact(1),
            Level1SourceSpawnKind::PossessionImpact,
        ),
        (
            SourceOccupant::GroundFire(1),
            Level1SourceSpawnKind::GroundFire,
        ),
        (
            SourceOccupant::PossessionAttraction(1),
            Level1SourceSpawnKind::PossessionAttraction,
        ),
        (
            SourceOccupant::StrongPossessionImpact(1),
            Level1SourceSpawnKind::StrongPossessionImpact,
        ),
        (
            SourceOccupant::FireballImpact(1),
            Level1SourceSpawnKind::FireballImpact,
        ),
        (
            SourceOccupant::WaterSplash(1),
            Level1SourceSpawnKind::WaterSplash,
        ),
        (
            SourceOccupant::ManaSphere(1),
            Level1SourceSpawnKind::ManaSphere,
        ),
        (
            SourceOccupant::ManaCarrier(1),
            Level1SourceSpawnKind::ManaCarrier,
        ),
        (
            SourceOccupant::DeathBurst(1),
            Level1SourceSpawnKind::DeathBurst,
        ),
        (
            SourceOccupant::PlayerDeathMarker(1),
            Level1SourceSpawnKind::PlayerDeathMarker,
        ),
        (
            SourceOccupant::SpeedTrail(1),
            Level1SourceSpawnKind::SpeedTrail,
        ),
        (
            SourceOccupant::CheckpointSmoke(1),
            Level1SourceSpawnKind::CheckpointSmoke,
        ),
        (SourceOccupant::Ambient(1), Level1SourceSpawnKind::Ambient),
        (
            SourceOccupant::MultipartSegment(1),
            Level1SourceSpawnKind::MultipartSegment,
        ),
    ];
    for (occupant, expected) in closed_spawns {
        assert_eq!(occupant.source_spawn_kind().unwrap(), expected);
    }
    for family in 0..4 {
        assert_eq!(
            SourceOccupant::SpellPickup { family }
                .source_spawn_kind()
                .unwrap(),
            Level1SourceSpawnKind::SpellPickup
        );
    }
    assert_eq!(
        SourceOccupant::SpellPickup { family: 4 }
            .source_spawn_kind()
            .unwrap_err(),
        "unknown Level 1 spell-pickup spawn tuple class=15 family=4"
    );
    assert_eq!(
        SourceOccupant::ImportedLive.source_spawn_kind().unwrap(),
        Level1SourceSpawnKind::ImportedResetTuple,
        "the enum family is only a routing tag; exact imported keys were proven above"
    );
    for (model, action, expected) in [
        (4, 33, Level1SourceSpawnKind::ResidentArcher),
        (12, 97, Level1SourceSpawnKind::ResidentBuilder),
        (13, 105, Level1SourceSpawnKind::ResidentVillager),
        (14, 113, Level1SourceSpawnKind::ResidentTrader),
    ] {
        let occupant = SourceOccupant::Resident {
            source_entity_index: 845,
            model,
            action,
        };
        assert_eq!(occupant.source_spawn_kind().unwrap(), expected);
    }
    assert_eq!(
        SourceOccupant::Resident {
            source_entity_index: 845,
            model: 13,
            action: 104,
        }
        .source_spawn_kind()
        .unwrap_err(),
        "unknown Level 1 resident spawn tuple class=5 model=13 action=104"
    );

    let generated = generated_source_sprite_census();
    assert_eq!(generated["dynamic_allocator_family_count"], 35);
    assert_eq!(generated["reset_tuple_manifest"]["tuple_count"], 17);

    let generated_reset = generated["reset_tuple_manifest"]["records"]
        .as_array()
        .expect("generated reset census is an array");
    assert_eq!(generated_reset.len(), IMPORTED_RESET_SPRITE_PROFILES.len());
    for (profile, expected) in IMPORTED_RESET_SPRITE_PROFILES.iter().zip(generated_reset) {
        let tuple = profile.tuple;
        assert_eq!(
            (
                i64::from(tuple.class),
                i64::from(tuple.model),
                i64::from(tuple.action),
                i64::from(tuple.entity_parameter_index),
                i64::from(tuple.particle_parameter_index),
                i64::from(tuple.animation_frame),
                i64::from(tuple.control_flags),
            ),
            (
                generated_i64(expected, "class"),
                generated_i64(expected, "model"),
                generated_i64(expected, "action"),
                generated_i64(expected, "source_parameter_index"),
                generated_i64(expected, "particle_parameter_index"),
                generated_i64(expected, "animation_frame"),
                generated_i64(expected, "control_flags_u32"),
            ),
            "Rust reset key must equal its production generated-census key: {expected}"
        );
        match profile.disposition {
            SourceSpriteTemplateDisposition::Render(template) => {
                assert_eq!(expected["disposition"], "Render");
                assert_eq!(
                    (
                        i64::from(template.render_parameter_index),
                        i64::from(template.base_tmap),
                        i64::from(template.render_mode),
                        i64::from(template.logical_height),
                    ),
                    (
                        generated_i64(expected, "render_parameter_index"),
                        generated_i64(expected, "base_tmap"),
                        generated_i64(expected, "render_mode"),
                        generated_i64(expected, "logical_height"),
                    ),
                    "Rust reset render profile must equal the generated profile: {expected}"
                );
                assert!(expected["excluded_reason"].is_null());
            }
            SourceSpriteTemplateDisposition::Excluded(reason) => {
                assert_eq!(expected["disposition"], "Excluded");
                assert_eq!(
                    expected["excluded_reason"],
                    format!("{reason:?}"),
                    "Rust reset exclusion reason must equal the generated reason"
                );
                for field in [
                    "render_parameter_index",
                    "base_tmap",
                    "render_mode",
                    "logical_height",
                ] {
                    assert!(
                        expected[field].is_null(),
                        "excluded reset profile unexpectedly has {field}: {expected}"
                    );
                }
            }
        }
    }

    let generated_castle = generated_castle_defense_outcomes(&generated);
    assert_eq!(generated_castle.len(), CASTLE_DEFENSE_SHOT_PROFILES.len());
    for (profile, expected) in CASTLE_DEFENSE_SHOT_PROFILES.iter().zip(generated_castle) {
        macro_rules! assert_generated_field {
            ($rust:ident, $generated:literal) => {
                assert_eq!(
                    i64::from(profile.$rust),
                    generated_i64(expected, $generated),
                    "castle-defense choice ({}, {}) field {}",
                    profile.spell_family,
                    profile.subspell,
                    $generated
                );
            };
        }
        assert_generated_field!(spell_family, "spell_family");
        assert_generated_field!(subspell, "subspell");
        assert_generated_field!(spell_life, "spell_life");
        assert_generated_field!(spell_subspell_index, "spell_subspell_index");
        assert_generated_field!(entity_class, "entity_class");
        assert_generated_field!(entity_model, "entity_model");
        assert_generated_field!(entity_action, "entity_action");
        assert_generated_field!(xclass, "xclass");
        assert_generated_field!(xmodel, "xmodel");
        assert_generated_field!(source_life_ticks, "source_life_ticks");
        assert_generated_field!(source_variant_byte, "source_variant_byte");
        assert_generated_field!(source_subspell_index, "source_subspell_index");
        assert_generated_field!(entity_parameter_index, "entity_parameter_index");
        assert_generated_field!(particle_parameter_index, "particle_parameter_index");
        assert_generated_field!(base_tmap, "base_tmap");
        assert_generated_field!(render_mode, "render_mode");
        assert_generated_field!(logical_height, "logical_height");
        assert_generated_field!(movement_speed, "movement_speed");
        assert_generated_field!(sound_id, "sound_id");
        assert_eq!(
            (
                generated_i64(expected, "class"),
                generated_i64(expected, "model"),
                generated_i64(expected, "action"),
                generated_i64(expected, "source_parameter_index"),
                generated_i64(expected, "particle_parameter_index"),
                generated_i64(expected, "render_parameter_index"),
            ),
            (
                i64::from(profile.entity_class),
                i64::from(profile.entity_model),
                i64::from(profile.entity_action),
                i64::from(profile.entity_parameter_index),
                i64::from(profile.particle_parameter_index),
                i64::from(profile.particle_parameter_index),
            ),
            "generated constructor and compositor fields must agree with the Rust profile"
        );
        assert_eq!(expected["disposition"], "Render");
        assert_eq!(expected["control_flags_u32"], 8);
        assert!(expected["excluded_reason"].is_null());
    }

    let mut heads = vec![0_i16; crate::renderable_map_chain::SOURCE_MAP_CELLS];
    heads[0x0504] = 50;
    let links = [(50, 17), (17, 81), (81, 22), (22, 90), (90, 0)];
    let raw = crate::renderable_map_chain::raw_source_map_chain_entries(&heads, |entity| {
        links
            .iter()
            .find_map(|(index, next)| (*index == entity).then_some(*next))
    })
    .unwrap();
    assert_eq!(
        raw.iter()
            .map(|entry| entry.entity_index)
            .collect::<Vec<_>>(),
        [50, 17, 81, 22, 90],
        "raw oldMapEntity traversal must retain excluded middle nodes before filtering"
    );
}
