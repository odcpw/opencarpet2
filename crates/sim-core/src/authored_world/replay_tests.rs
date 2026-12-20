use super::*;
use sim_definition::{
    ChangeSetBuilder, DefinitionOperation as Op, PublicationFault, RequestedTiming, SemanticId,
    WorkspaceStore,
    authored_world::{AuthoredAssetKind, AuthoredWorldPackage, ImportedAuthoredAsset},
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

#[path = "delivery_tests.rs"]
mod delivery;

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/authored-map-fixtures")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&root).unwrap();
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/salt-meadow/build_sample.py");
        assert!(
            Command::new("python3")
                .arg(script)
                .arg(root.join("packages"))
                .status()
                .unwrap()
                .success()
        );
        Self(root)
    }

    fn write_manifest(package: &Path, manifest: &serde_json::Value) {
        let bytes = serde_json::to_vec(manifest).unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let content_path = package.join("content/package.json");
        let mut content: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&content_path).unwrap()).unwrap();
        let artifact = content["artifacts"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|node| node["path"] == "world.json")
            .unwrap();
        artifact["bytes"] = bytes.len().into();
        artifact["sha256"] = digest.clone().into();
        content["provenance"]["source_sha256"] = digest.into();
        for path in ["manifest.json", "content/world.json"] {
            std::fs::write(package.join(path), &bytes).unwrap();
        }
        std::fs::write(content_path, serde_json::to_vec(&content).unwrap()).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn guard(runtime: &GameRuntime<AuthoredMission>) -> RuntimeGuard {
    let identity = runtime.identity();
    RuntimeGuard {
        runtime_id: identity.runtime_id,
        generation: identity.generation,
    }
}
fn map_guard(runtime: &GameRuntime<AuthoredMission>) -> crate::game_session::SessionGuard {
    crate::game_session::SessionGuard {
        session_id: runtime.identity().runtime_id,
        generation: 0,
        expected_tick: 0,
    }
}

#[test]
fn published_wizard_class_recovers_owner_free_from_a_saved_fall() {
    use sim_definition::level_definition::{PlayerKind, WizardClassProperties};

    let fixture = Fixture::new();
    let catalog = sim_definition::default_catalog().unwrap();
    let package = Arc::new(AuthoredWorldPackage::load(
        &fixture.0.join("packages/salt_meadow"),
        &sim_definition::engine_capabilities().unwrap(), &catalog,
    ).unwrap());
    let base = &package.definition;
    let store = WorkspaceStore::create(fixture.0.join("wizard-workspace"), "meadow-wizard", base.clone()).unwrap();
    let change = ChangeSetBuilder::new("meadow-wizard", base, "wizard-rules", RequestedTiming::SessionReset)
        .operation(Op::SetWizardClass { kind: PlayerKind::Human, properties: WizardClassProperties {
            max_life: Some(1_234), base_mana_capacity: Some(678), initial_mana: Some(321), revival_wait_visits: Some(3),
        } }).build().unwrap();
    let validation = store.validate(&catalog, change.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    store.apply(&catalog, change, &validation.receipt_hash, PublicationFault::None).unwrap();
    let definition = store.active_definition().unwrap();
    let mut mission = AuthoredMission::open(&definition, package.clone()).unwrap();
    assert_eq!((mission.player_life, mission.mana, mission.world.player_mana_capacity), (1_234, 321, 678));
    // Deliver one lethal mailbox payload from the live authored opponent.
    mission.player_attacker = mission.live.values().next().unwrap().slot;
    mission.player_damage = 1_235;
    for _ in 0..128 {
        mission.advance(PlayerCommand::default()).unwrap();
        if mission.recovery.grounded_visits == 1 { break; }
    }
    assert_eq!((mission.player_life, mission.recovery.grounded_visits), (-1, 1));
    let bytes = crate::authored_world::world_state::encode(&mission).unwrap();
    let saved: crate::authored_world::world_state::StoredMission = crate::game_runtime::world_save::decode_world(&bytes).unwrap();
    let mut restored = AuthoredMission::open(&definition, package).unwrap();
    saved.install(&mut restored).unwrap();
    for expected_life in [-1, 1_234] {
        mission.advance(PlayerCommand::default()).unwrap();
        restored.advance(PlayerCommand::default()).unwrap();
        assert_eq!(restored.player_life, expected_life);
        assert_eq!(mission.receipt(), restored.receipt());
    }
    assert_eq!(restored.mana, 678);
}

#[test]
fn authored_cave_creature_group_fireball_and_world_restore() {
    use crate::Position;
    use serde_json::{Value, json};
    use sim_definition::level_definition::CreatureKind;

    let fixture = Fixture::new();
    let dir = fixture.0.join("packages/salt_meadow");
    let content_file = dir.join("content/package.json");
    let mut content: Value = serde_json::from_slice(&std::fs::read(&content_file).unwrap()).unwrap();
    let ceiling = vec![80_u8; 256 * 256];
    std::fs::write(dir.join("content/terrain/ceiling.u8"), &ceiling).unwrap();
    content["artifacts"].as_array_mut().unwrap().push(json!({
        "id":"world.terrain.ceiling", "kind":"world", "path":"terrain/ceiling.u8",
        "sha256":format!("{:x}", Sha256::digest(&ceiling)),
        "bytes":ceiling.len(), "dependencies":[]
    }));
    std::fs::write(&content_file, serde_json::to_vec(&content).unwrap()).unwrap();

    let mut manifest: Value = serde_json::from_slice(
        &std::fs::read(dir.join("manifest.json")).unwrap(),
    ).unwrap();
    manifest["environment"] = json!("cave");
    manifest["materials"].as_object_mut().unwrap().remove("sky");
    manifest["terrain"]["ceiling"] = json!("world.terrain.ceiling");
    manifest.as_object_mut().unwrap().remove("goat_properties");
    let entity = &mut manifest["level_definition"]["entities"][0];
    entity["kind"] = json!({"creature":"creature_24"});
    entity["creature_health"] = json!({
        "default_max_life":16_000, "max_life":16_000, "max_life_access":"session_reset"
    });
    for field in ["condition", "default_condition"] {
        manifest["level_definition"]["objectives"][0][field] = json!({"no_living_creatures":"creature_24"});
    }
    let gate = json!({"x":128,"y":128});
    manifest["level_definition"]["entities"].as_array_mut().unwrap().push(json!({
        "id":"entity.gate", "kind":{"switch":"area_entry_trigger"},
        "default_position":gate, "position":gate,
        "switch_overlap":{"default_overlap_extent_tiles":2,"overlap_extent_tiles":2}
    }));
    manifest["activation_groups"] = json!([{
        "id":"group.cave_guards", "trigger":"entity.gate", "members":["entity.meadow_goat"]
    }]);
    manifest["presentation"]["sprites"].as_array_mut().unwrap().push(json!({
        "slot":"presentation.class.cave_guard.sprite", "artifact":"asset.fireball.ember"
    }));
    manifest["classes"] = json!({
        "variants":{"class.cave_guard":{"family":"creature_24","properties":{
            "max_life":30,"initial_speed":54,"maximum_speed":36,"attack_damage":900,
            "target_range":2400,"scan_period":5
        },
            "sprite":"presentation.class.cave_guard.sprite"}},
        "placements":{"entity.meadow_goat":"class.cave_guard"}
    });
    Fixture::write_manifest(&dir, &manifest);
    let package = Arc::new(AuthoredWorldPackage::load(
        &dir, &sim_definition::engine_capabilities().unwrap(), &sim_definition::default_catalog().unwrap(),
    ).unwrap());
    let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    assert!(mission.cave_creatures.rows.is_empty());
    assert_eq!(mission.pending_creatures(CreatureKind::Creature24), 1);
    for _ in 0..8 {
        mission.advance(PlayerCommand::default()).unwrap();
        if !mission.cave_creatures.rows.is_empty() {
            break;
        }
    }
    let (&slot, creature) = mission.cave_creatures.rows.first_key_value().expect("real group birth");
    assert_eq!((creature.life, creature.max_life, creature.vertical_extent), (30, 30, 225));
    assert_eq!((creature.maximum_speed, creature.damage), (36, 900));
    assert!(mission.actor_rows().any(|(actor, sprite, _, _)| {
        actor.kind.as_str() == "creature.creature_24" && sprite == "presentation.class.cave_guard.sprite"
    }));

    let pose = creature.position;
    mission.flight.position = Position { y: pose.y.wrapping_add(350), z: pose.z + 225, ..pose };
    mission.flight.yaw = crate::heading_for_positions(mission.flight.position, pose) as i16;
    mission.flight.actual_speed = 0;
    mission.flight.target_speed = 0;
    let shoot = mission.player_command(&sim_session::GameCommand {
        cast_left: true, ..Default::default()
    }).unwrap();
    let mana_before = mission.mana;
    mission.advance(shoot).unwrap();
    assert!(mission.mana < mana_before);
    let bytes = crate::authored_world::world_state::encode(&mission).unwrap();
    let save: crate::authored_world::world_state::StoredMission =
        crate::game_runtime::world_save::decode_world(&bytes).unwrap();
    let mut cold = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    save.install(&mut cold).unwrap();
    let mut hidden_seen = false;
    for _ in 0..35 {
        if mission.cave_creatures.hidden(slot) {
            hidden_seen = true;
        }
        mission.advance(PlayerCommand::default()).unwrap();
        cold.advance(PlayerCommand::default()).unwrap();
        assert_eq!(mission.receipt(), cold.receipt());
        assert_eq!(mission.journal_receipt(), cold.journal_receipt());
        if mission.completed() {
            break;
        }
    }
    assert!(hidden_seen && mission.completed(), "Fireball death callback and following-pass reclaim");
    assert!(mission.actor_rows().any(|(actor, _, _, _)| actor.kind.as_str() == "item.mana_sphere"));
}

#[test]
fn authored_portal_enters_and_returns_through_retained_publication_and_world_save() {
    use crate::game_runtime::{CampaignMenuCommand, RuntimeMode};
    use serde_json::json;
    let fixture = Fixture::new();
    let paths = ["salt_meadow", "cloudwell"].map(|name| fixture.0.join("packages").join(name));
    for (index, path) in paths.iter().enumerate() {
        let mut manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(path.join("manifest.json")).unwrap()).unwrap();
        let flow = &mut manifest["runtime_flow"];
        flow["entries"] = json!([{"level_id":"level.salt_meadow", "completion_destination":{"kind":"title","node_id":"flow.home"}}]);
        flow["secret_entries"] = json!([{"origin_level_id":"level.salt_meadow","secret_level_id":"level.cloudwell"}]);
        if index == 0 {
            let point = json!({"x":128,"y":128});
            let entities = manifest["level_definition"]["entities"].as_array_mut().unwrap();
            entities.push(json!({"id":"entity.portal_gate", "kind":{"switch":"area_entry_trigger"}, "default_position":point, "position":point,
                "switch_overlap":{"default_overlap_extent_tiles":1,"overlap_extent_tiles":1}}));
            entities.push(json!({"id":"entity.secret_portal", "kind":{"scenery":"secret_portal"}, "default_position":point, "position":point}));
            manifest["activation_groups"] = json!([{"id":"group.portal","trigger":"entity.portal_gate","members":["entity.secret_portal"]}]);
            manifest["secret_portals"] = json!({"entity.secret_portal":"level.cloudwell"});
            manifest["presentation"]["sprites"].as_array_mut().unwrap().push(json!({"slot":"presentation.scenery.secret_portal.sprite","artifact":"asset.fireball.ember"}));
        } else {
            for key in ["condition", "default_condition"] {
                manifest["level_definition"]["objectives"][0][key] = json!({"reach_location":{"x":128,"y":128}});
            }
        }
        Fixture::write_manifest(path, &manifest);
    }
    let inputs = || paths.iter().cloned().map(|path| (path, None)).collect::<Vec<_>>();
    let entry: serde_json::Value = serde_json::from_slice(
        &std::fs::read(paths[0].join("manifest.json")).unwrap(),
    ).unwrap();
    let flow: sim_definition::runtime_flow::RuntimeFlowDefinition =
        serde_json::from_value(entry["runtime_flow"].clone()).unwrap();
    let workspace = fixture.0.join("game");
    let original_revision = AuthoredRuntimePackageResolver::publish_game(inputs(), &workspace, flow.clone(), None).unwrap();
    let resolver = AuthoredRuntimePackageResolver::load_with_game_workspace(inputs(), Some(workspace.clone())).unwrap();
    let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
    let g = guard(&live); resolver.new_game(&mut live, g).unwrap();
    let g = guard(&live); resolver.show_new_game_map(&mut live, g).unwrap();
    let g = guard(&live); resolver.campaign_menu_command(&mut live, g, CampaignMenuCommand::StartMission).unwrap();
    let g = guard(&live); resolver.open_pending(&mut live, g, 1).unwrap();
    for _ in 0..200 {
        let session = live.session_mut().unwrap();
        let sg = session.identity().guard();
        session.step(sg, PlayerCommand::default()).unwrap();
        if session.backend().secret_entry_ready() { break; }
    }
    let session = live.session().unwrap();
    assert!(session.backend().secret_entry_ready(), "activated group and overlap should run the shared secret exit");
    assert!(session.snapshot().value.completed, "the desktop polls the completed snapshot before accepting the transition");
    assert!(session.backend().actor_rows().any(|(actor, _, _, _)| actor.kind.as_str() == "scenery.secret_portal"));
    let sg = session.identity().guard(); let g = guard(&live);
    let receipt = resolver.try_secret_transition(&mut live, g, sg).unwrap().unwrap();
    assert_eq!(receipt.kind, crate::game_runtime::SecretTransitionKind::Entry);
    assert_eq!(live.session().unwrap().definition().authored_game_revision(), Some(original_revision.as_str()));
    let sg = live.session().unwrap().identity().guard();
    let save = resolver.save_game_state(&live, guard(&live), sg).unwrap();

    let g = guard(&live);
    let abandoned = resolver.abandon_secret_if_active(&mut live, g, sg).unwrap().unwrap();
    assert_eq!(abandoned.kind, crate::game_runtime::SecretTransitionKind::AbandonedReturn);
    assert!(live.identity().secret_campaign.unwrap().completed_levels.is_empty());
    let secret = sim_definition::runtime_flow::SemanticLevelId::parse("level.cloudwell").unwrap();
    let g = guard(&live);
    resolver.campaign_menu_command(&mut live, g, CampaignMenuCommand::SelectMission { level_id: secret }).unwrap();
    let g = guard(&live); resolver.campaign_menu_command(&mut live, g, CampaignMenuCommand::StartMission).unwrap();
    let g = guard(&live); resolver.open_pending(&mut live, g, 1).unwrap();
    assert_eq!(live.identity().secret_campaign.unwrap().return_origin.unwrap().as_str(), "level.salt_meadow");

    let mut changed = serde_json::to_value(&flow).unwrap();
    changed["presentation"]["title_cue"] = json!("presentation.changed.title");
    let changed = serde_json::from_value(changed).unwrap();
    let new_revision = AuthoredRuntimePackageResolver::publish_game(inputs(), &workspace, changed, Some(&original_revision)).unwrap();
    assert_ne!(new_revision, original_revision);
    let resolver = AuthoredRuntimePackageResolver::load_with_game_workspace(inputs(), Some(workspace)).unwrap();
    let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
    let g = guard(&cold); resolver.load_game_state(&mut cold, g, 2, &save).unwrap();
    assert_eq!(cold.session().unwrap().definition().authored_game_revision(), Some(original_revision.as_str()));
    let session = cold.session_mut().unwrap(); let sg = session.identity().guard();
    session.step(sg, PlayerCommand::default()).unwrap();
    let sg = cold.session().unwrap().identity().guard(); let g = guard(&cold);
    let returned = resolver.try_secret_transition(&mut cold, g, sg).unwrap().unwrap();
    assert_eq!(returned.kind, crate::game_runtime::SecretTransitionKind::CompletedReturn);
    assert_eq!(cold.identity().mode, RuntimeMode::Campaign);
    assert_eq!(cold.identity().campaign_menu.unwrap().selected_level_id.unwrap().as_str(), "level.salt_meadow");
    assert_eq!(cold.identity().secret_campaign.unwrap().completed_levels[0].as_str(), "level.cloudwell");
}

#[test]
fn economy_tracks_ground_sphere_lifetimes_across_a_merge() {
    use crate::authored_world::{Actor, PLAYER, spatial};
    use sim_session::{EconomyAsset, GameSessionBackend, RuntimeParticipantId, SessionGuard};

    let fixture = Fixture::new();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &fixture.0.join("packages/salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(),
            &sim_definition::default_catalog().unwrap(),
        )
        .unwrap(),
    );
    let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    let position = crate::Position {
        x: 134 << 8,
        y: 130 << 8,
        z: 512,
    };
    for (mana, owner) in [(140, 0), (170, PLAYER)] {
        let handle = mission
            .slots
            .allocate_with(|handle| {
                Actor::ManaSphere(
                    None,
                    crate::world::mana::ManaSphere::at_rest(
                        handle.slot,
                        handle.slot,
                        position,
                        mana,
                        owner,
                    ),
                )
            })
            .unwrap();
        mission.live.insert(handle.slot, handle);
        spatial::link(&mut mission.map_chains, handle.slot, position);
    }
    let guard = SessionGuard {
        session_id: 1,
        generation: 1,
        expected_tick: 0,
    };
    let state = mission.state_hash();
    let actors = mission
        .observe_actors(guard, 0, 20)
        .into_iter()
        .filter(|row| row.kind.as_str() == "item.mana_sphere")
        .collect::<Vec<_>>();
    assert_eq!(actors.len(), 2);
    for (offset, (mana, owner)) in [
        (140, None),
        (170, Some(RuntimeParticipantId(u64::from(PLAYER)))),
    ]
    .into_iter()
    .enumerate()
    {
        let page = mission.observe_economy(guard, offset, 1);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].actor, actors[offset].actor);
        assert_eq!(page[0].lifecycle, actors[offset].lifecycle);
        assert_eq!(page[0].owner, owner);
        assert_eq!(
            page[0].asset,
            EconomyAsset::ManaSphere {
                mana,
                assigned_collector: None
            }
        );
    }
    assert!(mission.observe_economy(guard, 2, 1).is_empty());
    assert_eq!(mission.state_hash(), state);
    mission.advance(PlayerCommand::default()).unwrap();
    let merged = mission.observe_economy(
        SessionGuard {
            expected_tick: 1,
            ..guard
        },
        0,
        2,
    );
    assert_eq!(merged.len(), 1);
    assert!(actors.iter().any(|row| row.actor == merged[0].actor));
    assert_eq!(
        merged[0].owner,
        Some(RuntimeParticipantId(u64::from(PLAYER)))
    );
    assert_eq!(
        merged[0].asset,
        EconomyAsset::ManaSphere {
            mana: 310,
            assigned_collector: None
        }
    );
}

#[test]
fn target_death_waits_for_the_group_to_spawn_its_firefly() {
    use serde_json::{Value, json};

    let fixture = Fixture::new();
    let dir = fixture.0.join("packages/salt_meadow");
    let read =
        |path| serde_json::from_slice::<Value>(&std::fs::read(dir.join(path)).unwrap()).unwrap();
    let mut manifest = read("manifest.json");
    manifest.as_object_mut().unwrap().remove("goat_properties");
    let level = &mut manifest["level_definition"];
    let firefly = "entity.meadow_firefly";
    let gate = "entity.gate";
    let target = &mut level["entities"][0];
    target["id"] = json!(firefly);
    target["kind"] = json!({"creature": "firefly"});
    target["creature_health"]["max_life"] = json!(60);
    target["creature_health"]["default_max_life"] = json!(60);
    let point = json!({"x":128, "y":128});
    level["entities"].as_array_mut().unwrap().push(json!({
        "id":gate, "kind":{"switch":"area_entry_trigger"},
        "default_position":point, "position":point,
        "switch_overlap":{"default_overlap_extent_tiles":1, "overlap_extent_tiles":1}
    }));
    for key in ["condition", "default_condition"] {
        level["objectives"][0][key] = json!({"target_death":firefly});
    }
    manifest["activation_groups"] =
        json!([{"id":"group.ambush","trigger":gate,"members":[firefly]}]);
    Fixture::write_manifest(&dir, &manifest);
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &dir,
            &sim_definition::engine_capabilities().unwrap(),
            &sim_definition::default_catalog().unwrap(),
        )
        .unwrap(),
    );
    let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    for _ in 0..8 {
        assert!(!mission.completed());
        if !mission.fireflies.rows.is_empty() {
            break;
        }
        mission.advance(PlayerCommand::default()).unwrap();
    }
    assert_eq!(mission.fireflies.rows.len(), 1);
    let shot = mission.player_command(&sim_session::GameCommand {
        cast_left: true,
        ..Default::default()
    }).unwrap();
    mission.advance(shot).unwrap();
    for _ in 0..20 {
        if mission.completed() {
            break;
        }
        mission.advance(PlayerCommand::default()).unwrap();
    }
    assert!(mission.completed());
    assert!(mission.fireflies.rows.is_empty());
}

#[test]
fn grouped_firefly_census_finishes_after_public_fireball() {
    use serde_json::{Value, json};

    let fixture = Fixture::new();
    let dir = fixture.0.join("packages/salt_meadow");
    let read =
        |path| serde_json::from_slice::<Value>(&std::fs::read(dir.join(path)).unwrap()).unwrap();
    let mut manifest = read("manifest.json");
    manifest.as_object_mut().unwrap().remove("goat_properties");
    let level = &mut manifest["level_definition"];
    let firefly = "entity.meadow_firefly";
    let gate = "entity.gate";
    let target = &mut level["entities"][0];
    target["id"] = json!(firefly);
    target["kind"] = json!({"creature": "firefly"});
    target["creature_health"]["max_life"] = json!(60);
    target["creature_health"]["default_max_life"] = json!(60);
    let point = json!({"x":128, "y":128});
    level["entities"].as_array_mut().unwrap().push(json!({
        "id":gate, "kind":{"switch":"area_entry_trigger"},
        "default_position":point, "position":point,
        "switch_overlap":{"default_overlap_extent_tiles":1, "overlap_extent_tiles":1}
    }));
    for key in ["condition", "default_condition"] {
        level["objectives"][0][key] = json!({"no_living_creatures":"firefly"});
    }
    manifest["activation_groups"] =
        json!([{"id":"group.ambush","trigger":gate,"members":[firefly]}]);
    Fixture::write_manifest(&dir, &manifest);
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &dir,
            &sim_definition::engine_capabilities().unwrap(),
            &sim_definition::default_catalog().unwrap(),
        )
        .unwrap(),
    );
    let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    for _ in 0..8 {
        assert!(!mission.completed());
        if !mission.fireflies.rows.is_empty() {
            break;
        }
        mission.advance(PlayerCommand::default()).unwrap();
    }
    assert_eq!(mission.fireflies.rows.len(), 1);
    let shot = mission.player_command(&sim_session::GameCommand {
        cast_left: true,
        ..Default::default()
    }).unwrap();
    mission.advance(shot).unwrap();
    for _ in 0..20 {
        if mission.completed() {
            break;
        }
        mission.advance(PlayerCommand::default()).unwrap();
    }
    assert!(mission.completed());
    assert!(mission.fireflies.rows.is_empty());
}

#[test]
fn named_creature_classes_reach_initial_and_group_births_and_presentation() {
    use serde_json::{Value, json};
    use sim_definition::{authored_class::{AuthoredCreatureClass, AuthoredCreatureProperties}, level_definition::LevelEntityId};

    let fixture = Fixture::new();
    let dir = fixture.0.join("packages/salt_meadow");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    let template = manifest["level_definition"]["entities"][0].clone();
    let mut variants = serde_json::Map::new();
    let mut placements = serde_json::Map::new();
    let mut members = Vec::new();
    for (n, family) in ["archer", "skeleton", "firefly", "dragon"].into_iter().enumerate() {
        let class = format!("class.{family}");
        variants.insert(class.clone(), json!({"family":family,"properties":{"max_life":2000 + n as u32},"sprite":"presentation.spell.fireball.projectile_asset"}));
        for birth in ["initial", "group"] {
            let id = format!("entity.{family}_{birth}");
            let mut row = template.clone();
            row["id"] = json!(id);
            row["kind"] = json!({"creature":family});
            row["position"] = json!({"x":130 + n,"y":130});
            row["default_position"] = row["position"].clone();
            manifest["level_definition"]["entities"].as_array_mut().unwrap().push(row);
            placements.insert(id.clone(), json!(class));
            if birth == "group" { members.push(id); }
        }
    }
    manifest["classes"] = json!({"variants":variants,"placements":placements});
    let point = json!({"x":128,"y":128});
    manifest["level_definition"]["entities"].as_array_mut().unwrap().push(json!({
        "id":"entity.variant_gate", "kind":{"switch":"area_entry_trigger"},
        "default_position":point, "position":point,
        "switch_overlap":{"default_overlap_extent_tiles":1,"overlap_extent_tiles":1}
    }));
    manifest["activation_groups"] = json!([{"id":"group.classes","trigger":"entity.variant_gate","members":members}]);
    Fixture::write_manifest(&dir, &manifest);
    let content_path = dir.join("content/package.json");
    let mut content: Value = serde_json::from_slice(&std::fs::read(&content_path).unwrap()).unwrap();
    content["requires_capabilities"].as_array_mut().unwrap().push(json!({"id":sim_definition::ARCHER_MAX_LIFE_CAPABILITY_ID,"exact_version":1}));
    std::fs::write(content_path, serde_json::to_vec(&content).unwrap()).unwrap();
    let catalog = sim_definition::default_catalog().unwrap();
    let package = Arc::new(AuthoredWorldPackage::load(&dir, &sim_definition::engine_capabilities().unwrap(), &catalog).unwrap());
    let store = WorkspaceStore::create(&fixture.0.join("class-publication"), "classes", package.definition.clone()).unwrap();
    let archer = LevelEntityId::parse("entity.archer_initial").unwrap();
    let change = ChangeSetBuilder::new("classes", &package.definition, "placement-health", RequestedTiming::SessionReset)
        .operation(Op::SetEntityMaxLife { entity: archer.clone(), max_life: 3333, expected_max_life: None }).build().unwrap();
    let receipt = store.validate(&catalog, change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store.apply(&catalog, change, &receipt.receipt_hash, PublicationFault::None).unwrap();
    let previous = store.active_definition().unwrap();
    let update = ChangeSetBuilder::new("classes", &previous, "class-health", RequestedTiming::SessionReset)
        .operation(Op::PutCreatureClass { id: SemanticId::parse("class.archer").unwrap(), class: AuthoredCreatureClass::Archer {
            properties: AuthoredCreatureProperties { max_life: Some(4444) },
            sprite: Some(SemanticId::parse("presentation.spell.fireball.projectile_asset").unwrap()),
        }}).build().unwrap();
    let receipt = store.validate(&catalog, update.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store.apply(&catalog, update, &receipt.receipt_hash, PublicationFault::None).unwrap();
    let definition = WorkspaceStore::open(&fixture.0.join("class-publication")).active_definition().unwrap();
    let mut mission = AuthoredMission::open(&definition, package).unwrap();
    let check = |mission: &AuthoredMission, birth: &str| {
        for (n, family) in ["archer", "skeleton", "firefly", "dragon"].into_iter().enumerate() {
            let id = format!("entity.{family}_{birth}");
            let (actor, sprite, _, _) = mission.actor_rows().find(|(actor, _, _, _)| actor.kind.as_str() == format!("creature.{family}") && actor.entity_id.as_ref().is_some_and(|entity| entity.as_str() == id)).unwrap();
            let life = if family == "archer" { if birth == "initial" { 3333 } else { 4444 } } else { 2000 + n as i32 };
            assert_eq!((actor.life, actor.max_life), (Some(life), Some(life)), "{id}");
            assert_eq!(sprite, "presentation.spell.fireball.projectile_asset");
        }
        assert!(mission.actor_rows().filter(|(actor, _, _, _)| actor.kind.as_str() == "creature.dragon.part").all(|(_, sprite, _, _)| sprite == "presentation.creature.dragon.part.sprite"));
    };
    check(&mission, "initial");
    for _ in 0..8 { mission.advance(PlayerCommand::default()).unwrap(); if mission.actor_rows().any(|(actor, _, _, _)| actor.entity_id.as_ref().is_some_and(|id| id.as_str() == "entity.dragon_group")) { break; } }
    check(&mission, "group");
}

#[test]
fn authored_group_spawn_inherits_class_and_placement_goat_behavior() {
    use serde_json::{Value, json};

    let fixture = Fixture::new();
    let dir = fixture.0.join("packages/salt_meadow");
    let mut manifest: Value =
        serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    manifest["placement_overrides_classes"] = json!(true);
    manifest["classes"] = json!({
        "variants": {"class.runner": {"family":"goat", "properties":{"speed":40,"perception_radius":500}}},
        "placements": {"entity.meadow_goat":"class.runner"}
    });
    manifest["goat_properties"] = json!({"entity.meadow_goat":{"speed":21,"decision_cadence":7}});
    let point = json!({"x":128,"y":128});
    manifest["level_definition"]["entities"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":"entity.gate", "kind":{"switch":"area_entry_trigger"},
            "default_position":point, "position":point,
            "switch_overlap":{"default_overlap_extent_tiles":1,"overlap_extent_tiles":1}
        }));
    manifest["activation_groups"] = json!([{
        "id":"group.goats", "trigger":"entity.gate", "members":["entity.meadow_goat"]
    }]);
    Fixture::write_manifest(&dir, &manifest);
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &dir,
            &sim_definition::engine_capabilities().unwrap(),
            &sim_definition::default_catalog().unwrap(),
        )
        .unwrap(),
    );
    let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    assert!(mission.goats.goats().is_empty());
    for _ in 0..8 {
        mission.advance(PlayerCommand::default()).unwrap();
        if !mission.goats.goats().is_empty() {
            break;
        }
    }
    let goat = mission
        .goats
        .goats()
        .first()
        .expect("group spawned the Goat");
    assert_eq!((goat.minimum_speed, goat.maximum_speed), (21, 21));
    assert_eq!(goat.perception_override, Some((Some(500), Some(7))));
}

#[test]
fn authored_family_objectives_wait_for_untriggered_creature_groups() {
    use serde_json::{Value, json};

    for family in ["goat", "bee", "archer", "skeleton", "firefly", "dragon"] {
        let fixture = Fixture::new();
        let dir = fixture.0.join("packages/salt_meadow");
        let mut manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        if family != "goat" {
            manifest.as_object_mut().unwrap().remove("goat_properties");
            manifest["level_definition"]["entities"][0]["kind"] = json!({"creature":family});
        }
        for field in ["condition", "default_condition"] {
            manifest["level_definition"]["objectives"][0][field] = json!({"no_living_creatures":family});
        }
        let point = json!({"x":100,"y":100});
        manifest["level_definition"]["entities"].as_array_mut().unwrap().push(json!({
            "id":"entity.gate", "kind":{"switch":"area_entry_trigger"},
            "default_position":point, "position":point,
            "switch_overlap":{"default_overlap_extent_tiles":1,"overlap_extent_tiles":1}
        }));
        manifest["activation_groups"] = json!([{
            "id":"group.creatures", "trigger":"entity.gate", "members":["entity.meadow_goat"]
        }]);
        Fixture::write_manifest(&dir, &manifest);
        let package = Arc::new(AuthoredWorldPackage::load(&dir, &sim_definition::engine_capabilities().unwrap(), &sim_definition::default_catalog().unwrap()).unwrap());
        let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
        for _ in 0..3 {
            mission.advance(PlayerCommand::default()).unwrap();
            assert!(!mission.completed(), "{family} group has not spawned");
        }
    }
}

#[test]
fn grouped_flying_objectives_spawn_die_and_restore_legacy_snapshot() {
    use crate::authored_world::{PLAYER, tile_point};
    use serde_json::{Value, json};
    use sim_definition::level_definition::TilePosition;

    for family in ["firefly", "dragon"] {
        let fixture = Fixture::new();
        let dir = fixture.0.join("packages/salt_meadow");
        let mut manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        manifest.as_object_mut().unwrap().remove("goat_properties");
        let entity = &mut manifest["level_definition"]["entities"][0];
        entity["kind"] = json!({"creature":family});
        entity["creature_health"]["max_life"] = json!(60);
        entity["creature_health"]["default_max_life"] = json!(60);
        for field in ["condition", "default_condition"] {
            manifest["level_definition"]["objectives"][0][field] = json!({"no_living_creatures":family});
        }
        let point = json!({"x":100,"y":100});
        manifest["level_definition"]["entities"].as_array_mut().unwrap().push(json!({
            "id":"entity.gate", "kind":{"switch":"area_entry_trigger"},
            "default_position":point, "position":point,
            "switch_overlap":{"default_overlap_extent_tiles":1,"overlap_extent_tiles":1}
        }));
        manifest["activation_groups"] = json!([{
            "id":"group.creatures", "trigger":"entity.gate", "members":["entity.meadow_goat"]
        }]);
        Fixture::write_manifest(&dir, &manifest);
        let package = Arc::new(AuthoredWorldPackage::load(&dir, &sim_definition::engine_capabilities().unwrap(), &sim_definition::default_catalog().unwrap()).unwrap());
        let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
        mission.advance(PlayerCommand::default()).unwrap();
        assert!(!mission.completed(), "{family} remains pending before group activation");
        let bytes = crate::authored_world::world_state::encode(&mission).unwrap();
        let saved: crate::authored_world::world_state::StoredMission = crate::game_runtime::world_save::decode_world(&bytes).unwrap();
        let mut current_restored = AuthoredMission::open(&package.definition, package.clone()).unwrap();
        saved.install(&mut current_restored).unwrap();
        current_restored.advance(PlayerCommand::default()).unwrap();
        assert!(!current_restored.completed(), "new snapshot retains pending {family}");

        // An old snapshot did not have this rule or include these targets in its census.
        let mut old = AuthoredMission::open_with_replay_rules(&package.definition, package.clone(), false, false, false, false, true).unwrap();
        let bytes = crate::authored_world::world_state::encode(&old).unwrap();
        let mut stored: serde_cbor::Value = crate::game_runtime::world_save::decode_world(&bytes).unwrap();
        let serde_cbor::Value::Map(ref mut fields) = stored else { panic!("mission is a map") };
        fields.remove(&serde_cbor::Value::Text("legacy_grouped_flying_census".into()));
        let bytes = crate::game_runtime::world_save::encode_world(&stored).unwrap();
        let saved: crate::authored_world::world_state::StoredMission = crate::game_runtime::world_save::decode_world(&bytes).unwrap();
        let mut restored = AuthoredMission::open(&package.definition, package.clone()).unwrap();
        saved.install(&mut restored).unwrap();
        old.advance(PlayerCommand::default()).unwrap();
        restored.advance(PlayerCommand::default()).unwrap();
        assert!(old.completed() && restored.completed(), "old {family} census remains unchanged");
        assert_eq!(old.receipt(), restored.receipt());
        assert_eq!(old.journal_receipt(), restored.journal_receipt());

        // Activate the real switch and let the family constructor publish its slots.
        mission.flight.position = tile_point(TilePosition { x: 100, y: 100 });
        for _ in 0..8 {
            mission.advance(PlayerCommand::default()).unwrap();
            if !mission.fireflies.rows.is_empty() || !mission.dragons.roots.is_empty() { break; }
        }
        assert!(!mission.completed(), "spawned {family} still gates the objective");
        if family == "firefly" {
            let slot = *mission.fireflies.rows.keys().next().expect("group spawned Firefly");
            mission.fireflies.submit_damage(slot, 1000, PLAYER);
        } else {
            let slot = *mission.dragons.roots.keys().next().expect("group spawned Dragon");
            assert!(mission.dragons.submit_damage(slot, 1000, PLAYER));
        }
        for _ in 0..512 {
            mission.advance(PlayerCommand::default()).unwrap();
            if mission.completed() { break; }
        }
        assert!(mission.completed(), "{family} death and cleanup should finish its objective");
    }
}

#[test]
fn grouped_flying_v5_replay_reopens_with_its_original_census() {
    use serde_json::{Value, json};
    let fixture = Fixture::new();
    let meadow = fixture.0.join("packages/salt_meadow");
    let cloud = fixture.0.join("packages/cloudwell");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(meadow.join("manifest.json")).unwrap()).unwrap();
    manifest.as_object_mut().unwrap().remove("goat_properties");
    manifest["level_definition"]["entities"][0]["kind"] = json!({"creature":"firefly"});
    for field in ["condition", "default_condition"] {
        manifest["level_definition"]["objectives"][0][field] = json!({"no_living_creatures":"firefly"});
    }
    let point = json!({"x":100,"y":100});
    manifest["level_definition"]["entities"].as_array_mut().unwrap().push(json!({
        "id":"entity.gate", "kind":{"switch":"area_entry_trigger"},
        "default_position":point, "position":point,
        "switch_overlap":{"default_overlap_extent_tiles":1,"overlap_extent_tiles":1}
    }));
    manifest["activation_groups"] = json!([{
        "id":"group.creatures", "trigger":"entity.gate", "members":["entity.meadow_goat"]
    }]);
    Fixture::write_manifest(&meadow, &manifest);
    let package = Arc::new(AuthoredWorldPackage::load(&meadow, &sim_definition::engine_capabilities().unwrap(), &sim_definition::default_catalog().unwrap()).unwrap());
    let resolver = AuthoredRuntimePackageResolver::load_with_workspaces([(meadow, None), (cloud, None)]).unwrap();
    let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
    let g = guard(&live); resolver.new_game(&mut live, g).unwrap();
    let g = guard(&live);
    live.open_level(g, &ReplayAdapter {
        legacy_initial_pickup_phase: false,
        legacy_deferred_reclaim: false,
        legacy_missing_death_burst: false,
        legacy_missing_fireball_impact: false,
        legacy_grouped_flying_census: true,
    }, package, 1).unwrap();
    let session = live.session_mut().unwrap();
    let sg = session.identity().guard();
    session.step(sg, PlayerCommand::default()).unwrap();
    assert!(session.backend().completed());
    let save = resolver.save_replay(&live, guard(&live), live.session().unwrap().identity().guard()).unwrap();
    let envelope: SaveEnvelope = serde_json::from_slice(&save).unwrap();
    assert_eq!(envelope.payload.save_contract, PRE_GROUP_CENSUS_CONTRACT);
    let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
    let g = guard(&cold); resolver.load_replay(&mut cold, g, 2, &save).unwrap();
    assert_eq!(live.session().unwrap().backend().receipt(), cold.session().unwrap().backend().receipt());
    assert_eq!(live.session().unwrap().backend().journal_receipt(), cold.session().unwrap().backend().journal_receipt());
    let resaved = resolver.save_replay(&cold, guard(&cold), cold.session().unwrap().identity().guard()).unwrap();
    let envelope: SaveEnvelope = serde_json::from_slice(&resaved).unwrap();
    assert_eq!(envelope.payload.save_contract, PRE_GROUP_CENSUS_CONTRACT);
}

#[test]
fn authored_heal_and_fireball_share_menu_casting_and_restore_pending_charge() {
    use crate::authored_world::Actor;
    use serde_json::{Value, json};
    use sim_definition::level_definition::SpellKind;

    let fixture = Fixture::new();
    let dir = fixture.0.join("packages/salt_meadow");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    manifest["initial_mana"] = json!(2_000);
    manifest["initial_loadout"] = json!([
        {"slot":0,"spell":"fireball","tier":0}, {"slot":5,"spell":"heal","tier":0}
    ]);
    manifest["presentation"]["sprites"].as_array_mut().unwrap().push(json!({
        "slot":"presentation.spell.heal.icon", "artifact":"asset.goat.meadow"
    }));
    manifest["presentation"]["sounds"].as_array_mut().unwrap().push(json!({
        "slot":"audio.spell.heal.cast", "artifact":"asset.sound.ember"
    }));
    Fixture::write_manifest(&dir, &manifest);
    let package = Arc::new(AuthoredWorldPackage::load(&dir, &sim_definition::engine_capabilities().unwrap(), &sim_definition::default_catalog().unwrap()).unwrap());
    let catalog = sim_definition::default_catalog().unwrap();
    let workspace = WorkspaceStore::create(
        &fixture.0.join("spell-powers"), "spell-powers", package.definition.clone(),
    ).unwrap();
    let change = ChangeSetBuilder::new(
        "spell-powers", &package.definition, "new-power", RequestedTiming::SessionReset,
    )
        .operation(Op::SetSpellPower { spell: SpellKind::Heal, tier: 0, power: 16 })
        .operation(Op::SetSpellPower { spell: SpellKind::Fireball, tier: 0, power: 143 })
        .build().unwrap();
    let validation = workspace.validate(&catalog, change.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    workspace.apply(&catalog, change, &validation.receipt_hash, PublicationFault::None).unwrap();
    let admitted = workspace.active_definition().unwrap();
    let mut mission = AuthoredMission::open(&admitted, package.clone()).unwrap();
    let full = mission.world.player_max_life;
    mission.player_life = full / 2;
    let heal = mission.player_command(&sim_session::GameCommand { cast_right: true, ..Default::default() }).unwrap();
    mission.advance(heal).unwrap();
    assert_eq!(mission.player_life, full / 2 + full * 16 / 100);
    assert_eq!(mission.mana, 2_000);
    assert!(mission.events.iter().any(|event| event.event_id.as_str() == "spell.heal.cast" && event.asset.is_some()));
    assert!(!mission.audio.is_empty());
    let bytes = crate::authored_world::world_state::encode(&mission).unwrap();
    let saved: crate::authored_world::world_state::StoredMission = crate::game_runtime::world_save::decode_world(&bytes).unwrap();
    let mut restored = AuthoredMission::open(&admitted, package.clone()).unwrap();
    saved.install(&mut restored).unwrap();
    assert_eq!(mission.state_hash(), restored.state_hash());
    mission.advance(PlayerCommand::default()).unwrap();
    restored.advance(PlayerCommand::default()).unwrap();
    assert_eq!(mission.mana, 1_500);
    assert_eq!(mission.state_hash(), restored.state_hash());
    let select = mission.player_command(&sim_session::GameCommand { select_spell: Some(SemanticId::parse("spell.heal").unwrap()), ..Default::default() }).unwrap();
    mission.advance(select).unwrap();
    assert_eq!(mission.spell_icon_presentation().unwrap().0.id.as_str(), "spell.heal");
    let observation = mission.render_observation();
    assert_eq!(observation.player_spells.len(), 2);
    assert!(observation.player_spells.iter().any(|spell| {
        spell.id.as_str() == "spell.heal" && spell.selected
            && spell.mana_cost == 500
            && spell.published_tier_powers == Some([Some(16), None, None])
    }));
    let fire = mission.player_command(&sim_session::GameCommand { cast_left: true, ..Default::default() }).unwrap();
    mission.advance(fire).unwrap();
    assert!(mission.events.iter().any(|event| event.event_id.as_str() == "spell.fireball.launch"));
    assert!(mission.live.values().any(|&handle| {
        matches!(mission.slots.get(handle), Some(Actor::Fireball(projectile)) if projectile.damage == 143)
    }));

    use sim_session::{GameCommand, MarkedSpellCycle, SpellAssignmentHand, SpellCycleDirection, SpellHand, SpellMark, SpellMarkHand};
    let mut mission = AuthoredMission::open(&admitted, package).unwrap();
    for id in ["spell.fireball", "spell.heal"] {
        let mark = SpellMark { spell_id: SemanticId::parse(id).unwrap(), hand: SpellMarkHand::Left, holder_actor: None };
        let command = mission.player_command(&GameCommand { mark_spell: Some(mark), ..Default::default() }).unwrap();
        mission.advance(command).unwrap();
    }
    for (direction, expected) in [
        (SpellCycleDirection::Next, "spell.heal"),
        (SpellCycleDirection::Previous, "spell.fireball"),
    ] {
        let cycle = MarkedSpellCycle { hand: SpellAssignmentHand::Left, direction };
        let command = mission.player_command(&GameCommand { cycle_marked_spell: Some(cycle), ..Default::default() }).unwrap();
        mission.advance(command).unwrap();
        let observation = mission.render_observation();
        let left = observation.player_spells.iter().find(|spell| matches!(spell.hand, SpellHand::Left | SpellHand::Both)).unwrap();
        assert_eq!(left.id.as_str(), expected);
    }
}

#[test]
fn hidden_lower_slot_is_reclaimed_before_later_skeleton_birth() {
    use crate::authored_world::{Actor, spatial};
    use crate::native_world::creatures::archer::{ArcherChildRequest, archer_child_packet};
    let fixture = Fixture::new();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &fixture.0.join("packages/salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(),
            &sim_definition::default_catalog().unwrap(),
        )
        .unwrap(),
    );
    for deferred in [false, true] {
        let mut mission = AuthoredMission::open_with_replay_rules(
            &package.definition,
            package.clone(),
            false,
            deferred,
            true,
            true,
            true,
        )
        .unwrap();
        let player = mission.flight.position;
        let mut origin = player;
        origin.y = origin.y.wrapping_sub(512);
        let hidden = mission
            .slots
            .allocate_with(|address| {
                let request = ArcherChildRequest {
                    parent_entity_index: 1,
                    parent_entity_id: 1,
                    parent_word_0x96: 0,
                    parent_roll: 0,
                    parent_position: origin,
                    parent_fov: 0,
                    target_entity_index: 1,
                    target_class: 3,
                    target_model: 0,
                    target_position: player,
                };
                let mut arrow = archer_child_packet(address.slot, address.slot, request, 0)
                    .into_runtime(address.generation, false);
                arrow.drawing_enabled = false;
                Actor::ArcherArrow(arrow)
            })
            .unwrap();
        mission.live.insert(hidden.slot, hidden);
        spatial::link(&mut mission.map_chains, hidden.slot, origin);
        let skeleton = mission.slots.allocate(Actor::Skeleton(None)).unwrap();
        assert!(hidden.slot < skeleton.slot, "exercise a lower source slot");
        mission
            .skeletons
            .insert(skeleton.slot, origin, 3000, 0)
            .unwrap();
        mission.skeleton_rng_active = true;
        let source = mission.skeletons.0.get_mut(&skeleton.slot).unwrap();
        source.set_source_action(74);
        source.set_source_word_96(1);
        source.set_phase(0);
        mission.live.insert(skeleton.slot, skeleton);
        spatial::link(&mut mission.map_chains, skeleton.slot, origin);
        mission.advance(PlayerCommand::default()).unwrap();
        let born = mission
            .live
            .iter()
            .find_map(|(&slot, &handle)| {
                matches!(mission.slots.get(handle), Some(Actor::SkeletonArrow(_))).then_some(handle)
            })
            .expect("later Skeleton visit publishes an arrow");
        if deferred {
            assert!(
                born.slot > skeleton.slot,
                "v1/v2 retain the old deferred allocation"
            );
            assert!(
                mission
                    .events
                    .iter()
                    .any(|event| event.event_id.as_str() == "creature.skeleton.arrow.launch")
            );
        } else {
            assert_eq!(
                born.slot, hidden.slot,
                "the source boundary makes the lower slot available"
            );
            assert_ne!(born.generation, hidden.generation);
            assert!(
                !mission
                    .events
                    .iter()
                    .any(|event| event.event_id.as_str() == "creature.skeleton.arrow.launch"),
                "a lower slot waits until the following source pass"
            );
            mission.advance(PlayerCommand::default()).unwrap();
            assert!(
                mission
                    .events
                    .iter()
                    .any(|event| event.event_id.as_str() == "creature.skeleton.arrow.launch")
            );
        }
    }
}

#[test]
fn legacy_and_source_cadence_v1_pickups_restore_by_receipt() {
    use sim_definition::{
        authored_world::EntityClassProperties,
        level_definition::{LevelEntityId, LevelEntityKind, SpellKind, TilePosition},
    };
    let fixture = Fixture::new();
    let meadow = fixture.0.join("packages/salt_meadow");
    let cloud = fixture.0.join("packages/cloudwell");
    let catalog = sim_definition::default_catalog().unwrap();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &meadow,
            &sim_definition::engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap(),
    );
    let workspace = fixture.0.join("pickup_workspace");
    let store = WorkspaceStore::create(&workspace, "pickup", package.definition.clone()).unwrap();
    let change = ChangeSetBuilder::new(
        "pickup",
        &package.definition,
        "add_pickup",
        RequestedTiming::SessionReset,
    )
    .operation(Op::CreateEntity {
        entity: LevelEntityId::parse("entity.test_pickup").unwrap(),
        kind: LevelEntityKind::SpellPickup(SpellKind::Fireball),
        position: TilePosition { x: 100, y: 100 },
        properties: EntityClassProperties::SpellPickup,
    })
    .build()
    .unwrap();
    let checked = store.validate(&catalog, change.clone()).unwrap();
    assert!(checked.accepted, "{:?}", checked.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &checked.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let resolver = AuthoredRuntimePackageResolver::load_with_workspaces([
        (meadow, Some(workspace)),
        (cloud, None),
    ])
    .unwrap();
    let mut receipts = Vec::new();
    for legacy in [true, false] {
        let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
        resolver
            .new_game(
                &mut live,
                RuntimeGuard {
                    runtime_id: 1,
                    generation: 1,
                },
            )
            .unwrap();
        let g = guard(&live);
        resolver.show_new_game_map(&mut live, g).unwrap();
        let g = guard(&live);
        resolver
            .campaign_menu_command(
                &mut live,
                g,
                crate::game_runtime::CampaignMenuCommand::StartMission,
            )
            .unwrap();
        let g = guard(&live);
        live.open_level(
            g,
            &ReplayAdapter {
                legacy_initial_pickup_phase: legacy,
                legacy_deferred_reclaim: true,
                legacy_missing_death_burst: true,
                legacy_missing_fireball_impact: true,
                legacy_grouped_flying_census: true,
            },
            Arc::clone(&package),
            1,
        )
        .unwrap();
        let sg = live.session().unwrap().identity().guard();
        live.session_mut()
            .unwrap()
            .step(sg, PlayerCommand::default())
            .unwrap();
        let g = guard(&live);
        live.pause(g).unwrap();
        let sg = live.session().unwrap().identity().guard();
        let mut saved: SaveEnvelope =
            serde_json::from_slice(&resolver.save_replay(&live, guard(&live), sg).unwrap())
                .unwrap();
        receipts.push(saved.payload.state_receipt);
        // The short-lived source-cadence build also used v1.
        saved.payload.save_contract = LEGACY_SAVE_CONTRACT.into();
        saved.payload_sha256 = digest(&saved.payload).unwrap();
        let encoded = serde_json::to_vec(&saved).unwrap();
        let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
        resolver
            .load_replay(
                &mut cold,
                RuntimeGuard {
                    runtime_id: 2,
                    generation: 1,
                },
                2,
                &encoded,
            )
            .unwrap();
        assert_eq!(
            cold.session()
                .unwrap()
                .backend()
                .legacy_initial_pickup_phase,
            legacy
        );
        let sg = cold.session().unwrap().identity().guard();
        let resaved: SaveEnvelope =
            serde_json::from_slice(&resolver.save_replay(&cold, guard(&cold), sg).unwrap())
                .unwrap();
        assert_eq!(
            resaved.payload.save_contract,
            if legacy {
                LEGACY_SAVE_CONTRACT
            } else {
                DEFERRED_SAVE_CONTRACT
            }
        );
        let mut damaged = saved;
        damaged.payload.state_receipt[0] ^= 1;
        damaged.payload_sha256 = digest(&damaged.payload).unwrap();
        let mut rejected = GameRuntime::<AuthoredMission>::title(3).unwrap();
        let before = rejected.identity();
        assert!(
            resolver
                .load_replay(
                    &mut rejected,
                    RuntimeGuard {
                        runtime_id: 3,
                        generation: 1
                    },
                    3,
                    &serde_json::to_vec(&damaged).unwrap()
                )
                .is_err()
        );
        assert_eq!(rejected.identity(), before);
    }
    assert_ne!(
        receipts[0], receipts[1],
        "the two pickup schedules must be distinguishable"
    );
}

#[test]
fn compact_map_restores_retained_large_import_and_legacy_transactionally() {
    let fixture = Fixture::new();
    let meadow = fixture.0.join("packages/salt_meadow");
    let cloud = fixture.0.join("packages/cloudwell");
    let catalog = sim_definition::default_catalog().unwrap();
    let package = AuthoredWorldPackage::load(
        &meadow,
        &sim_definition::engine_capabilities().unwrap(),
        &catalog,
    )
    .unwrap();
    let workspace = fixture.0.join("workspace");
    let store =
        WorkspaceStore::create(&workspace, "large_map", package.definition.clone()).unwrap();
    // A valid 4 MiB PCM WAVE becomes >16 MiB when represented as a JSON byte
    // array. This used to make an otherwise valid campaign map unsavable.
    let mut wav = vec![255u8; 4 * 1024 * 1024];
    let wav_len = wav.len() as u32;
    wav[..4].copy_from_slice(b"RIFF");
    wav[4..8].copy_from_slice(&(wav_len - 8).to_le_bytes());
    wav[8..12].copy_from_slice(b"WAVE");
    wav[12..16].copy_from_slice(b"fmt ");
    wav[16..20].copy_from_slice(&16u32.to_le_bytes());
    wav[20..22].copy_from_slice(&1u16.to_le_bytes());
    wav[22..24].copy_from_slice(&1u16.to_le_bytes());
    wav[24..28].copy_from_slice(&22050u32.to_le_bytes());
    wav[28..32].copy_from_slice(&44100u32.to_le_bytes());
    wav[32..34].copy_from_slice(&2u16.to_le_bytes());
    wav[34..36].copy_from_slice(&16u16.to_le_bytes());
    wav[36..40].copy_from_slice(b"data");
    wav[40..44].copy_from_slice(&(wav_len - 44).to_le_bytes());
    let id = SemanticId::parse("asset.imported.long_audio").unwrap();
    let asset = ImportedAuthoredAsset {
        kind: AuthoredAssetKind::PcmWave,
        content_address: format!("sha256:{:x}", Sha256::digest(&wav)),
        bytes: wav,
    };
    let change = ChangeSetBuilder::new(
        "large_map",
        &package.definition,
        "import_large",
        RequestedTiming::SessionReset,
    )
    .operation(Op::ImportAuthoredAsset {
        artifact: id.clone(),
        asset,
    })
    .operation(Op::BindAuthoredAsset {
        slot: SemanticId::parse("audio.spell.fireball.launch").unwrap(),
        artifact: id,
    })
    .build()
    .unwrap();
    let validated = store.validate(&catalog, change.clone()).unwrap();
    assert!(validated.accepted, "{:?}", validated.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &validated.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let imported_hash = store
        .active_definition()
        .unwrap()
        .definition_hash()
        .to_owned();
    let resolver = AuthoredRuntimePackageResolver::load_with_workspaces([
        (meadow.clone(), Some(workspace.clone())),
        (cloud.clone(), None),
    ])
    .unwrap();
    let mut original = GameRuntime::<AuthoredMission>::title(1).unwrap();
    resolver
        .new_game(
            &mut original,
            RuntimeGuard {
                runtime_id: 1,
                generation: 1,
            },
        )
        .unwrap();
    let loading_guard = guard(&original);
    resolver
        .show_new_game_map(&mut original, loading_guard)
        .unwrap();
    let saved = resolver
        .save_replay(&original, guard(&original), map_guard(&original))
        .unwrap();
    assert!(
        saved.len() < 10_000,
        "map unexpectedly embeds asset bytes: {}",
        saved.len()
    );
    let envelope: MapEnvelope = serde_json::from_slice(&saved).unwrap();
    assert_eq!(envelope.payload.save_contract, MAP_CONTRACT);
    assert_eq!(envelope.payload.state.definition_hash, imported_hash);
    let active = store.active_definition().unwrap();
    let advance = ChangeSetBuilder::new(
        "large_map",
        &active,
        "advance_map",
        RequestedTiming::SessionReset,
    )
    .operation(Op::SetPlayerStart {
        start: sim_definition::authored_world::PlayerStart {
            x: 32768,
            y: 32768,
            z: 1024,
            yaw: 0,
            pitch: 0,
        },
    })
    .build()
    .unwrap();
    let validation = store.validate(&catalog, advance.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    store
        .apply(
            &catalog,
            advance,
            &validation.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    assert_ne!(
        store.active_definition().unwrap().definition_hash(),
        imported_hash
    );
    let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
    resolver
        .load_replay(
            &mut cold,
            RuntimeGuard {
                runtime_id: 2,
                generation: 1,
            },
            2,
            &saved,
        )
        .unwrap();
    assert_eq!(
        cold.campaign_save_state()
            .unwrap()
            .definition
            .definition_hash(),
        imported_hash
    );
    let map_guard = guard(&cold);
    resolver
        .campaign_menu_command(
            &mut cold,
            map_guard,
            crate::game_runtime::CampaignMenuCommand::StartMission,
        )
        .unwrap();
    let loading_guard = guard(&cold);
    resolver.open_pending(&mut cold, loading_guard, 2).unwrap();
    assert_eq!(
        cold.session().unwrap().definition().definition_hash(),
        imported_hash,
        "opening the restored selection must use the saved revision, not the new workspace active revision"
    );
    let before = GameRuntime::<AuthoredMission>::title(3).unwrap();
    let mut bad_target = before;
    let baseline = bad_target.identity();
    let mut invalid_resolution: MapEnvelope = serde_json::from_slice(&saved).unwrap();
    invalid_resolution.payload.display_settings.resolution_mode = 3;
    invalid_resolution.payload_sha256 = digest(&invalid_resolution.payload).unwrap();
    let invalid_resolution = serde_json::to_vec(&invalid_resolution).unwrap();
    assert!(
        resolver
            .load_replay(
                &mut bad_target,
                RuntimeGuard {
                    runtime_id: 3,
                    generation: 1
                },
                3,
                &invalid_resolution
            )
            .is_err()
    );
    assert_eq!(
        bad_target.identity(),
        baseline,
        "invalid resolution changed the live owner"
    );
    let mut wrong = envelope;
    wrong.payload.state.definition_hash = format!("sha256:{}", "0".repeat(64));
    wrong.payload_sha256 = digest(&wrong.payload).unwrap();
    let wrong = serde_json::to_vec(&wrong).unwrap();
    assert!(
        resolver
            .load_replay(
                &mut bad_target,
                RuntimeGuard {
                    runtime_id: 3,
                    generation: 1
                },
                3,
                &wrong
            )
            .is_err()
    );
    assert_eq!(
        bad_target.identity(),
        baseline,
        "invalid map changed the live owner"
    );
    // The v1 representation remains readable when it identifies a retained
    // original package definition, and its digest still covers its full state.
    let original_resolver = AuthoredRuntimePackageResolver::load([meadow, cloud]).unwrap();
    let mut legacy_source = GameRuntime::<AuthoredMission>::title(4).unwrap();
    original_resolver
        .new_game(
            &mut legacy_source,
            RuntimeGuard {
                runtime_id: 4,
                generation: 1,
            },
        )
        .unwrap();
    let loading_guard = guard(&legacy_source);
    original_resolver
        .show_new_game_map(&mut legacy_source, loading_guard)
        .unwrap();
    let legacy = LegacyMapPayload {
        save_contract: LEGACY_MAP_CONTRACT.into(),
        program_contract: PROGRAM_CONTRACT.into(),
        state: legacy_source.campaign_save_state().unwrap(),
        secret_flow: legacy_source.secret_flow_state().clone(),
        display_settings: legacy_source.identity().display_settings,
        free_play_all_missions: false,
    };
    let legacy = serde_json::to_vec(&LegacyMapEnvelope {
        payload_sha256: digest(&legacy).unwrap(),
        payload: legacy,
    })
    .unwrap();
    let mut legacy_target = GameRuntime::<AuthoredMission>::title(5).unwrap();
    resolver
        .load_replay(
            &mut legacy_target,
            RuntimeGuard {
                runtime_id: 5,
                generation: 1,
            },
            5,
            &legacy,
        )
        .unwrap();
    assert_eq!(
        legacy_target
            .campaign_save_state()
            .unwrap()
            .definition
            .definition_hash(),
        package.definition.definition_hash()
    );
}

#[test]
fn cold_flight_completes_into_its_retained_campaign_after_catalog_republication() {
    use crate::game_runtime::CampaignMenuCommand;
    let fixture = Fixture::new();
    let catalog = sim_definition::default_catalog().unwrap();
    let packages = ["salt_meadow", "cloudwell"].map(|name| {
        let path = fixture.0.join("packages").join(name);
        let package = AuthoredWorldPackage::load(
            &path,
            &sim_definition::engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap();
        let workspace = fixture.0.join(name);
        WorkspaceStore::create(&workspace, name, package.definition).unwrap();
        (path, Some(workspace))
    });
    let original = AuthoredRuntimePackageResolver::load_with_workspaces(packages.clone()).unwrap();
    let original_game = original.flow().game_id().clone();
    let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
    let g = guard(&live);
    original.new_game(&mut live, g).unwrap();
    let g = guard(&live);
    original.open_pending(&mut live, g, 1).unwrap();
    let session = live.session_mut().unwrap();
    session
        .step(
            session.identity().guard(),
            PlayerCommand {
                flags: 1,
                ..Default::default()
            },
        )
        .unwrap();
    let saved = original
        .save_replay(
            &live,
            guard(&live),
            live.session().unwrap().identity().guard(),
        )
        .unwrap();

    for (i, (_, workspace)) in packages.iter().enumerate() {
        let workspace = workspace.as_ref().unwrap();
        let store = WorkspaceStore::open(workspace);
        let base = store.active_definition().unwrap();
        let mut graph = serde_json::to_value(base.runtime_flow().unwrap()).unwrap();
        graph["game_id"] = "game.other_campaign".into();
        let change = ChangeSetBuilder::new(
            workspace.file_name().unwrap().to_str().unwrap(),
            &base,
            "new_catalog",
            RequestedTiming::SessionReset,
        )
        .operation(Op::SetRuntimeFlow {
            flow: serde_json::from_value(graph).unwrap(),
        })
        .build()
        .unwrap();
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
        if i == 0 {
            assert!(
                AuthoredRuntimePackageResolver::load_with_workspaces(packages.clone()).is_err()
            );
        }
    }
    let newer = AuthoredRuntimePackageResolver::load_with_workspaces(packages).unwrap();
    assert_eq!(newer.flow().game_id().as_str(), "game.other_campaign");
    let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
    let g = guard(&cold);
    newer.load_replay(&mut cold, g, 2, &saved).unwrap();
    for _ in 0..3 {
        let session = cold.session_mut().unwrap();
        session
            .step(
                session.identity().guard(),
                PlayerCommand {
                    flags: 0x10,
                    ..Default::default()
                },
            )
            .unwrap();
    }
    let g = guard(&cold);
    let sg = cold.session().unwrap().identity().guard();
    newer.accept_transition(&mut cold, g, sg).unwrap();
    for command in [
        CampaignMenuCommand::DismissResults,
        CampaignMenuCommand::SelectMission {
            level_id: SemanticLevelId::parse("level.cloudwell").unwrap(),
        },
        CampaignMenuCommand::StartMission,
    ] {
        let g = guard(&cold);
        newer.campaign_menu_command(&mut cold, g, command).unwrap();
    }
    let g = guard(&cold);
    newer.open_pending(&mut cold, g, 2).unwrap();
    let flow = cold.session().unwrap().definition().runtime_flow().unwrap();
    assert_eq!(flow.game_id(), &original_game);
    assert_eq!(flow.bound_level_id().as_str(), "level.cloudwell");
}

#[test]
fn published_fireball_impact_art_and_sound_follow_hit_without_changing_combat() {
    use sim_definition::level_definition::LevelEntityId;
    use sim_session::GameSessionBackend;

    let fixture = Fixture::new();
    let catalog = sim_definition::default_catalog().unwrap();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &fixture.0.join("packages/salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap(),
    );
    let store_path = fixture.0.join("impact_art");
    let store =
        WorkspaceStore::create(&store_path, "impact_art", package.definition.clone()).unwrap();
    let goat = LevelEntityId::parse("entity.meadow_goat").unwrap();
    let setup = ChangeSetBuilder::new(
        "impact_art",
        &package.definition,
        "setup",
        RequestedTiming::SessionReset,
    )
    .operation(Op::SetGoatProperties {
        entity: goat,
        properties: sim_definition::authored_world::AuthoredGoatProperties {
            speed: Some(21),
            perception_radius: Some(960),
            decision_cadence: Some(9),
            max_life: Some(1400),
        },
    })
    .build()
    .unwrap();
    let receipt = store.validate(&catalog, setup.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            setup,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let before_definition = store.active_definition().unwrap();
    let sprite = &package.presentation.sprites
        [&SemanticId::parse("presentation.spell.fireball.projectile_asset").unwrap()];
    let sound =
        &package.presentation.sounds[&SemanticId::parse("audio.spell.fireball.launch").unwrap()];
    let sprite_id = SemanticId::parse("asset.fireball.impact_image").unwrap();
    let sound_id = SemanticId::parse("asset.fireball.impact_sound").unwrap();
    let change = ChangeSetBuilder::new(
        "impact_art",
        &before_definition,
        "bind",
        RequestedTiming::SessionReset,
    )
    .operation(Op::ImportAuthoredAsset {
        artifact: sprite_id.clone(),
        asset: ImportedAuthoredAsset {
            kind: AuthoredAssetKind::IndexedSprite,
            content_address: sprite.content_address.clone(),
            bytes: sprite.bytes.to_vec(),
        },
    })
    .operation(Op::ImportAuthoredAsset {
        artifact: sound_id.clone(),
        asset: ImportedAuthoredAsset {
            kind: AuthoredAssetKind::PcmWave,
            content_address: sound.content_address.clone(),
            bytes: sound.wav.to_vec(),
        },
    })
    .operation(Op::BindAuthoredAsset {
        slot: SemanticId::parse("presentation.spell.fireball.impact").unwrap(),
        artifact: sprite_id.clone(),
    })
    .operation(Op::BindAuthoredAsset {
        slot: SemanticId::parse("presentation.spell.fireball.icon").unwrap(),
        artifact: sprite_id.clone(),
    })
    .operation(Op::BindAuthoredAsset {
        slot: SemanticId::parse("audio.spell.fireball.impact").unwrap(),
        artifact: sound_id.clone(),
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
    let definition = WorkspaceStore::open(&store_path)
        .active_definition()
        .unwrap();
    let mut oversized = sprite.asset.clone();
    oversized.width = 65;
    oversized.height = 1;
    oversized.indices = vec![1; 65];
    oversized.budgets.max_pixels = oversized.budgets.max_pixels.max(65);
    let bytes = serde_json::to_vec(&oversized).unwrap();
    let bad_icon = SemanticId::parse("asset.fireball.oversized_icon").unwrap();
    let invalid = ChangeSetBuilder::new(
        "impact_art",
        &definition,
        "bad_icon",
        RequestedTiming::SessionReset,
    )
    .operation(Op::ImportAuthoredAsset {
        artifact: bad_icon.clone(),
        asset: ImportedAuthoredAsset {
            kind: AuthoredAssetKind::IndexedSprite,
            content_address: format!("sha256:{:x}", Sha256::digest(&bytes)),
            bytes,
        },
    })
    .operation(Op::BindAuthoredAsset {
        slot: SemanticId::parse("presentation.spell.fireball.icon").unwrap(),
        artifact: bad_icon,
    })
    .build()
    .unwrap();
    assert!(!store.validate(&catalog, invalid).unwrap().accepted);
    let mut before = AuthoredMission::open(&before_definition, package.clone()).unwrap();
    let mut after = AuthoredMission::open(&definition, package.clone()).unwrap();
    assert!(before.spell_icon_presentation().is_none());
    let (spell, icon) = after
        .spell_icon_presentation()
        .expect("acquired Fireball publishes its bound icon");
    assert_eq!(spell.id.as_str(), "spell.fireball");
    assert_eq!(icon.indices, sprite.asset.indices);
    let mut old = AuthoredMission::open_with_replay_rules(
        &definition,
        package.clone(),
        false,
        false,
        false,
        true,
        true,
    )
    .unwrap();
    let mut impact = None;
    for turn in 0..100 {
        let command = PlayerCommand {
            flags: match turn {
                0 => 1,
                1 => 0x10,
                _ => 0,
            },
            ..Default::default()
        };
        before.advance(command).unwrap();
        after.advance(command).unwrap();
        old.advance(command).unwrap();
        assert_eq!(before.state_hash(), after.state_hash());
        assert_eq!(before.journal_receipt(), old.journal_receipt());
        if let Some(event) = after
            .events
            .iter()
            .find(|e| e.event_id.as_str() == "spell.fireball.impact")
        {
            let audio = after.audio_for_event(event.sequence).unwrap();
            assert_eq!(audio.asset.id, sound_id.as_str());
            impact = Some(event.sequence);
            break;
        }
    }
    assert!(
        impact.is_some(),
        "paid Fireball must reach a terminal contact"
    );
    let rendered = after.render_observation();
    let impact = rendered
        .presentation_entities
        .iter()
        .find(|e| e.kind.as_str() == "effect.fireball_impact")
        .expect("impact rendered");
    assert_eq!(impact.asset.id, sprite_id.as_str());
    assert!(
        !after
            .observe_actors(
                sim_session::SessionGuard {
                    session_id: 1,
                    generation: 1,
                    expected_tick: after.flight.tick
                },
                0,
                4096
            )
            .iter()
            .any(|a| a.kind.as_str() == "effect.fireball_impact")
    );
    for _ in 0..8 {
        before.advance(PlayerCommand::default()).unwrap();
        after.advance(PlayerCommand::default()).unwrap();
        assert_eq!(before.state_hash(), after.state_hash());
    }
    assert!(
        after.goats.goats().iter().any(|goat| goat.life < 1400),
        "the paid Fireball must actually damage the live Goat"
    );
    assert!(
        !after
            .render_observation()
            .presentation_entities
            .iter()
            .any(|e| e.kind.as_str() == "effect.fireball_impact")
    );

    let resolver = AuthoredRuntimePackageResolver::load_with_workspaces([
        (
            fixture.0.join("packages/salt_meadow"),
            Some(store_path.clone()),
        ),
        (fixture.0.join("packages/cloudwell"), None),
    ])
    .unwrap();
    let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
    let g = guard(&live);
    resolver.new_game(&mut live, g).unwrap();
    let g = guard(&live);
    resolver.open_pending(&mut live, g, 1).unwrap();
    for turn in 0..100 {
        let session = live.session_mut().unwrap();
        let sg = session.identity().guard();
        session
            .step(
                sg,
                PlayerCommand {
                    flags: match turn {
                        0 => 1,
                        1 => 0x10,
                        _ => 0,
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        if session
            .backend()
            .events
            .iter()
            .any(|e| e.event_id.as_str() == "spell.fireball.impact")
        {
            break;
        }
    }
    let session = live.session().unwrap();
    assert!(
        session
            .backend()
            .render_observation()
            .presentation_entities
            .iter()
            .any(|e| e.kind.as_str() == "effect.fireball_impact")
    );
    let save = resolver
        .save_replay(&live, guard(&live), session.identity().guard())
        .unwrap();
    let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
    let g = guard(&cold);
    resolver.load_replay(&mut cold, g, 2, &save).unwrap();
    let resumed = cold.session().unwrap().backend();
    assert_eq!(session.backend().state_hash(), resumed.state_hash());
    assert_eq!(
        session.backend().journal_receipt(),
        resumed.journal_receipt()
    );
    assert!(
        resumed
            .render_observation()
            .presentation_entities
            .iter()
            .any(
                |e| e.kind.as_str() == "effect.fireball_impact" && e.asset.id == sprite_id.as_str()
            )
    );

    let mut legacy = GameRuntime::<AuthoredMission>::title(3).unwrap();
    let g = guard(&legacy);
    resolver.new_game(&mut legacy, g).unwrap();
    let g = guard(&legacy);
    legacy
        .open_level(
            g,
            &ReplayAdapter {
                legacy_initial_pickup_phase: false,
                legacy_deferred_reclaim: false,
                legacy_missing_death_burst: false,
                legacy_missing_fireball_impact: true,
                legacy_grouped_flying_census: true,
            },
            package.clone(),
            3,
        )
        .unwrap();
    for turn in 0..session.identity().tick {
        let current = legacy.session_mut().unwrap();
        let sg = current.identity().guard();
        current
            .step(
                sg,
                PlayerCommand {
                    flags: match turn {
                        0 => 1,
                        1 => 0x10,
                        _ => 0,
                    },
                    ..Default::default()
                },
            )
            .unwrap();
    }
    let saved_legacy = resolver
        .save_replay(
            &legacy,
            guard(&legacy),
            legacy.session().unwrap().identity().guard(),
        )
        .unwrap();
    let payload: SaveEnvelope = serde_json::from_slice(&saved_legacy).unwrap();
    assert_eq!(payload.payload.save_contract, PRE_FIREBALL_IMPACT_CONTRACT);
    let mut reopened = GameRuntime::<AuthoredMission>::title(4).unwrap();
    let g = guard(&reopened);
    resolver
        .load_replay(&mut reopened, g, 4, &saved_legacy)
        .unwrap();
    let prior = legacy.session().unwrap().backend();
    let restored = reopened.session().unwrap().backend();
    assert_eq!(prior.journal_receipt(), restored.journal_receipt());
    assert!(restored.legacy_missing_fireball_impact);
    assert!(restored.fireball_impacts.is_empty());

    // A real class may reuse any sprite role, including the impact image.
    // That must not make its gameplay actor disappear from the actor query.
    let class_id = SemanticId::parse("class.impact_goat").unwrap();
    let class_change = ChangeSetBuilder::new(
        "impact_art",
        &definition,
        "goat_art",
        RequestedTiming::SessionReset,
    )
    .operation(Op::PutCreatureClass {
        id: class_id.clone(),
        class: sim_definition::authored_class::AuthoredCreatureClass::Goat {
            properties: Default::default(),
            sprite: Some(SemanticId::parse("presentation.spell.fireball.impact").unwrap()),
        },
    })
    .operation(Op::AssignCreatureClass {
        entity: LevelEntityId::parse("entity.meadow_goat").unwrap(),
        class: Some(class_id),
    })
    .build()
    .unwrap();
    let receipt = store.validate(&catalog, class_change.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            class_change,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let revised = WorkspaceStore::open(&store_path)
        .active_definition()
        .unwrap();
    let class_mission = AuthoredMission::open(&revised, package).unwrap();
    assert!(
        class_mission
            .observe_actors(
                sim_session::SessionGuard {
                    session_id: 1,
                    generation: 1,
                    expected_tick: 0
                },
                0,
                4096
            )
            .iter()
            .any(|actor| actor.kind.as_str() == "creature.goat")
    );
}

#[test]
fn published_area_entry_art_reaches_the_live_switch_and_survives_reopen() {
    use sim_definition::{
        authored_world::{AuthoredActivationGroup, EntityClassProperties},
        level_definition::{LevelEntityId, LevelEntityKind, SceneryKind, SwitchKind, TilePosition},
    };

    let fixture = Fixture::new();
    let catalog = sim_definition::default_catalog().unwrap();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &fixture.0.join("packages/salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap(),
    );
    let store_path = fixture.0.join("switch_art");
    let store =
        WorkspaceStore::create(&store_path, "switch_art", package.definition.clone()).unwrap();
    let switch = LevelEntityId::parse("entity.gate").unwrap();
    let stone = LevelEntityId::parse("entity.reward_stone").unwrap();
    let point = TilePosition { x: 128, y: 126 };
    let create = ChangeSetBuilder::new(
        "switch_art",
        &package.definition,
        "create",
        RequestedTiming::SessionReset,
    )
    .operation(Op::CreateEntity {
        entity: switch.clone(),
        kind: LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger),
        position: point,
        properties: EntityClassProperties::AreaEntry { extent_tiles: 1 },
    })
    .operation(Op::CreateEntity {
        entity: stone.clone(),
        kind: LevelEntityKind::Scenery(SceneryKind::Stone),
        position: point,
        properties: EntityClassProperties::Scenery,
    })
    .operation(Op::PutAuthoredActivationGroup {
        group: AuthoredActivationGroup {
            id: SemanticId::parse("group.gate_reward").unwrap(),
            trigger: switch,
            members: vec![stone],
        },
    })
    .build()
    .unwrap();
    let receipt = store.validate(&catalog, create.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            create,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let before_definition = store.active_definition().unwrap();
    let before = AuthoredMission::open(&before_definition, package.clone()).unwrap();
    assert!(
        !before
            .render_observation()
            .presentation_entities
            .iter()
            .any(|e| e.kind.as_str() == "switch.area_entry")
    );

    let source = &package.presentation.sprites
        [&SemanticId::parse("presentation.creature.goat.sprite").unwrap()];
    let bytes = source.bytes.to_vec();
    let content_address = format!("sha256:{:x}", Sha256::digest(&bytes));
    let artifact = SemanticId::parse("asset.gate.image").unwrap();
    let slot = SemanticId::parse("presentation.switch.area_entry.sprite").unwrap();
    let bind = ChangeSetBuilder::new(
        "switch_art",
        &before_definition,
        "bind",
        RequestedTiming::SessionReset,
    )
    .operation(Op::ImportAuthoredAsset {
        artifact: artifact.clone(),
        asset: ImportedAuthoredAsset {
            kind: AuthoredAssetKind::IndexedSprite,
            content_address: content_address.clone(),
            bytes,
        },
    })
    .operation(Op::BindAuthoredAsset {
        slot: slot.clone(),
        artifact: artifact.clone(),
    })
    .build()
    .unwrap();
    let receipt = store.validate(&catalog, bind.clone()).unwrap();
    assert!(receipt.accepted, "{:?}", receipt.diagnostics);
    store
        .apply(
            &catalog,
            bind,
            &receipt.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let reopened = WorkspaceStore::open(&store_path)
        .active_definition()
        .unwrap();
    let after = AuthoredMission::open(&reopened, package).unwrap();
    let observation = after.render_observation();
    let sprite = observation
        .presentation_entities
        .iter()
        .find(|e| e.kind.as_str() == "switch.area_entry")
        .expect("live gate publishes its bound sprite");
    assert_eq!(sprite.asset.id, artifact.as_str());
    assert_eq!(sprite.asset.content_address, content_address);
    assert_eq!(
        before.state_hash(),
        after.state_hash(),
        "presentation must not change gameplay"
    );
    assert_ne!(
        before.indexed_frame().unwrap(),
        after.indexed_frame().unwrap(),
        "the bound switch is drawn into the indexed frame"
    );
}

#[test]
fn published_terrain_and_sky_rebind_change_world_pixels_with_identical_flight() {
    let fixture = Fixture::new();
    let catalog = sim_definition::default_catalog().unwrap();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &fixture.0.join("packages/salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap(),
    );
    let store_path = fixture.0.join("world_art");
    let store =
        WorkspaceStore::create(&store_path, "world_art", package.definition.clone()).unwrap();
    let mut previous = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    let mut original_frame = previous.indexed_frame().unwrap();
    let goat = &package.presentation.sprites
        [&SemanticId::parse("presentation.creature.goat.sprite").unwrap()];
    for (key, side) in [
        ("presentation.terrain.material_1.texture", 32u16),
        ("presentation.sky.backdrop", 256),
    ] {
        let slot = SemanticId::parse(key).unwrap();
        let id = SemanticId::parse(&format!("asset.replacement.image_{side}")).unwrap();
        let mut image = goat.asset.clone();
        image.width = side;
        image.height = side;
        image.indices = vec![1; usize::from(side).pow(2)];
        image.budgets.max_pixels = u32::from(side).pow(2);
        image.budgets.max_bytes = 1024 * 1024;
        let bytes = serde_json::to_vec(&image).unwrap();
        let asset = ImportedAuthoredAsset {
            kind: AuthoredAssetKind::IndexedSprite,
            content_address: format!("sha256:{:x}", Sha256::digest(&bytes)),
            bytes,
        };
        let active = store.active_definition().unwrap();
        let change = ChangeSetBuilder::new(
            "world_art",
            &active,
            format!("replace_{side}"),
            RequestedTiming::SessionReset,
        )
        .operation(Op::ImportAuthoredAsset {
            artifact: id.clone(),
            asset,
        })
        .operation(Op::BindAuthoredAsset {
            slot: slot.clone(),
            artifact: id,
        })
        .build()
        .unwrap();
        let checked = store.validate(&catalog, change.clone()).unwrap();
        assert!(checked.accepted, "{:?}", checked.diagnostics);
        store
            .apply(
                &catalog,
                change,
                &checked.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let current = WorkspaceStore::open(&store_path)
            .active_definition()
            .unwrap();
        let mut updated = AuthoredMission::open(&current, package.clone()).unwrap();
        let frame = updated.indexed_frame().unwrap();
        let changed = frame
            .iter()
            .zip(&original_frame)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 0, "{key} did not affect any visible world pixels");
        eprintln!("{key} changed {changed} of {} indexed pixels", frame.len());
        // The art is bound to an immutable definition; the gameplay receipt
        // contains only authoritative state and remains identical after flight.
        assert_eq!(previous.state_hash(), updated.state_hash());
        previous.advance(PlayerCommand::default()).unwrap();
        updated.advance(PlayerCommand::default()).unwrap();
        assert_eq!(previous.state_hash(), updated.state_hash());
        original_frame = frame;
        previous = AuthoredMission::open(&current, package.clone()).unwrap();

        let wrong = ChangeSetBuilder::new(
            "world_art",
            &current,
            format!("bad_size_{side}"),
            RequestedTiming::SessionReset,
        )
        .operation(Op::BindAuthoredAsset {
            slot,
            artifact: goat.artifact_id.clone(),
        })
        .build()
        .unwrap();
        assert!(!store.validate(&catalog, wrong).unwrap().accepted);
        assert_eq!(
            store.active_definition().unwrap().definition_hash(),
            current.definition_hash()
        );
    }
}

#[test]
fn paid_fireball_publishes_typed_semantic_audio() {
    use sim_session::GameSessionBackend;

    let fixture = Fixture::new();
    let package = Arc::new(
        AuthoredWorldPackage::load(
            &fixture.0.join("packages/salt_meadow"),
            &sim_definition::engine_capabilities().unwrap(),
            &sim_definition::default_catalog().unwrap(),
        )
        .unwrap(),
    );
    let sound_slot = SemanticId::parse("audio.spell.fireball.launch").unwrap();
    let bound = &package.presentation.sounds[&sound_slot];
    let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
    let before = mission.mana;
    mission.advance(PlayerCommand { flags: 0x10, ..PlayerCommand::default() }).unwrap();
    assert!(mission.mana < before, "the actual Fireball cast spends mana");
    let event = mission.events.iter().find(|event| event.event_id.as_str() == "spell.fireball.launch")
        .expect("paid Fireball publishes its source semantic event");
    let asset = event.asset.as_ref().expect("compiled event resolves its bound sound");
    assert_eq!(asset.id, bound.artifact_id.as_str());
    assert_eq!(asset.content_address, bound.content_address);
    let command = mission.audio_for_event(event.sequence).unwrap();
    assert_eq!(command.asset, *asset);
    assert_eq!(command.event_sequence, event.sequence);
}

/// The same recorded inputs must reach the same states with either engine build.
/// games/salt-meadow/check_engine.py compares both traces, including intermediate ticks.
#[test]
fn salt_meadow_engine_trace() {
    use crate::game_runtime::CampaignMenuCommand;
    use sim_session::GameCommand;

    let fixture = Fixture::new();
    let games = AuthoredRuntimePackageResolver::load(
        ["salt_meadow", "cloudwell"].map(|name| fixture.0.join("packages").join(name)),
    )
    .unwrap();
    let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
    let g = guard(&live);
    games.new_game(&mut live, g).unwrap();
    let g = guard(&live);
    games.open_pending(&mut live, g, 1).unwrap();

    let input: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../games/salt-meadow/smoke-input.json"
    ))
    .unwrap();
    let mut hashes = Vec::new();
    for step in input["steps"].as_array().unwrap() {
        if let Some(id) = step["start_mission"].as_str() {
            for command in [
                CampaignMenuCommand::DismissResults,
                CampaignMenuCommand::SelectMission {
                    level_id: SemanticLevelId::parse(id).unwrap(),
                },
                CampaignMenuCommand::StartMission,
            ] {
                let g = guard(&live);
                games.campaign_menu_command(&mut live, g, command).unwrap();
            }
            let g = guard(&live);
            games.open_pending(&mut live, g, 2).unwrap();
        }
        let command: GameCommand = serde_json::from_value(step["command"].clone()).unwrap();
        let session = live.session_mut().unwrap();
        for _ in 0..step["repeat"].as_u64().unwrap_or(1) {
            let packet = session.backend().player_command(&command).unwrap();
            session.step(session.identity().guard(), packet).unwrap();
            hashes.push(session.backend().state_hash());
        }
        let snapshot = serde_json::to_value(session.snapshot()).unwrap();
        for check in step["expect"].as_array().unwrap() {
            let pointer = check["pointer"].as_str().unwrap();
            assert_eq!(
                snapshot.pointer(pointer),
                Some(&check["equals"]),
                "{pointer}"
            );
        }
        if step["accept_completion"] == true {
            let sg = session.identity().guard();
            let g = guard(&live);
            games.accept_transition(&mut live, g, sg).unwrap();
        }
    }
    assert!(!hashes.is_empty());
    println!("salt-meadow-trace {hashes:?}");
}
