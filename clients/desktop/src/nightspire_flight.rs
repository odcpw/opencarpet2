//! Reproducible full-player flight. Each sample draws one newly simulated turn
//! and includes SDL upload/present. Disk captures and game loading are untimed.
use crate::{
    AudioMixer, FrameBuf, FrontendUi, GameplayState, Runtime, SdlHost, TemporaryProfile,
    launch_mission, manifest::ResolvedManifest, mc2_assets, sdl, write_ppm,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path, time::Instant};

pub const MISSION: &str = "level.magic_carpet_2.night_spire";
const WARMUP: usize = 60;
const MEASURED: usize = 180;

pub fn run(manifest: &ResolvedManifest, reference_640: bool) -> Result<(), String> {
    let host = SdlHost::init_display(
        "Magic Carpet II · NightSpire flight",
        1440,
        1080,
        true,
        false,
    )?;
    let profile = TemporaryProfile::in_directory(&std::env::temp_dir(), "mc2-nightspire-flight")?;
    let (assets, mut speech, _) = mc2_assets(manifest)?;
    let mut runtime = Runtime::bootstrap_manifest(true, profile.0.clone(), manifest)?;
    if reference_640 {
        runtime.enable_high_scene();
    }
    // Render audio at a deterministic sample cadence so wall-clock driver
    // callbacks cannot change the recorded game state between the two runs.
    let mixer = AudioMixer::new_headless();
    let mut game = GameplayState::new();
    let mut ui = FrontendUi::new();
    launch_mission(
        MISSION,
        false,
        &mut runtime,
        &assets,
        &mut ui,
        &mut game,
        &mixer,
        &mut speech,
    );
    if runtime.mode() != "playing" {
        return Err(ui
            .notice
            .take()
            .map(|(msg, _)| msg)
            .unwrap_or_else(|| "NightSpire did not open".into()));
    }
    if let Some(error) = game.mission_presentation_error() {
        return Err(error.to_owned());
    }
    let expected = if runtime.native_1080() {
        (1440, 1080)
    } else {
        (640, 480)
    };
    let mut fb = FrameBuf::new(expected.0, expected.1);
    let source_mode = runtime.source_display_state().resolution_mode;
    let world_width = if runtime.native_1080() && source_mode != 1 {
        1440
    } else if source_mode == 2 || (runtime.hd_art_enabled() && source_mode != 1) {
        640
    } else {
        320
    };
    let capture = std::env::var_os("MC2_FLIGHT_CAPTURE_DIR");
    let mut route = Sha256::new();
    let mut keys = HashSet::new();
    let mut samples = Vec::with_capacity(MEASURED);
    let mut first_position = None;
    let mut moved = false;
    let (_, initial_tick) = runtime.session_counters().ok_or("missing mission clock")?;
    for frame in 0..WARMUP + MEASURED {
        while let Some(event) = host.poll_event() {
            if matches!(
                event,
                sdl::Event::Quit
                    | sdl::Event::KeyDown {
                        scancode: sdl::SC_ESCAPE,
                        ..
                    }
            ) {
                return Err("flight interrupted".into());
            }
        }
        let start = Instant::now();
        if frame == WARMUP {
            keys.insert(sdl::SC_UP);
        }
        let motion = match frame {
            65 => (0, -18),
            81 => (0, 55),
            96 => (45, 0),
            140 => (-80, -20),
            194 => (35, 12),
            _ => (0, 0),
        };
        if motion != (0, 0) {
            game.on_mouse_motion(320, 240, motion.0, motion.1, &mut runtime, &mixer);
        }
        game.tick(33_333, &keys, &mut runtime, &assets, &mixer, &mut speech);
        mixer.mix_test_peak(1_470);
        let after_update = Instant::now();
        game.render(&mut runtime, &assets, &mut fb);
        let after_draw = Instant::now();
        host.present(&fb.pixels, fb.width, fb.height);
        let after_present = Instant::now();
        if (fb.width, fb.height) != expected {
            return Err("unexpected flight render extent".into());
        }
        let obs = game.last_obs.as_ref().ok_or("missing flight observation")?;
        if obs.tick != initial_tick + frame as u64 + 1 {
            return Err(format!("flight stalled at tick {}", obs.tick));
        }
        let position = (obs.player_x, obs.player_y);
        moved |= *first_position.get_or_insert(position) != position;
        route.update(obs.tick.to_le_bytes());
        route.update(obs.player_x.to_le_bytes());
        route.update(obs.player_y.to_le_bytes());
        if frame >= WARMUP {
            samples.push([
                (after_present - start).as_secs_f64() * 1000.0,
                (after_update - start).as_secs_f64() * 1000.0,
                (after_draw - after_update).as_secs_f64() * 1000.0,
                (after_present - after_draw).as_secs_f64() * 1000.0,
            ]);
        }
        if matches!(frame, 60 | 85 | 125 | 165 | 214) {
            if fb.pixels.iter().all(|&c| c == fb.pixels[0]) {
                return Err("empty flight frame".into());
            }
            if let Some(dir) = &capture {
                let file = Path::new(dir).join(format!("nightspire-world{world_width}-{frame}.ppm"));
                write_ppm(file.to_str().ok_or("invalid capture path")?, &fb)?;
            }
        }
    }
    if !moved {
        return Err("player stayed stationary throughout the flight".into());
    }
    let saved_world = runtime.save_game_state()?;
    let means: Vec<f64> = (0..4)
        .map(|stage| samples.iter().map(|row| row[stage]).sum::<f64>() / MEASURED as f64)
        .collect();
    let mut times: Vec<f64> = samples.iter().map(|row| row[0]).collect();
    times.sort_by(f64::total_cmp);
    let result = json!({
        "width":fb.width, "height":fb.height, "world_width":world_width, "source_mode":source_mode,
        "display":host.display_info(),
        "art":if crate::cli::hd_art_root().is_some() { "restored" } else { "original" },
        "warmup_frames":WARMUP, "frames":MEASURED, "fps":1000.0/means[0],
        "mean_ms":means[0], "median_ms":(times[MEASURED/2-1]+times[MEASURED/2])*0.5,
        "p95_ms": times[(MEASURED*95).div_ceil(100)-1],
        "update_ms":means[1], "world_and_hud_ms":means[2], "present_ms":means[3],
        "route_sha256":format!("{:x}",route.finalize()), "world_sha256":format!("{:x}",Sha256::digest(saved_world)),
    });
    println!("{result}");
    Ok(())
}
