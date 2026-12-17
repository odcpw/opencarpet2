//! Standalone authored package and transaction regressions, using the original
//! sample generator rather than installed MC2 assets.
use crate::{
    ChangeSetBuilder, DefinitionOperation as Op, PublicationFault, RequestedTiming, SemanticId,
    WorkspaceStore,
    authored_world::{AuthoredAssetKind, AuthoredWorldPackage, ImportedAuthoredAsset},
};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "magiccarpet-authored-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/salt-meadow/build_sample.py");
        let status = Command::new("python3")
            .arg(script)
            .arg(path.join("packages"))
            .status()
            .expect("run standalone sample generator");
        assert!(status.success());
        Self(path)
    }
    fn package(&self) -> AuthoredWorldPackage {
        AuthoredWorldPackage::load(
            &self.0.join("packages/salt_meadow"),
            &crate::engine_capabilities().unwrap(),
            &crate::default_catalog().unwrap(),
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn id(value: &str) -> SemanticId {
    SemanticId::parse(value).unwrap()
}
fn import(kind: AuthoredAssetKind, bytes: Vec<u8>) -> ImportedAuthoredAsset {
    ImportedAuthoredAsset {
        kind,
        content_address: format!("sha256:{:x}", Sha256::digest(&bytes)),
        bytes,
    }
}

fn write_fixture_terrain(
    fixture: &Fixture,
    planes: &[(&str, Vec<u8>)],
    configure: impl FnOnce(&mut serde_json::Value),
) {
    use std::fs;

    let root = fixture.0.join("packages/salt_meadow");
    let content = root.join("content");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("manifest.json")).unwrap()).unwrap();
    configure(&mut manifest);
    let mut package_json: serde_json::Value =
        serde_json::from_slice(&fs::read(content.join("package.json")).unwrap()).unwrap();
    let artifacts = package_json["artifacts"].as_array_mut().unwrap();
    let manifest_node = artifacts
        .iter_mut()
        .find(|entry| entry["id"] == "world.authored_manifest")
        .unwrap();
    let mut terrain_nodes = Vec::new();
    for (role, bytes) in planes {
        let id = format!("world.terrain.{role}");
        let path = format!("terrain/{role}.u8");
        manifest["terrain"][*role] = serde_json::json!(id);
        manifest_node["dependencies"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!(id));
        fs::write(content.join(&path), bytes).unwrap();
        terrain_nodes.push(serde_json::json!({
            "id": id, "kind": "world", "path": path,
            "bytes": bytes.len(), "sha256": format!("{:x}", Sha256::digest(bytes)), "dependencies": []
        }));
    }
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    let manifest_sha = format!("{:x}", Sha256::digest(&manifest_bytes));
    manifest_node["bytes"] = serde_json::json!(manifest_bytes.len());
    manifest_node["sha256"] = serde_json::json!(manifest_sha);
    fs::write(root.join("manifest.json"), &manifest_bytes).unwrap();
    fs::write(content.join("world.json"), &manifest_bytes).unwrap();
    artifacts.extend(terrain_nodes);
    package_json["provenance"]["source_sha256"] = serde_json::json!(manifest_sha);
    fs::write(
        content.join("package.json"),
        serde_json::to_vec(&package_json).unwrap(),
    )
    .unwrap();
}

#[test]
fn published_height_edit_preserves_unaffected_shading_and_authored_angles() {
    use crate::{
        authored_world::TerrainRegion,
        level_definition::TilePosition,
        terrain_shading::diagonal_shade,
    };

    let fixture = Fixture::new();
    write_fixture_terrain(
        &fixture,
        &[
            ("shade", vec![37_u8; 65_536]),
            ("angles", vec![0x88; 65_536]),
        ],
        |_| {},
    );
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let base = package.definition.clone();
    let before = package.effective_world(&base).unwrap().terrain;
    let new_height = before.ground[0].saturating_add(12);
    assert_ne!(before.ground[0], new_height);
    let store = WorkspaceStore::create(fixture.0.join("terrain"), "terrain", base.clone()).unwrap();
    let change = ChangeSetBuilder::new(
        "terrain",
        &base,
        "one_corner",
        RequestedTiming::SessionReset,
    )
    .operation(Op::SetTerrainRegion {
        region: TerrainRegion {
            origin: TilePosition { x: 0, y: 0 },
            width: 1,
            height: 1,
            heights: vec![new_height],
            materials: vec![before.material[0]],
            water: None,
        },
    })
    .build()
    .unwrap();
    let receipt = store.validate(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let published = store.active_definition().unwrap();
    let after = package.effective_world(&published).unwrap().terrain;
    assert_eq!(after.ground[0], new_height);
    assert_eq!(&after.ground[1..], &before.ground[1..]);
    assert_eq!(after.angles, before.angles);
    let mut expected_shade = before.shade.unwrap();
    expected_shade[65_535] = diagonal_shade(before.ground[65_278], new_height, true);
    expected_shade[257] = diagonal_shade(new_height, before.ground[514], true);
    assert_eq!(after.shade.unwrap(), expected_shade);
}

#[test]
fn authored_cave_start_must_fit_roof_and_avoid_blocked_cells_before_publish() {
    use crate::authored_world::PlayerStart;

    let fixture = Fixture::new();
    let mut angles = vec![0; 65_536];
    angles[127 + 128 * 256] = 8;
    write_fixture_terrain(
        &fixture,
        &[("ceiling", vec![90; 65_536]), ("angles", angles)],
        |manifest| {
            manifest["environment"] = serde_json::json!("cave");
            manifest["materials"].as_object_mut().unwrap().remove("sky");
        },
    );

    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let base = package.definition.clone();
    let store =
        WorkspaceStore::create(fixture.0.join("start"), "start", base.clone()).unwrap();
    for (key, x, z) in [("too_high", 32_768, 2_560), ("blocked", 32_512, 800)] {
        let change = ChangeSetBuilder::new("start", &base, key, RequestedTiming::SessionReset)
            .operation(Op::SetPlayerStart {
                start: PlayerStart {
                    x,
                    y: 32_768,
                    z,
                    yaw: 0,
                    pitch: 0,
                },
            })
            .build()
            .unwrap();
        let receipt = store.validate(&catalog, change).unwrap();
        assert!(!receipt.accepted, "{key}");
        assert_eq!(store.active_definition().unwrap(), base);
    }

    // The runtime permits the exact clearance boundary, so the authoring
    // validator must also admit it.
    let boundary = ChangeSetBuilder::new("start", &base, "clear", RequestedTiming::SessionReset)
        .operation(Op::SetPlayerStart {
            start: PlayerStart {
                x: 32_768,
                y: 32_768,
                z: 2_496,
                yaw: 0,
                pitch: 0,
            },
        })
        .build()
        .unwrap();
    let receipt = store.validate(&catalog, boundary.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            boundary,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    assert_eq!(
        package.effective_world(&store.active_definition().unwrap()).unwrap().player_start.z,
        2_496,
    );
}

#[test]
fn imported_sprite_and_pcm_rebind_on_published_revision_and_reopen() {
    let fixture = Fixture::new();
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let base = package.definition.clone();
    assert_eq!(
        package.effective_world(&base).unwrap().player_max_life,
        crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES.revival_max_life
    );
    let store =
        WorkspaceStore::create(fixture.0.join("workspace"), "authored_test", base.clone()).unwrap();
    let sprite_slot = id("presentation.creature.goat.sprite");
    let sound_slot = id("audio.spell.fireball.launch");
    let mut sprite: serde_json::Value =
        serde_json::from_slice(&package.presentation.sprites[&sprite_slot].bytes).unwrap();
    sprite["width"] = 2.into();
    sprite["height"] = 2.into();
    sprite["indices"] = serde_json::json!([1, 0, 0, 1]);
    let image = import(
        AuthoredAssetKind::IndexedSprite,
        serde_json::to_vec(&sprite).unwrap(),
    );
    let mut wav = package.presentation.sounds[&sound_slot].wav.to_vec();
    let last = wav.len() - 1;
    wav[last] ^= 1;
    let audio = import(AuthoredAssetKind::PcmWave, wav);
    let sprite_id = id("asset.imported.goat");
    let sound_id = id("asset.imported.launch");
    let change = ChangeSetBuilder::new(
        "authored_test",
        &base,
        "publish",
        RequestedTiming::SessionReset,
    )
    .operation(Op::ImportAuthoredAsset {
        artifact: sprite_id.clone(),
        asset: image.clone(),
    })
    .operation(Op::ImportAuthoredAsset {
        artifact: sound_id.clone(),
        asset: audio.clone(),
    })
    .operation(Op::BindAsset {
        slot: sprite_slot.clone(),
        artifact: crate::ArtifactId::parse(sprite_id.as_str()).unwrap(),
        expected_artifact: base
            .authored_asset_binding(&sprite_slot)
            .unwrap()
            .effective_artifact_id
            .map(|id| crate::ArtifactId::parse(id.as_str()).unwrap()),
    })
    .operation(Op::BindAsset {
        slot: id(crate::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID),
        artifact: crate::ArtifactId::parse(sound_id.as_str()).unwrap(),
        expected_artifact: base
            .authored_asset_binding(&sound_slot)
            .unwrap()
            .effective_artifact_id
            .map(|id| crate::ArtifactId::parse(id.as_str()).unwrap()),
    })
    .build()
    .unwrap();
    let (receipt, diff) = store.diff(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    assert_eq!(diff.len(), 4);
    let published = store
        .apply(
            &catalog,
            change.clone(),
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let reopened = WorkspaceStore::open(fixture.0.join("workspace"));
    let replayed = reopened
        .apply(
            &catalog,
            change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    assert_eq!(
        published, replayed,
        "retry must return the original publication receipt"
    );
    let current = reopened.active_definition().unwrap();
    let presentation = package.effective_presentation(&current).unwrap();
    assert_eq!(presentation.sprites[&sprite_slot].asset.width, 2);
    assert_eq!(
        presentation.sprites[&sprite_slot].content_address,
        image.content_address
    );
    assert_eq!(presentation.sounds[&sound_slot].wav.as_ref(), audio.bytes);
    assert_eq!(
        presentation.sounds[&sound_slot].content_address,
        audio.content_address
    );
    let retained = reopened
        .retained_definition(base.definition_hash())
        .unwrap()
        .unwrap();
    assert_ne!(
        package.effective_presentation(&retained).unwrap().sprites[&sprite_slot].content_address,
        image.content_address
    );
    assert_eq!(
        current
            .authored_asset_binding(&sprite_slot)
            .unwrap()
            .effective_artifact_id
            .as_ref(),
        Some(&sprite_id)
    );
    for (key, operations) in [
        (
            "stale_binding",
            vec![Op::BindAsset {
                slot: sprite_slot.clone(),
                artifact: crate::ArtifactId::parse(sprite_id.as_str()).unwrap(),
                expected_artifact: Some(crate::ArtifactId::parse("asset.earlier.goat").unwrap()),
            }],
        ),
        (
            "duplicate_alias",
            vec![
                Op::BindAuthoredAsset {
                    slot: sound_slot.clone(),
                    artifact: sound_id.clone(),
                },
                Op::BindAsset {
                    slot: id(crate::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID),
                    artifact: crate::ArtifactId::parse(sound_id.as_str()).unwrap(),
                    expected_artifact: None,
                },
            ],
        ),
    ] {
        let builder = ChangeSetBuilder::new(
            "authored_test",
            &current,
            key,
            RequestedTiming::SessionReset,
        );
        let change = operations
            .into_iter()
            .fold(builder, |builder, op| builder.operation(op))
            .build()
            .unwrap();
        let result = reopened.validate(&catalog, change).unwrap();
        assert!(!result.accepted);
        assert_eq!(
            reopened.active_definition().unwrap().definition_hash(),
            current.definition_hash()
        );
    }
    let mut bad_digest = image.clone();
    bad_digest.content_address = "sha256:bad".to_owned();
    let invalid = [
        Op::ImportAuthoredAsset {
            artifact: id("asset.bad.digest"),
            asset: bad_digest,
        },
        Op::ImportAuthoredAsset {
            artifact: id("asset.bad.wav"),
            asset: import(AuthoredAssetKind::PcmWave, vec![0; 44]),
        },
        Op::BindAuthoredAsset {
            slot: sound_slot,
            artifact: sprite_id,
        },
        Op::BindAuthoredAsset {
            slot: id("presentation.unknown.slot"),
            artifact: sound_id,
        },
        Op::BindAuthoredAsset {
            slot: sprite_slot,
            artifact: id("asset.absent"),
        },
    ];
    for (n, operation) in invalid.into_iter().enumerate() {
        let change = ChangeSetBuilder::new(
            "authored_test",
            &current,
            format!("invalid_{n}"),
            RequestedTiming::SessionReset,
        )
        .operation(operation)
        .build()
        .unwrap();
        let receipt = reopened.validate(&catalog, change).unwrap();
        assert!(!receipt.accepted, "invalid import/binding {n} was admitted");
        assert_eq!(
            reopened.active_definition().unwrap().definition_hash(),
            current.definition_hash()
        );
    }
}

#[test]
fn bee_overrides_use_source_defaults_and_reject_invalid_arithmetic() {
    use crate::authored_world::AuthoredBeeProperties;
    use crate::level_definition::BEE_CLASS_PROPERTIES;
    assert_eq!(
        AuthoredBeeProperties::default().resolve().unwrap(),
        BEE_CLASS_PROPERTIES
    );
    let tuned = AuthoredBeeProperties {
        max_life: Some(1400),
        initial_mana: Some(200),
        scan_period: Some(9),
        target_range: Some(3000),
        ..Default::default()
    }
    .resolve()
    .unwrap();
    assert_eq!(
        (
            tuned.max_life,
            tuned.initial_mana,
            tuned.scan_period,
            tuned.target_range
        ),
        (1400, 200, 9, 3000)
    );
    assert_eq!(tuned.turn_response, BEE_CLASS_PROPERTIES.turn_response);
    for value in [
        serde_json::json!({"turn_response":1}),
        serde_json::json!({"scan_period":0}),
        serde_json::json!({"target_range":65536}),
        serde_json::json!({"minimum_speed":6554}),
        serde_json::json!({"maximum_speed":16384}),
        serde_json::json!({"collision_half_width":0}),
        serde_json::json!({"max_life":0}),
    ] {
        assert!(
            serde_json::from_value::<AuthoredBeeProperties>(value)
                .map_or(true, |props| props.resolve().is_err())
        );
    }
}

#[test]
fn authored_switch_group_and_typed_world_placements_publish_atomically() {
    use crate::authored_world::{AuthoredActivationGroup, EntityClassProperties};
    use crate::level_definition::{
        CreatureKind, ItemKind, LevelEntityId, LevelEntityKind, SceneryKind, SpellKind, SwitchKind,
        TilePosition,
    };
    let fixture = Fixture::new();
    let package = fixture.package();
    let base = package.definition.clone();
    let catalog = crate::default_catalog().unwrap();
    let store =
        WorkspaceStore::create(fixture.0.join("placements"), "placement_test", base.clone())
            .unwrap();
    let entity = |name: &str| LevelEntityId::parse(name).unwrap();
    let switch = entity("entity.gate");
    let jar = entity("entity.jar");
    let stone = entity("entity.stone");
    let sphere = entity("entity.mana");
    let firefly = entity("entity.firefly");
    let group = AuthoredActivationGroup {
        id: id("group.reward"),
        trigger: switch.clone(),
        members: vec![jar.clone(), stone.clone(), sphere.clone(), firefly.clone()],
    };
    let point = TilePosition { x: 128, y: 126 };
    let change = ChangeSetBuilder::new(
        "placement_test",
        &base,
        "publish",
        RequestedTiming::SessionReset,
    )
    .operation(Op::CreateEntity {
        entity: switch.clone(),
        kind: LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger),
        position: point,
        properties: EntityClassProperties::AreaEntry { extent_tiles: 1 },
    })
    .operation(Op::CreateEntity {
        entity: jar.clone(),
        kind: LevelEntityKind::SpellPickup(SpellKind::Fireball),
        position: point,
        properties: EntityClassProperties::SpellPickup,
    })
    .operation(Op::CreateEntity {
        entity: stone.clone(),
        kind: LevelEntityKind::Scenery(SceneryKind::Stone),
        position: point,
        properties: EntityClassProperties::Scenery,
    })
    .operation(Op::CreateEntity {
        entity: sphere.clone(),
        kind: LevelEntityKind::Item(ItemKind::ManaSphere),
        position: point,
        properties: EntityClassProperties::ManaSphere {
            mana: 250,
            owned_by_player: false,
        },
    })
    .operation(Op::CreateEntity {
        entity: firefly.clone(),
        kind: LevelEntityKind::Creature(CreatureKind::Firefly),
        position: point,
        properties: EntityClassProperties::Creature { max_life: 120 },
    })
    .operation(Op::PutAuthoredActivationGroup {
        group: group.clone(),
    })
    .build()
    .unwrap();
    let (receipt, _) = store.diff(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let active = store.active_definition().unwrap();
    assert_eq!(
        package.effective_world(&active).unwrap().activation_groups,
        vec![group]
    );
    let level = active.level_definition().unwrap();
    assert!(
        level.entity(&switch).is_some()
            && level.entity(&jar).is_some()
            && level.entity(&stone).is_some()
            && level.entity(&sphere).is_some()
            && level.entity(&firefly).is_some()
    );
    let remove = ChangeSetBuilder::new(
        "placement_test",
        &active,
        "remove",
        RequestedTiming::SessionReset,
    )
    .operation(Op::RemoveEntity { entity: jar })
    .build()
    .unwrap();
    let rejected = store.validate(&catalog, remove).unwrap();
    assert!(
        !rejected.accepted,
        "a live group cannot refer to a removed member"
    );
    assert_eq!(
        store.active_definition().unwrap().definition_hash(),
        active.definition_hash()
    );
}

#[test]
fn authored_house_requires_a_footprint_and_installed_sprite_through_publication() {
    use crate::authored_house::AuthoredHouseFootprint;
    use crate::authored_world::EntityClassProperties;
    use crate::level_definition::{BuildingKind, LevelEntityId, LevelEntityKind, TilePosition};

    let fixture = Fixture::new();
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let base = package.definition.clone();
    let store = WorkspaceStore::create(fixture.0.join("houses"), "houses", base.clone()).unwrap();
    let entity = LevelEntityId::parse("entity.cottage").unwrap();
    let footprint = AuthoredHouseFootprint {
        cells: [[1, 8]; 25],
    };
    let place = |footprint, visits| Op::CreateEntity {
        entity: entity.clone(),
        kind: LevelEntityKind::Building(BuildingKind::House),
        position: TilePosition { x: 100, y: 106 },
        properties: EntityClassProperties::House {
            footprint,
            construction_visits: visits,
            life_mana_scalar: 2,
        },
    };
    let bind = Op::BindAuthoredAsset {
        slot: id("presentation.building.house.sprite"),
        artifact: package.presentation.sprites[&id("presentation.creature.goat.sprite")]
            .artifact_id
            .clone(),
    };
    for (label, expected_error, invalid) in [
        (
            "missing_sprite",
            "bound presentation.building.house.sprite",
            vec![place(footprint, 3)],
        ),
        (
            "no_construction",
            "invalid life/mana scalar or construction visits",
            vec![bind.clone(), place(footprint, 0)],
        ),
        (
            "visit_overflow",
            "visits must be in 1..=256",
            vec![bind.clone(), place(footprint, 257)],
        ),
        (
            "empty_footprint",
            "at least one active cell",
            vec![
                bind.clone(),
                place(
                    AuthoredHouseFootprint {
                        cells: [[255, 255]; 25],
                    },
                    3,
                ),
            ],
        ),
    ] {
        let change = invalid
            .into_iter()
            .fold(
                ChangeSetBuilder::new("houses", &base, label, RequestedTiming::SessionReset),
                |change, op| change.operation(op),
            )
            .build()
            .unwrap();
        let rejection = store.validate(&catalog, change).unwrap();
        assert!(!rejection.accepted, "{label}");
        assert!(rejection.diagnostics.iter().any(|error| error.message.contains(expected_error)),
            "{label}: {:?}", rejection.diagnostics);
        assert_eq!(
            store.active_definition().unwrap().definition_hash(),
            base.definition_hash()
        );
    }
    let change = ChangeSetBuilder::new("houses", &base, "place", RequestedTiming::SessionReset)
        .operation(place(footprint, 3))
        .operation(bind)
        .build()
        .unwrap();
    let (receipt, _) = store.diff(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let published = store.active_definition().unwrap();
    assert_eq!(
        package
            .effective_world(&published)
            .unwrap()
            .house_footprints[&entity],
        footprint
    );
    let house = published
        .level_definition()
        .unwrap()
        .entity(&entity)
        .unwrap()
        .house_construction()
        .unwrap();
    assert_eq!(
        (house.life_mana_scalar(), house.construction_visits()),
        (2, 3)
    );

    let remove =
        ChangeSetBuilder::new("houses", &published, "clear", RequestedTiming::SessionReset)
            .operation(Op::RemoveEntity {
                entity: entity.clone(),
            })
            .build()
            .unwrap();
    let checked = store.validate(&catalog, remove.clone()).unwrap();
    assert!(checked.accepted, "{:?}", checked.diagnostics);
    store
        .apply(
            &catalog,
            remove,
            &checked.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    assert!(
        package
            .effective_world(&store.active_definition().unwrap())
            .unwrap()
            .house_footprints
            .is_empty()
    );
}

#[test]
fn two_creature_classes_share_a_family_without_sharing_placement_health() {
    use crate::authored_class::AuthoredCreatureClass;
    use crate::authored_world::AuthoredGoatProperties;
    use crate::level_definition::LevelEntityId;
    let fixture = Fixture::new();
    // This check exercises class defaults with no placement behavior overrides.
    write_fixture_terrain(&fixture, &[], |manifest| {
        manifest.as_object_mut().unwrap().remove("goat_properties");
    });
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let store = WorkspaceStore::create(
        fixture.0.join("classes"),
        "classes",
        package.definition.clone(),
    )
    .unwrap();
    let original = LevelEntityId::parse("entity.meadow_goat").unwrap();
    let second = LevelEntityId::parse("entity.salt_ram").unwrap();
    let runner = id("class.runner");
    let ram = id("class.ram");
    let class = |speed, life| AuthoredCreatureClass::Goat {
        properties: AuthoredGoatProperties {
            speed: Some(speed),
            max_life: Some(life),
            ..Default::default()
        },
        sprite: Some(id("presentation.creature.goat.sprite")),
    };
    let create: Op = serde_json::from_value(serde_json::json!({
        "operation":"create_entity", "entity":second.as_str(), "kind":{"creature":"goat"},
        "position":{"x":129,"y":124}, "properties":{"kind":"creature","max_life":140}
    }))
    .unwrap();
    let publish = |key: &str, ops: Vec<Op>| {
        let base = store.active_definition().unwrap();
        let change = ops
            .into_iter()
            .fold(
                ChangeSetBuilder::new("classes", &base, key, RequestedTiming::SessionReset),
                |builder, op| builder.operation(op),
            )
            .build()
            .unwrap();
        let receipt = store.validate(&catalog, change.clone()).unwrap();
        assert!(receipt.accepted, "{:?}", receipt.diagnostics);
        store
            .apply(
                &catalog,
                change,
                &receipt.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
    };
    publish(
        "two_classes",
        vec![
            create,
            Op::PutCreatureClass {
                id: runner.clone(),
                class: class(17, 420),
            },
            Op::PutCreatureClass {
                id: ram.clone(),
                class: class(42, 1300),
            },
            Op::AssignCreatureClass {
                entity: original.clone(),
                class: Some(runner.clone()),
            },
            Op::AssignCreatureClass {
                entity: second.clone(),
                class: Some(ram),
            },
        ],
    );
    let current = WorkspaceStore::open(fixture.0.join("classes"))
        .active_definition()
        .unwrap();
    let world = package.effective_world(&current).unwrap();
    assert_eq!(world.goat_properties(&original).unwrap().speed, Some(17));
    assert_eq!(world.goat_properties(&second).unwrap().max_life, Some(1300));
    publish(
        "edit_runner",
        vec![Op::PutCreatureClass {
            id: runner,
            class: class(27, 600),
        }],
    );
    let edited = store.active_definition().unwrap();
    let world = package.effective_world(&edited).unwrap();
    assert_eq!(
        world.goat_properties(&original).unwrap().max_life,
        Some(600)
    );
    assert_eq!(world.goat_properties(&second).unwrap().speed, Some(42));
    publish(
        "return_to_original",
        vec![Op::AssignCreatureClass {
            entity: original.clone(),
            class: None,
        }],
    );
    let restored = package
        .effective_world(&store.active_definition().unwrap())
        .unwrap();
    let untouched = package.effective_world(&package.definition).unwrap();
    assert_eq!(
        restored.goat_properties(&original),
        untouched.goat_properties(&original)
    );
}

#[test]
fn named_classes_preserve_manifest_and_published_placement_overrides() {
    use crate::{
        authored_class::AuthoredCreatureClass,
        authored_world::{AuthoredBeeProperties, AuthoredGoatProperties},
        level_definition::LevelEntityId,
    };

    let fixture = Fixture::new();
    write_fixture_terrain(&fixture, &[], |manifest| {
        let mut bee = manifest["level_definition"]["entities"][0].clone();
        bee["id"] = "entity.meadow_bee".into();
        bee["kind"] = serde_json::json!({"creature": "bee"});
        manifest["level_definition"]["entities"]
            .as_array_mut()
            .unwrap()
            .push(bee);
        manifest["goat_properties"] = serde_json::json!({
            "entity.meadow_goat": {"speed": 21, "max_life": 140}
        });
        manifest["bee_properties"] = serde_json::json!({
            "entity.meadow_bee": {"attack_damage": 33, "max_life": 180}
        });
        manifest["classes"] = serde_json::json!({
            "variants": {
                "class.runner": {"family": "goat", "properties": {"speed": 40, "perception_radius": 500, "max_life": 400}},
                "class.stinger": {"family": "bee", "properties": {"attack_damage": 70, "scan_period": 13, "max_life": 600}}
            },
            "placements": {"entity.meadow_goat": "class.runner", "entity.meadow_bee": "class.stinger"}
        });
    });
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let store = WorkspaceStore::create(
        fixture.0.join("precedence"),
        "precedence",
        package.definition.clone(),
    )
    .unwrap();
    let goat = LevelEntityId::parse("entity.meadow_goat").unwrap();
    let bee = LevelEntityId::parse("entity.meadow_bee").unwrap();
    let goat_class = id("class.runner");
    let bee_class = id("class.stinger");
    // Omitted inheritance policy preserves already published v1 semantics.
    let legacy = package.effective_world(&package.definition).unwrap();
    assert_eq!(legacy.goat_properties(&goat).unwrap().speed, Some(40));
    assert_eq!(legacy.goat_properties(&goat).unwrap().max_life, Some(400));
    assert_eq!(legacy.bee_properties(&bee).unwrap().attack_damage, 70);
    assert_eq!(legacy.bee_properties(&bee).unwrap().max_life, 600);
    let change = ChangeSetBuilder::new(
        "precedence",
        &package.definition,
        "classes",
        RequestedTiming::SessionReset,
    )
    .operation(Op::PutCreatureClass {
        id: goat_class.clone(),
        class: AuthoredCreatureClass::Goat {
            properties: AuthoredGoatProperties {
                speed: Some(40),
                perception_radius: Some(500),
                max_life: Some(400),
                ..Default::default()
            },
            sprite: None,
        },
    })
    .operation(Op::PutCreatureClass {
        id: bee_class.clone(),
        class: AuthoredCreatureClass::Bee {
            properties: AuthoredBeeProperties {
                attack_damage: Some(70),
                scan_period: Some(13),
                max_life: Some(600),
                ..Default::default()
            },
            sprite: None,
        },
    })
    .operation(Op::AssignCreatureClass {
        entity: goat.clone(),
        class: Some(goat_class),
    })
    .operation(Op::AssignCreatureClass {
        entity: bee.clone(),
        class: Some(bee_class),
    })
    .operation(Op::SetGoatProperties {
        entity: goat.clone(),
        properties: AuthoredGoatProperties {
            decision_cadence: Some(7),
            ..Default::default()
        },
    })
    .operation(Op::SetBeeProperties {
        entity: bee.clone(),
        properties: AuthoredBeeProperties {
            target_range: Some(2_000),
            ..Default::default()
        },
    })
    .build()
    .unwrap();
    let receipt = store.validate(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let reopened = WorkspaceStore::open(fixture.0.join("precedence"))
        .active_definition()
        .unwrap();
    let world = package.effective_world(&reopened).unwrap();
    let goat = world.goat_properties(&goat).unwrap();
    assert_eq!(goat.max_life, Some(140));
    assert_eq!(
        (goat.speed, goat.perception_radius, goat.decision_cadence),
        (Some(21), Some(500), Some(7))
    );
    let bee = world.bee_properties(&bee).unwrap();
    assert_eq!(bee.max_life, 180);
    assert_eq!(
        (bee.attack_damage, bee.scan_period, bee.target_range),
        (33, 13, 2_000)
    );
    assert_eq!(
        package
            .effective_world(&package.definition)
            .unwrap()
            .goat_properties(&LevelEntityId::parse("entity.meadow_goat").unwrap())
            .unwrap()
            .speed,
        Some(40)
    );
}

#[test]
fn explicit_health_survives_later_class_changes_and_reopen() {
    use crate::{
        authored_class::AuthoredCreatureClass, authored_world::AuthoredGoatProperties,
        level_definition::LevelEntityId,
    };
    let fixture = Fixture::new();
    write_fixture_terrain(&fixture, &[], |manifest| {
        manifest.as_object_mut().unwrap().remove("goat_properties");
    });
    let package_path = fixture.0.join("packages/salt_meadow/content/package.json");
    let mut package_json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&package_path).unwrap()).unwrap();
    package_json["requires_capabilities"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"id": crate::GOAT_MAX_LIFE_CAPABILITY_ID, "exact_version": 1}));
    std::fs::write(&package_path, serde_json::to_vec(&package_json).unwrap()).unwrap();
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let store = WorkspaceStore::create(
        fixture.0.join("health-owner"),
        "health-owner",
        package.definition.clone(),
    )
    .unwrap();
    let goat = LevelEntityId::parse("entity.meadow_goat").unwrap();
    let class_id = id("class.ram");
    let class = |life| AuthoredCreatureClass::Goat {
        properties: AuthoredGoatProperties {
            max_life: Some(life),
            ..Default::default()
        },
        sprite: None,
    };
    let publish = |key: &str, ops: Vec<Op>| {
        let base = store.active_definition().unwrap();
        let change = ops
            .into_iter()
            .fold(
                ChangeSetBuilder::new("health-owner", &base, key, RequestedTiming::SessionReset),
                |b, op| b.operation(op),
            )
            .build()
            .unwrap();
        let receipt = store.validate(&catalog, change.clone()).unwrap();
        assert!(receipt.accepted, "{:?}", receipt.diagnostics);
        store
            .apply(
                &catalog,
                change,
                &receipt.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
    };
    publish(
        "class",
        vec![
            Op::PutCreatureClass {
                id: class_id.clone(),
                class: class(400),
            },
            Op::AssignCreatureClass {
                entity: goat.clone(),
                class: Some(class_id.clone()),
            },
        ],
    );
    publish(
        "placement",
        vec![Op::SetEntityMaxLife {
            entity: goat.clone(),
            max_life: 750,
            expected_max_life: None,
        }],
    );
    let prior = store.active_definition().unwrap();
    publish(
        "class_update",
        vec![Op::PutCreatureClass {
            id: class_id,
            class: class(900),
        }],
    );
    let reopened = WorkspaceStore::open(fixture.0.join("health-owner"))
        .active_definition()
        .unwrap();
    for revision in [&prior, &reopened] {
        assert_eq!(
            package
                .effective_world(revision)
                .unwrap()
                .goat_properties(&goat)
                .unwrap()
                .max_life,
            Some(750)
        );
    }
}

#[test]
fn published_flow_retains_previous_catalog_and_rejects_a_foreign_mission() {
    let fixture = Fixture::new();
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let store = WorkspaceStore::create(
        fixture.0.join("flow-workspace"),
        "flow",
        package.definition.clone(),
    )
    .unwrap();
    let original = package.definition.runtime_flow().unwrap();
    let mut value = serde_json::to_value(original).unwrap();
    value["game_id"] = "game.stillwater".into();
    value["presentation"]["title_cue"] = "presentation.stillwater.title".into();
    let flow: crate::runtime_flow::RuntimeFlowDefinition =
        serde_json::from_value(value.clone()).unwrap();
    let publish = |key, value| {
        ChangeSetBuilder::new(
            "flow",
            &package.definition,
            key,
            RequestedTiming::SessionReset,
        )
        .operation(Op::SetRuntimeFlow { flow: value })
        .build()
        .unwrap()
    };
    value["bound_level_id"] = "level.cloudwell".into();
    let foreign = publish("foreign", serde_json::from_value(value).unwrap());
    assert!(!store.validate(&catalog, foreign).unwrap().accepted);
    let change = publish("stillwater", flow.clone());
    let validation = store.validate(&catalog, change.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &validation.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let active = store.active_definition().unwrap();
    assert_eq!(active.runtime_flow(), Some(&flow));
    assert_eq!(
        active.package_graph_hash(),
        package.definition.package_graph_hash()
    );
    assert_ne!(
        active.definition_hash(),
        package.definition.definition_hash()
    );
    package.effective_world(&active).unwrap();
    assert_eq!(
        store.definition_for_catalog(original).unwrap().unwrap(),
        package.definition
    );
    assert_eq!(
        store.definition_for_catalog(&flow).unwrap().unwrap(),
        active
    );
}

#[test]
fn typed_and_package_audio_bindings_publish_and_reopen() {
    use crate::asset_slot::{AssetSlot, SemanticAudioEvent};

    let fixture = Fixture::new();
    let manifest_path = fixture.0.join("packages/salt_meadow/manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    manifest["presentation"]["sounds"].as_array_mut().unwrap().push(serde_json::json!({
        "slot": "audio.package.bell",
        "artifact": "asset.sound.ember",
    }));
    let document = serde_json::to_vec(&manifest).unwrap();
    std::fs::write(&manifest_path, &document).unwrap();
    let content = fixture.0.join("packages/salt_meadow/content");
    std::fs::write(content.join("world.json"), &document).unwrap();
    let package_path = content.join("package.json");
    let mut package_manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&package_path).unwrap()).unwrap();
    let digest = format!("{:x}", Sha256::digest(&document));
    package_manifest["provenance"]["source_sha256"] = digest.clone().into();
    let world = package_manifest["artifacts"].as_array_mut().unwrap().iter_mut()
        .find(|node| node["id"] == "world.authored_manifest").unwrap();
    world["sha256"] = digest.into();
    world["bytes"] = document.len().into();
    std::fs::write(package_path, serde_json::to_vec(&package_manifest).unwrap()).unwrap();
    let package = fixture.package();
    let catalog = crate::default_catalog().unwrap();
    let base = package.definition.clone();
    let known = id("audio.spell.fireball.launch");
    let custom = id("audio.package.bell");
    assert_eq!(AssetSlot::compiled(&known), Some(AssetSlot::AudioSample(SemanticAudioEvent::FireballLaunch)));
    assert_eq!(SemanticAudioEvent::from_id(&known).unwrap().as_str(), known.as_str());
    let events = [
        SemanticAudioEvent::FireballLaunch, SemanticAudioEvent::FireballImpact, SemanticAudioEvent::FireballPickup,
        SemanticAudioEvent::GoatBleat, SemanticAudioEvent::BeeAcquire, SemanticAudioEvent::BeeContact,
        SemanticAudioEvent::DragonAttack, SemanticAudioEvent::DragonFireballImpact,
        SemanticAudioEvent::FireflyCharge, SemanticAudioEvent::FireflyFireballImpact,
        SemanticAudioEvent::ArcherArrowLaunch, SemanticAudioEvent::ArcherArrowReflect,
        SemanticAudioEvent::SkeletonArrowLaunch, SemanticAudioEvent::SkeletonArrowReflect,
        SemanticAudioEvent::DeathBurst, SemanticAudioEvent::WaterSplash, SemanticAudioEvent::Impact,
    ];
    let mut names = std::collections::BTreeSet::new();
    for event in events {
        let event_id = id(event.as_str());
        assert!(names.insert(event_id.clone()), "distinct semantic audio event");
        assert_eq!(SemanticAudioEvent::from_id(&event_id), Some(event));
        assert_eq!(SemanticAudioEvent::from_event_name(event.event_name()), Some(event));
        assert_eq!(AssetSlot::compiled(&event_id), Some(AssetSlot::AudioSample(event)));
    }
    assert_eq!(AssetSlot::compiled(&custom), None);
    for slot in [&known, &custom] {
        assert_eq!(base.authored_asset_binding(slot).unwrap().artifact_kind, AuthoredAssetKind::PcmWave);
    }

    let mut wav = package.presentation.sounds[&known].wav.to_vec();
    let last = wav.len() - 1;
    wav[last] ^= 1;
    let audio = import(AuthoredAssetKind::PcmWave, wav);
    let audio_id = id("asset.imported.shared_audio");
    let store = WorkspaceStore::create(
        fixture.0.join("audio-workspace"),
        "audio_test",
        base.clone(),
    )
    .unwrap();
    let mut change = ChangeSetBuilder::new(
        "audio_test",
        &base,
        "bind-known-and-custom",
        RequestedTiming::SessionReset,
    )
    .operation(Op::ImportAuthoredAsset {
        artifact: audio_id.clone(),
        asset: audio.clone(),
    });
    for slot in [&known, &custom] {
        let expected = base.authored_asset_binding(slot).unwrap().effective_artifact_id.unwrap();
        change = change.operation(Op::BindAsset {
            slot: slot.clone(),
            artifact: crate::ArtifactId::parse(audio_id.as_str()).unwrap(),
            expected_artifact: Some(crate::ArtifactId::parse(expected.as_str()).unwrap()),
        });
    }
    let change = change.build().unwrap();
    let receipt = store.validate(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let reopened = WorkspaceStore::open(fixture.0.join("audio-workspace"));
    let definition = reopened.active_definition().unwrap();
    let resolved = package.effective_presentation(&definition).unwrap();
    for slot in [&known, &custom] {
        assert_eq!(resolved.sounds[slot].wav.as_ref(), audio.bytes);
        assert_eq!(resolved.sounds[slot].content_address, audio.content_address);
        assert_eq!(definition.authored_asset_binding(slot).unwrap().effective_artifact_id.as_ref(), Some(&audio_id));
    }
    let retained = reopened.retained_definition(base.definition_hash()).unwrap().unwrap();
    let original = package.effective_presentation(&retained).unwrap();
    assert_ne!(original.sounds[&known].content_address, audio.content_address);
    assert_eq!(original.sounds[&known].content_address, original.sounds[&custom].content_address);
}

#[test]
fn visual_profile_defaults_to_classic_and_round_trips() {
    use crate::authored_world::{AuthoredSkyMode, AuthoredVisualProfile};
    let profile: AuthoredVisualProfile = serde_json::from_str("{}").unwrap();
    assert_eq!(profile, AuthoredVisualProfile::default());
    assert_eq!(profile.sky_mode, AuthoredSkyMode::Classic);
    assert!(!profile.reflections && !profile.dynamic_lighting && !profile.voxels_enabled);
    let enhanced: AuthoredVisualProfile = serde_json::from_str(r#"{"resolution_hint":[640,480],"reflections":true,"sky_mode":"enhanced"}"#).unwrap();
    assert_eq!(enhanced.resolution_hint, Some([640, 480]));
    assert_eq!(enhanced.sky_mode, AuthoredSkyMode::Enhanced);
    assert_eq!(serde_json::from_str::<AuthoredVisualProfile>(&serde_json::to_string(&enhanced).unwrap()).unwrap(), enhanced);
}
