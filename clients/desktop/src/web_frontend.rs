//! Owner-thread ABI for presenting the desktop frontend on a browser canvas.
#![cfg(feature = "browser-frontend")]
#![allow(dead_code)]
mod audio;
mod cli;
mod console;
mod gfx;
mod hud;
mod joystick;
mod keyboard;
mod manifest;
mod menu;
mod menu_action;
mod pause;
mod runtime_kind;
mod save_slots;
mod sdl;
mod sim;
use audio::{AudioMixer, SpeechBank};
use gfx::FrameBuf;
use menu::{
    FrontendAssets, FrontendSubscreen as Sub, FrontendUi, MenuOutcome,
    slot_dialog::{SlotPicker, SlotResponse},
};
use pause::{PauseResult, PauseUi};
use sdl::*;
use serde::Deserialize;
use sim::{PackageInput, Runtime};
use std::{
    ffi::{CStr, c_char},
    path::PathBuf,
};

fn find_repo_root() -> Result<PathBuf, String> {
    std::env::var_os("MC_REPO_ROOT")
        .map(PathBuf::from)
        .ok_or_else(|| "MC_REPO_ROOT unset".into())
}

#[derive(Deserialize)]
struct Paths {
    generated: PathBuf,
    profile: PathBuf,
    menu: PathBuf,
    music: Option<PathBuf>,
    speech: Option<PathBuf>,
    media: Option<PathBuf>,
    hud: Option<PathBuf>,
    packages: Vec<PackageInput>,
    #[cfg(target_arch = "wasm32")]
    #[serde(default)]
    levels: Vec<String>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Input {
    Move { x: i32, y: i32 },
    Navigate { dx: i32, dy: i32 },
    ClickCursor { button: u8 },
    Joystick { roll: i16, pitch: i16, down: bool, connected: bool },
    Down { x: i32, y: i32, button: u8 },
    Up { x: i32, y: i32, button: u8 },
    Key { code: i32 },
    Text { text: String },
    Wheel { dy: i32 },
}

// The previous desktop frontend has a separate reset scroll. Older package
// checkouts apply reset immediately. Inherent handlers take precedence when
// the desktop menu supplies the newer shared confirmation scroll.
#[allow(dead_code)]
trait DesktopModalEvents {
    fn handle_reset_dialog(&mut self, _event: &Event, _assets: &FrontendAssets) -> bool {
        false
    }
    fn advance_reset_dialog(&mut self, _elapsed: u64, _rt: &mut Runtime, _assets: &FrontendAssets) {
    }
    fn reset_dialog_open(&self) -> bool {
        false
    }
    fn handle_confirmation(&mut self, event: &Event, assets: &FrontendAssets) -> bool;
    fn advance_confirmation(
        &mut self,
        elapsed: u64,
        rt: &mut Runtime,
        assets: &FrontendAssets,
    ) -> bool;
    fn confirmation_open(&self) -> bool;
    fn open_quit(&mut self);
    fn toggle_help(&mut self, rt: &mut Runtime) {
        let mut prefs = rt.preferences();
        prefs.show_help = !prefs.show_help;
        let _ = rt.apply_preferences(&prefs);
    }
}
impl DesktopModalEvents for FrontendUi {
    fn handle_confirmation(&mut self, event: &Event, assets: &FrontendAssets) -> bool {
        self.handle_reset_dialog(event, assets)
    }
    fn advance_confirmation(
        &mut self,
        elapsed: u64,
        rt: &mut Runtime,
        assets: &FrontendAssets,
    ) -> bool {
        self.advance_reset_dialog(elapsed, rt, assets);
        false
    }
    fn confirmation_open(&self) -> bool {
        self.reset_dialog_open()
    }
    fn open_quit(&mut self) {
        self.subscreen = Sub::ConfirmQuit;
    }
}

struct Presenter {
    rt: Runtime,
    ui: FrontendUi,
    pause: PauseUi,
    assets: FrontendAssets,
    mixer: AudioMixer,
    speech: SpeechBank,
    fb: FrameBuf,
    profile: String,
    was_campaign: bool,
    #[cfg(target_arch = "wasm32")]
    levels: Vec<String>,
    #[cfg(target_arch = "wasm32")]
    pending_slot: Option<save_slots::SavedSlot>,
}
impl Drop for Presenter {
    fn drop(&mut self) {
        self.rt.handle = 0;
    }
}

impl Presenter {
    fn new(raw: &str) -> Result<Self, String> {
        let paths: Paths = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let media = paths.media.unwrap_or_else(|| paths.generated.join("mc2-campaign-media-cache-decoded"));
        let music = paths.music.unwrap_or_else(|| media.join("audio/music-4.wav"));
        let hud = paths.hud.unwrap_or_else(|| paths.generated.join("settlement-20261105-integration/owner-closed-v6/night-presentation-v6"));
        #[cfg(not(target_arch = "wasm32"))]
        let speech = paths.speech.unwrap_or_else(|| paths.generated.join("mc2-campaign-speech-current"));
        let assets = FrontendAssets::load_at(&paths.menu, &music)?;
        let mut ui = FrontendUi::new();
        ui.enable_browser_map_interpolation();
        ui.slots = SlotPicker::at(paths.profile.join("slots"));
        Ok(Self {
            rt: Runtime::browser_view(0, paths.profile, paths.packages, paths.menu, hud, media),
            ui,
            assets,
            pause: PauseUi::new(),
            mixer: AudioMixer::new_headless(),
            #[cfg(not(target_arch = "wasm32"))]
            speech: SpeechBank::open_at(speech),
            #[cfg(target_arch = "wasm32")]
            speech: SpeechBank::streamed(),
            fb: FrameBuf::new(640, 480),
            profile: "night".into(),
            was_campaign: false,
            #[cfg(target_arch = "wasm32")]
            levels: paths.levels,
            #[cfg(target_arch = "wasm32")]
            pending_slot: None,
        })
    }

    fn key(&mut self, code: i32) -> Result<i32, String> {
        let u = &mut self.ui;
        let rt = &mut self.rt;
        if u.dismiss_statistics() {
            return Ok(0);
        }
        match u.subscreen {
            Sub::Language => match code {
                SC_LEFT | SC_RIGHT => u.cycle_language(&self.assets, code == SC_RIGHT),
                SC_RETURN => u.confirm_language(&self.assets, rt),
                SC_ESCAPE => u.close_language(),
                _ => {}
            },
            Sub::Settings => match code {
                SC_RETURN | SC_SPACE => u.confirm_settings(rt),
                SC_ESCAPE => u.cancel_settings(),
                _ => {}
            },
            Sub::PlayerName => match code {
                SC_BACKSPACE => u.backspace_player_name(),
                SC_RETURN => u.commit_player_name(rt),
                SC_ESCAPE => u.subscreen = Sub::None,
                _ => {}
            },
            Sub::Keyboard => u.keyboard_key(code, rt),
            Sub::ConfirmQuit => match code {
                SC_ESCAPE => u.subscreen = Sub::None,
                SC_RETURN | SC_SPACE => return Ok(1),
                _ => {}
            },
            Sub::None => match code {
                SC_ESCAPE | SC_P if rt.mode() == "paused" => {
                    if !self.pause.dismiss_submenu() {
                        rt.toggle_pause()?;
                    }
                }
                SC_ESCAPE if rt.abandon_confirmation_open() => return Ok(2),
                SC_ESCAPE if rt.mode() == "campaign" => rt.return_to_title()?,
                SC_ESCAPE if rt.mode() == "title" => u.open_quit(),
                #[cfg(target_arch = "wasm32")]
                SC_RETURN if rt.mode() == "title" => rt.enter_campaign_map(false)?,
                SC_RETURN | SC_SPACE if rt.mode() == "campaign" => {
                    if rt.campaign_menu().is_some_and(|m| m.phase == "results") {
                        u.dismiss_results_with_click(rt, &self.assets, &self.mixer);
                    } else if let Some(id) = rt.selected_level_id() {
                        u.begin_campaign_travel(&id, rt, &self.assets, &self.mixer);
                    }
                }
                SC_LEFT => u.pan_campaign_map(-24, 0),
                SC_RIGHT => u.pan_campaign_map(24, 0),
                SC_UP => u.pan_campaign_map(0, -24),
                SC_DOWN => u.pan_campaign_map(0, 24),
                SC_F1 => u.toggle_help(rt),
                _ => {}
            },
        }
        Ok(0)
    }

    fn frame(&mut self, events: Vec<Input>, elapsed: u64) -> Result<i32, String> {
        self.rt.refresh_identity()?;
        let prefs = self.rt.preferences_ref();
        self.assets
            .select_locale(prefs.selected_locale.as_deref())?;
        self.mixer.set_preferences(
            prefs.sound_enabled,
            prefs.sound_volume,
            prefs.music_enabled,
            prefs.music_volume,
            prefs.speech_enabled,
        );
        if self.rt.mode() == "campaign" && !self.was_campaign {
            self.ui.reset_campaign_entry(&self.rt, &self.assets);
        }
        self.was_campaign = self.rt.mode() == "campaign";
        if let Some(m) = self
            .rt
            .active_level_id()
            .and_then(|id| self.assets.mission_by_id(&id))
        {
            self.profile.clone_from(&m.pause_profile);
        }
        self.pause.has_saves = self.ui.slots.has_saves();
        self.pause.speech_available = self.speech.is_available();
        let had_input = !events.is_empty();
        let mut command = 0;
        for item in events {
            let event = match item {
                Input::Joystick { roll, pitch, down, connected } => {
                    self.ui.observe_joystick_setup(connected.then_some(joystick::RawJoystickState {
                        roll,
                        pitch,
                        buttons: u16::from(down),
                        ..Default::default()
                    }));
                    continue;
                }
                Input::Move { x, y } => Event::MouseMotion { x, y, dx: 0, dy: 0 },
                Input::ClickCursor { button } => Event::MouseDown { x: self.ui.mouse_x, y: self.ui.mouse_y, button },
                Input::Navigate { dx, dy } => {
                    let targets = if !self.ui.slots.is_open() && self.pause.is_cursor_needed(&self.rt) {
                        self.pause.gamepad_targets(&self.profile, &self.rt, &self.assets)
                    } else {
                        self.ui.gamepad_targets(&self.rt, &self.assets)
                    };
                    let pointer = (self.ui.mouse_x, self.ui.mouse_y);
                    if let Some((x, y)) = joystick::snap(pointer, (dx, dy), &targets) {
                        Event::MouseMotion { x, y, dx: x - pointer.0, dy: y - pointer.1 }
                    } else if self.ui.slots.is_open() {
                        Event::KeyDown { scancode: if dy < 0 { SC_UP } else { SC_DOWN }, keycode: 0, repeat: false }
                    } else { continue; }
                }
                Input::Down { x, y, button } => Event::MouseDown { x, y, button },
                Input::Up { x, y, button } => Event::MouseUp { x, y, button },
                Input::Key { code } => Event::KeyDown {
                    scancode: code,
                    keycode: 0,
                    repeat: false,
                },
                Input::Wheel { dy } => Event::MouseWheel { dy },
                Input::Text { text } => Event::TextInput(text),
            };
            if let Event::MouseDown { x, y, .. }
            | Event::MouseMotion { x, y, .. }
            | Event::MouseUp { x, y, .. } = &event
            {
                self.ui.mouse_x = *x;
                self.ui.mouse_y = *y;
            }
            if self.ui.joystick_setup_open()
                && matches!(event, Event::KeyDown { scancode: SC_F2, .. })
            {
                self.ui.open_desktop_settings(&self.rt);
                continue;
            }
            if self.ui.slots.handle(&event) || self.ui.handle_confirmation(&event, &self.assets) {
                continue;
            }
            match event {
                Event::TextInput(t) if self.ui.subscreen == Sub::PlayerName => {
                    self.ui.edit_player_name(&t)
                }
                Event::KeyDown { scancode, .. } => command = self.key(scancode)?,
                Event::MouseMotion { x, y, .. } => {
                    self.pause.on_mouse_move(x, y, &mut self.rt, &self.mixer)
                }
                Event::MouseUp { .. } => self.pause.on_mouse_up(),
                Event::MouseDown { button, x, y }
                    if matches!(self.rt.mode(), "playing" | "paused") =>
                {
                    match self.pause.handle_click(
                        button,
                        x,
                        y,
                        &self.profile,
                        &mut self.rt,
                        &self.assets,
                        &self.mixer,
                    ) {
                        PauseResult::Slots(action) => self.ui.slots.open(action, self.rt.mode()),
                        PauseResult::Resume => {
                            if self.rt.mode() == "paused" {
                                self.rt.toggle_pause()?;
                            }
                        }
                        PauseResult::AbandonChoice(yes) => command = if yes { 2 } else { 3 },
                        _ => {}
                    }
                }
                Event::MouseDown { .. } if self.ui.dismiss_statistics() => {}
                Event::MouseDown { button: 1, x, y } => match self.ui.handle_click(
                    x,
                    y,
                    &mut self.rt,
                    &self.assets,
                    &self.mixer,
                    &mut self.speech,
                ) {
                    MenuOutcome::Quit => command = 1,
                    MenuOutcome::ReplayIntro => command = 4,
                    #[cfg(target_arch = "wasm32")]
                    MenuOutcome::Multiplayer => command = 7,
                    _ => {}
                },
                Event::MouseDown { button: 3, x, y } => {
                    self.ui.handle_map_right_click(x, y, &self.rt, &self.assets)
                }
                _ => {}
            }
            if command != 0 {
                break;
            }
        }
        if self
            .ui
            .advance_confirmation(elapsed, &mut self.rt, &self.assets)
        {
            command = 1;
        }
        // A browser mounts a deferred environment between two frontend
        // frames. Keep the original slot and the active session intact until
        // the validated candidate is ready to replace it.
        let mut loading = None;
        #[cfg(target_arch = "wasm32")]
        if let Some(slot) = self.pending_slot.take() {
            loading = Some(Ok(slot));
        }
        if loading.is_none() {
            if let SlotResponse::Load(index) = self.ui.slots.advance(elapsed, &mut self.rt) {
                let save = self.ui.slots.store().load(index);
                #[cfg(target_arch = "wasm32")]
                if let Ok(slot) = &save {
                    if let Ok(id) = sim_core::campaign::backend::Mc2RuntimePackageResolver::saved_world_level(&slot.payload) {
                        if let Some(mission) = self.levels.iter().position(|level| level == id.as_str()) {
                            self.pending_slot = save.ok();
                            return Ok(8 + mission as i32);
                        }
                    }
                }
                loading = Some(save);
            }
        }
        if let Some(save) = loading {
            let result = save.and_then(|s| {
                let mut candidate = self
                    .rt
                    .prepare_saved_session(&s.payload, s.preferences.as_ref())?;
                if let Some(p) = s.preferences {
                    candidate.apply_preferences(&p)?;
                }
                self.rt = candidate;
                Ok(())
            });
            self.ui.slots.finish(result);
        }
        if self.rt.mode() == "title" && self.rt.frontend_media().is_some() && command == 0 {
            let busy = self.ui.subscreen != Sub::None
                || self.ui.slots.is_open()
                || self.ui.confirmation_open();
            self.rt.media_cmd(
                &serde_json::json!({"operation":"frame","elapsed_us":elapsed,
                "input": had_input || busy,"escape":false}),
            )?;
        }
        if let Some(id) = self.ui.advance_campaign_motion(elapsed, &self.rt) {
            // The WASM worker must mount the chosen environment asynchronously
            // before the same runtime can open it. Selection and travel are
            // already complete here, including clicks on earlier portals.
            #[cfg(target_arch = "wasm32")]
            {
                if self.rt.selected_level_id().as_deref() != Some(id.as_str()) {
                    return Err("Campaign selection changed during travel".into());
                }
                return Ok(6);
            }
            #[cfg(not(target_arch = "wasm32"))]
            self.rt.start_mission(Some(&id), false)?;
        }
        if command == 1 {
            self.ui.subscreen = Sub::None;
            self.fb.clear(0xff00_0000);
            self.mixer.stop_all_voices();
            return Ok(command);
        }
        self.fb.clear(0);
        if matches!(self.rt.mode(), "paused" | "playing") {
            self.pause.tick_flash();
            self.pause
                .render(&self.profile, &self.rt, &self.assets, &mut self.fb);
        } else {
            self.ui.advance(
                (elapsed / 1000) as u32,
                &mut self.rt,
                &self.assets,
                &self.mixer,
                &mut self.speech,
            );
            self.ui.render(&self.rt, &self.assets, &mut self.fb);
        }
        if self.ui.slots.is_open() {
            self.ui.slots.render(
                &self.assets,
                &mut self.fb,
                (self.ui.mouse_x, self.ui.mouse_y),
            );
        }
        // A stationary pause panel only changes on input. Timed dialogs and
        // the flashing abandon prompt still need the presentation clock.
        if command == 0 && self.rt.mode() == "paused" && !self.rt.abandon_confirmation_open()
            && !self.ui.slots.is_open() && !self.ui.confirmation_open()
        {
            return Ok(5);
        }
        Ok(command)
    }
}

thread_local! {static STATE:std::cell::RefCell<Option<Presenter>>=const{std::cell::RefCell::new(None)};}
/// Only the active calibration scroll needs raw controller samples.
#[unsafe(no_mangle)]
pub extern "C" fn mc_browser_frontend_joystick_setup() -> i32 {
    STATE.with(|state| {
        let state = state.borrow();
        let Some(p) = state.as_ref() else { return 0 };
        if p.ui.joystick_calibration_active() {
            2
        } else {
            i32::from(p.ui.joystick_setup_open())
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mc_browser_frontend_open(config: *const c_char) -> i32 {
    if config.is_null() {
        return -1;
    }
    let raw = unsafe { CStr::from_ptr(config) }.to_string_lossy();
    match Presenter::new(&raw) {
        Ok(p) => {
            STATE.with(|s| *s.borrow_mut() = Some(p));
            0
        }
        Err(e) => {
            eprintln!("Browser frontend: {e}");
            -1
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mc_browser_frontend_frame(
    handle: *mut u64,
    events: *const c_char,
    elapsed: u64,
    out: *mut u32,
    len: usize,
) -> i32 {
    if handle.is_null() || events.is_null() || out.is_null() || len != 640 * 480 {
        return -1;
    }
    let Ok(events) = serde_json::from_slice(unsafe { CStr::from_ptr(events) }.to_bytes()) else {
        return -1;
    };
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        let Some(p) = state.as_mut() else { return -1 };
        p.rt.handle = unsafe { *handle };
        let result = p.frame(events, elapsed.min(250_000));
        unsafe {
            *handle = p.rt.handle;
            std::ptr::copy_nonoverlapping(p.fb.pixels.as_ptr(), out, len);
        }
        p.rt.handle = 0;
        result.unwrap_or_else(|e| {
            eprintln!("Frontend frame: {e}");
            -1
        })
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mc_browser_frontend_map_viewport() -> i32 {
    STATE.with(|s| {
        let state = s.borrow();
        let Some(p) = state.as_ref().filter(|p| p.rt.mode() == "campaign") else {
            return -1;
        };
        let [x, y] = p.ui.browser_map_viewport();
        x | (y << 10)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_browser_frontend_close() {
    STATE.with(|s| *s.borrow_mut() = None);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mc_browser_frontend_audio(out: *mut i16, len: usize) -> i32 {
    if out.is_null() || len > 22050 || len % 2 != 0 {
        return 0;
    }
    STATE.with(|s| {
        let state = s.borrow();
        let Some(p) = state.as_ref() else { return 0 };
        let samples = unsafe { std::slice::from_raw_parts_mut(out, len) };
        p.mixer.mix_browser(samples);
        i32::from(samples.iter().any(|&v| v != 0))
    })
}
