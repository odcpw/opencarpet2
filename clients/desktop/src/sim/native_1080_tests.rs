use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::gameplay::{GameplayState, MissionEntry};
use crate::gfx::{FrameBuf, pack_rgba};
use crate::menu::{
    FrontendAssets,
    slot_dialog::{SlotAction, SlotPicker},
};
use std::collections::HashSet;

fn render(game: &mut GameplayState, rt: &mut Runtime, assets: &FrontendAssets) -> FrameBuf {
    let mut fb = FrameBuf::new(640, 480);
    game.render(rt, assets, &mut fb);
    fb
}

fn assert_full_compositor_matches(game: &mut GameplayState, rt: &mut Runtime, assets: &FrontendAssets, state: &str) {
    let optimized = render(game, rt, assets);
    let mut reference = FrameBuf::new(640, 480);
    // A no-op logical overlay intentionally selects the full nine-pass path.
    game.render_with_overlay(rt, assets, &mut reference, |_| {});
    assert!(optimized.pixels == reference.pixels, "{state} must match the full compositor at every native pixel");
}

#[test]
#[ignore = "requires prepared owner campaign and SDL frontend caches"]
fn native_flight_matches_full_compositor_and_keeps_logical_overlays() {
    let root = crate::find_repo_root().unwrap();
    let generated = root.join("private/generated");
    let profile = crate::TemporaryProfile::new(&root, "sdl-native-1080").unwrap();
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.0.clone()).unwrap();
    rt.native_1080 = true;
    rt.enable_high_scene();
    let mut prefs = rt.preferences();
    prefs.show_help = true;
    rt.apply_preferences(&prefs).unwrap();
    rt.start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(MissionEntry::New, &mut rt, &assets, &mixer, &mut speech)
        .unwrap();
    let keys = HashSet::new();
    for _ in 0..30 {
        game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
    }
    game.request_objective();
    game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(game.last_obs.as_ref().is_some_and(|o| o.objective_textbox_ticks > 0));
    assert_full_compositor_matches(&mut game, &mut rt, &assets, "objective");
    let mut got_hint = false;
    for _ in 0..160 {
        game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
        if game.hint_tracker.visible.is_some() {
            assert_full_compositor_matches(&mut game, &mut rt, &assets, "help callout");
            got_hint = true;
            break;
        }
    }
    assert!(got_hint, "automatic help callout must appear");
    rt.toggle_pause().unwrap();
    prefs.show_help = false;
    rt.apply_preferences(&prefs).unwrap();
    rt.toggle_pause().unwrap();
    for _ in 0..240 {
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    }
    let obs = game.last_obs.as_ref().unwrap();
    assert!(!obs.map_open && !obs.spells_open && !obs.player_information_open);
    assert_eq!(obs.objective_textbox_ticks, 0);
    assert!(obs.participant_notifications.is_empty());
    assert!(game.hint_tracker.visible.is_none());
    assert_ne!(rt.source_display_state().resolution_mode, 1);

    let flight = render(&mut game, &mut rt, &assets);
    assert_eq!((flight.width, flight.height), (1440, 1080));
    let mut reference = FrameBuf::new(640, 480);
    game.render_with_overlay(&mut rt, &assets, &mut reference, |_| {});
    assert!(
        flight.pixels == reference.pixels,
        "cropped ordinary-flight HUD must match the full exact path"
    );

    // Outside the HUD band the image is the actual native world, not a 640×480 upscale.
    let rows = game.hud_assets.as_ref().unwrap().flight_overlay_height();
    assert!(
        rows < 480,
        "flight HUD band should leave world samples to check"
    );
    let mut indices = vec![0; 1440 * 1080];
    let mut palette = vec![0; 768];
    rt.render_high_scene(&mut indices, &mut palette, false)
        .unwrap();
    for y in ((rows * 9 + 3) / 4..1080).step_by(17) {
        for x in (0..1440).step_by(19) {
            let p = usize::from(indices[y * 1440 + x]) * 3;
            assert_eq!(
                flight.pixels[y * 1440 + x],
                pack_rgba(palette[p], palette[p + 1], palette[p + 2], 255)
            );
        }
    }
    rt.source_viewport(false).unwrap();
    let viewport = render(&mut game, &mut rt, &assets);
    assert_eq!((viewport.width, viewport.height), (1440, 1080));
    let mut viewport_reference = FrameBuf::new(640, 480);
    game.render_with_overlay(&mut rt, &assets, &mut viewport_reference, |_| {});
    assert!(
        viewport.pixels == viewport_reference.pixels,
        "viewport position must agree with the full compositor"
    );

    game.request_menu_action("toggle_gameplay_map");
    for _ in 0..4 {
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    }
    assert!(game.map_open());
    let map = render(&mut game, &mut rt, &assets);
    assert_eq!((map.width, map.height), (1440, 1080));
    assert!(
        map.pixels != viewport.pixels,
        "opening the map must change the native frame"
    );

    rt.toggle_pause().unwrap();
    let paused = render(&mut game, &mut rt, &assets);
    assert_eq!((paused.width, paused.height), (1440, 1080));
    assert!(paused.pixels != map.pixels, "pause UI must be visible");
    let mut slots = SlotPicker::at(profile.0.join("saves"));
    slots.open(SlotAction::Save, rt.mode());
    for _ in 0..16 {
        slots.advance(33_333, &mut rt);
    }
    let mut slot_frame = FrameBuf::new(640, 480);
    game.render_with_overlay(&mut rt, &assets, &mut slot_frame, |logical| {
        slots.render(&assets, logical, (320, 240));
    });
    assert!(slot_frame.pixels != paused.pixels, "slot UI must be composed over pause");
    let mut overlaid = FrameBuf::new(640, 480);
    let marker = pack_rgba(3, 19, 211, 255);
    game.render_with_overlay(&mut rt, &assets, &mut overlaid, |logical| {
        slots.render(&assets, logical, (320, 240));
        logical.put(300, 200, marker);
    });
    for y in (200 * 9 + 3) / 4..(201 * 9 + 3) / 4 {
        for x in (300 * 9 + 3) / 4..(301 * 9 + 3) / 4 {
            assert_eq!(
                overlaid.pixels[y * 1440 + x],
                marker,
                "logical overlay position"
            );
        }
    }

    // The source resolution option is available from the paused settings menu.
    for _ in 0..3 {
        if rt.source_display_state().resolution_mode == 1 {
            break;
        }
        if rt.mode() == "playing" {
            rt.toggle_pause().unwrap();
        }
        rt.source_resolution_toggle().unwrap();
    }
    assert_eq!(rt.source_display_state().resolution_mode, 1);
    game.on_resolution_changed(true);
    let mut low = render(&mut game, &mut rt, &assets);
    assert_eq!(
        (low.width, low.height),
        (640, 480),
        "VGA draws into its logical canvas"
    );
    low.finish_low_resolution();
    assert_eq!(
        (low.width, low.height),
        (320, 200),
        "explicit VGA retains its stock output"
    );
    for _ in 0..3 {
        if rt.source_display_state().resolution_mode != 1 {
            break;
        }
        if rt.mode() == "playing" {
            rt.toggle_pause().unwrap();
        }
        rt.source_resolution_toggle().unwrap();
    }
    assert_ne!(rt.source_display_state().resolution_mode, 1);
    game.on_resolution_changed(false);
    let restored = render(&mut game, &mut rt, &assets);
    assert_eq!((restored.width, restored.height), (1440, 1080));
}
