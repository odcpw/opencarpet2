//! Translation of legacy MC2 menu cache selectors into semantic actions.
use std::collections::HashMap;

use super::{MenuAction, PauseProfileAssets, StartupHelpCallout};

const LEGACY_MENU_SCHEMAS: [&str; 3] = [
    "mc2-owner-campaign-menu-cache/v1",
    "mc2-owner-campaign-menu-cache/v2",
    "mc2-owner-campaign-menu-cache/v3",
];

fn is_mc2_cache(schema: &str) -> bool {
    LEGACY_MENU_SCHEMAS.contains(&schema)
}

/// `textBoxStr_E2516` in the pinned remc2 source. Legacy caches retain the
/// button help keys but predate an explicit campaign-help table.
pub(super) fn campaign_help(schema: &str) -> Vec<StartupHelpCallout> {
    if !is_mc2_cache(schema) { return Vec::new(); }
    [
        (466, 303, 361, 476, 362, 572, 440, 11),
        (405, 350, 65, 529, 82, 596, 28, 8),
        (406, 126, 65, 123, 82, 55, 28, 9),
        (467, 127, 360, 123, 374, 52, 432, 16),
    ].into_iter().map(|(text_selector, x, y, line_x, line_y, line_end_x, line_end_y, help_key)|
        StartupHelpCallout { text_selector, x, y, line_x, line_y, line_end_x, line_end_y, help_key }
    ).collect()
}

pub(super) fn action(
    schema: &str,
    semantic: Option<MenuAction>,
    source: u32,
) -> Option<MenuAction> {
    semantic.or_else(|| {
        if !is_mc2_cache(schema) {
            return None;
        }
        Some(match source {
            2458448 => MenuAction::PlayGame,
            2461936 | 2488352 => MenuAction::LoadGame,
            2463536 | 2488320 => MenuAction::SaveGame,
            2466144 => MenuAction::Joystick,
            2467344 => MenuAction::Keyboard,
            2460128 => MenuAction::Language,
            2465280 => MenuAction::PlayerName,
            2460032 => MenuAction::Quit,
            2485888 => MenuAction::Multiplayer,
            2487840 => MenuAction::BackToTitle,
            2487872 => MenuAction::ResetCampaign,
            _ => return None,
        })
    })
}

const MC2_PAUSE_ACTIONS: [(&str, usize); 5] = [
    ("save_game", 174),
    ("load_game", 175),
    ("sound", 176),
    ("music", 177),
    ("settings", 178),
];

pub(super) fn pause_actions(
    schema: &str,
    mut actions: HashMap<String, usize>,
) -> HashMap<String, usize> {
    if is_mc2_cache(schema) {
        for (name, selector) in MC2_PAUSE_ACTIONS {
            actions.entry(name.to_owned()).or_insert(selector);
        }
    }
    actions
}

/// Low-resolution MC2 HUD symbols have source selectors regardless of the
/// menu cache's chosen semantic keys. Re-key them together so swaps are safe.
pub(crate) fn bind_low_pause_actions(
    profile: &mut PauseProfileAssets,
    actions: &HashMap<String, usize>,
) {
    for sprites in [&mut profile.bitmaps, &mut profile.disabled] {
        let originals = MC2_PAUSE_ACTIONS.map(|(_, selector)| sprites.remove(&selector));
        for ((name, _), sprite) in MC2_PAUSE_ACTIONS.into_iter().zip(originals) {
            if let (Some(&selector), Some(sprite)) = (actions.get(name), sprite) {
                sprites.insert(selector, sprite);
            }
        }
    }
}

/// Keep the original profile for dialog and option artwork: a custom action
/// selector may overlap one of those source-only bitmap numbers.
pub(crate) fn low_pause_action_profile(
    source: &PauseProfileAssets,
    actions: &HashMap<String, usize>,
) -> PauseProfileAssets {
    let mut profile = source.clone();
    bind_low_pause_actions(&mut profile, actions);
    profile
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::RgbaSprite;

    #[test]
    fn legacy_defaults_and_custom_actions_are_resolved_at_the_cache_boundary() {
        let explicit = HashMap::from([("settings".to_owned(), 901)]);
        let legacy = pause_actions("mc2-owner-campaign-menu-cache/v3", explicit.clone());
        assert_eq!(legacy["settings"], 901);
        assert_eq!(legacy["save_game"], 174);
        assert_eq!(legacy.len(), 5);
        assert_eq!(
            pause_actions("standalone-menu/v1", explicit.clone()),
            explicit
        );
        assert!(pause_actions("standalone-menu/v1", HashMap::new()).is_empty());
    }

    #[test]
    fn low_resolution_pause_sprites_follow_semantic_selector_swaps() {
        let sprites = MC2_PAUSE_ACTIONS
            .into_iter()
            .map(|(_, selector)| {
                (
                    selector,
                    RgbaSprite {
                        width: selector,
                        height: 1,
                        rgba: vec![0; 4],
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        let mut profile = PauseProfileAssets {
            palette_rgb8: [[0; 3]; 256],
            colour_indices: [0; 5],
            building_colours: [0; 3],
            bitmaps: sprites.clone(),
            disabled: sprites,
        };
        let actions = pause_actions(
            "mc2-owner-campaign-menu-cache/v3",
            HashMap::from([("save_game".to_owned(), 178), ("settings".to_owned(), 174)]),
        );
        bind_low_pause_actions(&mut profile, &actions);
        for sprites in [&profile.bitmaps, &profile.disabled] {
            assert_eq!(sprites[&actions["save_game"]].width, 174);
            assert_eq!(sprites[&actions["settings"]].width, 178);
            assert_eq!(sprites[&actions["load_game"]].width, 175);
        }
    }

    #[test]
    fn custom_action_selector_does_not_replace_dialog_artwork() {
        let mut source = PauseProfileAssets {
            palette_rgb8: [[0; 3]; 256], colour_indices: [0; 5], building_colours: [0; 3],
            bitmaps: HashMap::new(), disabled: HashMap::new(),
        };
        source.bitmaps.insert(168, RgbaSprite { width: 50, height: 1, rgba: vec![0; 4] });
        source.bitmaps.insert(174, RgbaSprite { width: 70, height: 1, rgba: vec![0; 4] });
        let actions = HashMap::from([("save_game".to_owned(), 168)]);
        let action_profile = low_pause_action_profile(&source, &actions);
        assert_eq!(source.bitmaps[&168].width, 50);
        assert_eq!(action_profile.bitmaps[&168].width, 70);
    }
}
