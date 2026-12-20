use super::*;
use crate::menu::{FrontendAssets, MenuAction};

#[test]
fn installed_title_and_map_help_follow_the_hovered_source_action() {
    let root = crate::find_repo_root().unwrap();
    let assets = FrontendAssets::load(&root.join("private/generated")).unwrap();
    let mut state = TitleHelp::default();
    let first = state.selected(&assets.startup_help).unwrap().text_selector;
    let load = assets
        .startup_buttons
        .iter()
        .find(|b| b.action == Some(MenuAction::LoadGame))
        .unwrap();
    state.advance(16, Some(load.help_key), &assets.startup_help);
    let load_help = state.selected(&assets.startup_help).unwrap();
    assert_eq!(load_help.help_key, load.help_key);
    assert_ne!(load_help.text_selector, first);
    state.advance(1_000, None, &assets.startup_help);
    assert_eq!(
        state.selected(&assets.startup_help).unwrap().help_key,
        load.help_key
    );
    state.advance(1_001, None, &assets.startup_help);
    assert_eq!(
        state.selected(&assets.startup_help).unwrap().text_selector,
        first
    );
    state.advance(2_000, None, &assets.startup_help);
    assert_ne!(
        state.selected(&assets.startup_help).unwrap().text_selector,
        first
    );

    for (action, record) in [
        (MenuAction::BackToTitle, 466),
        (MenuAction::ResetCampaign, 467),
        (MenuAction::SaveGame, 406),
        (MenuAction::LoadGame, 405),
    ] {
        let control = assets
            .campaign_controls
            .iter()
            .find(|control| control.action == Some(action))
            .unwrap();
        let row = assets
            .campaign_help
            .iter()
            .find(|row| row.help_key == control.help_key)
            .unwrap();
        assert_eq!(row.text_selector, record);
        assert!(!assets.text(record).is_empty());
    }
}
