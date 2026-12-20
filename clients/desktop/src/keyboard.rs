//! SDL physical scancodes for the ten portable CONFIG.DAT assignments.
use sim_core::game_runtime::preferences::{InputKey, PlayerPreferences};
use std::collections::HashSet;

use crate::sdl::*;

use InputKey::*;
const KEY_CODES: &[(InputKey, i32)] = &[
    (A, 4),
    (B, 5),
    (C, 6),
    (D, 7),
    (E, 8),
    (F, 9),
    (G, 10),
    (H, 11),
    (I, 12),
    (J, 13),
    (K, 14),
    (L, 15),
    (M, 16),
    (N, 17),
    (O, 18),
    (Q, 20),
    (S, 22),
    (T, 23),
    (U, 24),
    (V, 25),
    (W, 26),
    (X, 27),
    (Y, 28),
    (Z, 29),
    (Minus, 45),
    (Equals, 46),
    (Backslash, 49),
    (Semicolon, 51),
    (Comma, 54),
    (Period, 55),
    (Slash, 56),
    (UpArrow, SC_UP),
    (DownArrow, SC_DOWN),
    (LeftArrow, SC_LEFT),
    (RightArrow, SC_RIGHT),
    (Return, SC_RETURN),
    (Space, SC_SPACE),
    (LeftControl, SC_LCTRL),
    (RightControl, SC_RCTRL),
    (LeftShift, SC_LSHIFT),
    (RightShift, SC_RSHIFT),
    (LeftAlt, SC_LALT),
    (RightAlt, SC_RALT),
];

pub fn input_key(scancode: i32) -> Option<InputKey> {
    KEY_CODES
        .iter()
        .find(|(_, code)| *code == scancode)
        .map(|(key, _)| *key)
}

pub fn scancode(key: InputKey) -> Option<i32> {
    KEY_CODES.iter().find(|&&(entry, _)| entry == key).map(|&(_, code)| code)
}

pub fn matches_binding(prefs: &PlayerPreferences, index: usize, scancode: i32) -> bool {
    let binding = prefs.keys[index];
    let key = input_key(scancode);
    if let Some(key) = key {
        if binding == key {
            return true;
        }
        if prefs.keys.contains(&key) {
            return false;
        }
    }
    match (index, binding) {
        (0, UpArrow) => scancode == SC_W,
        (1, DownArrow) => scancode == SC_S,
        (2, LeftArrow) => matches!(scancode, SC_A | SC_Q),
        (3, RightArrow) => scancode == SC_D,
        (4, Return) => matches!(scancode, SC_TAB | SC_M),
        (5, LeftControl) => scancode == SC_RCTRL,
        (6 | 9, LeftAlt) => scancode == SC_RALT,
        (7 | 8, RightShift) => scancode == SC_LSHIFT,
        _ => false,
    }
}

pub fn held(keys: &HashSet<i32>, prefs: &PlayerPreferences, index: usize) -> bool {
    keys.iter()
        .any(|&scancode| matches_binding(prefs, index, scancode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remapped_keys_displace_aliases_and_reach_their_actions() {
        let mut prefs = PlayerPreferences::default();
        assert!(matches_binding(&prefs, 0, SC_W));
        assert!(matches_binding(&prefs, 4, SC_TAB));
        assert!(matches_binding(&prefs, 5, SC_LCTRL));
        prefs.keys[0] = F;
        prefs.keys[4] = W;
        prefs.keys[5] = E;
        prefs.validate().unwrap();
        assert!(!matches_binding(&prefs, 0, SC_W));
        assert!(matches_binding(&prefs, 0, SC_F));
        assert!(matches_binding(&prefs, 4, SC_W));
        assert!(!matches_binding(&prefs, 4, SC_TAB));
        assert!(matches_binding(&prefs, 5, SC_E));
        assert!(!matches_binding(&prefs, 5, SC_LCTRL));
    }

    #[test]
    fn saved_keyboard_dialog_drives_map_spells_and_source_speed_after_restart() {
        use crate::audio::{AudioMixer, SpeechBank};
        use crate::gameplay::GameplayState;
        use crate::menu::{FrontendAssets, FrontendSubscreen, FrontendUi};
        use crate::sim::Runtime;

        let root = crate::find_repo_root().unwrap();
        let profile = crate::TemporaryProfile::new(&root, "sdl-keys").unwrap();
        let generated = root.join("private/generated");
        let assets = FrontendAssets::load(&generated).unwrap();
        let mixer = AudioMixer::new_headless();
        let mut speech = SpeechBank::open(&generated);
        let mut ui = FrontendUi::new();
        let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.0.clone()).unwrap();
        ui.handle_click(435, 253, &mut rt, &assets, &mixer, &mut speech);
        assert!(ui.subscreen == FrontendSubscreen::Keyboard);
        ui.handle_click(200, 180, &mut rt, &assets, &mixer, &mut speech); // Source Map row
        ui.keyboard_key(SC_F, &mut rt);
        ui.keyboard_key(SC_E, &mut rt); // Spells
        drop(rt);
        let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.0.clone()).unwrap();
        assert_eq!(&rt.preferences_ref().keys[4..6], &[F, E]);
        let id = "level.magic_carpet_2.night_spire";
        rt.start_mission(Some(id), false).unwrap();
        let mut game = GameplayState::new();
        let mission = assets.mission_by_id(id).unwrap();
        game.reset_for_level(
            Some(id),
            Some(mission.source_internal_index),
            Some(&mission.pause_profile),
            &rt,
            &mixer,
        ).unwrap();
        let mut keys = HashSet::new();
        for want_map in [true, false] {
            game.on_key_down(SC_F, &keys, &mut rt, speech.is_available());
            game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
            assert_eq!(game.map_open(), want_map);
        }
        keys.insert(SC_E);
        game.on_key_down(SC_E, &keys, &mut rt, speech.is_available());
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert!(game.spells_open());
        keys.remove(&SC_E);
        game.on_key_up(SC_E, &keys, rt.preferences_ref());
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert!(!game.spells_open());
        let before = rt.session_counters().unwrap().1;
        game.on_key_down(SC_F3, &keys, &mut rt, speech.is_available());
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert_eq!(rt.session_counters().unwrap().1 - before, 4);
    }
}
