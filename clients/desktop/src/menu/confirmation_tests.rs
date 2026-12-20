use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::menu::{FrontendSubscreen, MenuAction};

fn key(scancode: i32) -> Event {
    Event::KeyDown {
        scancode,
        keycode: 0,
        repeat: false,
    }
}

#[test]
fn original_map_reset_cancel_and_confirm_keep_or_clear_the_frontier() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-campaign-reset").unwrap();
    let mut rt = Runtime::bootstrap_with_profile(&root, false, scratch.0.join("profile")).unwrap();
    let assets = FrontendAssets::load(&root.join("private/generated")).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&root.join("private/generated"));
    let mut ui = FrontendUi::new();
    rt.enter_campaign_map(true).unwrap();
    let before = rt.campaign_menu().unwrap();
    assert!(before.available_levels.len() > 1);
    let control = assets
        .campaign_controls
        .iter()
        .find(|c| c.source_action == 0x25f640)
        .unwrap();
    assert_eq!(control.action, Some(MenuAction::ResetCampaign));
    let open = |ui: &mut FrontendUi, rt: &mut Runtime, speech: &mut SpeechBank| {
        ui.handle_click(control.x + 1, control.y + 1, rt, &assets, &mixer, speech);
        assert!(ui.confirmation_open());
    };
    open(&mut ui, &mut rt, &mut speech);
    // Input during opening is drained, so the opening action cannot confirm it.
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    ui.advance_confirmation(200_000, &mut rt, &assets);
    assert!(ui.confirmation_open());
    assert!(ui.handle_confirmation(&key(SC_ESCAPE), &assets));
    ui.advance_confirmation(200_000, &mut rt, &assets);
    assert!(!ui.confirmation_open());
    let cancelled = rt.campaign_menu().unwrap();
    assert_eq!(cancelled.available_levels, before.available_levels);
    assert_eq!(cancelled.completed_levels, before.completed_levels);
    assert_eq!(cancelled.selected_level_id, before.selected_level_id);
    open(&mut ui, &mut rt, &mut speech);
    ui.advance_confirmation(200_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    assert_eq!(
        rt.campaign_menu().unwrap().available_levels,
        before.available_levels,
        "the campaign is retained until the scroll closes"
    );
    ui.advance_confirmation(200_000, &mut rt, &assets);
    let reset = rt.campaign_menu().unwrap();
    assert!(!ui.confirmation_open());
    assert_eq!(reset.available_levels.len(), 1);
    assert!(reset.completed_levels.is_empty());
    assert!(ui.subscreen == FrontendSubscreen::None);
}

#[test]
fn title_help_and_f1_use_the_persisted_preference() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-title-help").unwrap();
    let profile = scratch.0.join("profile");
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    let assets = FrontendAssets::load(&root.join("private/generated")).unwrap();
    let mut ui = FrontendUi::new();
    let mut prefs = rt.preferences();
    prefs.show_help = false;
    rt.apply_preferences(&prefs).unwrap();
    let mut without = FrameBuf::new(640, 480);
    ui.render_title(&assets, &mut without, rt.preferences_ref().show_help);
    ui.toggle_help(&mut rt);
    let mut with = FrameBuf::new(640, 480);
    ui.render_title(&assets, &mut with, rt.preferences_ref().show_help);
    assert_ne!(without.pixels, with.pixels);
    drop(rt);
    let cold = Runtime::bootstrap_with_profile(&root, false, profile).unwrap();
    assert!(cold.preferences_ref().show_help);
}

#[test]
fn title_quit_waits_for_scroll_and_cancel_returns_to_title() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-quit-scroll").unwrap();
    let mut rt = Runtime::bootstrap_with_profile(&root, false, scratch.0.join("profile")).unwrap();
    let assets = FrontendAssets::load(&root.join("private/generated")).unwrap();
    let mut ui = FrontendUi::new();
    ui.open_quit();
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    assert!(!ui.advance_confirmation(250_000, &mut rt, &assets));
    assert!(ui.confirmation_open(), "held opening input cannot quit");
    assert!(ui.handle_confirmation(&key(SC_ESCAPE), &assets));
    assert!(!ui.advance_confirmation(250_000, &mut rt, &assets));
    assert!(!ui.confirmation_open());
    assert!(ui.subscreen == FrontendSubscreen::None);
    assert_eq!(rt.mode(), "title");
    ui.open_quit();
    assert!(!ui.advance_confirmation(250_000, &mut rt, &assets));
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    assert!(ui.confirmation_open());
    assert!(ui.advance_confirmation(250_000, &mut rt, &assets));
}

#[test]
fn source_name_scroll_cancels_or_publishes_after_closing() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-name-scroll").unwrap();
    let profile = scratch.0.join("profile");
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    let assets = FrontendAssets::load(&root.join("private/generated")).unwrap();
    let mut ui = FrontendUi::new();
    let original = rt.preferences_ref().player_name.clone();
    ui.subscreen = FrontendSubscreen::PlayerName;
    ui.name_draft.clear();
    ui.open_player_name();
    assert!(ui.handle_confirmation(&Event::TextInput("EARLY".into()), &assets));
    assert!(ui.name_draft.is_empty(), "opening input is drained");
    ui.advance_confirmation(250_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&Event::TextInput("OLIVER".into()), &assets));
    assert!(ui.handle_confirmation(&key(SC_ESCAPE), &assets));
    ui.advance_confirmation(250_000, &mut rt, &assets);
    assert_eq!(rt.preferences_ref().player_name, original);
    ui.subscreen = FrontendSubscreen::PlayerName;
    ui.name_draft.clear();
    ui.open_player_name();
    ui.advance_confirmation(250_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&Event::TextInput("OLIVER".into()), &assets));
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    assert_eq!(rt.preferences_ref().player_name, original);
    ui.advance_confirmation(250_000, &mut rt, &assets);
    assert_eq!(rt.preferences_ref().player_name, "OLIVER");
    drop(rt);
    let cold = Runtime::bootstrap_with_profile(&root, false, profile).unwrap();
    assert_eq!(cold.preferences_ref().player_name, "OLIVER");
}
