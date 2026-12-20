//! SDL presentation and controls for a manifest-selected authored game.
use crate::audio::AudioMixer;
use crate::authored_runtime::AuthoredRuntime;
use crate::authored_slots::validate_named_authored_save;
use crate::gfx::{FrameBuf, pack_rgba};
use crate::manifest::{ResolvedManifest, profile_directory};
use crate::sdl::{self, Event, SdlHost};
use crate::smoke_game::{self, LiveSmokeSession};
use serde_json::json;
use sim_core::authored_world::MAX_AUTHORED_WORLD_SAVE_BYTES;
use std::collections::HashSet;
use std::io::Read;
use std::path::PathBuf;

#[path = "authored_menu.rs"]
mod authored_menu;
use authored_menu::{Action as MenuAction, Menu};

pub fn run(manifest: &ResolvedManifest, smoke: bool, quick: bool) -> Result<crate::PlayerExit, String> {
    let menu = manifest
        .frontend
        .menu_cache_dir
        .as_deref()
        .map(Menu::load)
        .transpose()?;
    let sdl = SdlHost::init(&manifest.window_title, 960, 600)?;
    let mixer = if smoke {
        AudioMixer::new_headless()
    } else {
        AudioMixer::new(&sdl)
    };
    let mut runtime = AuthoredRuntime::open(manifest)?;
    if smoke {
        runtime.start_selected()?;
        let script = manifest
            .smoke_replay
            .as_deref()
            .map(smoke_game::read_replay)
            .transpose()?;
        let result = smoke_game::run(&mut runtime, &mixer, script)?;
        let mut frame = FrameBuf::new(320, 200);
        let (indices, palette) = runtime.frame();
        for (pixel, &index) in frame.pixels.iter_mut().zip(indices) {
            let i = usize::from(index) * 3;
            *pixel = pack_rgba(palette[i], palette[i + 1], palette[i + 2], 255);
        }
        sdl.present(&frame.pixels, frame.width, frame.height);
        println!("SMOKE GAME OK: {result}");
        return Ok(crate::PlayerExit::Quit);
    }
    if quick { runtime.start_selected()?; }
    play(manifest, &sdl, &mixer, &mut runtime, menu.as_ref())
}

fn save_path(manifest: &ResolvedManifest) -> Result<PathBuf, String> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or("no user data directory")?;
    Ok(profile_directory(&data, &manifest.save_namespace)?.join("save.json"))
}

#[derive(Clone, Copy)]
enum PlayerAction {
    EnterMap,
    Start,
    Pause,
    Save,
    Load,
    SelectPrevious,
    SelectNext,
    AbandonSecret,
    Quit,
}

fn perform_action(
    action: PlayerAction,
    manifest: &ResolvedManifest,
    mixer: &AudioMixer,
    runtime: &mut AuthoredRuntime,
    input: &mut FlightInput,
    message: &mut String,
) -> Result<bool, String> {
    match action {
        PlayerAction::Quit => return Ok(true),
        PlayerAction::EnterMap => {
            runtime.enter_map()?;
            input.clear();
        }
        PlayerAction::Start => {
            runtime.start_selected()?;
            input.clear();
            mixer.stop_all_voices();
        }
        PlayerAction::Pause => {
            runtime.toggle_pause()?;
            input.clear();
        }
        PlayerAction::SelectPrevious => runtime.select_adjacent_mission(false)?,
        PlayerAction::SelectNext => runtime.select_adjacent_mission(true)?,
        PlayerAction::AbandonSecret => {
            runtime.abandon_secret()?;
            input.clear();
            mixer.stop_all_voices();
        }
        PlayerAction::Save => {
            let result = (|| -> Result<(), String> {
                let path = save_path(manifest)?;
                let bytes = runtime.save()?;
                validate_named_authored_save(&bytes)?;
                std::fs::create_dir_all(path.parent().ok_or("invalid save path")?)
                    .map_err(|e| e.to_string())?;
                let temp = path.with_extension(format!("{}.tmp", std::process::id()));
                std::fs::write(&temp, bytes).map_err(|e| format!("save: {e}"))?;
                std::fs::rename(&temp, &path).map_err(|e| format!("save: {e}"))?;
                Ok(())
            })();
            *message = match result {
                Ok(()) => "SAVED".into(),
                Err(e) => format!("SAVE FAILED: {e}"),
            };
        }
        PlayerAction::Load => {
            let result = (|| -> Result<(), String> {
                let mut bytes = Vec::new();
                std::fs::File::open(save_path(manifest)?)
                    .and_then(|file| file.take(MAX_AUTHORED_WORLD_SAVE_BYTES as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|e| format!("load: {e}"))?;
                if bytes.len() > MAX_AUTHORED_WORLD_SAVE_BYTES {
                    return Err("authored save exceeds byte budget".into());
                }
                validate_named_authored_save(&bytes)?;
                runtime.load(manifest, &bytes)?;
                Ok(())
            })();
            *message = match result {
                Ok(()) => {
                    mixer.stop_all_voices();
                    input.clear();
                    "LOADED".into()
                }
                Err(e) => format!("LOAD FAILED: {e}"),
            };
        }
    }
    Ok(false)
}

struct FlightInput {
    keys: HashSet<i32>,
    mouse_left: bool,
    mouse_right: bool,
    look: (i32, i32),
    focused: bool,
}

impl Default for FlightInput {
    fn default() -> Self {
        Self {
            keys: HashSet::new(),
            mouse_left: false,
            mouse_right: false,
            look: (0, 0),
            focused: true,
        }
    }
}

impl FlightInput {
    fn clear(&mut self) {
        self.keys.clear();
        self.mouse_left = false;
        self.mouse_right = false;
        self.look = (0, 0);
    }

    fn observe(&mut self, event: &Event, playing: bool) {
        match *event {
            Event::KeyDown {
                scancode,
                repeat: false,
                ..
            } if playing && self.focused => {
                self.keys.insert(scancode);
            }
            Event::KeyUp { scancode, .. } => {
                self.keys.remove(&scancode);
            }
            Event::MouseDown { button: 1, .. } if playing && self.focused => self.mouse_left = true,
            Event::MouseDown { button: 3, .. } if playing && self.focused => {
                self.mouse_right = true
            }
            Event::MouseUp { button: 1, .. } => self.mouse_left = false,
            Event::MouseUp { button: 3, .. } => self.mouse_right = false,
            Event::MouseMotion { dx, dy, .. } if playing && self.focused => {
                self.look.0 = self.look.0.saturating_add(dx);
                self.look.1 = self.look.1.saturating_add(dy);
            }
            Event::FocusLost => {
                self.clear();
                self.focused = false;
            }
            Event::FocusGained => self.focused = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gameplay_input_is_scoped_to_the_live_flight_and_focus() {
        let key = Event::KeyDown {
            scancode: sdl::SC_W,
            keycode: 0,
            repeat: false,
        };
        let click = Event::MouseDown {
            button: 1,
            x: 10,
            y: 10,
        };
        let motion = Event::MouseMotion {
            x: 10,
            y: 10,
            dx: 500,
            dy: -300,
        };
        let mut input = FlightInput::default();
        for event in [&key, &click, &motion] {
            input.observe(event, true);
        }
        assert!(input.keys.contains(&sdl::SC_W));
        assert!(input.mouse_left);
        assert_eq!(input.look, (500, -300));

        input.clear(); // entering pause, a new mission or a loaded session
        for event in [&key, &click, &motion] {
            input.observe(event, false);
        }
        assert!(input.keys.is_empty());
        assert!(!input.mouse_left);
        assert_eq!(input.look, (0, 0));

        let repeat = Event::KeyDown {
            scancode: sdl::SC_W,
            keycode: 0,
            repeat: true,
        };
        input.observe(&repeat, true);
        assert!(
            input.keys.is_empty(),
            "an OS repeat cannot resurrect a held key after pause"
        );

        for event in [&key, &click, &motion] {
            input.observe(event, true);
        }
        assert!(input.keys.contains(&sdl::SC_W) && input.mouse_left);
        assert_eq!(input.look, (500, -300));
        input.observe(&Event::FocusLost, true);
        assert!(input.keys.is_empty());
        assert!(!input.mouse_left);
        assert_eq!(input.look, (0, 0));
        for event in [&key, &click, &motion] {
            input.observe(event, true);
        }
        assert!(input.keys.is_empty() && !input.mouse_left);
        assert_eq!(input.look, (0, 0));
        input.observe(&Event::FocusGained, true);
        input.observe(&key, true);
        assert!(input.keys.contains(&sdl::SC_W));
    }
}

fn play(
    manifest: &ResolvedManifest,
    sdl: &SdlHost,
    mixer: &AudioMixer,
    runtime: &mut AuthoredRuntime,
    menu: Option<&Menu>,
) -> Result<crate::PlayerExit, String> {
    let mut input = FlightInput::default();
    let mut frame = FrameBuf::new(320, 200);
    let mut last_step = sdl.ticks();
    let mut message = String::new();
    let mut pointer = (-1, -1);
    let mut pressed = None;
    // Establish the 320x200 logical coordinates before accepting menu input.
    sdl.present(&frame.pixels, frame.width, frame.height);
    let mut console = crate::console::QuakeConsole::for_sample();
    let mut joystick = crate::joystick::JoystickInput::default();
    let mut joystick_events = std::collections::VecDeque::new();
    let prefs = sim_core::game_runtime::preferences::PlayerPreferences::default();
    let mut levels = Vec::new();
    let mut last_poll = std::time::Instant::now();
    let mut previous_life = None;
    let mut spell_rows: Vec<serde_json::Value> = Vec::new();
    let mut spell_index = 0;
    let mut spell_command = None;
    let mut console_presented = false;
    'running: loop {
        let available = runtime.available_levels();
        if !available.is_empty() { levels = available; }
        let missions: Vec<_> = levels.iter().map(|id| (id.rsplit('.').next().unwrap_or(id), id.as_str())).collect();
        let sampled = sdl.joystick_state();
        let spells_open = runtime.mode() == "playing" && !console.open
            && sampled.is_some_and(|pad| pad.standard != 0 && pad.buttons & crate::joystick::X != 0
                && pad.buttons & crate::joystick::B == 0);
        if spells_open && spell_rows.is_empty() {
            spell_rows = runtime.hud()?.get("spells").and_then(|value| value.as_array())
                .into_iter().flatten().filter(|row| row["acquired"] == true).cloned().collect();
            spell_index = spell_rows.iter().position(|row| row["selected"] == true).unwrap_or(0);
        } else if !spells_open {
            spell_rows.clear();
        }
        let steering = runtime.mode() == "playing" && !console.open && !spells_open;
        let elapsed_us = last_poll.elapsed().as_micros().min(100_000) as u64;
        last_poll = std::time::Instant::now();
        let axes = joystick.update(sampled, &prefs, crate::joystick::InputContext {
            focused: input.focused, steering, in_mission: matches!(runtime.mode(), "playing" | "paused"),
            pointer: (pointer.0.max(0) * 2, pointer.1.max(0) * 2), elapsed_us, spells: spells_open, map: false,
            console: console.open, menu_height: 400,
        }, &mut joystick_events);
        if steering && joystick.trigger_pressed.iter().any(|pressed| *pressed) {
            sdl.gamepad_rumble(12_000, 0, 40);
        }
        if spells_open && let Some(row) = spell_rows.get(spell_index) {
            for (index, hand) in ["left", "right"].into_iter().enumerate() {
                if joystick.trigger_pressed[index] {
                    spell_command = Some(("assign_spell", json!({
                        "spell_id":row["id"], "tier":row["tier"], "hand":hand,
                    })));
                }
            }
        }
        while let Some(mut event) = sdl.poll_event().map(|event| {
            if !console_presented { return event; }
            match event {
                Event::MouseMotion { x, y, dx, dy } => Event::MouseMotion { x:x/2, y:y/2, dx:dx/2, dy:dy/2 },
                Event::MouseDown { button, x, y } => Event::MouseDown { button, x:x/2, y:y/2 },
                Event::MouseUp { button, x, y } => Event::MouseUp { button, x:x/2, y:y/2 },
                event => event,
            }
        }).or_else(|| joystick_events.pop_front().map(|event| {
            match event {
                Event::MouseMotion { x, y, dx, dy } => Event::MouseMotion { x:x/2, y:y/2, dx:dx/2, dy:dy/2 },
                Event::MouseDown { button, x, y } => Event::MouseDown { button, x:x/2, y:y/2 },
                Event::MouseUp { button, x, y } => Event::MouseUp { button, x:x/2, y:y/2 },
                event => event,
            }
        })) {
            if console.open && !matches!(event, Event::Quit | Event::FocusLost | Event::FocusGained)
                || crate::console::QuakeConsole::is_toggle(&event)
            {
                if let Event::MouseDown { x, y, .. } = &mut event { *x *= 2; *y *= 2; }
                if let Some(command) = console.handle(&event, &missions) {
                    use sim_core::game_session::console::ConsoleCommand;
                    match command {
                        ConsoleCommand::Boot => return Ok(crate::PlayerExit::Boot),
                        ConsoleCommand::Debug(_) => console.print(runtime.debug_command(console.command_line())),
                        ConsoleCommand::Map(query) => {
                            let result = runtime.debug_warp(&query);
                            if result.is_ok() { console.open = false; }
                            console.print(result);
                        }
                        ConsoleCommand::Fps => console.print(Ok(format!("{:.1} frame/s", 1_000_000.0 / elapsed_us.max(1) as f64))),
                        ConsoleCommand::Visual("classic" | "vga") => console.print(Ok("Visual classic".into())),
                        ConsoleCommand::Visual(_) => console.print(Err("This realm uses the classic renderer".into())),
                        _ => {}
                    }
                }
                input.clear();
                continue;
            }
            if let Event::KeyDown { scancode, .. } = &mut event {
                use crate::joystick::{CYCLE_LEFT, CYCLE_RIGHT, MARK, RECOVER, SNAP_UP, SNAP_DOWN, SNAP_LEFT, SNAP_RIGHT};
                if spells_open {
                    match *scancode {
                        sdl::SC_LEFT | sdl::SC_UP => spell_index = (spell_index + spell_rows.len().max(1) - 1) % spell_rows.len().max(1),
                        sdl::SC_RIGHT | sdl::SC_DOWN => spell_index = (spell_index + 1) % spell_rows.len().max(1),
                        MARK => if let Some(row) = spell_rows.get(spell_index) {
                            spell_command = Some(("mark_spell", json!({"spell_id":row["id"],
                                "hand":if row["marked_hand"] == "none" { "left" } else { "none" }})));
                        },
                        _ => {}
                    }
                    continue;
                }
                match *scancode {
                    RECOVER => *scancode = sdl::SC_H,
                    CYCLE_LEFT | CYCLE_RIGHT => {
                        spell_command = Some(("cycle_marked_spell", json!({"hand":if *scancode == CYCLE_LEFT { "left" } else { "right" }, "direction":"next"})));
                        continue;
                    }
                    SNAP_UP | SNAP_LEFT if runtime.mode() == "campaign" => *scancode = sdl::SC_LEFT,
                    SNAP_DOWN | SNAP_RIGHT if runtime.mode() == "campaign" => *scancode = sdl::SC_RIGHT,
                    _ => {}
                }
            }
            input.observe(&event, runtime.mode() == "playing");
            let mut action = None;
            match event {
                Event::Quit => action = Some(PlayerAction::Quit),
                Event::FocusLost => pressed = None,
                Event::MouseMotion { x, y, .. } => pointer = (x, y),
                Event::MouseDown { button: 1, x, y } if input.focused => {
                    pointer = (x, y);
                    pressed = menu
                        .and_then(|m| m.press(runtime.mode(), x, y))
                        .map(|action| (runtime.mode().to_owned(), action));
                }
                Event::MouseUp { button: 1, x, y } if input.focused => {
                    pointer = (x, y);
                    if let Some((mode, pressed_index)) = pressed.take() {
                        if mode == runtime.mode() {
                            if let Some(hit) =
                                menu.and_then(|m| m.release(&mode, pressed_index, x, y))
                            {
                                action = Some(match hit {
                                    MenuAction::PlayGame if mode == "title" => {
                                        PlayerAction::EnterMap
                                    }
                                    MenuAction::PlayGame => PlayerAction::Pause,
                                    MenuAction::LaunchMission => PlayerAction::Start,
                                    MenuAction::SaveGame => PlayerAction::Save,
                                    MenuAction::LoadGame => PlayerAction::Load,
                                    MenuAction::Quit => PlayerAction::Quit,
                                    _ => continue, // The validated cache cannot select this action.
                                });
                            }
                        }
                    }
                }
                Event::KeyDown {
                    scancode,
                    repeat: false,
                    ..
                } if input.focused => {
                    action = match scancode {
                        sdl::SC_ESCAPE if matches!(runtime.mode(), "playing" | "paused") => {
                            Some(PlayerAction::Pause)
                        }
                        sdl::SC_ESCAPE => Some(PlayerAction::Quit),
                        sdl::SC_P if matches!(runtime.mode(), "playing" | "paused") => {
                            Some(PlayerAction::Pause)
                        }
                        sdl::SC_RETURN if matches!(runtime.mode(), "title" | "campaign") => {
                            Some(PlayerAction::Start)
                        }
                        sdl::SC_LEFT if runtime.mode() == "campaign" => Some(PlayerAction::SelectPrevious),
                        sdl::SC_RIGHT if runtime.mode() == "campaign" => Some(PlayerAction::SelectNext),
                        sdl::SC_BACKSPACE if runtime.mode() == "paused" && runtime.secret_active() => Some(PlayerAction::AbandonSecret),
                        sdl::SC_F5 if matches!(runtime.mode(), "paused" | "campaign" | "title") => {
                            Some(PlayerAction::Save)
                        }
                        sdl::SC_F9 => Some(PlayerAction::Load),
                        _ => None,
                    };
                }
                _ => {}
            }
            if let Some(action) = action {
                pressed = None;
                if perform_action(action, manifest, mixer, runtime, &mut input, &mut message)? {
                    break 'running;
                }
            }
        }
        let now = sdl.ticks();
        if runtime.mode() == "playing" && now.wrapping_sub(last_step) >= (33.0 / console.timescale) as u32 {
            last_step = now;
            let longitudinal =
                if input.keys.contains(&sdl::SC_W) || input.keys.contains(&sdl::SC_UP) || axes.is_some_and(|axis| axis.throttle > 0) {
                    "accelerate"
                } else if input.keys.contains(&sdl::SC_S) || input.keys.contains(&sdl::SC_DOWN) || axes.is_some_and(|axis| axis.throttle < 0) {
                    "decelerate"
                } else {
                    "coast"
                };
            let lateral = if input.keys.contains(&sdl::SC_A) || axes.is_some_and(|axis| axis.strafe < 0) {
                "negative"
            } else if input.keys.contains(&sdl::SC_D) || axes.is_some_and(|axis| axis.strafe > 0) {
                "positive"
            } else {
                "neutral"
            };
            let roll = i8::from(input.keys.contains(&sdl::SC_RIGHT)) * 64
                - i8::from(input.keys.contains(&sdl::SC_LEFT)) * 64;
            let mut command = json!({
                "longitudinal":longitudinal, "lateral":lateral, "roll_axis":axes.map_or(roll, |axis| axis.roll),
                "pitch_axis":axes.map_or(0, |axis| axis.pitch),
                "look_yaw":input.look.0.clamp(-32768,32767), "look_pitch":input.look.1.clamp(-32768,32767),
                "cast_left":steering && (input.mouse_left || input.keys.contains(&sdl::SC_SPACE) || joystick.trigger_held[0]),
                "cast_right":steering && (input.mouse_right || joystick.trigger_held[1]),
            });
            if let Some((field, value)) = spell_command.take() {
                command[field] = value;
            } else {
                command["recover_player"] = json!(input.keys.remove(&sdl::SC_H));
                command["full_stop"] = json!(input.keys.remove(&sdl::SC_BACKSPACE));
            }
            input.look = (0, 0);
            runtime.step(&command)?;
            runtime.service_audio(mixer)?;
            if runtime
                .snapshot()?
                .pointer("/value/completed")
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                runtime.accept_completion()?;
                input.clear();
            }
        }
        frame.resize(320, 200);
        if matches!(runtime.mode(), "playing" | "paused") {
            runtime.render()?;
            let (indices, palette) = runtime.frame();
            for (pixel, &index) in frame.pixels.iter_mut().zip(indices) {
                let i = usize::from(index) * 3;
                *pixel = pack_rgba(palette[i], palette[i + 1], palette[i + 2], 255);
            }
            let snapshot = runtime.snapshot()?;
            let objectives = runtime.objectives()?;
            let hud = runtime.hud()?;
            let life = hud.pointer("/vitals/life").and_then(|value| value.as_i64());
            if previous_life.zip(life).is_some_and(|(old, new)| old > new) {
                sdl.gamepad_rumble(8_000, 38_000, 160);
            }
            previous_life = life;
            crate::authored_hud::draw(&mut frame, &hud, &snapshot, &objectives);
            if runtime.mode() == "paused"
                && !menu.is_some_and(|m| m.draw("paused", &mut frame, pointer))
            {
                frame.draw_tiny_text(
                    "PAUSED - P RESUME - F5 SAVE - F9 LOAD",
                    5,
                    5,
                    pack_rgba(255, 255, 255, 255),
                );
            }
        } else {
            frame.clear(pack_rgba(10, 18, 28, 255));
            if !menu.is_some_and(|m| m.draw(runtime.mode(), &mut frame, pointer)) {
                frame.draw_tiny_text(
                    &manifest.window_title,
                    20,
                    45,
                    pack_rgba(255, 225, 145, 255),
                );
                frame.draw_tiny_text(
                    "ENTER: CONTINUE    F9: LOAD    ESC: QUIT",
                    20,
                    75,
                    pack_rgba(255, 255, 255, 255),
                );
            }
        }
        if runtime.mode() == "campaign" {
            if let Some((id, index, count)) = runtime.selected_mission() {
                let name = id.strip_prefix("level.").unwrap_or(&id).replace(['_', '.'], " ").to_uppercase();
                frame.fill_rect(4, 34, 312, 23, 10, 18, 28, 255);
                frame.draw_tiny_text(&format!("WORLD {index}/{count}: {}", name.chars().take(35).collect::<String>()), 8, 37, pack_rgba(255, 225, 145, 255));
                frame.draw_tiny_text("LEFT / RIGHT: SELECT WORLD", 8, 47, pack_rgba(255, 255, 255, 255));
            }
        } else if runtime.mode() == "paused" && runtime.secret_active() {
            frame.draw_tiny_text("BACKSPACE: LEAVE SECRET", 5, 178, pack_rgba(255, 255, 255, 255));
        }
        if !message.is_empty() {
            frame.draw_tiny_text(&message, 5, 168, pack_rgba(255, 255, 255, 255));
        }
        if spells_open {
            frame.fill_rect(174, 12, 132, 16 + 12 * spell_rows.len() as i32, 25, 19, 15, 230);
            for (index, row) in spell_rows.iter().enumerate() {
                let name = row["display_name"].as_str().unwrap_or("Spell");
                let cursor = if index == spell_index { ">" } else { " " };
                frame.draw_tiny_text(&format!("{cursor} {name}"), 180, 19 + index as i32 * 12, pack_rgba(230, 207, 148, 255));
            }
        }
        console_presented = console.open;
        if console_presented {
            crate::console::QuakeConsole::enlarge_scene(&mut frame);
            console.render(&missions, &mut frame);
        }
        sdl.present(&frame.pixels, frame.width, frame.height);
        sdl.delay(5);
    }
    Ok(crate::PlayerExit::Quit)
}
