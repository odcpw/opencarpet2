use super::{Fixture, guard};
use crate::{
    PlayerCommand,
    authored_world::{AuthoredMission, AuthoredRuntimePackageResolver},
    game_runtime::{CampaignMenuCommand, GameRuntime},
};
use serde_json::{Value, json};

fn start(resolver: &AuthoredRuntimePackageResolver) -> GameRuntime<AuthoredMission> {
    let mut live = GameRuntime::<AuthoredMission>::title(1).unwrap();
    let g = guard(&live);
    resolver.new_game(&mut live, g).unwrap();
    let g = guard(&live);
    resolver.show_new_game_map(&mut live, g).unwrap();
    let g = guard(&live);
    resolver
        .campaign_menu_command(&mut live, g, CampaignMenuCommand::StartMission)
        .unwrap();
    let g = guard(&live);
    resolver.open_pending(&mut live, g, 1).unwrap();
    live
}

fn step(runtime: &mut GameRuntime<AuthoredMission>) {
    let session = runtime.session_mut().unwrap();
    let sg = session.identity().guard();
    session
        .step(
            sg,
            PlayerCommand {
                flags: 1,
                ..PlayerCommand::default()
            },
        )
        .unwrap();
}

fn resume_from_save(
    live: &mut GameRuntime<AuthoredMission>,
    resolver: &AuthoredRuntimePackageResolver,
    cold_resolver: &AuthoredRuntimePackageResolver,
) -> GameRuntime<AuthoredMission> {
    let g = guard(live);
    live.pause(g).unwrap();
    let sg = live.session().unwrap().identity().guard();
    let bytes = resolver.save_replay(live, guard(live), sg).unwrap();
    let mut cold = GameRuntime::<AuthoredMission>::title(2).unwrap();
    let g = guard(&cold);
    cold_resolver.load_replay(&mut cold, g, 2, &bytes).unwrap();
    live.resume(guard(live)).unwrap();
    cold.resume(guard(&cold)).unwrap();
    cold
}

#[test]
fn authored_delivery_requires_the_named_owned_object_at_the_destination_and_replays() {
    let fixture = Fixture::new();
    let meadow = fixture.0.join("packages/salt_meadow");
    let cloud = fixture.0.join("packages/cloudwell");
    let mut world: Value =
        serde_json::from_slice(&std::fs::read(meadow.join("manifest.json")).unwrap()).unwrap();
    world.as_object_mut().unwrap().remove("goat_properties");
    world["initial_loadout"] = json!([]);
    world["player_start"]["pitch"] = json!(0);
    let target = "entity.delivery_jar";
    let other = "entity.other_jar";
    let point = json!({"x": 128, "y": 121});
    let jar = |id, point: &Value| {
        json!({
            "id": id, "kind": {"spell_pickup": "fireball"},
            "default_position": point, "position": point
        })
    };
    world["level_definition"]["entities"] = json!([
        jar(target, &point),
        jar(other, &json!({"x": 128, "y": 100}))
    ]);
    let objective = |id: &str, target: &str, to: &Value| {
        let rule = json!({"owned_target_at_location": {"target": target, "location": to}});
        json!({"id": id, "condition": rule, "default_condition": rule})
    };
    world["level_definition"]["objectives"] = json!([
        objective("objective.delivery", target, &point),
        objective("objective.other", other, &point),
    ]);
    let roots = || [meadow.clone(), cloud.clone()];
    // A presentation-only stone cannot supply a player's ownership relation.
    let mut invalid = world.clone();
    invalid["level_definition"]["entities"][0]["kind"] = json!({"scenery": "stone"});
    Fixture::write_manifest(&meadow, &invalid);
    assert!(
        AuthoredRuntimePackageResolver::load(roots())
            .unwrap_err()
            .contains("objective")
    );

    for (second_target, second_destination) in [
        (other, point.clone()),
        (target, json!({"x": 128, "y": 114})),
    ] {
        world["level_definition"]["objectives"][1] =
            objective("objective.other", second_target, &second_destination);
        Fixture::write_manifest(&meadow, &world);
        let resolver = AuthoredRuntimePackageResolver::load(roots()).unwrap();
        let mut live = start(&resolver);
        step(&mut live);
        assert_eq!(live.session().unwrap().backend().objective, 0);
        let mut cold = resume_from_save(
            &mut live,
            &resolver,
            &AuthoredRuntimePackageResolver::load(roots()).unwrap(),
        );
        let mut crossed_destination = false;
        for _ in 0..128 {
            step(&mut live);
            step(&mut cold);
            let a = live.session().unwrap().backend();
            let b = cold.session().unwrap().backend();
            assert_eq!((a.objective, a.state_hash()), (b.objective, b.state_hash()));
            if a.flight.position.y < 114 * 256 {
                crossed_destination = true;
                break;
            }
        }
        let mission = live.session().unwrap().backend();
        assert!(
            crossed_destination,
            "the player flew past both destinations"
        );
        assert!(
            mission.loadout.fireball_tier_and_price().is_some(),
            "ordinary overlap acquired the original jar"
        );
        assert_eq!(
            mission.objective, 1,
            "the subsequent objective used the wrong object or position"
        );
    }
}

#[test]
fn authored_delivery_follows_the_live_named_ally_from_spawn_to_destination() {
    let fixture = Fixture::new();
    let meadow = fixture.0.join("packages/salt_meadow");
    let cloud = fixture.0.join("packages/cloudwell");
    let mut world: Value =
        serde_json::from_slice(&std::fs::read(meadow.join("manifest.json")).unwrap()).unwrap();
    world.as_object_mut().unwrap().remove("goat_properties");
    let ally = "entity.escort";
    let gate = "entity.gate";
    let spawn = json!({"x":120, "y":125});
    let gate_position = json!({"x":120, "y":122});
    let destination = json!({"x":120, "y":119});
    let actor = &mut world["level_definition"]["entities"][0];
    actor["id"] = json!(ally);
    actor["kind"] = json!({"creature":"bee"});
    actor["default_position"] = spawn.clone();
    actor["position"] = spawn;
    world["level_definition"]["entities"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id":gate, "kind":{"switch":"area_entry_trigger"},
            "default_position":gate_position, "position":gate_position,
            "switch_overlap":{"default_overlap_extent_tiles":1, "overlap_extent_tiles":1}
        }));
    let rule = json!({"owned_target_at_location":{"target":ally,"location":destination}});
    for field in ["condition", "default_condition"] {
        world["level_definition"]["objectives"][0][field] = rule.clone();
    }
    world["player_start"]["pitch"] = json!(0);
    world["player_start"]["x"] = json!(120 * 256);
    world["player_summons"] = json!([ally]);
    world["activation_groups"] = json!([{"id":"group.escort","trigger":gate,"members":[ally]}]);
    world["bee_properties"] = json!({(ally): {"minimum_speed":96, "initial_speed":96,
        "maximum_speed":96, "turn_limit":256, "maximum_slope":32000}});
    Fixture::write_manifest(&meadow, &world);
    let load = || AuthoredRuntimePackageResolver::load([meadow.clone(), cloud.clone()]).unwrap();
    let resolver = load();
    let mut live = start(&resolver);
    assert!(live.session().unwrap().backend().bees.0.is_empty());
    for _ in 0..128 {
        step(&mut live);
        if !live.session().unwrap().backend().bees.0.is_empty() {
            break;
        }
    }
    let just_spawned = live.session().unwrap().backend();
    let actor = just_spawned
        .bees
        .0
        .values()
        .next()
        .expect("ordinary flight activated the group");
    assert_eq!(actor.parent_entity_index, crate::authored_world::PLAYER);
    assert!(actor.position.y.abs_diff(119 * 256) > 768);
    assert!(!just_spawned.completed());
    let mut cold = resume_from_save(&mut live, &resolver, &load());
    for _ in 0..64 {
        step(&mut live);
        step(&mut cold);
        let mission = live.session().unwrap().backend();
        assert_eq!(
            cold.session().unwrap().backend().state_hash(),
            mission.state_hash()
        );
        if mission.completed() {
            let actor = mission
                .bees
                .0
                .values()
                .next()
                .expect("delivery preceded expiry");
            assert!(actor.position.x.abs_diff(120 * 256) <= 768);
            assert!(actor.position.y.abs_diff(119 * 256) <= 768);
            return;
        }
    }
    panic!(
        "escort failed to reach its destination: {:?}",
        live.session().unwrap().backend().bees
    );
}
