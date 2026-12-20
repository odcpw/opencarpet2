use super::*;
use crate::{ChangeSet, ChangeSetBuilder, PublicationFault, RequestedTiming, SemanticAudioEvent, WorkspaceStore};
use serde_json::json;

const WORKSPACE: &str = "campaign-presentation";

fn id(value: &str) -> SemanticId {
    SemanticId::parse(value).unwrap()
}

fn owner_definition() -> GameDefinition {
    let source = "a".repeat(64);
    let package = crate::adapter::game_package(
        "mc2.campaign",
        1,
        [
            "engine.spell.projectile",
            crate::GOAT_MAX_LIFE_CAPABILITY_ID,
            crate::BEE_MAX_LIFE_CAPABILITY_ID,
        ]
        .into_iter()
        .map(|capability| crate::RequiredCapability {
            id: id(capability),
            exact_version: 1,
        })
        .collect(),
        vec![
            crate::adapter::artifact_node(
                "campaign.world",
                crate::ArtifactKind::World,
                "campaign/synthetic.json",
                &source,
                10,
                &[],
            )
            .unwrap(),
        ],
        Vec::new(),
        crate::adapter::owner_provenance(&source).unwrap(),
    )
    .unwrap();
    GameDefinition::from_package(
        package,
        &crate::engine_capabilities().unwrap(),
        &crate::default_catalog().unwrap(),
    )
    .unwrap()
    .with_level_definition(crate::adapter::build_level_definition(vec![], vec![], vec![]).unwrap())
}

fn sprite(alpha: u8, max_bytes: u32) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema": crate::INDEXED_SPRITE_SCHEMA,
        "kind": "indexed_sprite",
        "runtime_format": "indexed8-rgba8/v1",
        "width": 2,
        "height": 2,
        "frame_count": 1,
        "palette_rgba8": [0, 0, 0, 0, 10, 150, 200, alpha],
        "color_contract": "srgb-straight-alpha-rgba8",
        "frame_duration_ms": 0,
        "origin": "center",
        "coordinates": "x_right_y_down",
        "dependencies": [],
        "budgets": {"max_bytes": max_bytes, "max_frames": 1, "max_palette_colors": 2, "max_pixels": 4},
        "indices": [0, 1, 1, 0],
    }))
    .unwrap()
}

fn wave(sample: i16) -> Vec<u8> {
    let mut bytes = b"RIFF\x26\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00".to_vec();
    bytes.extend(22_050_u32.to_le_bytes());
    bytes.extend(44_100_u32.to_le_bytes());
    bytes.extend(b"\x02\x00\x10\x00data\x02\x00\x00\x00");
    bytes.extend(sample.to_le_bytes());
    bytes
}

fn import(asset: &str, kind: AuthoredAssetKind, bytes: Vec<u8>) -> DefinitionOperation {
    DefinitionOperation::ImportAuthoredAsset {
        artifact: id(asset),
        asset: ImportedAuthoredAsset {
            kind,
            content_address: format!("sha256:{:x}", Sha256::digest(&bytes)),
            bytes,
        },
    }
}

fn bind(slot: &str, asset: &str) -> DefinitionOperation {
    DefinitionOperation::BindAuthoredAsset {
        slot: id(slot),
        artifact: id(asset),
    }
}

fn changes(
    definition: &GameDefinition,
    name: &str,
    operations: impl IntoIterator<Item = DefinitionOperation>,
) -> ChangeSet {
    let builder = ChangeSetBuilder::new(WORKSPACE, definition, name, RequestedTiming::SessionReset);
    operations
        .into_iter()
        .fold(builder, ChangeSetBuilder::operation)
        .build()
        .unwrap()
}

#[test]
fn campaign_workspace_publishes_and_retains_exact_presentation_assets() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("mc2-presentation-{}-{stamp}", std::process::id()));
    let base = owner_definition();
    let store = WorkspaceStore::create(&root, WORKSPACE, base.clone()).unwrap();
    let catalog = crate::default_catalog().unwrap();
    let launch = SemanticAudioEvent::FireballLaunch.as_str();
    let first_wave = wave(4100);
    let first_changes = changes(
        &base,
        "campaign-presentation-first",
        [
            import(
                "custom.fireball",
                AuthoredAssetKind::IndexedSprite,
                sprite(255, 2048),
            ),
            bind(FIREBALL_PROJECTILE, "custom.fireball"),
            import(
                "custom.launch",
                AuthoredAssetKind::PcmWave,
                first_wave.clone(),
            ),
            bind(crate::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID, "custom.launch"),
            bind(CampaignSpellAudioRole::SpeedCast.as_str(), "custom.launch"),
            bind("presentation.spell.speed.pickup", "custom.fireball"),
        ],
    );
    let (validation, diff) = store.diff(&catalog, first_changes.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    assert_eq!(diff.len(), 6);
    assert!(
        diff.iter()
            .all(|entry| entry.before == SemanticValue::Structured(serde_json::Value::Null))
    );
    store
        .apply(
            &catalog,
            first_changes,
            &validation.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let first = store.active_definition().unwrap();
    let visual = first.presentation_asset(&id(FIREBALL_PROJECTILE)).unwrap();
    assert_eq!(visual.asset.indices, [0, 1, 1, 0]);
    let (audio, source_bytes) = first.mc2_fireball_launch_override().unwrap().unwrap();
    assert_eq!(source_bytes, first_wave.as_slice());
    assert_eq!(audio.asset.sample_rate, 22_050);
    assert_eq!(audio.asset.frame_count, 1);
    let (_, speed_bytes) = first.mc2_spell_audio_override(CampaignSpellAudioRole::SpeedCast)
        .unwrap().unwrap();
    assert_eq!(speed_bytes, first_wave.as_slice());
    let pickup_visuals = first.mc2_spell_pickup_visuals().unwrap();
    assert_eq!(pickup_visuals[&SpellKind::Speed].asset.indices, [0, 1, 1, 0]);

    let before = store.state_bytes().unwrap();
    let mut malformed_wave = wave(3500);
    malformed_wave.pop();
    for (name, ops) in [
        (
            "campaign-invalid-audio",
            vec![import(
                "custom.invalid",
                AuthoredAssetKind::PcmWave,
                malformed_wave,
            )],
        ),
        (
            "campaign-invalid-kind",
            vec![bind(launch, "custom.fireball")],
        ),
        (
            "campaign-missing-asset",
            vec![bind(launch, "custom.missing")],
        ),
        (
            "campaign-over-budget",
            vec![import(
                "custom.over_budget",
                AuthoredAssetKind::IndexedSprite,
                sprite(255, 1),
            )],
        ),
        (
            "campaign-invalid-alpha",
            vec![
                import(
                    "custom.translucent",
                    AuthoredAssetKind::IndexedSprite,
                    sprite(127, 2048),
                ),
                bind(FIREBALL_PROJECTILE, "custom.translucent"),
            ],
        ),
    ] {
        let request = changes(&first, name, ops);
        let validation = store.validate(&catalog, request.clone()).unwrap();
        assert!(!validation.accepted, "{name}");
        assert!(
            store
                .apply(
                    &catalog,
                    request,
                    &validation.receipt_hash,
                    PublicationFault::None
                )
                .is_err()
        );
        assert_eq!(store.state_bytes().unwrap(), before);
    }

    let second_wave = wave(-2400);
    let second_changes = changes(
        &first,
        "campaign-presentation-second",
        [
            import(
                "custom.launch_second",
                AuthoredAssetKind::PcmWave,
                second_wave.clone(),
            ),
            bind(launch, "custom.launch_second"),
        ],
    );
    let validation = store.validate(&catalog, second_changes.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    assert!(
        store
            .apply(
                &catalog,
                second_changes.clone(),
                &validation.receipt_hash,
                PublicationFault::BeforeCommit,
            )
            .is_err()
    );
    assert_eq!(store.state_bytes().unwrap(), before);
    store
        .apply(
            &catalog,
            second_changes,
            &validation.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();

    let reopened = WorkspaceStore::open(&root);
    let current = reopened.active_definition().unwrap();
    let earlier = reopened
        .retained_definition(first.definition_hash())
        .unwrap()
        .unwrap();
    let original = reopened
        .retained_definition(base.definition_hash())
        .unwrap()
        .unwrap();
    current
        .verify_semantic_variant_of(&original, &catalog)
        .unwrap();
    assert_eq!(current.artifact_graph_hash(), base.artifact_graph_hash());
    assert_eq!(
        current.mc2_fireball_launch_override().unwrap().unwrap().1,
        second_wave.as_slice()
    );
    assert_eq!(
        earlier.mc2_fireball_launch_override().unwrap().unwrap().1,
        first_wave.as_slice()
    );
    assert!(original.mc2_fireball_launch_override().unwrap().is_none());
    assert!(
        original
            .mc2_fireball_projectile_override()
            .unwrap()
            .is_none()
    );
    let wire: serde_json::Value = serde_json::from_slice(&reopened.state_bytes().unwrap()).unwrap();
    assert_eq!(wire["retained_payloads"].as_object().unwrap().len(), 3);
    let visual_digest = visual.content_address.strip_prefix("sha256:").unwrap();
    assert_eq!(
        wire["definition_import_refs"][first.definition_hash()]["custom.fireball"],
        visual_digest
    );
    assert_eq!(
        wire["definition_import_refs"][current.definition_hash()]["custom.fireball"],
        visual_digest
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn campaign_class_sprite_layouts_are_validated_after_asset_and_class_edits() {
    use crate::authored_class::AuthoredCreatureClass;

    let base = owner_definition();
    let catalog = crate::default_catalog().unwrap();
    let goat_slot = "presentation.class.goat_variant.sprite";
    let bee_slot = "presentation.class.bee_variant.sprite";
    let goat = DefinitionOperation::PutCreatureClass {
        id: id("class.goat_variant"),
        class: AuthoredCreatureClass::Goat {
            properties: Default::default(),
            sprite: Some(id(goat_slot)),
        },
    };
    let bee = DefinitionOperation::PutCreatureClass {
        id: id("class.bee_variant"),
        class: AuthoredCreatureClass::Bee {
            properties: Default::default(),
            sprite: Some(id(bee_slot)),
        },
    };
    let art = |frames: usize| {
        let mut asset: serde_json::Value = serde_json::from_slice(&sprite(255, 2048)).unwrap();
        asset["frame_count"] = json!(frames);
        asset["frame_duration_ms"] = json!(1);
        asset["budgets"]["max_frames"] = json!(frames);
        asset["budgets"]["max_pixels"] = json!(frames * 4);
        asset["indices"] = json!([0, 1, 1, 0].repeat(frames));
        serde_json::to_vec(&asset).unwrap()
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("mc2-class-sprites-{}-{stamp}", std::process::id()));
    let store = WorkspaceStore::create(&root.join("sprites"), WORKSPACE, base.clone()).unwrap();

    let first = changes(
        &base,
        "bind-class-sprites",
        [
            goat.clone(),
            bee.clone(),
            import(
                "custom.goat.sprite",
                AuthoredAssetKind::IndexedSprite,
                art(15),
            ),
            import(
                "custom.bee.sprite",
                AuthoredAssetKind::IndexedSprite,
                art(8),
            ),
            bind(goat_slot, "custom.goat.sprite"),
            bind(bee_slot, "custom.bee.sprite"),
        ],
    );
    let check = store.validate(&catalog, first.clone()).unwrap();
    assert!(check.accepted, "{:?}", check.diagnostics);
    store
        .apply(&catalog, first, &check.receipt_hash, PublicationFault::None)
        .unwrap();
    let retained = store.active_definition().unwrap();
    assert_eq!(
        retained
            .presentation_asset(&id(goat_slot))
            .unwrap()
            .asset
            .frame_count,
        15
    );
    assert_eq!(
        retained
            .presentation_asset(&id(bee_slot))
            .unwrap()
            .asset
            .frame_count,
        8
    );

    let swapped = changes(
        &retained,
        "swap-incompatible-class-sprites",
        [bind(goat_slot, "custom.bee.sprite")],
    );
    let check = store.validate(&catalog, swapped).unwrap();
    assert!(
        !check.accepted,
        "eight Bee directions cannot replace all Goat direction frames"
    );

    let unbound = changes(&base, "class-cannot-use-unbound-sprite", [goat]);
    let unbound_store = WorkspaceStore::create(&root.join("unbound"), WORKSPACE, base).unwrap();
    let check = unbound_store.validate(&catalog, unbound).unwrap();
    assert!(
        !check.accepted,
        "class cannot promise a sprite without a retained asset"
    );
    std::fs::remove_dir_all(root).unwrap();
}
