//! Software 320x200 indexed world gameplay loop, 640x480 remc2 HUD + overlays,
//! Pause/Abandon menus, mouse/keyboard steering, in-level objective speech, and live audio.
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

mod flight_mouse;
#[cfg(test)]
mod flight_input_tests;
#[cfg(test)]
mod installed_audio_tests;
#[cfg(all(test, unix))]
mod mission_entry_tests;
#[cfg(test)]
mod mission_clock_tests;
#[cfg(test)]
mod play_report_tests;

use crate::audio::{AudioMixer, PcmClip, SpeechBank};
use crate::audio::campaign_music::CampaignMusic;
use crate::gfx::FrameBuf;
use crate::keyboard::{held, matches_binding};
use crate::joystick::JoystickFlight;
use crate::sim::PlayerPreferences;
use crate::hud::{MapHintTracker, OriginalHudAssets};
use crate::menu::FrontendAssets;
use crate::pause::{PauseResult, PauseUi};
use crate::sdl::{SC_BACKSPACE, SC_F1, SC_F2, SC_F3, SC_F4, SC_F5, SC_F6, SC_F7, SC_F8, SC_LALT, SC_LSHIFT, SC_O, SC_RALT, SC_RETURN, SC_RSHIFT, SC_SPACE};
use crate::sim::{
    GameplayAudioJournal, MinimapSnapshot, ObjectiveStageState, PackageInput,
    RenderObservation, Runtime, WorldMapSnapshot,
};

enum SpellInput {
    Assign { spell: String, tier: u8, hand: &'static str },
    Mark { spell: String, holder: u64, hand: &'static str },
    Cycle { hand: &'static str, direction: &'static str },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MissionEntry {
    New,
    Restored,
}

struct MissionEntryFailure {
    entry: MissionEntry,
    error: String,
}

/// Owned inputs for preparing mission assets away from the SDL event thread.
pub(crate) struct MissionAssetContext {
    bound_level: Option<String>,
    hud_root: PathBuf,
    menu_root: PathBuf,
    packages: Vec<PackageInput>,
}

pub(crate) struct PreparedMissionAssets {
    level_id: Option<String>,
    bank: crate::audio::campaign_bank::CampaignBank,
    hud: OriginalHudAssets,
    hud_low: OriginalHudAssets,
}

impl MissionAssetContext {
    pub(crate) fn prepare_for(
        self, level_id: Option<&str>, internal_index: Option<usize>,
    ) -> Result<Option<PreparedMissionAssets>, String> {
        if level_id == self.bound_level.as_deref() {
            return Ok(None);
        }
        let (pkg, bank) = crate::audio::campaign_bank::CampaignBank::for_level(
            &self.packages, internal_index.ok_or("mission has no installed environment")?,
        )?;
        let hud = OriginalHudAssets::load_for_package(&self.hud_root, &self.menu_root, &pkg)
            .map_err(|error| format!(
                "mission HUD at {} for {}: {error}", self.hud_root.display(), pkg.package_dir,
            ))?;
        let hud_low = hud.low_resolution_variant()?;
        Ok(Some(PreparedMissionAssets {
            level_id: level_id.map(str::to_owned),
            bank,
            hud,
            hud_low,
        }))
    }
}

pub struct GameplayState {
    pub scene_indices: Vec<u8>,
    high_scene_indices: Vec<u8>,
    native_sample: Vec<u8>,
    native_composite: Vec<u8>,
    native_logical_fb: FrameBuf,
    pub palette_rgb8: Vec<u8>,
    screen_buf: Vec<u8>,
    audio_journal: GameplayAudioJournal,
    effect_cursor: u64,
    pub speech_triggers: u32,
    sound_bank_level: Option<String>,
    mission_entry_failure: Option<MissionEntryFailure>,
    pub sounds: HashMap<u16, Arc<PcmClip>>,
    pub hud_assets: Option<OriginalHudAssets>,
    hud_assets_low: Option<OriginalHudAssets>,
    pause_assets_current: bool,
    pub pause_profile: String,
    pub pause_ui: PauseUi,
    pub last_obs: Option<RenderObservation>,
    pub last_minimap: Option<MinimapSnapshot>,
    pub last_world_map: Option<WorldMapSnapshot>,
    pub last_objective_stage: Option<ObjectiveStageState>,
    pub hint_tracker: MapHintTracker,
    ability_notice_text: Option<String>,
    ability_notice_ticks: u32,
    music: CampaignMusic,
    turn_accum_us: u64,
    mission_clock_us: u64,
    rendered_tick: Option<u64>,
    last_scene_error: Option<String>,
    last_high_scene_error: Option<String>,
    flight_mouse: flight_mouse::FlightMouse,
    joystick: Option<JoystickFlight>,
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub hovered_spell_slot: u8,
    pub hovered_spell_tier: u8,
    left_mouse: bool,
    gamepad_triggers: [bool; 2],
    right_mouse: bool,
    mouse_gesture_consumed: bool,
    spell_drag_hand: Option<u8>,
    close_spell_after_assignment: bool,
    reconcile_spell_after_pause: bool,
    stop_pending: bool,
    cast_left_pending: bool,
    cast_right_pending: bool,
    objective_pending: bool,
    recover_pending: bool,
    pending_menu_action: Option<String>,
    pending_spell: Option<SpellInput>,
    ctrl_spell_held: bool,
    active_voice_looping: HashMap<u16, (u16, bool)>,
    pub played_sfx_mask: u128,
}

impl GameplayState {
    pub fn new() -> Self {
        Self {
            scene_indices: vec![0u8; 320 * 200],
            high_scene_indices: vec![0u8; 640 * 480],
            native_sample: Vec::new(),
            native_composite: Vec::new(),
            native_logical_fb: FrameBuf::new(0, 0),
            palette_rgb8: vec![0u8; 768],
            screen_buf: vec![0u8; 640 * 480],
            audio_journal: GameplayAudioJournal::new(),
            effect_cursor: 0,
            speech_triggers: 0,
            sound_bank_level: None,
            mission_entry_failure: None,
            sounds: HashMap::new(),
            hud_assets: None,
            hud_assets_low: None,
            pause_assets_current: false,
            pause_profile: "night".into(),
            pause_ui: PauseUi::new(),
            last_obs: None,
            last_minimap: None,
            last_world_map: None,
            last_objective_stage: None,
            hint_tracker: MapHintTracker::new(),
            ability_notice_text: None,
            ability_notice_ticks: 0,
            music: CampaignMusic::default(),
            turn_accum_us: 0,
            mission_clock_us: 0,
            rendered_tick: None,
            last_scene_error: None,
            last_high_scene_error: None,
            flight_mouse: flight_mouse::FlightMouse::default(),
            joystick: None,
            mouse_x: 320,
            mouse_y: 240,
            hovered_spell_slot: 0,
            hovered_spell_tier: 0,
            left_mouse: false,
            gamepad_triggers: [false; 2],
            right_mouse: false,
            mouse_gesture_consumed: false,
            spell_drag_hand: None,
            close_spell_after_assignment: false,
            reconcile_spell_after_pause: false,
            stop_pending: false,
            cast_left_pending: false,
            cast_right_pending: false,
            objective_pending: false,
            recover_pending: false,
            pending_menu_action: None,
            pending_spell: None,
            ctrl_spell_held: false,
            active_voice_looping: HashMap::new(),
            played_sfx_mask: 0,
        }
    }

    pub fn needs_cursor(&self, rt: &Runtime) -> bool {
        self.pause_ui.is_cursor_needed(rt) || self.last_obs.as_ref().is_some_and(|o| o.spells_open)
    }

    pub fn set_joystick(&mut self, flight: Option<JoystickFlight>) {
        if self.joystick.is_some() != flight.is_some() {
            self.flight_mouse.reset();
        }
        self.joystick = flight;
    }

    pub fn set_gamepad_triggers(&mut self, enabled: bool, held: [bool; 2], pressed: [bool; 2]) -> bool {
        self.gamepad_triggers = if enabled && !self.spells_open() && !self.map_open() { held } else { [false; 2] };
        if enabled && self.spells_open() {
            for (index, hand) in ["left", "right"].into_iter().enumerate() {
                if pressed[index] {
                    if let Some(row) = self.last_obs.as_ref().and_then(|obs| obs.player_spells.iter()
                        .find(|row| row.menu_slot == self.hovered_spell_slot && row.acquired && row.holder_actor.is_some()))
                    {
                        self.pending_spell = Some(SpellInput::Assign {
                            spell: row.id.clone(), tier: self.hovered_spell_tier.min(row.unlocked_tier), hand,
                        });
                    }
                }
            }
        }
        let left = self.gamepad_triggers[0] && pressed[0];
        let right = self.gamepad_triggers[1] && pressed[1];
        self.cast_left_pending |= left;
        self.cast_right_pending |= right;
        left || right
    }

    pub fn spells_open(&self) -> bool {
        self.last_obs.as_ref().is_some_and(|o| o.spells_open)
    }

    pub fn map_open(&self) -> bool {
        self.last_obs.as_ref().is_some_and(|o| o.map_open)
    }

    pub fn request_menu_action(&mut self, action: &str) {
        self.pending_menu_action = Some(action.to_string());
    }

    pub fn request_objective(&mut self) {
        self.objective_pending = true;
    }

    pub(crate) fn mission_presentation_error(&self) -> Option<&str> {
        self.mission_entry_failure.as_ref().map(|failure| failure.error.as_str())
    }

    pub(crate) fn clear_mission_presentation_error(&mut self) {
        self.mission_entry_failure = None;
    }

    pub(crate) fn enter_committed_mission(
        &mut self, entry: MissionEntry, rt: &mut Runtime, assets: &FrontendAssets,
        mixer: &AudioMixer, speech: &mut SpeechBank,
    ) {
        let result = self.bind_active_session(entry, rt, assets, mixer, speech);
        self.finish_mission_presentation(entry, result, rt, mixer);
    }

    pub(crate) fn enter_prepared_committed_mission(
        &mut self, entry: MissionEntry, rt: &mut Runtime, assets: &FrontendAssets,
        mixer: &AudioMixer, speech: &mut SpeechBank, prepared: Option<PreparedMissionAssets>,
    ) {
        let result = self.bind_prepared_active_session(entry, rt, assets, mixer, speech, prepared);
        self.finish_mission_presentation(entry, result, rt, mixer);
    }

    pub(crate) fn retry_mission_presentation(
        &mut self, rt: &mut Runtime, assets: &FrontendAssets, mixer: &AudioMixer,
        speech: &mut SpeechBank,
    ) {
        if let Some(failure) = &self.mission_entry_failure {
            let entry = failure.entry;
            let result = self.bind_active_session(entry, rt, assets, mixer, speech);
            self.finish_mission_presentation(entry, result, rt, mixer);
        }
    }

    fn finish_mission_presentation(
        &mut self, entry: MissionEntry, result: Result<(), String>, rt: &mut Runtime,
        mixer: &AudioMixer,
    ) {
        match result {
            Ok(()) => self.clear_mission_presentation_error(),
            Err(error) => {
                rt.report_failure("presentation", &error);
                eprintln!("Cannot present mission: {error}");
                self.clear_transient_controls();
                self.mission_entry_failure = Some(MissionEntryFailure { entry, error });
                mixer.stop_all_voices();
                mixer.stop_speech();
                mixer.stop_music();
            }
        }
    }

    pub fn bind_active_session(
        &mut self,
        entry: MissionEntry,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
        speech: &mut SpeechBank,
    ) -> Result<(), String> {
        let level_id = rt.active_level_id();
        let mission = level_id.as_deref().and_then(|id| assets.mission_by_id(id));
        let context = self.mission_asset_context(rt);
        let prepared = context.prepare_for(level_id.as_deref(), mission.map(|m| m.source_internal_index))?;
        self.bind_prepared_active_session(entry, rt, assets, mixer, speech, prepared)
    }

    pub(crate) fn bind_prepared_active_session(
        &mut self,
        entry: MissionEntry,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
        speech: &mut SpeechBank,
        prepared: Option<PreparedMissionAssets>,
    ) -> Result<(), String> {
        let level_id = rt.active_level_id();
        let mission = level_id.as_deref().and_then(|id| assets.mission_by_id(id));
        if let Some(prepared) = &prepared {
            if prepared.level_id.as_deref() != level_id.as_deref() {
                return Err("prepared mission assets belong to a different level".into());
            }
        } else if self.sound_bank_level.as_deref() != level_id.as_deref() {
            return Err("prepared mission assets are missing for the restored level".into());
        }
        let restored_head = if entry == MissionEntry::Restored {
            Some(rt.read_observation().ok_or("missing restored campaign observation")?.effect_head)
        } else {
            None
        };
        rt.enter_report_session();
        self.enter_prepared_level(level_id.as_deref(), mission.map(|m| m.pause_profile.as_str()), mixer, prepared);
        if let Some(head) = restored_head {
            // The restored journal contains sounds and speech already delivered before saving.
            self.effect_cursor = head;
            self.audio_journal.cursor = head;
        }
        self.bind_resolution_assets(assets);
        self.reconcile_spell_after_pause = rt.mode() == "paused";
        self.refresh_scene(rt);
        self.refresh_observations(rt, assets, mixer, speech);
        self.music.sync(rt, mixer, false);
        Ok(())
    }

    pub fn bind_resolution_assets(&mut self, assets: &FrontendAssets) {
        if self.pause_assets_current { return; }
        self.pause_ui.bind_low_assets(self.hud_assets.as_ref(), assets.pause.profiles.get(&self.pause_profile), &assets.pause.actions);
        self.pause_assets_current = true;
    }

    pub(crate) fn mission_asset_context(&self, rt: &Runtime) -> MissionAssetContext {
        MissionAssetContext {
            bound_level: self.sound_bank_level.clone(),
            packages: rt.packages.clone(),
            hud_root: rt.hud_cache_dir.clone(),
            menu_root: rt.menu_cache_dir.clone(),
        }
    }

    pub fn reset_for_level(
        &mut self, level_id: Option<&str>, internal_index: Option<usize>, pause_profile: Option<&str>,
        rt: &Runtime, mixer: &AudioMixer,
    ) -> Result<(), String> {
        let prepared = self.mission_asset_context(rt).prepare_for(level_id, internal_index)?;
        self.enter_prepared_level(level_id, pause_profile, mixer, prepared);
        Ok(())
    }

    pub(crate) fn enter_prepared_level(
        &mut self, level_id: Option<&str>, pause_profile: Option<&str>, mixer: &AudioMixer,
        prepared: Option<PreparedMissionAssets>,
    ) {
        self.audio_journal.reset();
        self.effect_cursor = 0;
        self.speech_triggers = 0;
        self.turn_accum_us = 0;
        self.mission_clock_us = 0;
        self.rendered_tick = None;
        self.last_obs = None;
        self.last_minimap = None;
        self.last_world_map = None;
        self.last_objective_stage = None;
        self.hint_tracker.reset();
        self.ability_notice_text = None;
        self.ability_notice_ticks = 0;
        self.flight_mouse.reset();
        self.left_mouse = false;
        self.right_mouse = false;
        self.mouse_gesture_consumed = false;
        self.spell_drag_hand = None;
        self.close_spell_after_assignment = false;
        self.reconcile_spell_after_pause = false;
        self.pending_menu_action = None;
        self.pending_spell = None;
        self.ctrl_spell_held = false;
        self.active_voice_looping.clear();
        self.stop_pending = false;
        self.cast_left_pending = false;
        self.cast_right_pending = false;
        self.recover_pending = false;
        self.objective_pending = false;
        self.played_sfx_mask = 0;
        self.pause_ui.reset_for_level();
        if let Some(prof) = pause_profile {
            if self.pause_profile != prof { self.pause_assets_current = false; }
            self.pause_profile = prof.to_string();
        }
        mixer.stop_speech();
        mixer.stop_all_voices();
        let music_track = prepared.map(|prepared| {
            self.sound_bank_level = level_id.map(str::to_owned);
            self.sounds = prepared.bank.sounds;
            self.hud_assets = Some(prepared.hud);
            self.hud_assets_low = Some(prepared.hud_low);
            self.pause_assets_current = false;
            prepared.bank.music
        });
        self.music.reset(music_track, mixer);
    }

    pub fn on_mouse_motion(&mut self, x: i32, y: i32, dx: i32, dy: i32, rt: &mut Runtime, mixer: &AudioMixer) {
        self.mouse_x = x;
        self.mouse_y = y;
        if self.pause_ui.is_cursor_needed(rt) {
            self.pause_ui.on_mouse_move(x, y, rt, mixer);
            return;
        }
        let hud = if rt.source_display_state().resolution_mode == 1 { &self.hud_assets_low } else { &self.hud_assets };
        if let (Some(hud), Some(obs)) = (hud, &self.last_obs) {
            if obs.spells_open {
                if let Some((slot, tier, _)) =
                    hud.hit_test_spell_menu(x, y, obs, self.hovered_spell_slot, self.hovered_spell_tier)
                {
                    self.hovered_spell_slot = slot;
                    self.hovered_spell_tier = tier;
                }
                return;
            }
        }
        // Ctrl and the first cursor motion can arrive before the next turn
        // publishes the grid. Keep the saved steering position throughout.
        if !self.ctrl_spell_held && !self.spells_open()
            && self.pending_menu_action.as_deref() != Some("open_spell_menu")
        {
            self.flight_mouse.motion(dx, dy, rt.preferences_ref().mouse_sensitivity, rt.source_display_state().resolution_mode == 1);
        }
    }

    pub fn on_mouse_button(
        &mut self,
        button: u8,
        down: bool,
        x: i32,
        y: i32,
        keys: &HashSet<i32>,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
    ) -> PauseResult {
        self.mouse_x = x;
        self.mouse_y = y;
        if !down {
            self.pause_ui.on_mouse_up();
            if button == 1 {
                self.left_mouse = false;
            } else if button == 3 {
                self.right_mouse = false;
            }
            if self.spell_drag_hand == Some(button) {
                self.spell_drag_hand = None;
                let hud = if rt.source_display_state().resolution_mode == 1 { &self.hud_assets_low } else { &self.hud_assets };
                if let (Some(hud), Some(obs)) = (hud, &self.last_obs) {
                    if obs.spells_open {
                        let hit = hud.hit_test_spell_menu(x, y, obs, self.hovered_spell_slot, self.hovered_spell_tier)
                            .or_else(|| obs.player_spells.iter().find(|row| row.menu_slot == self.hovered_spell_slot
                                && row.acquired && row.holder_actor.is_some()
                                && row.menu_help.as_ref().is_some_and(|help| help.definition_enabled)
                                && self.hovered_spell_tier <= row.unlocked_tier)
                                .map(|row| (self.hovered_spell_slot, self.hovered_spell_tier, Some(row.id.clone()))));
                        if let Some((slot, tier, Some(id))) = hit
                        {
                            self.hovered_spell_slot = slot;
                            self.hovered_spell_tier = tier;
                            self.pending_spell = Some(SpellInput::Assign {
                                spell: id, tier, hand: if button == 1 { "left" } else { "right" },
                            });
                        }
                    }
                }
            }
            if !self.left_mouse && !self.right_mouse {
                self.mouse_gesture_consumed = false;
                if !self.ctrl_spell_held && (self.spells_open() ||
                    self.pending_menu_action.as_deref() == Some("open_spell_menu")) {
                    if self.pending_spell.is_some() {
                        self.close_spell_after_assignment = true;
                    } else {
                        self.pending_menu_action = Some("close_spell_menu".into());
                    }
                }
            }
            return PauseResult::None;
        }

        if self.pause_ui.is_cursor_needed(rt) {
            let result = self.pause_ui.handle_click(button, x, y, &self.pause_profile, rt, assets, mixer);
            self.rendered_tick = None;
            return result;
        }

        if !matches!(button, 1 | 3) { return PauseResult::None; }
        let was_both = self.left_mouse && self.right_mouse;
        if button == 1 { self.left_mouse = true; } else { self.right_mouse = true; }
        let hand = if button == 1 { "left" } else { "right" };
        let prefs = rt.preferences_ref();
        let spells_open = self.spells_open();
        let both = self.left_mouse && self.right_mouse;
        let spell_requested = held(keys, prefs, 5)
            || self.pending_menu_action.as_deref() == Some("open_spell_menu");
        let cycling = held(keys, prefs, 8) || held(keys, prefs, 9);
        if both && !was_both && !spells_open && (self.map_open() || (!spell_requested && !cycling)) {
            self.mouse_gesture_consumed = true;
            self.cast_left_pending = false;
            self.cast_right_pending = false;
            self.pending_menu_action = Some("toggle_gameplay_map".into());
            return PauseResult::None;
        }
        if self.mouse_gesture_consumed { return PauseResult::None; }
                let hud = if rt.source_display_state().resolution_mode == 1 { &self.hud_assets_low } else { &self.hud_assets };
                if let (Some(hud), Some(obs)) = (hud, &self.last_obs) {
            if obs.spells_open {
                if let Some((slot, tier, spell_id)) =
                    hud.hit_test_spell_menu(x, y, obs, self.hovered_spell_slot, self.hovered_spell_tier)
                {
                    self.hovered_spell_slot = slot;
                    self.hovered_spell_tier = tier;
                    if held(keys, prefs, 7) {
                        if let Some(row) = obs.player_spells.iter().find(|s| s.menu_slot == slot && s.acquired && s.menu_artwork.is_some())
                            && let Some(holder) = row.holder_actor {
                            let unmark = (button == 1 && row.marked_hand == 1) || (button == 3 && row.marked_hand == 2);
                            self.pending_spell = Some(SpellInput::Mark {
                                spell: row.id.clone(), holder, hand: if unmark { "none" } else { hand },
                            });
                        }
                    } else if spell_id.is_some() && self.spell_drag_hand.is_none() {
                        self.spell_drag_hand = Some(button);
                        if let Some(clip) = &assets.click_clip {
                            mixer.play_voice(999_001, clip.clone(), 127, 0.5, 1.0, false, false, None);
                        }
                    }
                } else if !self.ctrl_spell_held {
                    self.pending_menu_action = Some("close_spell_menu".into());
                }
                return PauseResult::None;
            }
        }

        if spells_open || spell_requested { return PauseResult::None; }

        if held(keys, prefs, 9) || held(keys, prefs, 8) {
            let direction = if held(keys, prefs, 9) { "previous" } else { "next" };
            self.pending_spell = Some(SpellInput::Cycle { hand, direction });
            self.mouse_gesture_consumed = true;
            return PauseResult::None;
        }
        if button == 1 {
            self.cast_left_pending = true;
        } else if button == 3 {
            self.cast_right_pending = true;
        }
        PauseResult::None
    }

    pub fn on_key_down(&mut self, scancode: i32, keys: &HashSet<i32>, rt: &mut Runtime, speech_available: bool) -> PauseResult {
        if rt.abandon_confirmation_open() {
            if scancode == SC_RETURN {
                return PauseResult::AbandonChoice(true);
            }
            return PauseResult::None;
        }
        if rt.mode() != "playing" {
            return PauseResult::None;
        }
        if (SC_F1..=SC_F8).contains(&scancode) {
            let alt = keys.contains(&SC_LALT) || keys.contains(&SC_RALT);
            let shift = keys.contains(&SC_LSHIFT) || keys.contains(&SC_RSHIFT);
            if !alt && !self.spells_open() {
                let result = match (shift, scancode) {
                    (true, SC_F1) => rt.source_graphics_toggle("reflections"),
                    (true, SC_F2) => rt.source_graphics_toggle("sky"),
                    (true, SC_F3) => rt.source_graphics_toggle("shadows"),
                    (true, SC_F4) => rt.source_graphics_toggle("dynamic_lighting"),
                    (true, SC_F5) => rt.toggle_icons_map(),
                    (true, SC_F6) => rt.toggle_panel_transparency(),
                    (true, SC_F7) => rt.toggle_flat_shading(),
                    (false, SC_F1) => rt.source_help_mode_toggle(),
                    (false, SC_F2) => rt.source_flight_assistance_toggle(),
                    (false, SC_F3) => rt.source_speed(false),
                    (false, SC_F4) => rt.source_audio_toggle("speech", speech_available),
                    (false, SC_F5) => rt.source_audio_toggle("sound", true),
                    (false, SC_F6) => rt.source_audio_toggle("music", true),
                    (false, SC_F7) => rt.cycle_brightness(),
                    (false, SC_F8) => rt.toggle_player_names(),
                    _ => return PauseResult::None,
                };
                if let Err(err) = result { eprintln!("Flight setting: {err}"); }
            }
            return PauseResult::None;
        }
        use crate::joystick::{CYCLE_LEFT, CYCLE_RIGHT, MARK, RECOVER};
        use crate::sdl::{SC_UP, SC_DOWN, SC_LEFT, SC_RIGHT};
        if self.spells_open() {
            match scancode {
                SC_LEFT => self.hovered_spell_slot = (self.hovered_spell_slot / 13) * 13 + (self.hovered_spell_slot + 12) % 13,
                SC_RIGHT => self.hovered_spell_slot = (self.hovered_spell_slot / 13) * 13 + (self.hovered_spell_slot + 1) % 13,
                SC_UP | SC_DOWN => self.hovered_spell_slot = (self.hovered_spell_slot + 13) % 26,
                MARK => {
                    if let Some(row) = self.last_obs.as_ref().and_then(|obs| obs.player_spells.iter()
                        .find(|row| row.menu_slot == self.hovered_spell_slot && row.acquired))
                        && let Some(holder) = row.holder_actor
                    {
                        self.pending_spell = Some(SpellInput::Mark { spell: row.id.clone(), holder,
                            hand: if row.marked_hand != 0 { "none" } else { "left" } });
                    }
                }
                _ => {}
            }
        }
        if matches!(scancode, CYCLE_LEFT | CYCLE_RIGHT) {
            self.pending_spell = Some(SpellInput::Cycle {
                hand: if scancode == CYCLE_LEFT { "left" } else { "right" },
                direction: "next",
            });
            return PauseResult::None;
        }
        if scancode == RECOVER {
            self.recover_pending = true;
            return PauseResult::None;
        }
        let prefs = rt.preferences_ref();
        if matches_binding(prefs, 4, scancode) {
            self.pending_menu_action = Some("toggle_gameplay_map".into());
        } else if matches_binding(prefs, 5, scancode) {
            self.ctrl_spell_held = true;
            if !self.spells_open() { self.pending_menu_action = Some("open_spell_menu".into()); }
        } else if self.map_open() && (matches_binding(prefs, 6, scancode) || matches_binding(prefs, 9, scancode)) {
            self.pending_menu_action = Some("show_player_information".into());
        } else {
            match scancode {
                SC_O => self.objective_pending = true,
                SC_SPACE if !prefs.keys.contains(&sim_core::game_runtime::preferences::InputKey::Space) => self.recover_pending = true,
                SC_BACKSPACE => self.stop_pending = true,
                _ => {}
            }
        }
        PauseResult::None
    }

    pub(crate) fn clear_transient_controls(&mut self) {
        self.gamepad_triggers = [false; 2];
        self.left_mouse = false;
        self.right_mouse = false;
        self.mouse_gesture_consumed = false;
        self.spell_drag_hand = None;
        self.close_spell_after_assignment = false;
        self.cast_left_pending = false;
        self.cast_right_pending = false;
        self.pending_spell = None;
        self.pending_menu_action = None;
        self.flight_mouse.reset();
        self.pause_ui.on_mouse_up();
    }

    pub fn on_focus_lost(&mut self) {
        let spells_open = self.spells_open();
        self.clear_transient_controls();
        self.ctrl_spell_held = false;
        if spells_open { self.pending_menu_action = Some("close_spell_menu".into()); }
    }

    pub fn on_resolution_changed(&mut self, low: bool) {
        self.clear_transient_controls();
        self.mouse_x = 320;
        self.mouse_y = if low { 200 } else { 240 };
        self.pause_ui.mouse_x = self.mouse_x;
        self.pause_ui.mouse_y = self.mouse_y;
        self.rendered_tick = None;
        self.turn_accum_us = 0;
    }

    pub fn on_key_up(&mut self, scancode: i32, keys: &HashSet<i32>, prefs: &PlayerPreferences) {
        if self.map_open() && (matches_binding(prefs, 6, scancode) || matches_binding(prefs, 9, scancode))
            && !held(keys, prefs, 6) && !held(keys, prefs, 9) {
            self.pending_menu_action = Some("hide_player_information".into());
        }
        if matches_binding(prefs, 5, scancode) && !held(keys, prefs, 5) && self.ctrl_spell_held {
            self.ctrl_spell_held = false;
            if !self.left_mouse && !self.right_mouse && (self.spells_open()
                || self.pending_menu_action.as_deref() == Some("open_spell_menu")
            ) {
                if self.pending_spell.is_some() {
                    self.close_spell_after_assignment = true;
                } else {
                    self.pending_menu_action = Some("close_spell_menu".into());
                }
            }
        }
    }

    pub fn handle_escape(&mut self, rt: &mut Runtime) -> PauseResult {
        if rt.abandon_confirmation_open() {
            // sub_18B30 admits source key 1 (Escape) as action 29 here.
            return PauseResult::AbandonChoice(true);
        }
        if rt.mode() == "paused" {
            if self.pause_ui.dismiss_submenu() {
                return PauseResult::None;
            }
            let _ = rt.toggle_pause();
            return PauseResult::Resume;
        }
        self.request_menu_action(if self.spells_open() {
            "close_spell_menu"
        } else {
            "open_abandon_confirmation"
        });
        PauseResult::None
    }

    pub fn handle_pause_key(&mut self, rt: &mut Runtime) {
        if rt.abandon_confirmation_open() {
            return;
        }
        self.pause_ui.dismiss_submenu();
        let entering_pause = rt.mode() == "playing";
        if rt.toggle_pause().is_ok() && entering_pause {
            self.clear_transient_controls();
            self.reconcile_spell_after_pause = true;
        }
    }

    fn refresh_observations(
        &mut self,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
        speech: &mut SpeechBank,
    ) {
        self.last_obs = rt.read_observation();
        if self.last_obs.as_ref().is_some_and(|o| o.return_to_title_requested) {
            if let Err(error) = rt.return_to_title() {
                rt.report_failure("transition", &error);
            }
            return;
        }
        rt.read_minimap_into(&mut self.last_minimap);
        let show_help = rt.preferences_ref().show_help;
        let objective_stages = if show_help {
            self.last_obs.as_ref().map(|obs| rt.read_objective_stages(obs.objective_total_count)).unwrap_or_default()
        } else {
            rt.read_objective_stage_at(0).into_iter().collect()
        };
        self.last_objective_stage = objective_stages.iter().find(|stage| stage.stage_slot == 0).copied();
        if self.last_obs.as_ref().is_some_and(|o| o.map_open) {
            rt.read_world_map_into(&mut self.last_world_map);
        } else {
            self.last_world_map = None;
        }

        if let Some(obs) = self.last_obs.clone() {
            // Drain canonical engine effects: 0x104 objective speech + 0x101 ability improved
            let effects = rt.poll_campaign_effects(&mut self.effect_cursor, &obs);
            let prefs = rt.preferences_ref();
            let sound_and_speech = prefs.sound_enabled && prefs.speech_enabled;
            for eff in &effects {
                if eff.kind == 0x104 {
                    let track = (eff.code >> 8) & 0xFF;
                    let duck = (eff.code & 2) != 0;
                    let start_ms = eff.value_0.max(0) as u32;
                    let length_ms = eff.value_1.max(0) as u32;
                    if track > 0 && length_ms > 0 {
                        self.speech_triggers += 1;
                        if sound_and_speech {
                            speech.play(mixer, track, start_ms, length_ms, duck);
                        }
                    }
                } else if eff.kind == 0x101 && eff.code == 5 {
                    let fam = eff.value_1;
                    if (0..26).contains(&fam) {
                        let fmt = assets.text(159);
                        let name = assets.text(160 + fam as usize);
                        if !fmt.is_empty() && !name.is_empty() {
                            let msg: String = fmt.replace("%s", name).chars().take(48).collect();
                            self.ability_notice_text = Some(msg);
                            self.ability_notice_ticks = 200;
                        }
                    }
                }
            }

            if let Some(hud_assets) = &self.hud_assets {
                let suppressed = obs.objective_textbox_ticks > 0
                    || obs.spells_open
                    || obs.player_information_open
                    || obs.exit_sequence_active
                    || rt.abandon_confirmation_open();
                self.hint_tracker.advance(
                    hud_assets,
                    &obs,
                    self.last_minimap.as_ref(),
                    self.last_world_map.as_ref(),
                    &objective_stages,
                    &effects,
                    show_help,
                    rt.mode() == "paused",
                    suppressed,
                );
            }
            if self.ability_notice_ticks > 0 {
                self.ability_notice_ticks -= 1;
                if self.ability_notice_ticks == 0 {
                    self.ability_notice_text = None;
                }
            }
        }
    }

    const TURN_US: u64 = 33_333;

    fn turn_centiseconds(&mut self) -> u32 {
        self.mission_clock_us = self.mission_clock_us.saturating_add(Self::TURN_US);
        let centiseconds = self.mission_clock_us / 10_000;
        self.mission_clock_us %= 10_000;
        u32::try_from(centiseconds).unwrap_or(u32::MAX)
    }

    pub fn tick(
        &mut self,
        elapsed_us: u64,
        keys: &HashSet<i32>,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
        speech: &mut SpeechBank,
    ) {
        if rt.transition_needs_retry() || self.mission_entry_failure.is_some() {
            return;
        }

        self.pause_ui.tick_flash();
        self.pause_ui.speech_available = speech.is_available();
        mixer.tick_speech_ducking((elapsed_us / 1000) as u32);

        if let Some((sg, _)) = rt.session_counters() {
            for (voice_idx, seq) in mixer.drain_completed() {
                if self.audio_journal.voices.get(&voice_idx) == Some(&seq) {
                    self.audio_journal.voices.remove(&voice_idx);
                    self.active_voice_looping.remove(&voice_idx);
                    rt.complete_audio_voice(sg, voice_idx, seq);
                }
            }
        } else {
            let _ = mixer.drain_completed();
        }

        if !matches!(rt.mode(), "playing" | "paused") {
            return;
        }
        // The source mission clock includes time spent waiting for the next
        // frame. Bound physics catch-up without dropping that time from Results.
        let physics_us = elapsed_us.min(100_000);
        self.mission_clock_us = self.mission_clock_us.saturating_add(elapsed_us - physics_us);
        self.turn_accum_us = self.turn_accum_us.saturating_add(physics_us);
        if rt.mode() == "paused" {
            self.music.sync(rt, mixer, self.pause_ui.volume_mode == 2);
            while self.turn_accum_us >= Self::TURN_US {
                self.turn_accum_us -= Self::TURN_US;
                let centiseconds = self.turn_centiseconds();
                let show_objective = keys.contains(&SC_O) || std::mem::take(&mut self.objective_pending);
                if let Err(error) = rt.paused_frame(centiseconds, show_objective) { rt.report_failure("paused_frame", &error); break; }
                self.rendered_tick = None;
                self.refresh_observations(rt, assets, mixer, speech);
                self.sync_audio_events(rt, mixer);
            }
            return;
        }
        if self.reconcile_spell_after_pause {
            self.reconcile_spell_after_pause = false;
            self.ctrl_spell_held = held(keys, rt.preferences_ref(), 5);
            if self.spells_open() && !self.ctrl_spell_held {
                self.pending_menu_action = Some("close_spell_menu".into());
            } else if !self.spells_open() && self.ctrl_spell_held {
                self.pending_menu_action = Some("open_spell_menu".into());
            }
        }

        if self.refresh_scene(rt) {
            self.refresh_observations(rt, assets, mixer, speech);
        }

        let mut stepped = false;
        while self.turn_accum_us >= Self::TURN_US {
            self.turn_accum_us -= Self::TURN_US;
            let in_spell_menu = self.spells_open();
            let prefs = rt.preferences_ref();
            let suppress_cast = in_spell_menu || self.mouse_gesture_consumed
                || held(keys, prefs, 5) || held(keys, prefs, 8) || held(keys, prefs, 9)
                || (self.map_open() && held(keys, prefs, 6))
                || self.pending_menu_action.as_deref() == Some("open_spell_menu");
            let accel = !in_spell_menu && (held(keys, prefs, 0) || self.joystick.is_some_and(|input| input.throttle > 0));
            let decel = !in_spell_menu && (held(keys, prefs, 1) || self.joystick.is_some_and(|input| input.throttle < 0));
            let longitudinal = if accel && !decel {
                "accelerate"
            } else if decel && !accel {
                "decelerate"
            } else {
                "coast"
            };
            let neg = !in_spell_menu && (held(keys, prefs, 2) || self.joystick.is_some_and(|input| input.strafe < 0));
            let pos = !in_spell_menu && (held(keys, prefs, 3) || self.joystick.is_some_and(|input| input.strafe > 0));
            let lateral = if neg && !pos {
                "negative"
            } else if pos && !neg {
                "positive"
            } else {
                "neutral"
            };
            let low = rt.source_display_state().resolution_mode == 1;
            let ((roll_axis, pitch_axis), steering_observation) = if let Some(input) = self.joystick {
                ((input.roll, input.pitch), [f32::from(input.roll).to_bits(), f32::from(input.pitch).to_bits()])
            } else {
                (self.flight_mouse.axes(prefs.invert_mouse, low), self.flight_mouse.observation(prefs.invert_mouse, low))
            };

            let left_pulse = std::mem::take(&mut self.cast_left_pending);
            let right_pulse = std::mem::take(&mut self.cast_right_pending);
            let mut cmd = json!({
                "longitudinal": longitudinal,
                "lateral": lateral,
                "roll_axis": roll_axis,
                "pitch_axis": pitch_axis,
                "steering_observation": steering_observation,
                "full_stop": std::mem::take(&mut self.stop_pending),
                "cast_left": !suppress_cast && left_pulse,
                "cast_right": !suppress_cast && right_pulse,
                "cast_left_held": !suppress_cast && (self.left_mouse || self.gamepad_triggers[0]),
                "cast_right_held": !suppress_cast && (self.right_mouse || self.gamepad_triggers[1]),
                "show_objective": keys.contains(&SC_O) || std::mem::take(&mut self.objective_pending),
                "recover_player": std::mem::take(&mut self.recover_pending),
            });
            if let Some(menu_act) = self.pending_menu_action.take() {
                cmd["abandon_action"] = json!(menu_act);
            }
            match self.pending_spell.take() {
                Some(SpellInput::Assign { spell, tier, hand }) => {
                    cmd["assign_spell"] = json!({ "spell_id": spell, "tier": tier, "hand": hand });
                }
                Some(SpellInput::Mark { spell, holder, hand }) => {
                    cmd["mark_spell"] = json!({ "spell_id": spell, "holder_actor": holder.to_string(), "hand": hand });
                }
                Some(SpellInput::Cycle { hand, direction }) => {
                    cmd["cycle_marked_spell"] = json!({ "hand": hand, "direction": direction });
                }
                None => {}
            }

            if rt.abandon_confirmation_open() {
                // The menu owns the flight controls until the source admits a choice.
                cmd = match cmd.get("abandon_action").and_then(|v| v.as_str()) {
                    Some(action @ ("confirm_abandon" | "cancel_abandon_confirmation")) => {
                        json!({"abandon_action": action})
                    }
                    _ => json!({}),
                };
            }
            cmd["elapsed_centiseconds"] = json!(self.turn_centiseconds());
            let generation = rt.session_counters().map(|(generation, _)| generation);
            let assistance_before = rt.flight_assistance_sequence();
            let full_stop = cmd["full_stop"].as_bool() == Some(true)
                && cmd["recover_player"].as_bool() != Some(true)
                && !self.last_obs.as_ref().is_some_and(|obs| obs.exit_sequence_active);
            if let Err(error) = rt.step_session(&cmd) {
                let rejected_choice = (error.contains("not acquired") || error.contains("not been acquired")) && ["select_spell", "assign_spell", "mark_spell"]
                    .into_iter().any(|field| cmd.get(field).is_some());
                if !rejected_choice {
                    rt.report_failure("step", &error);
                    break;
                }
                for field in ["select_spell", "assign_spell", "mark_spell"] {
                    cmd.as_object_mut().unwrap().remove(field);
                }
                if let Err(error) = rt.step_session(&cmd) {
                    rt.report_failure("step", &error);
                    break;
                }
            }
            if full_stop || rt.flight_assistance_sequence() != assistance_before {
                self.flight_mouse.reset();
            }
            // Exit actions turn and move the camera while the flight tick can stay fixed.
            self.rendered_tick = None;
            if self.close_spell_after_assignment {
                self.close_spell_after_assignment = false;
                self.pending_menu_action = Some("close_spell_menu".into());
            }
            stepped = true;
            if rt.mode() != "playing" {
                break;
            }
            if rt.session_counters().map(|(generation, _)| generation) != generation {
                // Both a mission retry and a portal can commit a new session here.
                self.enter_committed_mission(MissionEntry::New, rt, assets, mixer, speech);
                break;
            }
            self.refresh_scene(rt);
            self.refresh_observations(rt, assets, mixer, speech);
            if rt.mode() != "playing" {
                break;
            }
            self.music.step(rt, mixer);
            self.sync_audio_events(rt, mixer);
        }
        if !stepped {
            self.music.sync(rt, mixer, false);
            self.sync_audio_events(rt, mixer);
        }
    }

    fn loop_target_units(sound_id: u16) -> i32 {
        match sound_id {
            1 | 2 => 70,
            5 => 120,
            31 => 85,
            _ => 127,
        }
    }

    fn sync_audio_events(&mut self, rt: &mut Runtime, mixer: &AudioMixer) {
        let Some(obs) = self.last_obs.clone() else {
            return;
        };
        let cmds = rt.poll_gameplay_audio(&mut self.audio_journal, &obs, &self.sounds);
        for cmd in cmds {
            let vkey = 100_000 + i64::from(cmd.voice_index);
            let looping = cmd.loop_count < 0;
            let pan = crate::audio::Pan::SourceSample(if looping || cmd.play_type == 4 {
                64
            } else {
                (u32::from(cmd.pan_q16) * 127 / 65_535) as u8
            });
            let units = if looping {
                Self::loop_target_units(cmd.sound_id)
            } else {
                i32::from(cmd.volume_q15 >> 8).min(127)
            };
            match cmd.action {
                1 | 2 => {
                    if let Some(clip) = self.audio_journal.sample(&cmd, &self.sounds) {
                        let rate = if cmd.playback_rate_hz > 0 {
                            f64::from(cmd.playback_rate_hz) / 22_050.0
                        } else {
                            1.0
                        };
                        self.active_voice_looping
                            .insert(cmd.voice_index, (cmd.sound_id, looping));
                        if cmd.sound_id < 128 {
                            self.played_sfx_mask |= 1u128 << cmd.sound_id;
                        }
                        mixer.play_voice(
                            vkey,
                            clip.clone(),
                            if looping { 0 } else { units },
                            pan,
                            rate,
                            looping,
                            false,
                            Some((cmd.voice_index, cmd.event_sequence)),
                        );
                        if looping { mixer.fade_gameplay_voice(vkey, units, 60); }
                    }
                }
                7 => {
                    // Matches `original-audio.ts`: action 7 refreshes active looping ambience target gain.
                    if let Some(&(sid, is_loop)) = self.active_voice_looping.get(&cmd.voice_index) {
                        if sid == cmd.sound_id && is_loop {
                            mixer.fade_gameplay_voice(vkey, Self::loop_target_units(cmd.sound_id), 60);
                        }
                    }
                }
                8 => {
                    if let Some(&(sid, is_loop)) = self.active_voice_looping.get(&cmd.voice_index) {
                        if sid != cmd.sound_id { continue; }
                        if !is_loop && cmd.play_type == 4 && cmd.volume_q15 == 512 {
                            self.active_voice_looping.remove(&cmd.voice_index);
                            mixer.stop_voice(vkey);
                        } else {
                            // Finite samples keep their natural tail. A muted ambient loop
                            // retains its native voice and sample cursor until the next rise.
                            mixer.fade_gameplay_voice(vkey, 0, if is_loop { 60 } else { 120 });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn refresh_scene(&mut self, rt: &mut Runtime) -> bool {
        let Some((_, tick)) = rt.session_counters() else { return false };
        if self.rendered_tick == Some(tick) { return false; }
        match rt.render_indexed_scene(&mut self.scene_indices, &mut self.palette_rgb8) {
            Ok(()) => {
                self.rendered_tick = Some(tick);
                self.last_scene_error = None;
                true
            }
            Err(error) => {
                if self.last_scene_error.as_ref() != Some(&error) {
                    rt.report_failure("presentation", &error);
                    eprintln!("Campaign world frame: {error}");
                    self.last_scene_error = Some(error);
                }
                false
            }
        }
    }

    pub fn render(&mut self, rt: &mut Runtime, assets: &FrontendAssets, fb: &mut FrameBuf) {
        self.render_inner(rt, assets, fb, false, |_| {});
    }

    /// Draw additional logical-coordinate UI before the native samples are composed.
    pub fn render_with_overlay(
        &mut self,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        overlay: impl FnMut(&mut FrameBuf),
    ) {
        self.render_inner(rt, assets, fb, true, overlay);
    }

    fn render_inner(
        &mut self,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        has_overlay: bool,
        mut overlay: impl FnMut(&mut FrameBuf),
    ) {
        let display = rt.source_display_state();
        if let Some(observation) = &mut self.last_obs {
            observation.panels_opaque = display.panels_opaque;
        }
        self.refresh_scene(rt);

        let hud_snap = rt.hud_state();
        // VGA=1 is the original 320×200 mode even when native presentation is enabled.
        let native = rt.native_1080() && display.resolution_mode != 1;
        if native {
            self.high_scene_indices.resize(1440 * 1080, 0);
            self.native_sample.resize(640 * 480, 0);
        }
        let source_high = display.resolution_mode == 2;
        let mut high = native || source_high || (rt.hd_art_enabled() && display.resolution_mode != 1);
        if high {
            let map_viewport = self.map_open();
            let count = if native { 1440 * 1080 } else { 640 * 480 };
            if let Err(error) = rt.render_high_scene(&mut self.high_scene_indices[..count], &mut self.palette_rgb8, map_viewport) {
                if self.last_high_scene_error.as_ref() != Some(&error) {
                    rt.report_failure("presentation", &error);
                    self.last_high_scene_error = Some(error);
                }
                if native {
                    // Do not silently present the 640×480 renderer as native.
                    fb.resize(1440, 1080);
                    fb.clear(0xff00_0000);
                    return;
                }
                high = false;
            } else {
                self.last_high_scene_error = None;
            }
        }
        let hud = if display.resolution_mode == 1 { &self.hud_assets_low } else { &self.hud_assets };
        if native { fb.resize(1440, 1080); }
        // Flight HUD operations are applied once to each covered native sample.
        // Dialogs and menus retain the full logical compositor below.
        let direct_flight = native && !has_overlay && rt.mode() == "playing"
            && !rt.abandon_confirmation_open() && hud.is_some()
            && self.last_obs.as_ref().is_some_and(|o| {
                !o.map_open && !o.spells_open && !o.player_information_open
            });
        if direct_flight {
            self.native_composite.resize(1440 * 1080, 0);
            self.native_composite.copy_from_slice(&self.high_scene_indices[..1440 * 1080]);
            hud.as_ref().unwrap().compose_into(
                &self.scene_indices, Some(&self.native_sample), &self.palette_rgb8,
                hud_snap.as_ref(), self.last_obs.as_ref(), self.last_minimap.as_ref(),
                self.last_world_map.as_ref(), self.last_objective_stage.as_ref(),
                self.ability_notice_text.as_deref(), self.hint_tracker.visible.as_ref(),
                false, display.top_bar, self.hovered_spell_slot, self.hovered_spell_tier,
                assets, &mut self.screen_buf, &mut self.native_logical_fb, 480,
                Some(&mut self.native_composite),
            );
            let mut lut = [0u32; 256];
            for (i, color) in lut.iter_mut().enumerate() {
                let p = i * 3;
                *color = crate::gfx::pack_rgba(self.palette_rgb8[p], self.palette_rgb8[p + 1], self.palette_rgb8[p + 2], 255);
            }
            for (dst, &idx) in fb.pixels.iter_mut().zip(&self.native_composite) {
                *dst = lut[idx as usize];
            }
            return;
        }
        // Non-flight overlays retain the exact logical compositor for each
        // native sample, including its RGBA operations.
        let rows = 480;
        let draw_cursor = self.spells_open() && !self.pause_ui.is_cursor_needed(rt);
        let passes = if native { 9 } else { 1 };
        for pass in 0..passes {
            if native {
                let dx = pass % 3;
                let dy = pass / 3;
                for y in 0..rows {
                    let sy = native_start(y) + dy;
                    let sy = if sy < native_start(y + 1) { sy } else { native_start(y) };
                    for x in 0..640 {
                        let sx = native_start(x) + dx;
                        let sx = if sx < native_start(x + 1) { sx } else { native_start(x) };
                        self.native_sample[y * 640 + x] = self.high_scene_indices[sy * 1440 + sx];
                    }
                }
            }
            let logical_fb = if native { &mut self.native_logical_fb } else { &mut *fb };
            let high_pixels = if native {
                Some(self.native_sample.as_slice())
            } else if high {
                Some(&self.high_scene_indices[..640 * 480])
            } else {
                None
            };
            if let Some(hud_assets) = hud {
                hud_assets.compose_into(
                    &self.scene_indices, high_pixels, &self.palette_rgb8,
                    hud_snap.as_ref(), self.last_obs.as_ref(), self.last_minimap.as_ref(),
                    self.last_world_map.as_ref(), self.last_objective_stage.as_ref(),
                    self.ability_notice_text.as_deref(), self.hint_tracker.visible.as_ref(),
                    rt.mode() == "paused", display.top_bar, self.hovered_spell_slot,
                    self.hovered_spell_tier, assets, &mut self.screen_buf, logical_fb, rows,
                    None,
                );
            } else {
                logical_fb.resize(640, 480);
                if let Some(pixels) = high_pixels {
                    logical_fb.blit_indexed_rgb8(pixels, &self.palette_rgb8, 640, 480);
                } else {
                    for y in 0..480 {
                        let sy = (y * 200) / 480;
                        for x in 0..640 {
                            let pal = usize::from(self.scene_indices[sy * 320 + (x >> 1)]) * 3;
                            logical_fb.pixels[y * 640 + x] = crate::gfx::pack_rgba(
                                self.palette_rgb8[pal], self.palette_rgb8[pal + 1],
                                self.palette_rgb8[pal + 2], 255,
                            );
                        }
                    }
                }
            }
            if draw_cursor {
                logical_fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
            }
            self.pause_ui.render(&self.pause_profile, rt, assets, logical_fb);
            overlay(logical_fb);
            if native {
                let dx = pass % 3;
                let dy = pass / 3;
                for y in 0..rows {
                    let py = native_start(y) + dy;
                    if py >= native_start(y + 1) { continue; }
                    for x in 0..640 {
                        let px = native_start(x) + dx;
                        if px < native_start(x + 1) {
                            fb.pixels[py * 1440 + px] = self.native_logical_fb.pixels[y * 640 + x];
                        }
                    }
                }
            }
        }
    }
}

// First physical coordinate that maps to a logical 640×480 coordinate.
#[inline]
fn native_start(logical: usize) -> usize {
    (logical * 9 + 3) / 4
}
