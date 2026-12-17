use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::gameplay::GameplayState;
use std::collections::HashSet;

fn capture(name: &str, frame: &crate::gfx::FrameBuf) {
    let Some(dir) = std::env::var_os("MC_ITALIAN_CAPTURE") else { return; };
    let mut ppm = format!("P6\n{} {}\n255\n", frame.width, frame.height).into_bytes();
    for pixel in &frame.pixels {
        ppm.extend_from_slice(&pixel.to_le_bytes()[..3]);
    }
    std::fs::write(std::path::Path::new(&dir).join(name), ppm).unwrap();
}

#[test]
#[ignore = "requires a qualified MC_ITALIAN_MENU_CACHE"]
fn italian_selection_renders_the_live_objective_in_both_resolutions() {
    let root = crate::find_repo_root().unwrap();
    let generated = root.join("private/generated");
    let menu_root = std::path::PathBuf::from(std::env::var_os("MC_ITALIAN_MENU_CACHE").unwrap());
    let profile = crate::TemporaryProfile::new(&root, "sdl-italian-objective").unwrap();
    let mut manifest = crate::manifest::default_mc2(&root).unwrap();
    manifest.frontend.menu_cache_dir = Some(menu_root.clone());
    let mut assets = FrontendAssets::load_at(
        &menu_root,
        manifest.frontend.title_music_path.as_ref().unwrap(),
    ).unwrap();
    let italian = assets.languages.summaries.iter()
        .find(|locale| locale.aliases.iter().any(|alias| alias.eq_ignore_ascii_case("LANGUAGE/L5.TXT")))
        .expect("the qualified cache includes the original Italian L5 pack").id.clone();
    let briefing_record = assets.mission_by_id("level.magic_carpet_2.night_spire").unwrap().briefing_selector;
    let english_briefing = assets.text(briefing_record).to_owned();
    let mut rt = Runtime::bootstrap_manifest(false, profile.0.clone(), &manifest).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut ui = FrontendUi::new();
    let button = assets.startup_buttons.iter().find(|button| button.action == Some(MenuAction::Language))
        .expect("the original language button exists");
    ui.handle_click(button.x + 1, button.y + 1, &mut rt, &assets, &mixer, &mut speech);
    assert!(ui.subscreen == FrontendSubscreen::Language);
    let initial_language = ui.language_index;
    ui.handle_click(358, 206, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(ui.language_index, initial_language, "a click outside the control does not cycle");
    let choose_next = |ui: &mut FrontendUi, rt: &mut Runtime, speech: &mut SpeechBank| {
        ui.handle_click(LANGUAGE_NEXT.0 + 1, LANGUAGE_NEXT.1 + 1, rt, &assets, &mixer, speech);
    };
    for _ in 0..assets.lang_flags.len() {
        if assets.lang_flags[ui.language_index].0 == italian { break; }
        choose_next(&mut ui, &mut rt, &mut speech);
    }
    assert_eq!(assets.lang_flags[ui.language_index].0, italian);
    ui.close_language();
    assert!(rt.preferences_ref().selected_locale.is_none());
    ui.handle_click(button.x + 1, button.y + 1, &mut rt, &assets, &mixer, &mut speech);
    for _ in 0..assets.lang_flags.len() {
        if assets.lang_flags[ui.language_index].0 == italian { break; }
        choose_next(&mut ui, &mut rt, &mut speech);
    }
    ui.handle_click(LANGUAGE_ACCEPT.0 + 1, LANGUAGE_ACCEPT.1 + 1,
        &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(rt.preferences_ref().selected_locale.as_deref(), Some(italian.as_str()));
    assets.select_locale(rt.preferences_ref().selected_locale.as_deref()).unwrap();
    assert!(!rt.preferences_ref().auto_show_objectives_for_foreign_languages);

    rt.enter_campaign_map(true).unwrap();
    rt.campaign_menu_cmd(&json!({"action":"select_mission", "level_id":"level.magic_carpet_2.payahandra_ruins"})).unwrap();
    let map = rt.campaign_menu().unwrap();
    assert_eq!(map.selected_level_id.as_deref(), Some("level.magic_carpet_2.payahandra_ruins"));
    assert_eq!(map.briefing_level_id.as_deref(), Some("level.magic_carpet_2.night_spire"));
    ui.reset_campaign_entry(&rt, &assets);
    let original_briefing = assets.text(briefing_record).to_owned();
    assert_ne!(original_briefing, english_briefing, "the selected Italian briefing differs from English");
    let mut translated_map = crate::gfx::FrameBuf::new(640, 480);
    ui.render(&rt, &assets, &mut translated_map);
    capture("italian-map.ppm", &translated_map);
    assets.texts[briefing_record] = english_briefing;
    let mut english_map = crate::gfx::FrameBuf::new(640, 480);
    ui.render(&rt, &assets, &mut english_map);
    assert_ne!(translated_map.pixels, english_map.pixels, "the campaign map draws the selected locale briefing");
    assets.texts[briefing_record] = original_briefing;
    let secret = assets.missions.iter().find(|mission| mission.is_secret).unwrap().level_id.clone();
    rt.campaign_menu_cmd(&json!({"action":"select_mission", "level_id":secret})).unwrap();
    assert!(rt.campaign_menu().unwrap().briefing_text_level_id.is_none());
    let mut secret_frame = crate::gfx::FrameBuf::new(640, 480);
    ui.render(&rt, &assets, &mut secret_frame);
    let secret_record = assets.mission_by_id(&secret).unwrap().briefing_selector;
    let secret_text = std::mem::replace(&mut assets.texts[secret_record], "changed secret briefing".into());
    let mut secret_changed = crate::gfx::FrameBuf::new(640, 480);
    ui.render(&rt, &assets, &mut secret_changed);
    assert_eq!(secret_frame.pixels, secret_changed.pixels, "secret briefing remains suppressed");
    assets.texts[secret_record] = secret_text;
    drop(rt);
    let mut rt = Runtime::bootstrap_manifest(true, profile.0.clone(), &manifest).unwrap();
    assert_eq!(rt.preferences_ref().selected_locale.as_deref(), Some(italian.as_str()));

    let level = "level.magic_carpet_2.revealed_way";
    rt.start_mission(Some(level), true).unwrap();
    let mission = assets.mission_by_id(level).unwrap();
    let mut game = GameplayState::new();
    game.reset_for_level(Some(level), Some(mission.source_internal_index), Some(&mission.pause_profile),
        &rt, &mixer).unwrap();
    let keys = HashSet::new();
    for _ in 0..80 {
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
        if game.speech_triggers > 0 { break; }
    }
    assert!(game.speech_triggers > 0, "ordinary objective speech was presented");
    assert_eq!(game.last_obs.as_ref().unwrap().objective_textbox_ticks, 0,
        "speech alone does not show foreign text while the preference is off");
    game.on_key_down(crate::sdl::SC_O, &keys, &mut rt, true);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    let obs = game.last_obs.as_ref().unwrap();
    assert!(obs.objective_textbox_ticks > 0, "ordinary objective input opened the textbox");
    let record = game.hud_assets.as_ref().unwrap().objective_record(
        game.last_objective_stage.as_ref().unwrap(), obs.objective_secret_announcement_record,
    ).unwrap();
    let text = assets.text(record).to_owned();
    let accented = text.chars().find(|c| (0x80..=0xff).contains(&u32::from(*c)))
        .expect("the actual selected Italian objective contains a source high byte");
    let locale = assets.languages.binding(Some(&italian)).unwrap();
    for font_id in ["font1", "hfont3"] {
        let font = &locale.fonts[font_id];
        let glyph = &font.glyphs[accented as usize + 1];
        assert_eq!(glyph.width, font.glyphs[33].width, "the comparison preserves text layout");
        assert!(font.masks[glyph.offset..glyph.offset + glyph.length].iter().any(|pixel| *pixel != 0),
            "the selected {font_id} source glyph has visible pixels");
    }
    if rt.source_display_state().resolution_mode == 0 {
        rt.toggle_pause().unwrap();
        rt.source_resolution_toggle().unwrap();
        game.on_resolution_changed(true);
    }
    let mut modes = HashSet::new();
    for _ in 0..2 {
        let mode = rt.source_display_state().resolution_mode;
        modes.insert(mode);
        let mut original = crate::gfx::FrameBuf::new(640, 480);
        game.render(&mut rt, &assets, &mut original);
        assets.texts[record] = text.replace(accented, " ");
        let mut without_accent = crate::gfx::FrameBuf::new(640, 480);
        game.render(&mut rt, &assets, &mut without_accent);
        if mode == 1 {
            original.finish_low_resolution();
            without_accent.finish_low_resolution();
        }
        assert_eq!((original.width, original.height), if mode == 1 { (320, 200) } else { (640, 480) });
        capture(if mode == 1 { "italian-objective-low.ppm" } else { "italian-objective-high.ppm" }, &original);
        assert_ne!(original.pixels, without_accent.pixels,
            "the Italian objective byte contributes visible pixels in source resolution {mode}");
        assets.texts[record] = text.clone();
        rt.toggle_pause().unwrap();
        assert_eq!(rt.mode(), "paused", "source resolution can be changed only from a paused mission");
        rt.source_resolution_toggle().unwrap();
        assert_eq!(rt.mode(), "playing", "source resolution change resumes the mission");
        game.on_resolution_changed(rt.source_display_state().resolution_mode == 1);
    }
    assert!(modes.contains(&1) && modes.iter().any(|mode| *mode != 1));
    drop(rt);
    let mut cold = Runtime::bootstrap_manifest(true, profile.0.clone(), &manifest).unwrap();
    assert_eq!(cold.preferences_ref().selected_locale.as_deref(), Some(italian.as_str()));
    let mut prefs = cold.preferences();
    prefs.auto_show_objectives_for_foreign_languages = true;
    cold.apply_preferences(&prefs).unwrap();
    cold.start_mission(Some(level), true).unwrap();
    let mission = assets.mission_by_id(level).unwrap();
    let mut automatic = GameplayState::new();
    automatic.reset_for_level(Some(level), Some(mission.source_internal_index), Some(&mission.pause_profile),
        &cold, &mixer).unwrap();
    for _ in 0..80 {
        automatic.tick(33_333, &keys, &mut cold, &assets, &mixer, &mut speech);
        if automatic.speech_triggers > 0 { break; }
    }
    assert!(automatic.speech_triggers > 0, "ordinary objective speech was presented after cold reopen");
    assert!(automatic.last_obs.as_ref().unwrap().objective_textbox_ticks > 0,
        "the enabled foreign-language policy displays text alongside speech");
    drop(cold);
    let mut muted = Runtime::bootstrap_manifest(true, profile.0.clone(), &manifest).unwrap();
    let mut prefs = muted.preferences();
    prefs.speech_enabled = false;
    prefs.auto_show_objectives_for_foreign_languages = false;
    muted.apply_preferences(&prefs).unwrap();
    muted.start_mission(Some(level), true).unwrap();
    let mut silent = GameplayState::new();
    silent.reset_for_level(Some(level), Some(mission.source_internal_index), Some(&mission.pause_profile),
        &muted, &mixer).unwrap();
    for _ in 0..80 {
        silent.tick(33_333, &keys, &mut muted, &assets, &mixer, &mut speech);
        if silent.last_obs.as_ref().is_some_and(|obs| obs.objective_textbox_ticks > 0) { break; }
    }
    assert_eq!(silent.speech_triggers, 0, "disabled speech never queues an objective segment");
    assert!(silent.last_obs.as_ref().unwrap().objective_textbox_ticks > 0,
        "the source shows objective text when speech is disabled");
}
