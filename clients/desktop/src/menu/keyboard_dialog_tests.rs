use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::menu::MenuAction;
use sim_core::game_runtime::preferences::{InputKey, PlayerPreferences};

#[test]
fn source_keyboard_defaults_reset_the_owned_preferences_and_survive_restart() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-keyboard-defaults").unwrap();
    let path = profile.0.join("profile");
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, false, path.clone()).unwrap();
    let mut prefs = rt.preferences();
    prefs.keys[0] = InputKey::F;
    prefs.sound_volume = 22;
    prefs.music_volume = 37;
    prefs.show_help = false;
    prefs.brightness = [1, 2, 3];
    prefs.player_name = "TESTER".into();
    rt.apply_preferences(&prefs).unwrap();
    let mut ui = FrontendUi::new();
    let button = assets
        .startup_buttons
        .iter()
        .find(|button| button.action == Some(MenuAction::Keyboard))
        .unwrap();
    ui.handle_click(
        button.x + 1,
        button.y + 1,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    );
    assert!(ui.subscreen == FrontendSubscreen::Keyboard);
    ui.handle_click(274, 11, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(rt.preferences_ref().keys, PlayerPreferences::default().keys);
    assert_eq!(
        (
            rt.preferences_ref().sound_volume,
            rt.preferences_ref().music_volume
        ),
        (127, 127)
    );
    assert!(rt.preferences_ref().show_help);
    assert_eq!(rt.preferences_ref().brightness, [0, 2, 0]);
    assert_eq!(rt.preferences_ref().player_name, "TESTER");
    ui.handle_click(284, 382, &mut rt, &assets, &mixer, &mut speech);
    assert!(ui.subscreen == FrontendSubscreen::None);
    drop(rt);
    let cold = Runtime::bootstrap_with_profile(&root, false, path).unwrap();
    assert_eq!(
        cold.preferences_ref().keys,
        PlayerPreferences::default().keys
    );
    assert_eq!(cold.preferences_ref().sound_volume, 127);
    assert_eq!(cold.preferences_ref().player_name, "TESTER");
}
