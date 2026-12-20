use super::{GameplayState, MissionEntry};
use crate::audio::{AudioMixer, SpeechBank};
use crate::manifest;
use crate::menu::FrontendAssets;
use crate::sim::Runtime;
use std::collections::HashSet;
use std::{fs, os::unix::fs::symlink};

#[test]
fn missing_hud_after_mission_commit_freezes_then_rebinds_the_same_session() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-mission-entry-retry").unwrap();
    let mut manifest = manifest::default_mc2(&root).unwrap();
    manifest.packages.truncate(3);
    let menu = manifest.frontend.menu_cache_dir.as_ref().unwrap();
    let title_music = manifest.frontend.title_music_path.as_ref().unwrap();
    let assets = FrontendAssets::load_at(menu, title_music).unwrap();
    let mut speech = SpeechBank::open_at(manifest.frontend.speech_cache_dir.clone().unwrap());
    let mixer = AudioMixer::new_headless();
    let mut runtime =
        Runtime::bootstrap_manifest(true, profile.0.join("profile"), &manifest).unwrap();
    runtime
        .start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    let identity = runtime.identity.clone();
    let counters = runtime.session_counters().unwrap();

    // The core has already published the flight. Give the SDL binder a
    // private copy of its normal HUD layout with one required file withheld.
    let original = runtime.hud_cache_dir.clone();
    let copy = profile.0.join("frontend");
    fs::create_dir_all(copy.join("hud")).unwrap();
    for entry in fs::read_dir(&original).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() != "hud" {
            symlink(entry.path(), copy.join(entry.file_name())).unwrap();
        }
    }
    for entry in fs::read_dir(original.join("hud")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() != "level1.json" {
            symlink(entry.path(), copy.join("hud").join(entry.file_name())).unwrap();
        }
    }
    runtime.hud_cache_dir = copy.clone();

    let mut gameplay = GameplayState::new();
    gameplay.enter_committed_mission(
        MissionEntry::New,
        &mut runtime,
        &assets,
        &mixer,
        &mut speech,
    );
    let error = gameplay.mission_presentation_error().unwrap();
    assert!(error.contains(copy.to_str().unwrap()) && error.contains("hud/level1.json"));
    assert_eq!(runtime.identity, identity);

    gameplay.tick(
        2_000_000,
        &HashSet::from([crate::sdl::SC_SPACE]),
        &mut runtime,
        &assets,
        &mixer,
        &mut speech,
    );
    gameplay.retry_mission_presentation(&mut runtime, &assets, &mixer, &mut speech);
    assert!(gameplay.mission_presentation_error().is_some());
    assert_eq!(runtime.session_counters().unwrap(), counters);
    assert_eq!(runtime.identity, identity);

    fs::copy(
        original.join("hud/level1.json"),
        copy.join("hud/level1.json"),
    )
    .unwrap();
    gameplay.retry_mission_presentation(&mut runtime, &assets, &mixer, &mut speech);
    assert!(gameplay.mission_presentation_error().is_none());
    assert!(gameplay.hud_assets.is_some());
    assert_eq!(runtime.session_counters().unwrap(), counters);
    assert_eq!(runtime.identity, identity);

    gameplay.tick(
        33_333,
        &HashSet::new(),
        &mut runtime,
        &assets,
        &mixer,
        &mut speech,
    );
    assert_eq!(
        runtime.session_counters(),
        Some((counters.0, counters.1 + 1))
    );
}
