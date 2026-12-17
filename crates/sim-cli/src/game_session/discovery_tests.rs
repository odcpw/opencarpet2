use super::*;

#[test]
fn authored_discovery_survives_binding_and_identifies_live_actor_query() {
    let package_dir = tempfile::tempdir().unwrap();
    let builder =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/salt-meadow/build_sample.py");
    assert!(
        std::process::Command::new("python3")
            .arg(builder)
            .arg(package_dir.path())
            .status()
            .unwrap()
            .success()
    );
    let mut stream = Stream::new();
    stream.manifest_packages = Some(
        ["salt_meadow", "cloudwell"]
            .map(|name| PackageInput {
                package: package_dir.path().join(name),
                owner_cache: None,
                gameplay_cache_path: None,
                authored_workspace: None,
            })
            .to_vec(),
    );
    let title = stream.dispatch(Command::Discover).unwrap();
    let runtime_guard = |identity: &Value| RuntimeGuardInput {
        runtime_id: Decimal(identity["runtime_id"].as_str().unwrap().parse().unwrap()),
        generation: Decimal(identity["generation"].as_str().unwrap().parse().unwrap()),
    };
    let loading = stream
        .dispatch(Command::Open {
            guard: runtime_guard(&title["identity"]),
            packages: None,
        })
        .unwrap();
    let playing = stream
        .dispatch(Command::OpenPending {
            guard: runtime_guard(&loading),
        })
        .unwrap();
    let bound = stream.dispatch(Command::Discover).unwrap();
    assert_eq!(bound["package_kind"], "authored");
    assert_eq!(bound["operations"], title["operations"]);
    assert_eq!(bound["wire"], title["wire"]);
    assert_eq!(bound["identity"], playing);
    assert_eq!(
        bound["operations"]["actors"]["session_guard"],
        "session_guard"
    );
    assert!(bound["game_command"].get("recover_player").is_none());
    let identity = &bound["identity"]["session"];
    let actors = stream.dispatch(serde_json::from_value(json!({
        "operation": "actors", "limit": 1, "session_guard": {
            "session_id": identity["session_id"], "generation": identity["generation"], "expected_tick": identity["tick"]
        }
    })).unwrap()).unwrap();
    assert_eq!(actors["value"]["actors"].as_array().unwrap().len(), 1);
    assert_eq!(stream.dispatch(Command::Identity).unwrap(), playing);
}
