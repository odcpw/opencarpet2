//! Pure native Rust SDL2 desktop client for Magic Carpet II (`sim-core` + `remc2` fidelity).
mod audio;
mod authored_audio;
mod authored_hud;
mod authored_player;
mod authored_runtime;
mod authored_slots;
mod cli;
mod manifest;
mod runtime_kind;
mod smoke_game;
mod gameplay;
mod gfx;
mod hud;
mod joystick;
mod installed_campaign;
mod console;
mod boot_menu;
mod keyboard;
mod media;
mod menu;
mod menu_action;
mod nightspire_flight;
mod pause;
mod save_slots;
mod slot_load;
mod sdl;
mod sim;

use serde_json::json;
use std::collections::{HashSet, VecDeque};
use std::env;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::audio::{AudioMixer, SpeechBank};
use crate::gameplay::GameplayState;
use crate::gfx::{FrameBuf, pack_rgba};
use crate::media::MediaPlayer;
use crate::menu::{FrontendAssets, FrontendSubscreen, FrontendUi, MenuOutcome};
use crate::menu::slot_dialog::{SlotPicker, SlotResponse};
use crate::pause::PauseResult;
use crate::sdl::{
    Event, SC_DOWN, SC_ESCAPE, SC_F1, SC_LEFT, SC_P, SC_RETURN, SC_RIGHT,
    SC_SPACE, SC_UP, SdlHost,
};
use crate::sim::Runtime;

fn is_player_root(path: &Path) -> bool {
    // Packaged players ship the game manifest. A standalone engine checkout
    // can run authored worlds without any campaign or retail data.
    path.join("games/mc2/game-manifest.json").is_file()
        || (path.join("crates/sim-core/Cargo.toml").is_file()
            && path.join("clients/desktop/Cargo.toml").is_file())
}

fn find_repo_root() -> Result<PathBuf, String> {
    if let Ok(explicit) = env::var("MC_REPO_ROOT") {
        let p = PathBuf::from(explicit);
        if is_player_root(&p) {
            return Ok(p);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        let mut cur = exe.parent().map(Path::to_path_buf);
        while let Some(d) = cur {
            candidates.push(d.clone());
            cur = d.parent().map(Path::to_path_buf);
        }
    }
    if let Ok(cwd) = env::current_dir() {
        let mut cur = Some(cwd);
        while let Some(d) = cur {
            candidates.push(d.clone());
            cur = d.parent().map(Path::to_path_buf);
        }
    }
    #[cfg(debug_assertions)]
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    for c in candidates {
        if is_player_root(&c) {
            return Ok(c);
        }
    }
    Err("Could not locate the player root (set MC_REPO_ROOT)".into())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--smoke-clipboard") {
        console::screenshot::smoke_clipboard();
        return;
    }
    if args.iter().any(|a| a == "--smoke-sdl") {
        let sdl = SdlHost::init("Magic Carpet II (SDL Hardware Test)", 640, 480)
            .expect("SDL init failed");
        let mixer = AudioMixer::new(&sdl);
        if !mixer.available {
            eprintln!("SMOKE SDL FAILED: SDL audio device unavailable");
            std::process::exit(1);
        }
        let fb = FrameBuf::new(640, 480);
        sdl.present(&fb.pixels, fb.width, fb.height);
        sdl.delay(50);
        println!("SMOKE SDL OK: video=SDL2 audio_available={}", mixer.available);
        return;
    }
    if let Err(error) = run_launcher(args) {
        eprintln!("Game error: {error}");
        std::process::exit(1);
    }
}

fn run_launcher(args: Vec<String>) -> Result<(), String> {
    use sim_core::game_definition::game_discovery::{discover, launcher_directory};
    let repo = find_repo_root()?;
    let local = env::current_dir().map_err(|error| error.to_string())?;
    let launcher = launcher_directory();
    let cli_ai = cli::ai_selection(&args)?;
    let mut ai = cli_ai.clone().unwrap_or_default();
    let mut catalog = discover(&repo, &local, &launcher);
    let mut selected = match cli::game_selection(&args)? {
        cli::GameSelection::DefaultMc2 => None,
        cli::GameSelection::Manifest(path) | cli::GameSelection::SmokeManifest(path) => Some(catalog.resolve_game(&path)),
    };
    let mut pack = args.iter().position(|arg| arg == "--pack").map(|index| {
        args.get(index + 1).filter(|value| !value.starts_with("--")).cloned()
            .ok_or("--pack requires a preset or a path")
    }).transpose()?;
    if let Some(value) = &mut pack
        && let Some(row) = catalog.packs.iter().find(|row| row.name == *value)
    {
        *value = row.path.to_string_lossy().into_owned();
    }
    let mut explicit = selected.is_some() || pack.is_some() || cli_ai.is_some() || args.iter().any(|arg| {
        matches!(arg.as_str(), "--smoke" | "--smoke-game" | "--menu" | "--nightspire" | "--benchmark-nightspire"
            | "--hd-art" | "--1080p" | "--640x480")
    });
    let mut launch_args = args;
    let mut return_to_selector = false;
    loop {
        let mut quick = false;
        if return_to_selector || (!explicit && (catalog.games.len() > 1 || !catalog.packs.is_empty()
            || !boot_menu::discover_ai_mods(&repo, &local).is_empty())) {
            let Some(choice) = boot_menu::select(&repo, &local, &launcher, catalog, &ai)? else { return Ok(()) };
            selected = Some(choice.game);
            pack = Some(choice.pack);
            ai = choice.ai;
            quick = choice.entry == "Quick flight";
            launch_args.truncate(1);
            if quick { launch_args.push("--nightspire".into()); }
            if choice.entry == "Title disc" { launch_args.push("--menu".into()); }
        }
        let manifest = selected.as_ref().map_or_else(|| manifest::default_mc2(&repo), |path| manifest::GameManifest::read(path))?;
        let smoke = launch_args.iter().any(|arg| matches!(arg.as_str(), "--smoke" | "--smoke-game"));
        let exit = match manifest::package_set_kind(&manifest)? {
            runtime_kind::RuntimeKind::Authored => {
                if ai != cli::AiChoice::default() { return Err("AI options require an Original campaign".into()); }
                authored_player::run(&manifest, smoke, quick)?
            }
            runtime_kind::RuntimeKind::Mc2 if smoke => { run_smoke(&manifest)?; PlayerExit::Quit }
            runtime_kind::RuntimeKind::Mc2 => {
                let ai_mod = boot_menu::load_ai_choice(&ai, &repo, &local)?;
                run(&launch_args, &manifest, pack.as_deref(), ai.clone(), ai_mod)?
            }
        };
        if exit == PlayerExit::Quit || env::var_os("MC2_STANDALONE").is_some() { return Ok(()); }
        catalog = discover(&repo, &local, &launcher);
        explicit = false;
        return_to_selector = true;
        selected = None;
        pack = None;
    }
}

fn write_ppm(name: &str, fb: &FrameBuf) -> Result<(), String> {
    let path = env::temp_dir().join(name);
    let mut header = format!("P6\n{} {}\n255\n", fb.width, fb.height).into_bytes();
    header.reserve(fb.width * fb.height * 3);
    for &px in &fb.pixels {
        header.push((px & 0xFF) as u8);
        header.push(((px >> 8) & 0xFF) as u8);
        header.push(((px >> 16) & 0xFF) as u8);
    }
    std::fs::write(&path, header).map_err(|err| format!("write smoke frame {}: {err}", path.display()))
}

struct TemporaryProfile(PathBuf);

impl TemporaryProfile {
    #[cfg(test)]
    fn new(root: &Path, label: &str) -> Result<Self, String> {
        Self::in_directory(&root.join("private/generated"), label)
    }

    fn in_directory(directory: &Path, label: &str) -> Result<Self, String> {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?.as_nanos();
        let path = directory.join(format!("{label}-{}-{unique}", std::process::id()));
        std::fs::create_dir(&path).map_err(|e| format!("create isolated profile: {e}"))?;
        Ok(Self(path))
    }
}

impl Drop for TemporaryProfile {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn run_smoke(manifest: &manifest::ResolvedManifest) -> Result<(), String> {
    if env::args_os().any(|arg| arg == "--check-missions") {
        installed_campaign::check(manifest)?;
    }
    let profile = TemporaryProfile::in_directory(&env::temp_dir(), "sdl-smoke-profile")?;
    let (assets, mut speech, media_root) = mc2_assets(manifest)?;
    // Data-only CDs have no voice tracks. Only the installer can explicitly
    // mark this case. A broken or missing speech bank still fails verification.
    let data_only = manifest.frontend.speech_cache_dir.as_ref()
        .is_some_and(|dir| dir.join("no-cd-audio").is_file()) && !speech.is_available();
    if data_only {
        println!("SMOKE: data-only CD, skipping the voice playback assertion");
    }
    let mut media_player = MediaPlayer::load(&media_root)?;
    let mut rt = Runtime::bootstrap_manifest(true, profile.0.clone(), manifest)?;
    let mixer = AudioMixer::new_headless();
    let mut fb = FrameBuf::new(320, 200);

    // 0. Assert Preferences deserialization is 100% faithful (the exact bug that caused zero sound!)
    let prefs = rt.preferences();
    if !prefs.sound_enabled || !prefs.music_enabled || !prefs.speech_enabled || prefs.sound_volume != 127 || prefs.music_volume != 127 {
        return Err(format!(
            "preferences failed to parse cleanly: sound={}/{} music={}/{} speech={}",
            prefs.sound_enabled, prefs.sound_volume, prefs.music_enabled, prefs.music_volume, prefs.speech_enabled
        ));
    }
    mixer.set_preferences(
        prefs.sound_enabled,
        prefs.sound_volume,
        prefs.music_enabled,
        prefs.music_volume,
        prefs.speech_enabled,
    );
    // Also verify apply_preferences round-trip succeeds without error
    rt.apply_preferences(&prefs)?;
    println!(
        "SMOKE OK: preferences sound={}/{} music={}/{} speech={}",
        prefs.sound_enabled, prefs.sound_volume, prefs.music_enabled, prefs.music_volume, prefs.speech_enabled
    );

    // 1. Verify cold start begins on `welcome` (Bullfrog splash) with fade-in
    let m0 = rt.frontend_media().ok_or("missing frontend_media on cold start")?;
    if !m0.active || m0.clip_id != "welcome" {
        return Err(format!("expected welcome on cold start, got {:?}", m0.clip_id));
    }
    rt.media_cmd(&json!({ "operation": "frame", "elapsed_us": 400_000_u64, "input": false, "escape": false }))?;
    let m1 = rt.frontend_media().ok_or("missing welcome after 400ms")?;
    media_player.apply_actions(&m1.actions, &mixer);
    media_player.render(&m1, &mut fb)?;
    write_ppm("mc2-smoke-welcome.ppm", &fb)?;

    // 2. Skip welcome -> advance into `intro1` and verify AUDIBLE PCM output (peak > 500!)
    rt.media_cmd(&json!({ "operation": "frame", "elapsed_us": 30_000_u64, "input": true, "escape": false }))?;
    let mut intro_audio_ops = Vec::new();
    for _ in 0..25 {
        rt.media_cmd(&json!({ "operation": "frame", "elapsed_us": 40_000_u64, "input": false, "escape": false }))?;
        if let Some(m) = rt.frontend_media() {
            for a in &m.actions {
                if let Some(p) = &a.asset_path {
                    intro_audio_ops.push(format!("{}:{}", a.op, p));
                }
            }
            media_player.apply_actions(&m.actions, &mixer);
            media_player.render(&m, &mut fb)?;
            if m.clip_id == "intro1" && m.frame_index >= 8 {
                write_ppm("mc2-smoke-intro1.ppm", &fb)?;
                break;
            }
        }
    }
    let intro_peak = mixer.mix_test_peak(8192);
    if intro_peak < 500 {
        return Err(format!("intro1 audio is SILENT (peak={intro_peak})!"));
    }
    println!("SMOKE OK: intro1 audio peak={intro_peak} events={intro_audio_ops:?}");

    // 3. Skip intro1 -> intro2 -> MainMenu (`title`) + verify title music peak > 500!
    let skip_current_clip = |rt: &mut Runtime| -> Result<(), String> {
        let start_clip = rt.frontend_media().map(|m| m.clip_id).unwrap_or_default();
        rt.media_cmd(&json!({ "operation": "frame", "elapsed_us": 20_000_u64, "input": true, "escape": false }))?;
        for _ in 0..30 {
            rt.media_cmd(&json!({ "operation": "frame", "elapsed_us": 60_000_u64, "input": false, "escape": false }))?;
            match rt.frontend_media() {
                Some(m) if m.active && m.clip_id != start_clip => return Ok(()),
                Some(m) if !m.active && !m.clear_input => return Ok(()),
                None => return Ok(()),
                _ => {}
            }
        }
        Err(format!("timed out skipping clip {start_clip}"))
    };
    skip_current_clip(&mut rt)?;
    if rt.frontend_media().is_some_and(|m| m.active || m.clear_input) {
        skip_current_clip(&mut rt)?;
    }
    if rt.mode() != "title" {
        return Err(format!("did not return to title, mode={}", rt.mode()));
    }
    mixer.stop_all_voices();
    mixer.stop_music();
    let mut ui = FrontendUi::new();
    ui.slots = SlotPicker::at(profile.0.join("slots"));
    ui.advance(16, &mut rt, &assets, &mixer, &mut speech);
    let title_peak = mixer.mix_test_peak(8192);
    if title_peak < 500 {
        return Err(format!("MainMenu title music is SILENT (peak={title_peak})!"));
    }
    ui.render(&rt, &assets, &mut fb);
    write_ppm("mc2-smoke-mainmenu.ppm", &fb)?;
    println!("SMOKE OK: MainMenu title_music_peak={title_peak}");

    // 3b. Verify MainMenu buttons do NOT all route to Settings!
    // Save (200+40, 157+40) is disabled on Title -> stays None
    ui.handle_click(240, 197, &mut rt, &assets, &mixer, &mut speech);
    if ui.subscreen != FrontendSubscreen::None || rt.mode() != "title" {
        return Err("Save Current Game on Title should be disabled (must not open Settings!)".into());
    }
    // Player Name (281+40, 65+40) -> PlayerName (not Settings!)
    ui.handle_click(321, 105, &mut rt, &assets, &mixer, &mut speech);
    if ui.subscreen != FrontendSubscreen::PlayerName {
        return Err("Center Title icon should open PlayerName, not Settings!".into());
    }
    ui.subscreen = FrontendSubscreen::None;
    // Keyboard (405+30, 231+22) -> Keyboard (not Settings!)
    ui.handle_click(435, 253, &mut rt, &assets, &mixer, &mut speech);
    if ui.subscreen != FrontendSubscreen::Keyboard {
        return Err("Keyboard Title icon should open Keyboard controls!".into());
    }
    ui.subscreen = FrontendSubscreen::None;
    // Play Game (206+40, 67+40) -> enters Campaign Map!
    ui.handle_click(246, 107, &mut rt, &assets, &mixer, &mut speech);
    if rt.mode() != "campaign" || ui.subscreen != FrontendSubscreen::None {
        return Err(format!("Play Game click failed to enter campaign map: mode={}", rt.mode()));
    }
    println!("SMOKE OK: MainMenu button routing verified (Save disabled, PlayerName, Keyboard, Play Game -> Campaign Map)");

    // 4. Verify ONLY Level 1 is unlocked on natural Campaign Map + briefing speech plays!
    mixer.stop_music();
    mixer.stop_all_voices();
    ui.advance(16, &mut rt, &assets, &mixer, &mut speech);
    let cm = rt.campaign_menu().ok_or("missing campaign_menu")?;
    if cm.available_levels.len() != 1 {
        return Err(format!("expected natural campaign start with 1 unlocked level, got {}", cm.available_levels.len()));
    }
    let map_speech_peak = mixer.mix_test_peak(16384);
    ui.render(&rt, &assets, &mut fb);
    write_ppm("mc2-smoke-map.ppm", &fb)?;
    println!(
        "SMOKE OK: Campaign Map natural_unlocked={} briefing_speech={:?} audio_peak={map_speech_peak}",
        cm.available_levels.len(),
        cm.briefing_speech
    );

    // 5. Verify Night (L1), Day (L2), Cave (L4) 640x480 HUD render + Pause Menu + Escape Abandon Dialog + audio!
    let mut game = GameplayState::new();
    for (idx, lvl) in [
        "level.magic_carpet_2.night_spire",
        "level.magic_carpet_2.payahandra_ruins",
        "level.magic_carpet_2.spider_cave",
    ]
    .iter()
    .enumerate()
    {
        rt.start_mission(Some(lvl), idx > 0)?;
        let mission = assets.mission_by_id(lvl);
        game.reset_for_level(
            Some(lvl),
            mission.map(|m| m.source_internal_index),
            mission.map(|m| m.pause_profile.as_str()),
            &rt,
            &mixer,
        )?;
        if game.sounds.is_empty() || game.hud_assets.is_none() {
            return Err(format!("missing sound bank or HUD assets for {lvl}"));
        }
        let keys = HashSet::new();
        for tick_i in 0..45 {
            game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
            // Verify Level 1 opening in-level objective voice (0x104) fired and is audibly playing!
            if idx == 0 && tick_i == 25 && !data_only {
                if game.speech_triggers == 0 {
                    return Err("Level 1 opening objective speech (0x104) did NOT fire!".into());
                }
                if !mixer.is_speech_playing() {
                    return Err("Level 1 opening objective speech is NOT playing in mixer!".into());
                }
                println!(
                    "SMOKE OK: Level 1 in-level voice fired (triggers={}) and playing in mixer!",
                    game.speech_triggers
                );
            }
            // Hold `O` on tick 30 to verify the remc2 Objective Textbox overlay renders cleanly!
            if idx == 0 && tick_i == 30 {
                game.request_objective();
                game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
                if game.last_obs.as_ref().is_none_or(|o| o.objective_textbox_ticks == 0) {
                    return Err("Level 1 Objective Textbox overlay did NOT open on `O`!".into());
                }
                game.render(&mut rt, &assets, &mut fb);
                write_ppm("mc2-smoke-objective-overlay.ppm", &fb)?;
                println!(
                    "SMOKE OK: Level 1 Objective Textbox overlay rendered on `O` (ticks={})",
                    game.last_obs.as_ref().map(|o| o.objective_textbox_ticks).unwrap_or(0)
                );
            }
        }
        let game_audio_peak = mixer.mix_test_peak(8192);
        game.render(&mut rt, &assets, &mut fb);
        let short_name = lvl.rsplit('.').next().unwrap_or("level");
        write_ppm(&format!("mc2-smoke-{short_name}.ppm"), &fb)?;
        let (width, height) = if rt.native_1080() { (1440, 1080) } else { (640, 480) };
        if (fb.width, fb.height) != (width, height) {
            return Err(format!("expected {width}x{height} HUD frame for {lvl}, got {}x{}", fb.width, fb.height));
        }
        let non_black = fb.pixels.iter().filter(|&&p| p != 0xFF00_0000).count();
        if non_black == 0 { return Err(format!("empty campaign frame in {lvl}")); }
        println!("SMOKE OK: {lvl} {width}x{height} HUD non_black={non_black} sounds={} audio_peak={game_audio_peak}", game.sounds.len());

        // On Level 1, also capture Help Callout, Full-Screen World Map (`Tab`/`M`), Spell Menu (`Enter`), Pause (`P`), and Abandon (`Escape`)!
        if idx == 0 {
            // Advance a few more ticks until automatic Help Mode callout appears (after objective textbox closes)
            let mut got_hint = false;
            for _ in 0..80 {
                game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
                if game.hint_tracker.visible.is_some() {
                    game.render(&mut rt, &assets, &mut fb);
                    write_ppm("mc2-smoke-help-callout.ppm", &fb)?;
                    println!("SMOKE OK: Level 1 Help Callout overlay visible: {:?}", game.hint_tracker.visible);
                    got_hint = true;
                    break;
                }
            }
            if !got_hint {
                return Err("Level 1 automatic Help Mode callout overlay did not appear!".into());
            }

            // Full-Screen Tactical World Map (`Tab`/`M`) — assert stays open across 10 ticks!
            game.request_menu_action("toggle_gameplay_map");
            for map_t in 0..10 {
                game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
                if !game.map_open() {
                    return Err(format!("Full-screen world map vanished on tick {map_t}!"));
                }
            }
            game.render(&mut rt, &assets, &mut fb);
            write_ppm("mc2-smoke-worldmap.ppm", &fb)?;
            game.request_menu_action("toggle_gameplay_map");
            game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
            if game.map_open() {
                return Err("Full-screen world map did not close on toggle!".into());
            }

            // Hold-Ctrl Spell Menu — assert stays open across 20 ticks while Ctrl held, closes on release!
            let mut held_keys = HashSet::new();
            held_keys.insert(sdl::SC_LCTRL);
            game.on_key_down(sdl::SC_LCTRL, &held_keys, &mut rt, speech.is_available());
            for sp_t in 0..20 {
                game.tick(34_000, &held_keys, &mut rt, &assets, &mixer, &mut speech);
                if !game.spells_open() {
                    return Err(format!("Hold-Ctrl Spell Menu vanished on tick {sp_t}!"));
                }
            }
            game.render(&mut rt, &assets, &mut fb);
            write_ppm("mc2-smoke-spellmenu.ppm", &fb)?;
            held_keys.remove(&sdl::SC_LCTRL);
            game.on_key_up(sdl::SC_LCTRL, &held_keys, rt.preferences_ref());
            game.tick(34_000, &held_keys, &mut rt, &assets, &mixer, &mut speech);
            if game.spells_open() {
                return Err("Hold-Ctrl Spell Menu did not close when Ctrl released!".into());
            }
            println!("SMOKE OK: World Map (10 ticks) & Hold-Ctrl Spell Menu (20 ticks) stay open cleanly!");

            // Possession (right click, sound 40) + Fireball (left click, sound 9) SFX audio proof
            // Mute music & speech temporarily so ONLY real SFX can produce non-zero PCM!
            mixer.stop_music();
            mixer.stop_speech();
            mixer.stop_all_voices();
            mixer.set_preferences(true, 127, false, 0, false);
            game.played_sfx_mask = 0;
            let _ = game.on_mouse_button(3, true, 320, 240, &keys, &mut rt, &assets, &mixer);
            let _ = game.on_mouse_button(3, false, 320, 240, &keys, &mut rt, &assets, &mixer);
            for _ in 0..6 {
                game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
            }
            let poss_peak = mixer.mix_test_peak(4096);
            if (game.played_sfx_mask & (1u128 << 40)) == 0 || poss_peak < 500 {
                return Err(format!(
                    "Possession cast SFX failed! mask={:#x} peak={poss_peak}",
                    game.played_sfx_mask
                ));
            }
            println!("SMOKE OK: Possession cast SFX (sound 40 MANASHOT.WAV) peak={poss_peak}!");

            mixer.stop_all_voices();
            game.played_sfx_mask = 0;
            let _ = game.on_mouse_button(1, true, 320, 240, &keys, &mut rt, &assets, &mixer);
            let _ = game.on_mouse_button(1, false, 320, 240, &keys, &mut rt, &assets, &mixer);
            for _ in 0..6 {
                game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
            }
            let fb_peak = mixer.mix_test_peak(4096);
            if (game.played_sfx_mask & (1u128 << 9)) == 0 || fb_peak < 500 {
                return Err(format!(
                    "Fireball cast SFX failed! mask={:#x} peak={fb_peak}",
                    game.played_sfx_mask
                ));
            }
            println!("SMOKE OK: Fireball cast SFX (sound 9 FIREBAL1.WAV) peak={fb_peak}!");
            mixer.set_preferences(true, 127, true, 127, true);

            // Pause (`P`) + Options + Abandon (`Escape`)
            game.handle_pause_key(&mut rt);
            game.render(&mut rt, &assets, &mut fb);
            write_ppm("mc2-smoke-pause.ppm", &fb)?;

            game.pause_ui.options_open = true;
            game.render(&mut rt, &assets, &mut fb);
            write_ppm("mc2-smoke-options.ppm", &fb)?;
            game.pause_ui.options_open = false;

            game.handle_pause_key(&mut rt); // resume
            game.handle_escape(&mut rt);
            game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
            if !rt.abandon_confirmation_open() {
                return Err("Escape did not open the source abandon confirmation".into());
            }
            game.render(&mut rt, &assets, &mut fb);
            write_ppm("mc2-smoke-abandon.ppm", &fb)?;
            let cancel = game.on_mouse_button(1, true, 335, 116, &keys, &mut rt, &assets, &mixer);
            handle_pause_result(cancel, &rt, &mut ui, &mut game);
            game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
            if rt.mode() != "playing" || rt.abandon_confirmation_open() {
                return Err("Cancel did not return from the abandon confirmation to flight".into());
            }
        }
    }
    // Save the last live mission from its pause menu and reopen it on a new engine handle.
    game.handle_pause_key(&mut rt);
    let saved = rt.read_observation().ok_or("missing paused flight")?;
    let level_id = rt.active_level_id().ok_or("missing paused mission")?;
    let saved_flow = rt.identity["active_runtime_flow"].clone();
    let keys = HashSet::new();
    let result = game.on_mouse_button(1, true, 310, 90, &keys, &mut rt, &assets, &mixer);
    handle_pause_result(result, &rt, &mut ui, &mut game);
    let choose_first_slot = |picker: &mut SlotPicker, rt: &mut Runtime, name: Option<&str>| {
        picker.advance(16 * 33_333, rt);
        let key = |scancode| Event::KeyDown { scancode, keycode: 0, repeat: false };
        picker.handle(&key(SC_DOWN));
        if let Some(name) = name { picker.handle(&Event::TextInput(name.into())); }
        picker.handle(&key(SC_RETURN));
        picker.advance(16 * 33_333, rt)
    };
    if choose_first_slot(&mut ui.slots, &mut rt, Some("SPIDER CAVE")) != SlotResponse::Saved {
        return Err("pause menu did not save the named Spider Cave slot".into());
    }
    drop(rt);
    let mut rt = Runtime::bootstrap_manifest(true, profile.0.clone(), manifest)?;
    rt.skip_to_title_menu()?;
    let load = assets.startup_buttons.iter().find(|b| b.source_action == 2461936)
        .ok_or("missing Title Load button")?;
    ui.handle_click(load.x + 1, load.y + 1, &mut rt, &assets, &mixer, &mut speech);
    let SlotResponse::Load(index) = choose_first_slot(&mut ui.slots, &mut rt, None) else {
        return Err("title did not select the named Spider Cave slot".into());
    };
    let prepared = slot_load::RestoredSlot::prepare(ui.slots.store(), index, &rt,
        game.mission_asset_context(&rt), &mission_indices(&assets))?
        .install(&mut rt)?;
    ui.slots.finish(Ok(()));
    let restored = rt.read_observation().ok_or("missing restored flight")?;
    if rt.identity["active_runtime_flow"] != saved_flow
        || !rt.packages.iter().map(|p| &p.package_dir).eq(manifest.packages.iter().map(|p| &p.package_dir)) {
        return Err("cold slot did not retain the selected campaign and package set".into());
    }
    if rt.mode() != "paused" || rt.active_level_id().as_deref() != Some(level_id.as_str())
        || (restored.tick, restored.player_life, restored.player_mana) != (saved.tick, saved.player_life, saved.player_mana) {
        return Err("cold slot did not restore the saved mission, tick, life and mana".into());
    }
    game.bind_prepared_active_session(crate::gameplay::MissionEntry::Restored, &mut rt, &assets, &mixer, &mut speech, prepared)?;
    game.handle_pause_key(&mut rt);
    game.handle_escape(&mut rt);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    let confirm = game.on_mouse_button(1, true, 285, 116, &keys, &mut rt, &assets, &mixer);
    handle_pause_result(confirm, &rt, &mut ui, &mut game);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    if rt.mode() != "title" || rt.session_counters().is_some() {
        return Err(format!("confirmed ordinary abandon returned to {}", rt.mode()));
    }
    println!("SMOKE OK: cold named slot restored {level_id} at tick {} and confirmed abandon returned to Title", saved.tick);
    println!("SMOKE PASSED ALL CHECKS (audio peak verified, natural 1-level Map, campaign HUD, Pause/Options/Save/Load/Abandon)");
    Ok(())
}

fn launch_mission(
    level_id: &str,
    unlock_all: bool,
    rt: &mut Runtime,
    assets: &FrontendAssets,
    ui: &mut FrontendUi,
    game: &mut GameplayState,
    mixer: &AudioMixer,
    speech: &mut SpeechBank,
) {
    let mission = assets.mission_by_id(level_id);
    // Admit mission assets before replacing the mission or stopping the current audio.
    let prepared = match game.mission_asset_context(rt).prepare_for(Some(level_id), mission.map(|m| m.source_internal_index)) {
        Ok(prepared) => prepared,
        Err(error) => { ui.notice = Some((error, 5000)); return; }
    };
    if let Err(error) = rt.start_mission(Some(level_id), unlock_all) {
        ui.notice = Some((error, 5000));
        return;
    }
    ui.stop_title_music(mixer);
    game.enter_prepared_committed_mission(
        gameplay::MissionEntry::New, rt, assets, mixer, speech, prepared,
    );
}

fn handle_pause_result(
    res: PauseResult,
    rt: &Runtime,
    ui: &mut FrontendUi,
    game: &mut GameplayState,
) {
    match res {
        PauseResult::AbandonChoice(confirm) => {
            game.request_menu_action(if confirm { "confirm_abandon" } else { "cancel_abandon_confirmation" });
        }
        PauseResult::Slots(action) => ui.slots.open_with_low_resolution(
            action, rt.mode(), rt.source_display_state().resolution_mode == 1),
        PauseResult::ResolutionChanged => game.on_resolution_changed(rt.source_display_state().resolution_mode == 1),
        PauseResult::None | PauseResult::Resume => {}
    }
}

fn mc2_assets(manifest: &manifest::ResolvedManifest) -> Result<(FrontendAssets, SpeechBank, PathBuf), String> {
    let menu = manifest.frontend.menu_cache_dir.as_ref().ok_or("MC2 manifest requires frontend.menu_cache_dir")?;
    let media = manifest.frontend.media_cache_dir.as_ref().ok_or("MC2 manifest requires frontend.media_cache_dir")?;
    let speech = manifest.frontend.speech_cache_dir.clone().ok_or("MC2 manifest requires frontend.speech_cache_dir")?;
    let music = manifest.frontend.title_music_path.clone().unwrap_or_else(|| media.join("audio/music-4.wav"));
    Ok((FrontendAssets::load_at(menu, &music)?, SpeechBank::open_at(speech), media.clone()))
}

fn mission_indices(assets: &FrontendAssets) -> Vec<(String, usize)> {
    assets.missions.iter().map(|m| (m.level_id.clone(), m.source_internal_index)).collect()
}

fn render_console(console: &mut console::QuakeConsole, assets: &FrontendAssets, frame: &mut FrameBuf) {
    if console.open {
        let missions: Vec<_> = assets.missions.iter().map(|mission| (mission.name.as_str(), mission.level_id.as_str())).collect();
        console.render(&missions, frame);
    }
}

#[derive(PartialEq, Eq)]
enum PlayerExit { Quit, Boot }

fn run(args: &[String], manifest: &manifest::ResolvedManifest, pack: Option<&str>,
    ai: cli::AiChoice, ai_mod: Option<sim_ai_policy::AiModManifest>) -> Result<PlayerExit, String> {
    let window_title = manifest.window_title.as_str();
    if args.iter().any(|a| a == "--benchmark-nightspire") {
        return nightspire_flight::run(manifest, args.iter().any(|a| a == "--reference-640")).map(|_| PlayerExit::Quit);
    }
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or("no user data directory")?;
    let profile = manifest::profile_directory(&base, &manifest.save_namespace)?;
    let initialize = || -> Result<_, String> {
        let fullscreen = cli::native_1080() || cli::classic_640();
        let assets = mc2_assets(manifest)?;
        // Keep the responsive launcher visible during cold starts. Opening SDL
        // before package verification leaves an unpainted window without an event loop.
        let (rt, (sdl, mixer)) = Runtime::bootstrap_with_host(profile.clone(), manifest, || {
            let sdl = SdlHost::init_display(window_title, 1280, 960, fullscreen, true)?;
            let mixer = AudioMixer::new(&sdl);
            let available = mixer.available;
            Ok(((sdl, mixer), available))
        })?;
        Ok((sdl, mixer, assets, rt))
    };
    let (sdl, mixer, (mut assets, mut speech, media_root), mut rt) = initialize().inspect_err(|error| {
        match Runtime::startup_failure(&profile, &manifest.game_id, error) {
            Ok(path) => eprintln!("Startup report: {}", path.display()),
            Err(error) => eprintln!("Cannot write startup report: {error}"),
        }
    })?;
    let mut active_pack_path: Option<PathBuf> = None;
    let mut active_visual_preset = "classic".to_owned();
    if let Some(pack) = pack {
        if matches!(pack, "classic" | "hd2x" | "1080p") {
            rt.set_visual(pack, None)?;
            active_visual_preset = pack.to_owned();
        } else {
            let path = PathBuf::from(pack);
            rt.set_visual("hd2x", Some(path.as_path()))?;
            active_pack_path = Some(path);
            active_visual_preset = "hd2x".to_owned();
        }
    }
    let mut ui = FrontendUi::new();
    let mut media_player = if rt.frontend_media().is_some_and(|m| m.error.is_some()) {
        None
    } else {
        match MediaPlayer::load(&media_root) {
            Ok(player) => Some(player),
            Err(error) => {
                rt.report_media_failure(&error)?;
                None
            }
        }
    };
    if let Some(error) = rt.frontend_media().and_then(|m| m.error) {
        ui.notice = Some((error, 5000));
    }
    ui.slots = SlotPicker::at(profile);
    let mut game = GameplayState::new();
    game.pause_ui.has_saves = ui.slots.has_saves();
    let mut console = console::QuakeConsole::new();
    console.configure_ai(ai, ai_mod);
    let active_pack_name = active_pack_path
        .as_deref()
        .and_then(|path| path.file_name().and_then(|n| n.to_str()))
        .map(str::to_owned);
    console.set_visual_status(&active_visual_preset, active_pack_name.as_deref());
    let mut fb = FrameBuf::new(320, 200);

    if args.iter().any(|a| a == "--nightspire") {
        launch_mission(nightspire_flight::MISSION, false, &mut rt, &assets, &mut ui, &mut game, &mixer, &mut speech);
        if rt.mode() != "playing" {
            return Err(ui.notice.take().map(|(message, _)| message).unwrap_or_else(|| "NightSpire did not open".into()));
        }
    } else if args.iter().any(|a| a == "--menu") {
        rt.skip_to_title_menu()?;
    }

    let mut keys = HashSet::<i32>::new();
    let mut held_keys = HashSet::<i32>::new();
    let mut pointer_down = false;
    // Menu keys held when a mission opens must be released before flight can
    // consume them, including operating-system repeat events.
    let mut draining_keys = HashSet::new();
    let mut clicked = false;
    let mut escaped = false;
    let mut last_time = Instant::now();
    let mut relative_mouse = false;
    let mut window_focused = true;
    let mut last_mode = String::new();
    let mut last_audio_prefs: Option<(bool, u8, bool, u8, bool)> = None;
    let mut presented_low = false;
    let mut joystick = joystick::JoystickInput::default();
    let mut joystick_events = VecDeque::new();
    let mut previous_vitals = None;

    'app: loop {
        let mut pointer_moved = false;
        let now = Instant::now();
        let wall_us = u64::try_from(now.duration_since(last_time).as_micros()).unwrap_or(u64::MAX);
        let elapsed_us = wall_us.clamp(1, 100_000);
        let elapsed_ms = (elapsed_us / 1000) as u32;
        last_time = now;

        let prefs = rt.preferences_ref();
        assets.select_locale(prefs.selected_locale.as_deref())?;
        let audio_tuple = (
            prefs.sound_enabled,
            prefs.sound_volume,
            prefs.music_enabled,
            prefs.music_volume,
            prefs.speech_enabled,
        );
        if last_audio_prefs != Some(audio_tuple) {
            last_audio_prefs = Some(audio_tuple);
            mixer.set_preferences(
                audio_tuple.0,
                audio_tuple.1,
                audio_tuple.2,
                audio_tuple.3,
                audio_tuple.4,
            );
        }

        let media_active = rt.frontend_media().is_some_and(|m| {
            m.active || m.clear_input || m.campaign_return.as_ref().is_some_and(|r| r.blocking)
        });
        let entry_blocked = game.mission_presentation_error().is_some() || rt.transition_needs_retry();
        let in_gameplay_flight =
            window_focused && rt.mode() == "playing" && !media_active && !console.open
                && !entry_blocked && !game.needs_cursor(&rt);
        if in_gameplay_flight != relative_mouse {
            relative_mouse = in_gameplay_flight;
            sdl.set_relative_mouse(relative_mouse);
            sdl.show_cursor(false);
        } else if !in_gameplay_flight {
            sdl.show_cursor(console.open || media_active);
        }

        let mut joystick_polled = false;
        while let Some((ev, physical)) = sdl.poll_event().map(|event| (event, true)).or_else(|| {
            if !joystick_polled {
                joystick_polled = true;
                let flight = rt.mode() == "playing" && !media_active
                    && !game.needs_cursor(&rt) && !ui.slots.is_open();
                let preferences = rt.preferences_ref();
                let sampled = sdl.joystick_state();
                ui.observe_joystick_setup(sampled);
                let axes = joystick.update(sampled, preferences, joystick::InputContext {
                    focused: window_focused && !entry_blocked && !ui.joystick_calibration_active(),
                    steering: flight,
                    in_mission: matches!(rt.mode(), "playing" | "paused"),
                    pointer: (ui.mouse_x, ui.mouse_y),
                    elapsed_us,
                    spells: game.spells_open(),
                    map: game.map_open(),
                    console: console.open,
                    menu_height: 480,
                }, &mut joystick_events);
                if game.set_gamepad_triggers(!console.open && rt.mode() == "playing", joystick.trigger_held, joystick.trigger_pressed) {
                    sdl.gamepad_rumble(12_000, 0, 40);
                }
                game.set_joystick(axes);
            }
            joystick_events.pop_front().map(|event| (event, false))
        }) {
            // SDL reports positions in the most recently presented logical
            // size. Source menu hit tests use 640×400 virtual coordinates.
            let ev = if physical && presented_low {
                match ev {
                    Event::MouseMotion { x, y, dx, dy } => Event::MouseMotion { x: x * 2, y: y * 2, dx: dx.saturating_mul(2), dy: dy.saturating_mul(2) },
                    Event::MouseDown { button, x, y } => Event::MouseDown { button, x: x * 2, y: y * 2 },
                    Event::MouseUp { button, x, y } => Event::MouseUp { button, x: x * 2, y: y * 2 },
                    other => other,
                }
            } else { ev };
            let ev = if let Event::KeyDown { scancode, .. } = &ev
                && let Some(direction) = joystick::direction(*scancode)
            {
                let targets = if !ui.slots.is_open() && game.pause_ui.is_cursor_needed(&rt) {
                    game.pause_ui.gamepad_targets(&game.pause_profile, &rt, &assets)
                } else {
                    ui.gamepad_targets(&rt, &assets)
                };
                let pointer = (ui.mouse_x, ui.mouse_y);
                if let Some((x, y)) = joystick::snap(pointer, direction, &targets) {
                    Event::MouseMotion { x, y, dx: x - pointer.0, dy: y - pointer.1 }
                } else if ui.slots.is_open() {
                    Event::KeyDown { scancode: if direction.1 < 0 { SC_UP } else { SC_DOWN }, keycode: 0, repeat: false }
                } else { ev }
            } else { ev };
            match &ev {
                Event::KeyDown { scancode, .. } => { held_keys.insert(*scancode); }
                Event::KeyUp { scancode, .. } => { held_keys.remove(scancode); }
                Event::FocusLost => held_keys.clear(),
                _ => {}
            }
            match &ev {
                Event::KeyDown { scancode, .. } if draining_keys.contains(scancode) => continue,
                Event::KeyUp { scancode, .. } => { draining_keys.remove(scancode); }
                Event::FocusLost => draining_keys.clear(),
                _ => {}
            }
            if console.open && !matches!(ev, Event::Quit | Event::FocusLost | Event::FocusGained)
                || (ui.subscreen != FrontendSubscreen::Keyboard &&
                    (console::QuakeConsole::is_toggle(&ev) || matches!(ev, Event::KeyDown { scancode: sdl::SC_F9, .. })))
            {
                let missions: Vec<_> = assets.missions.iter().map(|mission| (mission.name.as_str(), mission.level_id.as_str())).collect();
                let was_open = console.open;
                console.update_context(&mut rt, matches!(ev, Event::KeyDown { scancode: sdl::SC_RETURN | sdl::SC_F9, .. }));
                let console_ev = match &ev {
                    Event::MouseDown { button, x, y } if fb.width > 0 && fb.height > 0 => {
                        let logical_h = if fb.height * 4 < fb.width * 3 { 400 } else { 480 };
                        let mapped_x = (*x as i64 * 640 / fb.width as i64) as i32;
                        let mapped_y = (*y as i64 * logical_h as i64 / fb.height as i64) as i32;
                        Event::MouseDown { button: *button, x: mapped_x, y: mapped_y }
                    }
                    other => other.clone(),
                };
                if let Some(command) = console.handle(&console_ev, &missions) {
                    use sim_core::game_session::console::ConsoleCommand;
                    match command {
                        ConsoleCommand::Boot => return Ok(PlayerExit::Boot),
                        ConsoleCommand::Map(query) => {
                            if let Some(id) = console::mission_id(&missions, &query) {
                                let id = id.to_owned();
                                if rt.mode() == "playing" || rt.mode() == "paused" { let _ = rt.return_to_title(); }
                                let _ = rt.debug_command("unlock_all");
                                console.open = false;
                                launch_mission(&id, true, &mut rt, &assets, &mut ui, &mut game, &mixer, &mut speech);
                            } else { console.print(Err(format!("Unknown mission {query}"))); }
                        }
                        ConsoleCommand::Debug(_) => console.print(rt.debug_command(console.command_line())),
                        ConsoleCommand::Visual(preset) => {
                            let pack_arg = if matches!(preset, "hd2x" | "1080p") {
                                active_pack_path.as_deref()
                            } else {
                                None
                            };
                            match rt.set_visual(preset, pack_arg) {
                                Ok(msg) => {
                                    let label = pack_arg.and_then(|p| p.file_name().and_then(|n| n.to_str()));
                                    console.set_visual_status(preset, label);
                                    console.print(Ok(format!("{msg} [pack: {}]", label.unwrap_or("vanilla"))));
                                }
                                Err(err) => console.print(Err(err)),
                            }
                        }
                        ConsoleCommand::Fps => console.print(Ok(format!("{:.1} frame/s", 1_000_000.0 / elapsed_us as f64))),
                        _ => {}
                    }
                }
                if console.open != was_open {
                    pointer_down = false;
                    keys.clear();
                    game.clear_transient_controls();
                }
                continue;
            }
            if (game.mission_presentation_error().is_some() || rt.transition_needs_retry())
                && !matches!(&ev, Event::KeyDown { scancode: sdl::SC_F12, repeat: false, .. })
            {
                keys.clear();
                pointer_down = false;
                game.clear_transient_controls();
                match ev {
                    Event::Quit => break 'app,
                    Event::FocusLost => window_focused = false,
                    Event::FocusGained => window_focused = true,
                    Event::KeyDown { scancode: SC_ESCAPE, repeat: false, .. } => {
                        match rt.return_to_title() {
                            Ok(()) => {
                                game.clear_mission_presentation_error();
                                rt.play_notice = None;
                                rt.enter_report_session();
                            }
                            Err(error) => rt.play_notice = Some(error),
                        }
                        last_time = Instant::now();
                    }
                    Event::KeyDown { scancode: SC_RETURN, repeat: false, .. } => {
                        if game.mission_presentation_error().is_some() {
                            game.retry_mission_presentation(&mut rt, &assets, &mixer, &mut speech);
                        } else {
                            let generation = rt.session_counters().map(|(generation, _)| generation);
                            match rt.retry_transition() {
                                Ok(()) => {
                                    rt.play_notice = None;
                                    if rt.mode() == "playing" && rt.session_counters().map(|(g, _)| g) != generation {
                                        game.enter_committed_mission(
                                            gameplay::MissionEntry::New, &mut rt, &assets, &mixer, &mut speech,
                                        );
                                    }
                                }
                                Err(error) => rt.play_notice = Some(error),
                            }
                        }
                        last_time = Instant::now();
                    }
                    _ => {}
                }
                continue;
            }
            if !media_active && ui.slots.is_open() {
                if let Event::MouseUp { .. } = ev {
                    pointer_down = false;
                }
                if ui.slots.handle(&ev) {
                    continue;
                }
            }
            if !media_active && ui.confirmation_open() {
                if ui.joystick_setup_open()
                    && matches!(&ev, Event::KeyDown { scancode: sdl::SC_F2, repeat: false, .. })
                {
                    ui.open_desktop_settings(&rt);
                    continue;
                }
                if let Event::MouseUp { .. } = ev { pointer_down = false; }
                if ui.handle_confirmation(&ev, &assets) { continue; }
            }
            if !media_active && ui.subscreen == FrontendSubscreen::PlayerName {
                match &ev {
                    Event::TextInput(text) => { ui.edit_player_name(text); continue; }
                    Event::KeyDown { scancode, .. } => {
                        match *scancode {
                            SC_ESCAPE => ui.subscreen = FrontendSubscreen::None,
                            SC_RETURN => ui.commit_player_name(&mut rt),
                            sdl::SC_BACKSPACE | sdl::SC_DELETE => ui.backspace_player_name(),
                            _ => {}
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            match ev {
                Event::Quit => break 'app,
                Event::TextInput(_) => {}
                Event::KeyDown { scancode, repeat, .. } => {
                    if media_active {
                        keys.insert(scancode);
                        if !repeat {
                            clicked = true;
                            if scancode == SC_ESCAPE {
                                escaped = true;
                            }
                        }
                        continue;
                    }
                    if ui.subscreen == FrontendSubscreen::Keyboard && !console.open {
                        if !repeat { ui.keyboard_key(scancode, &mut rt); }
                        continue;
                    }
                    if scancode == sdl::SC_F12 && !repeat && rt.session_counters().is_some() {
                        rt.play_notice = Some(match rt.mark_play_report() {
                            Ok(path) => {
                                eprintln!("Play report: {}", path.display());
                                format!("Saved reports/{}", path.file_name().unwrap_or_default().to_string_lossy())
                            },
                            Err(error) => format!("Cannot save play report: {error}"),
                        });
                        continue;
                    }
                    if ui.subscreen == FrontendSubscreen::Language {
                        if !repeat {
                            match scancode {
                                SC_LEFT | SC_RIGHT => ui.cycle_language(&assets, scancode == SC_RIGHT),
                                SC_RETURN => ui.confirm_language(&assets, &mut rt),
                                SC_ESCAPE => ui.close_language(),
                                _ => {}
                            }
                        }
                        continue;
                    }

                    if ui.subscreen == FrontendSubscreen::Settings {
                        if !repeat {
                            match scancode {
                                SC_RETURN | SC_SPACE => ui.confirm_settings(&mut rt),
                                SC_ESCAPE => ui.cancel_settings(),
                                _ => {}
                            }
                        }
                        continue;
                    }

                    if !repeat && ui.dismiss_statistics() {
                        continue;
                    }

                    if rt.mode() == "campaign" && ui.campaign_motion_active() {
                        continue;
                    }
                    keys.insert(scancode);

                    if rt.mode() == "playing" || rt.mode() == "paused" {
                        if !repeat {
                            let res = if scancode == SC_ESCAPE {
                                game.handle_escape(&mut rt)
                            } else if scancode == SC_P {
                                game.handle_pause_key(&mut rt);
                                PauseResult::None
                            } else {
                                game.on_key_down(scancode, &keys, &mut rt, speech.is_available())
                            };
                            handle_pause_result(res, &rt, &mut ui, &mut game);
                        }
                    } else if !repeat {
                        if ui.subscreen == FrontendSubscreen::ConfirmQuit {
                            match scancode {
                                SC_RETURN | SC_SPACE => break 'app,
                                SC_ESCAPE => ui.subscreen = FrontendSubscreen::None,
                                _ => {}
                            }
                            continue;
                        }
                        match scancode {
                            SC_F1 => ui.toggle_help(&mut rt),
                            sdl::SC_F2 if rt.mode() == "title" => ui.open_desktop_settings(&rt),
                            SC_ESCAPE => {
                                if ui.subscreen != FrontendSubscreen::None {
                                    ui.subscreen = FrontendSubscreen::None;
                                } else if rt.mode() == "campaign" {
                                    mixer.stop_speech();
                                    let _ = rt.return_to_title();
                                } else if rt.mode() == "title" {
                                    ui.open_quit();
                                }
                            }
                            SC_RETURN | SC_SPACE => {
                                let is_results = rt.mode() == "campaign"
                                    && rt.campaign_menu().is_some_and(|m| m.phase == "results");
                                if ui.subscreen != FrontendSubscreen::None {
                                    ui.subscreen = FrontendSubscreen::None;
                                } else if is_results {
                                    ui.dismiss_results_with_click(&mut rt, &assets, &mixer);
                                } else if rt.mode() == "campaign" {
                                    if let Some(sel) = rt.selected_level_id() {
                                        ui.begin_campaign_travel(&sel, &mut rt, &assets, &mixer);
                                    }
                                }
                            }
                            SC_LEFT if rt.mode() == "campaign" => ui.pan_campaign_map(-24, 0),
                            SC_RIGHT if rt.mode() == "campaign" => ui.pan_campaign_map(24, 0),
                            SC_UP if rt.mode() == "campaign" => ui.pan_campaign_map(0, -24),
                            SC_DOWN if rt.mode() == "campaign" => ui.pan_campaign_map(0, 24),
                            _ => {}
                        }
                    }
                }
                Event::KeyUp { scancode, .. } => {
                    keys.remove(&scancode);
                    if !media_active && rt.mode() == "playing" {
                        game.on_key_up(scancode, &keys, rt.preferences_ref());
                    }
                }
                Event::MouseMotion { x, y, dx, dy } => {
                    pointer_moved |= dx != 0 || dy != 0;
                    ui.mouse_x = x;
                    ui.mouse_y = y;
                    if !media_active && !ui.slots.is_open() && (rt.mode() == "playing" || rt.mode() == "paused") {
                        game.on_mouse_motion(x, y, dx, dy, &mut rt, &mixer);
                    }
                }
                Event::MouseDown { button, x, y } => {
                    ui.mouse_x = x;
                    ui.mouse_y = y;
                    pointer_down = true;
                    clicked = true;
                    if media_active {
                        continue;
                    }
                    if console.open {
                        continue;
                    }
                    if rt.mode() == "playing" || rt.mode() == "paused" {
                        let res = game.on_mouse_button(button, true, x, y, &keys, &mut rt, &assets, &mixer);
                        handle_pause_result(res, &rt, &mut ui, &mut game);
                    } else if ui.dismiss_statistics() {
                        continue;
                    } else if button == 3 && rt.mode() == "campaign"
                        && rt.campaign_menu().is_some_and(|m| m.phase == "mission_select") {
                        ui.handle_map_right_click(x, y, &rt, &assets);
                    } else if button != 1
                        && rt.campaign_menu().is_some_and(|m| m.phase == "results")
                    {
                        ui.dismiss_results_with_click(&mut rt, &assets, &mixer);
                    } else if button == 1 {
                        let opens_joystick = rt.mode() == "title" && ui.joystick_title_hit(x, y, &assets);
                        match ui.handle_click(x, y, &mut rt, &assets, &mixer, &mut speech) {
                            MenuOutcome::Quit => break 'app,
                            MenuOutcome::ReplayIntro => {
                                ui.stop_title_music(&mixer);
                                for _ in 0..13 {
                                    rt.media_cmd(&json!({ "operation": "frame", "elapsed_us": 5_000_000_u64, "input": false, "escape": false }))?;
                                    if rt.frontend_media().is_some_and(|m| m.active) { break; }
                                }
                            }
                            MenuOutcome::Stay => {}
                        }
                        if opens_joystick && ui.subscreen == FrontendSubscreen::Settings {
                            ui.open_source_joystick(&rt);
                        }
                        if ui.subscreen == FrontendSubscreen::ConfirmQuit && !ui.confirmation_open() {
                            ui.open_quit();
                        }
                        if ui.subscreen == FrontendSubscreen::PlayerName && !ui.confirmation_open() {
                            ui.open_player_name();
                        }
                    }
                }
                Event::MouseUp { button, x, y } => {
                    pointer_down = false;
                    if !media_active && (rt.mode() == "playing" || rt.mode() == "paused") {
                        let _ = game.on_mouse_button(button, false, x, y, &keys, &mut rt, &assets, &mixer);
                    }
                }
                Event::FocusLost => {
                    window_focused = false;
                    keys.clear();
                    pointer_down = false;
                    game.on_focus_lost();
                }
                Event::FocusGained => {
                    window_focused = true;
                }
                Event::MouseWheel { .. } => {}
            }
        }

        if !media_active && game.mission_presentation_error().is_none() && !rt.transition_needs_retry() {
            if ui.advance_confirmation(elapsed_us, &mut rt, &assets) { break 'app; }
            match ui.slots.advance(elapsed_us, &mut rt) {
                SlotResponse::Saved => game.pause_ui.has_saves = true,
                SlotResponse::Load(index) => {
                    draining_keys.extend(held_keys.iter().copied());
                    keys.clear();
                    pointer_down = false;
                    clicked = false;
                    escaped = false;
                    game.on_focus_lost();
                    let context = game.mission_asset_context(&rt);
                    let Some((current, restored)) = slot_load::load_with_events(rt, ui.slots.store().clone(),
                        index, context, mission_indices(&assets), &sdl, &mut fb, &mut window_focused, &mut held_keys)? else {
                        break 'app;
                    };
                    draining_keys.clear();
                    draining_keys.extend(held_keys.iter().copied());
                    rt = current;
                    match restored.and_then(|slot| slot.install(&mut rt)) {
                        Ok(prepared) => {
                            ui.slots.finish(Ok(()));
                            ui.stop_title_music(&mixer);
                            if matches!(rt.mode(), "playing" | "paused") {
                                game.enter_prepared_committed_mission(gameplay::MissionEntry::Restored,
                                    &mut rt, &assets, &mixer, &mut speech, prepared);
                            } else {
                                mixer.stop_all_voices();
                                mixer.stop_music();
                                mixer.stop_speech();
                                ui.reset_campaign_entry(&rt, &assets);
                            }
                        }
                        Err(error) => { ui.slots.finish(Err(error)); }
                    }
                    last_time = Instant::now();
                    continue;
                }
                SlotResponse::Consumed => {}
            }
        }

        let cur_mode = rt.mode();
        if cur_mode != last_mode.as_str() {
            sdl.set_title(&format!("{window_title} · {cur_mode}"));
            last_mode.clear();
            last_mode.push_str(cur_mode);
        }

        let had_input = pointer_down || clicked || !keys.is_empty();
        let had_escape = keys.contains(&SC_ESCAPE) || escaped;
        clicked = false;
        escaped = false;

        if let Some(media) = rt.frontend_media() {
            let blocking = media.active
                || media.campaign_return.as_ref().is_some_and(|r| r.blocking)
                || media.clear_input;
            let title_idle = rt.mode() == "title";
            let idle_suspended = ui.subscreen != FrontendSubscreen::None || ui.slots.is_open() || ui.confirmation_open();
            if blocking || title_idle {
                rt.media_cmd(&json!({
                    "operation": "frame",
                    "elapsed_us": elapsed_us,
                    "input": had_input || (!blocking && (pointer_moved || idle_suspended)),
                    "escape": had_escape,
                }))?;
                if let Some(mut m2) = rt.frontend_media() {
                    // Q/U media events name a record in the currently selected
                    // source language table, not the media cache's build locale.
                    if m2.subtitle.is_some() && let Some(index) = m2.subtitle_index {
                        m2.subtitle = Some(assets.text(index as usize).to_owned());
                    }
                    match MediaPlayer::present(&mut media_player, &media_root, &m2, &mixer, &mut fb) {
                        Ok(true) => {
                            render_console(&mut console, &assets, &mut fb);
                            sdl.present(&fb.pixels, fb.width, fb.height);
                            presented_low = false;
                            sdl.delay(1);
                            continue;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            rt.report_media_failure(&error)?;
                            media_player = None;
                            mixer.stop_all_voices();
                            mixer.stop_music();
                            ui.stop_title_music(&mixer);
                            ui.notice = Some((error, 5000));
                            continue;
                        }
                    }
                }
            }
        }

        if let Some(level) = ui.advance_campaign_motion(elapsed_us, &rt) {
            draining_keys.extend(held_keys.iter().copied());
            keys.clear();
            pointer_down = false;
            game.clear_transient_controls();
            launch_mission(&level, false, &mut rt, &assets, &mut ui, &mut game, &mixer, &mut speech);
        }
        let mut drew_game_overlay = false;
        // An HD overlay can be rendered in several logical passes. Only the
        // completed frame has every pixel, including the HUD, for a report.
        let reporting = console.reporting();
        let text_console_after_low = console.open && rt.source_display_state().resolution_mode == 1
            && matches!(rt.mode(), "playing" | "paused");
        if rt.mode() == "playing" || rt.mode() == "paused" {
            game.tick((wall_us as f64 * console.timescale) as u64, &keys, &mut rt, &assets, &mixer, &mut speech);
            if let Some(obs) = &game.last_obs {
                let current = (rt.active_level_id(), obs.player_life);
                if let Some((level, life)) = &previous_vitals {
                    if *level != current.0 { sdl.gamepad_rumble(10_000, 4_000, 200); }
                    else if *life > current.1 { sdl.gamepad_rumble(8_000, 38_000, 160); }
                }
                previous_vitals = Some(current);
            }
            if let Some(error) = game.mission_presentation_error() {
                fb.resize(640, 480);
                fb.clear(0xff00_0000);
                let color = pack_rgba(255, 240, 180, 255);
                fb.draw_tiny_text("Cannot display this mission", 8, 16, color);
                for (line, text) in error.as_bytes().chunks(98).enumerate() {
                    fb.draw_tiny_text(&String::from_utf8_lossy(text), 8, 40 + line as i32 * 10, color);
                }
                fb.draw_tiny_text("Enter: retry presentation    Esc: leave mission", 8, 112, color);
                drew_game_overlay = true;
            } else if rt.mode() == "playing" || rt.mode() == "paused" {
                if ui.slots.is_open() || (console.open && !reporting) {
                    game.render_with_overlay(&mut rt, &assets, &mut fb, |logical| {
                        ui.slots.render(&assets, logical, (ui.mouse_x, ui.mouse_y));
                        if !text_console_after_low && !reporting { render_console(&mut console, &assets, logical); }
                    });
                    drew_game_overlay = true;
                } else {
                    game.render(&mut rt, &assets, &mut fb);
                }
            } else {
                mixer.stop_all_voices();
                mixer.stop_music();
                mixer.stop_speech();
                ui.reset_campaign_entry(&rt, &assets);
                ui.render(&rt, &assets, &mut fb);
            }
        } else {
            ui.advance(elapsed_ms, &mut rt, &assets, &mixer, &mut speech);
            ui.render(&rt, &assets, &mut fb);
        }

        if let Some(notice) = rt.play_notice.as_deref()
            && (game.mission_presentation_error().is_none() || !notice.starts_with("presentation: "))
        {
            fb.draw_tiny_text(notice, 8, 6, pack_rgba(255, 240, 180, 255));
        }
        if rt.transition_needs_retry() {
            fb.draw_tiny_text("Enter: retry    Esc: leave mission", 8, 16, pack_rgba(255, 240, 180, 255));
        }
        if !drew_game_overlay {
            ui.slots.render(&assets, &mut fb, (ui.mouse_x, ui.mouse_y));
            if !reporting { render_console(&mut console, &assets, &mut fb); }
        }
        if game.mission_presentation_error().is_none()
            && matches!(rt.mode(), "playing" | "paused") && rt.source_display_state().resolution_mode == 1 {
            fb.finish_low_resolution();
            if text_console_after_low {
                console::QuakeConsole::enlarge_scene(&mut fb);
                if !reporting { render_console(&mut console, &assets, &mut fb); }
            }
        }
        if reporting { render_console(&mut console, &assets, &mut fb); }
        presented_low = fb.width == 320 && fb.height == 200 && matches!(rt.mode(), "playing" | "paused");
        sdl.present(&fb.pixels, fb.width, fb.height);
        sdl.delay(1);
    }

    Ok(PlayerExit::Quit)
}
