use super::*;

#[test]
fn slots_survive_reopen_and_isolate_bad_and_legacy_files() {
    let dir = std::env::temp_dir().join(format!(
        "magiccarpet-slots-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let slots = SaveSlots::new(dir.clone());
    assert!(!slots.has_saves());
    fs::write(dir.join("midlevel-save.json"), b"legacy replay").unwrap();
    assert!(slots.has_saves());
    assert_eq!(slots.load(0).unwrap().payload, b"legacy replay");
    assert!(slots.load(0).unwrap().preferences.is_none());
    let mut prefs = PlayerPreferences::default();
    prefs.player_name = "OLIVER".into();
    for index in 0..SLOT_COUNT {
        slots
            .save(
                index,
                &format!("Game {}", index + 1),
                b"{\"save_contract\":\"carpet-flight-mc2-campaign-map-save/v1\"}",
                &prefs,
            )
            .unwrap();
    }
    let reopened = SaveSlots::new(dir.clone());
    for (index, name) in reopened.list().into_iter().enumerate() {
        assert_eq!(name.unwrap().unwrap(), format!("Game {}", index + 1));
        let loaded = reopened.load(index).unwrap();
        assert_eq!(
            loaded.payload,
            b"{\"save_contract\":\"carpet-flight-mc2-campaign-map-save/v1\"}"
        );
        assert_eq!(loaded.preferences.unwrap(), prefs);
    }
    assert_eq!(
        fs::read(dir.join("midlevel-save.json")).unwrap(),
        b"legacy replay"
    );
    fs::write(dir.join("slot-2.json"), b"corrupt").unwrap();
    assert!(reopened.has_saves(), "invalid files remain visible to the picker");
    let names = reopened.list();
    assert!(names[1].is_err());
    assert_eq!(names[2].as_ref().unwrap().as_deref(), Some("Game 3"));
    let playing = format!(
        "{{\"save_contract\":\"{}\",\"paused\":false}}",
        sim_core::campaign::backend::MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
    );
    assert!(
        reopened
            .save(0, "Playing", playing.as_bytes(), &prefs)
            .is_err()
    );
    assert_eq!(reopened.load(0).unwrap().name, "Game 1");
    let third = dir.join("slot-3.json");
    let mut corrupt: serde_json::Value =
        serde_json::from_slice(&fs::read(&third).unwrap()).unwrap();
    corrupt["state"] = serde_json::Value::String(playing);
    fs::write(&third, serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(
        reopened.load(2).is_err(),
        "named slots reject a playing replay paired with preferences"
    );
    assert_eq!(reopened.load(3).unwrap().name, "Game 4");
    // v1 files keep their original paused replay payload, whereas a v2
    // file may contain only direct world state or campaign-map state.
    let legacy = format!(
        "{{\"save_contract\":\"{}\",\"paused\":true}}",
        sim_core::campaign::backend::MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
    );
    let old_slot = serde_json::json!({"contract":"magiccarpet2-desktop-slot/v1", "name":"OLD FLIGHT",
        "replay":legacy, "preferences":prefs});
    fs::write(
        dir.join("slot-4.json"),
        serde_json::to_vec(&old_slot).unwrap(),
    )
    .unwrap();
    assert_eq!(reopened.load(3).unwrap().payload, legacy.as_bytes());
    assert!(
        validate_named_load(legacy.as_bytes()).is_ok(),
        "Runtime accepts a v1 paused replay"
    );
    assert!(
        validate_named_save(legacy.as_bytes()).is_err(),
        "v2 refuses legacy replays"
    );
    assert!(
        reopened
            .save(3, "INVALID V2", legacy.as_bytes(), &prefs)
            .is_err()
    );
    assert_eq!(reopened.load(3).unwrap().name, "OLD FLIGHT");
    let world = format!(
        "{{\"save_contract\":\"{}\",\"paused\":true}}",
        sim_core::campaign::backend::MC2_WORLD_SAVE_CONTRACT
    );
    reopened
        .save(4, "DIRECT", world.as_bytes(), &prefs)
        .unwrap();
    assert_eq!(reopened.load(4).unwrap().payload, world.as_bytes());
    let stored: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("slot-5.json")).unwrap()).unwrap();
    assert_eq!(stored["contract"], "magiccarpet2-desktop-slot/v2");
    assert_eq!(stored["state"], world);
    assert!(stored.get("replay").is_none());
    let unpaused = format!(
        "{{\"save_contract\":\"{}\",\"paused\":false}}",
        sim_core::campaign::backend::MC2_WORLD_SAVE_CONTRACT
    );
    assert!(
        reopened
            .save(4, "NOT PAUSED", unpaused.as_bytes(), &prefs)
            .is_err()
    );
    assert_eq!(reopened.load(4).unwrap().name, "DIRECT");
    assert!(reopened.save(8, "bad", b"{}", &prefs).is_err());
    assert!(reopened.save(0, "", b"{}", &prefs).is_err());
    let presence_dir = dir.join("presence");
    fs::create_dir_all(&presence_dir).unwrap();
    let presence = SaveSlots::new(presence_dir.clone());
    assert!(!presence.has_saves());
    fs::write(presence_dir.join("slot-4.json"), b"corrupt").unwrap();
    assert!(presence.has_saves(), "a lone corrupt slot remains selectable for an error");
    assert!(presence.list()[3].is_err());
    fs::remove_file(presence_dir.join("slot-4.json")).unwrap();
    fs::write(presence_dir.join("midlevel-save.json"), b"").unwrap();
    assert!(presence.has_saves(), "even a damaged legacy quicksave remains visible");
    fs::remove_dir_all(dir).unwrap();
}
