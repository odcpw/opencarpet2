#![allow(dead_code)]
//! Faithful `remc2` Pause Menu (`DrawPauseMenu_2FD90`), Volume Slider (`DrawVolumeSettings_303D0`),
//! In-Game Options (`DrawInGameOptionsMenu_30050`), and Abandon/Save/Load Confirmation (`DrawOkCancelMenu_30A60`).
use crate::menu::slot_dialog::SlotAction;
use crate::audio::AudioMixer;
use crate::gfx::{FrameBuf, pack_rgba};
use crate::menu::{FrontendAssets, PauseProfileAssets};
use crate::sim::Runtime;

const ON_TEXT: [usize; 17] = [400, 390, 392, 469, 398, 7, 382, 13, 359, 363, 357, 395, 365, 441, 442, 468, 402];
const OFF_TEXT: [usize; 17] = [401, 391, 393, 470, 399, 7, 381, 14, 360, 364, 358, 396, 366, 440, 443, 468, 403];

#[derive(Clone, Copy, Eq, PartialEq)]
enum PauseAction { Save, Load, Sound, Music, Settings }
impl PauseAction {
    const ALL: [Self; 5] = [Self::Save, Self::Load, Self::Sound, Self::Music, Self::Settings];
    fn name(self) -> &'static str { match self { Self::Save => "save_game", Self::Load => "load_game", Self::Sound => "sound", Self::Music => "music", Self::Settings => "settings" } }
    fn selector(self, assets: &FrontendAssets) -> Option<usize> {
        assets.pause.actions.get(self.name()).copied()
    }
    fn bitmap<'a>(self, assets: &FrontendAssets, profile: &'a PauseProfileAssets) -> Option<&'a crate::gfx::RgbaSprite> {
        self.selector(assets).and_then(|selector| profile.bitmaps.get(&selector))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PauseResult {
    None,
    Resume,
    ResolutionChanged,
    AbandonChoice(bool),
    Slots(SlotAction),
}

pub struct PauseUi {
    pub options_open: bool,
    pub volume_mode: u8, // 0=none, 1=sound, 2=music
    pub has_saves: bool,
    pub speech_available: bool,
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub dragging_volume: bool,
    flash_ticks: u32,
    low_profile: Option<PauseProfileAssets>,
    low_action_profile: Option<PauseProfileAssets>,
    low_font: Option<crate::gfx::BitmapFont>,
    low_settings_selector: Option<usize>,
}

impl PauseUi {
    pub fn new() -> Self {
        Self {
            options_open: false,
            volume_mode: 0,
            has_saves: false,
            speech_available: false,
            mouse_x: 320,
            mouse_y: 240,
            dragging_volume: false,
            flash_ticks: 0,
            low_profile: None,
            low_action_profile: None,
            low_font: None,
            low_settings_selector: None,
        }
    }

    pub fn bind_low_assets(&mut self, hud: Option<&crate::hud::OriginalHudAssets>, profile: Option<&PauseProfileAssets>, actions: &std::collections::HashMap<String, usize>) {
        let low = hud.zip(profile).and_then(|(hud, profile)| hud.low_pause_assets(profile).ok());
        self.low_settings_selector = actions.get("settings").copied();
        match low {
            Some((profile, font)) => {
                self.low_action_profile = Some(crate::menu::compat::low_pause_action_profile(&profile, actions));
                self.low_profile = Some(profile);
                self.low_font = Some(font);
            }
            None => { self.low_profile = None; self.low_action_profile = None; self.low_font = None; }
        }
    }

    pub fn reset_for_level(&mut self) {
        self.options_open = false;
        self.volume_mode = 0;
        self.dragging_volume = false;
    }

    pub fn is_cursor_needed(&self, rt: &Runtime) -> bool {
        rt.mode() == "paused" || rt.abandon_confirmation_open()
    }

    pub fn tick_flash(&mut self) {
        self.flash_ticks = self.flash_ticks.wrapping_add(1);
    }

    pub fn dismiss_submenu(&mut self) -> bool {
        if self.options_open || self.volume_mode != 0 {
            self.options_open = false;
            self.volume_mode = 0;
            self.dragging_volume = false;
            return true;
        }
        false
    }

    fn icon_rect(action: PauseAction, show_w: i32, show_h: i32) -> (i32, i32, i32, i32) {
        let width = show_w + 2;
        let x = ((640 - width) / 2) & !1;
        let y = (((400 - 4 * show_h) / 2) - 60) & !1;
        match action {
            PauseAction::Save => (x, y, width, show_h),
            PauseAction::Load => (x, y + show_h, width, show_h),
            PauseAction::Sound => (x, y + 2 * show_h, width / 2, show_h),
            PauseAction::Music => (x + width / 2, y + 2 * show_h, width / 2, show_h),
            PauseAction::Settings => (x, y + 3 * show_h, width, show_h),
        }
    }

    pub fn gamepad_targets(&self, profile_id: &str, rt: &Runtime, assets: &FrontendAssets) -> Vec<(i32, i32)> {
        if rt.abandon_confirmation_open() { return vec![(295, 120), (345, 120)]; }
        let Some(profile) = assets.pause.profiles.get(profile_id) else { return Vec::new() };
        if self.options_open {
            let (x, width) = self.options_box_geom(assets);
            return (0..17).filter(|index| self.option_supported(*index, rt))
                .map(|index| (x + width / 2, 76 + index as i32 * 18)).collect();
        }
        let layout = if rt.source_display_state().resolution_mode == 1 { self.low_action_profile.as_ref().unwrap_or(profile) } else { profile };
        let (width, height) = PauseAction::Settings.bitmap(assets, layout).map_or((102, 32), |bitmap| (bitmap.width as i32, bitmap.height as i32));
        PauseAction::ALL.into_iter().filter(|action| action.bitmap(assets, layout).is_some() && self.icon_enabled(*action, rt.preferences_ref()))
            .map(|action| {
                let (x, y, width, height) = Self::icon_rect(action, width, height);
                (x + width / 2, y + height / 2)
            }).collect()
    }

    fn hit(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
        x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3
    }

    pub fn on_mouse_move(&mut self, x: i32, y: i32, rt: &mut Runtime, mixer: &AudioMixer) {
        self.mouse_x = x;
        self.mouse_y = y;
        if self.dragging_volume && self.volume_mode != 0 {
            self.apply_volume_from_x(x, rt, mixer);
        }
    }

    pub fn on_mouse_up(&mut self) {
        if self.dragging_volume && self.volume_mode == 2 {
            self.volume_mode = 0;
        }
        self.dragging_volume = false;
    }

    fn apply_and_sync_prefs(prefs: &crate::sim::PlayerPreferences, rt: &mut Runtime, mixer: &AudioMixer) {
        if rt.apply_preferences(prefs).is_ok() {
            mixer.set_preferences(
                prefs.sound_enabled,
                prefs.sound_volume,
                prefs.music_enabled,
                prefs.music_volume,
                prefs.speech_enabled,
            );
        }
    }

    fn icon_enabled(&self, action: PauseAction, prefs: &crate::sim::PlayerPreferences) -> bool {
        match action {
            PauseAction::Load => self.has_saves,
            PauseAction::Sound => prefs.sound_enabled,
            PauseAction::Music => prefs.music_enabled,
            _ => true,
        }
    }

    fn option_supported(&self, index: usize, rt: &Runtime) -> bool {
        match index {
            // The ABI publishes capabilities lazily; an unknown value must
            // remain actionable so the guarded command can resolve it.
            1 => rt.identity["source_audio_capabilities"]["sound_available"].as_bool().unwrap_or(true),
            2 => rt.identity["source_audio_capabilities"]["music_available"].as_bool().unwrap_or(true),
            3 => self.speech_available,
            15 => self.low_profile.is_some() && self.low_font.is_some(),
            0 | 4..=14 | 16 => true,
            _ => false,
        }
    }

    fn apply_volume_from_x(&self, x: i32, rt: &mut Runtime, mixer: &AudioMixer) {
        let (width, height) = if rt.source_display_state().resolution_mode == 1 {
            self.low_action_profile.as_ref().and_then(|p| self.low_settings_selector.and_then(|selector| p.bitmaps.get(&selector))).map_or((102, 32), |b| (b.width as i32, b.height as i32))
        } else { (102, 32) };
        let (rx, _, rw, _) = Self::icon_rect(PauseAction::Settings, width, height);
        let span = (rw - 12).max(1);
        let setting = (((x - (rx + 4)) * 127) / span).clamp(0, 127) as u8;
        let mut prefs = rt.preferences();
        if self.volume_mode == 1 {
            prefs.sound_volume = setting;
        } else {
            prefs.music_volume = setting;
        }
        Self::apply_and_sync_prefs(&prefs, rt, mixer);
    }

    pub fn handle_click(
        &mut self,
        button: u8,
        x: i32,
        y: i32,
        profile_id: &str,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
    ) -> PauseResult {
        self.mouse_x = x;
        self.mouse_y = y;

        // 1. Abandon confirmation dialog (DrawOkCancelMenu_30A60: OK at 270,104; Cancel at 320,104)
        if rt.abandon_confirmation_open() {
            if Self::hit((270, 104, 50, 32), x, y) {
                assets.play_click_sfx(mixer);
                return PauseResult::AbandonChoice(true);
            }
            if Self::hit((320, 104, 50, 32), x, y) {
                assets.play_click_sfx(mixer);
                return PauseResult::AbandonChoice(false);
            }
            return PauseResult::None;
        }

        if rt.mode() != "paused" {
            return PauseResult::None;
        }
        let Some(profile) = assets.pause.profiles.get(profile_id) else {
            return PauseResult::None;
        };

        // 2. Options submenu (DrawInGameOptionsMenu_30050)
        if self.options_open {
            let (ox, ow) = self.options_box_geom(assets);
            for index in 0..17usize {
                let ry = 67 + index as i32 * 18;
                if Self::hit((ox, ry, ow, 18), x, y) {
                    if !self.option_supported(index, rt) { return PauseResult::None; }
                    assets.play_click_sfx(mixer);
                    if index == 15 {
                        if let Err(error) = rt.source_resolution_toggle() {
                            eprintln!("Pause resolution: {error}");
                            return PauseResult::None;
                        }
                        self.options_open = false;
                        self.dragging_volume = false;
                        return PauseResult::ResolutionChanged;
                    }
                    self.toggle_option(index, button == 3, rt, mixer);
                    return PauseResult::None;
                }
            }
            let okay_x = (ow - 84) / 2 + ox;
            if Self::hit((okay_x, 377, 84, 18), x, y) {
                assets.play_click_sfx(mixer);
                self.options_open = false;
            }
            return PauseResult::None;
        }

        // 3. Volume slider bar (DrawVolumeSettings_303D0)
        if self.volume_mode != 0 {
            let layout = if rt.source_display_state().resolution_mode == 1 { self.low_action_profile.as_ref().unwrap_or(profile) } else { profile };
            let (w, h) = PauseAction::Settings.bitmap(assets, layout).map_or((102, 32), |b| (b.width as i32, b.height as i32));
            let (vx, vy, vw, vh) = Self::icon_rect(PauseAction::Settings, w, h);
            let bar = (vx, vy + vh, vw - 2, 24);
            if Self::hit(bar, x, y) {
                self.dragging_volume = true;
                self.apply_volume_from_x(x, rt, mixer);
                return PauseResult::None;
            }
            self.volume_mode = 0;
            self.dragging_volume = false;
        }

        // 4. Main Pause actions
        let layout = if rt.source_display_state().resolution_mode == 1 { self.low_action_profile.as_ref().unwrap_or(profile) } else { profile };
        let show_w = PauseAction::Settings.bitmap(assets, layout).map(|b| b.width as i32).unwrap_or(102);
        let show_h = PauseAction::Settings.bitmap(assets, layout).map(|b| b.height as i32).unwrap_or(32);
        for action in PauseAction::ALL {
            if action.bitmap(assets, layout).is_none() { continue; }
            let enabled = self.icon_enabled(action, rt.preferences_ref());
            let rect = Self::icon_rect(action, show_w, show_h);
            if enabled && Self::hit(rect, x, y) {
                assets.play_click_sfx(mixer);
                match action {
                    PauseAction::Save => return PauseResult::Slots(SlotAction::Save),
                    PauseAction::Load => return PauseResult::Slots(SlotAction::Load),
                    PauseAction::Sound => self.volume_mode = 1,
                    PauseAction::Music => self.volume_mode = 2,
                    PauseAction::Settings => self.options_open = true,
                }
                return PauseResult::None;
            }
        }
        PauseResult::None
    }

    fn toggle_option(&mut self, index: usize, secondary: bool, rt: &mut Runtime, mixer: &AudioMixer) {
        let result = match index {
            0 => rt.source_help_mode_toggle(),
            1 => rt.source_audio_toggle("sound", self.speech_available),
            2 => rt.source_audio_toggle("music", self.speech_available),
            3 => rt.source_audio_toggle("speech", self.speech_available),
            4 => rt.source_flight_assistance_toggle(),
            5 => rt.source_brightness_adjust(secondary),
            6 => rt.source_speed(secondary),
            7 => rt.source_viewport(secondary),
            8 => rt.source_graphics_toggle("reflections"),
            9 => rt.source_graphics_toggle("sky"),
            10 => rt.source_graphics_toggle("shadows"),
            11 => rt.source_graphics_toggle("dynamic_lighting"),
            12 => rt.toggle_icons_map(),
            13 => rt.toggle_panel_transparency(),
            14 => rt.toggle_flat_shading(),
            16 => rt.toggle_player_names(),
            _ => return,
        };
        if let Err(error) = result {
            eprintln!("Pause option {}: {error}", index + 1);
            return;
        }
        let prefs = rt.preferences();
        mixer.set_preferences(prefs.sound_enabled, prefs.sound_volume, prefs.music_enabled,
            prefs.music_volume, prefs.speech_enabled);
    }

    fn render_ok_cancel(
        &self,
        profile: &PauseProfileAssets,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        label: &str,
        label_y: i32,
        color: [u8; 3],
        font: &crate::gfx::BitmapFont,
    ) {
        fb.draw_bitmap_text_tinted(font, label, 132, label_y, Some(color));
        if let Some(ok_spr) = profile.bitmaps.get(&257) {
            fb.blit_rgba(ok_spr, 270, 104);
        }
        if let Some(cancel_spr) = profile.bitmaps.get(&258) {
            fb.blit_rgba(cancel_spr, 320, 104);
        }
        fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
    }

    fn options_box_geom(&self, assets: &FrontendAssets) -> (i32, i32) {
        let longest = ON_TEXT
            .iter()
            .chain(OFF_TEXT.iter())
            .map(|&id| assets.text(id).chars().count() as i32)
            .max()
            .unwrap_or(18)
            * 8;
        let width = 6 * ((longest - 11) / 6 + 1) + 16;
        let x = (640 - width) / 2;
        (x, width)
    }

    pub fn render(&self, profile_id: &str, rt: &Runtime, assets: &FrontendAssets, fb: &mut FrameBuf) {
        let Some(default_profile) = assets.pause.profiles.get(profile_id) else {
            return;
        };
        let low = rt.source_display_state().resolution_mode == 1;
        let profile = if low { self.low_profile.as_ref().unwrap_or(default_profile) } else { default_profile };
        let font = if low { self.low_font.as_ref().unwrap_or(&assets.pause.font) } else { &assets.pause.font };

        // Abandon Level? confirmation (Escape during flight -> DrawOkCancelMenu_30A60)
        if rt.abandon_confirmation_open() {
            let label = format!("{}?", assets.text(2));
            let flash = (self.flash_ticks / 12) % 2 == 0;
            let color = profile.color(profile.colour_indices[if flash { 2 } else { 0 }]);
            self.render_ok_cancel(profile, assets, fb, &label, 50, color, font);
            return;
        }

        if rt.mode() != "paused" {
            return;
        }

        // Draw "Paused!" in original remc2 HFONT3 color
        let paused_col = profile.color(profile.colour_indices[1]);
        fb.draw_bitmap_text_tinted(font, "Paused!", 132, 50, Some(paused_col));

        if self.options_open {
            self.render_options(profile, rt, assets, fb, font);
            fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
            return;
        }

        // Main Pause buttons
        let prefs = rt.preferences_ref();
        let action_profile = if low { self.low_action_profile.as_ref().unwrap_or(profile) } else { profile };
        let show_w = PauseAction::Settings.bitmap(assets, action_profile).map(|b| b.width as i32).unwrap_or(102);
        let show_h = PauseAction::Settings.bitmap(assets, action_profile).map(|b| b.height as i32).unwrap_or(32);
        for action in PauseAction::ALL {
            let Some(selector) = action.selector(assets) else { continue; };
            let enabled = self.icon_enabled(action, prefs);
            let (rx, ry, rw, _) = Self::icon_rect(action, show_w, show_h);
            let spr = if enabled {
                action_profile.bitmaps.get(&selector)
            } else {
                action_profile.disabled.get(&selector).or_else(|| action_profile.bitmaps.get(&selector))
            };
            if let Some(s) = spr {
                let draw_x = if action == PauseAction::Music {
                    rx + (rw - s.width as i32).max(0)
                } else {
                    rx
                };
                fb.blit_rgba(s, draw_x, ry);
            }
        }

        if self.volume_mode != 0 {
            self.render_volume_slider(action_profile, rt, assets, fb);
        }

        fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
    }

    fn render_volume_slider(&self, profile: &PauseProfileAssets, rt: &Runtime, assets: &FrontendAssets, fb: &mut FrameBuf) {
        let show_w = PauseAction::Settings.bitmap(assets, profile).map(|b| b.width as i32).unwrap_or(102);
        let show_h = PauseAction::Settings.bitmap(assets, profile).map(|b| b.height as i32).unwrap_or(32);
        let (x, ry, rw, rh) = Self::icon_rect(PauseAction::Settings, show_w, show_h);
        let y = ry + rh;
        let width = rw - 2;
        let bg = profile.color(profile.building_colours[0]);
        let light = profile.color(profile.building_colours[1]);
        let dark = profile.color(profile.building_colours[2]);
        let c0 = profile.color(profile.colour_indices[0]);
        let c1 = profile.color(profile.colour_indices[1]);

        fb.fill_rect(x, y, width, 24, bg[0], bg[1], bg[2], 255);
        fb.fill_rect(x, y, width, 2, light[0], light[1], light[2], 255);
        fb.fill_rect(x, y + 22, width, 2, dark[0], dark[1], dark[2], 255);
        fb.fill_rect(x, y, 2, 22, light[0], light[1], light[2], 255);
        fb.fill_rect(x + width - 2, y, 2, 24, dark[0], dark[1], dark[2], 255);

        fb.fill_rect(x + 4, y + 4, width - 8, 16, bg[0], bg[1], bg[2], 255);
        fb.fill_rect(x + 4, y + 4, width - 8, 2, dark[0], dark[1], dark[2], 255);
        fb.fill_rect(x + 4, y + 18, width - 8, 2, light[0], light[1], light[2], 255);
        fb.fill_rect(x + 4, y + 4, 2, 14, dark[0], dark[1], dark[2], 255);
        fb.fill_rect(x + width - 6, y + 4, 2, 16, light[0], light[1], light[2], 255);

        let prefs = rt.preferences();
        let val = if self.volume_mode == 1 {
            prefs.sound_volume
        } else {
            prefs.music_volume
        };
        fb.fill_rect(x + 6, y + 6, width - 12, 12, c0[0], c0[1], c0[2], 255);
        if val > 0 {
            let fill_w = (i32::from(val) * (width - 12)) / 127;
            fb.fill_rect(x + 6, y + 6, fill_w, 12, c1[0], c1[1], c1[2], 255);
        }
    }

    fn render_options(
        &self,
        profile: &PauseProfileAssets,
        rt: &Runtime,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        font: &crate::gfx::BitmapFont,
    ) {
        let Some(left) = profile.bitmaps.get(&168) else { return; };
        let Some(mid) = profile.bitmaps.get(&169) else { return; };
        let Some(right) = profile.bitmaps.get(&170) else { return; };
        let (x, width) = self.options_box_geom(assets);
        let prefs = rt.preferences();
        let (reflections, sky, shadows, dyn_light) = rt.display_settings();
        let display = rt.source_display_state();

        let draw_row = |fb: &mut FrameBuf, rx: i32, ry: i32, rw: i32| {
            fb.blit_rgba(left, rx, ry);
            fb.blit_rgba(right, rx + rw - right.width as i32, ry);
            let mut tx = rx + left.width as i32;
            let end = rx + rw - right.width as i32;
            while tx < end {
                fb.blit_rgba(mid, tx, ry);
                tx += mid.width as i32;
            }
        };

        for index in 0..17usize {
            let supported = self.option_supported(index, rt);
            let enabled = match index {
                0 => prefs.show_help,
                1 => prefs.sound_enabled,
                2 => prefs.music_enabled,
                3 => prefs.speech_enabled,
                4 => prefs.flight_assistance,
                // sub_1A280 sets the options speed bit for either fast tier.
                6 => rt.source_speed_index() != 0,
                7 => true,
                8 => reflections,
                9 => sky,
                10 => shadows,
                11 => dyn_light,
                12 => display.minimap,
                13 => display.panels_opaque,
                14 => display.flat_shading,
                16 => display.player_names,
                _ => false,
            };
            let text_id = if supported && enabled {
                ON_TEXT[index]
            } else {
                OFF_TEXT[index]
            };
            let label = assets.text(text_id);
            let y = 67 + index as i32 * 18;
            draw_row(fb, x, y, width);
            let hovered = Self::hit((x, y, width, 18), self.mouse_x, self.mouse_y);
            let col_idx = if !supported {
                4
            } else if hovered {
                2
            } else {
                3
            };
            let col = profile.color(profile.colour_indices[col_idx]);
            let tx = x + (width - 8 * label.chars().count() as i32) / 2;
            fb.draw_bitmap_text_tinted(font, label, tx, y + 2, Some(col));
        }
        let okay_x = (width - 84) / 2 + x;
        draw_row(fb, okay_x, 377, 84);
        let ok_hovered = Self::hit((okay_x, 377, 84, 18), self.mouse_x, self.mouse_y);
        let ok_col = profile.color(profile.colour_indices[if ok_hovered { 2 } else { 3 }]);
        fb.draw_bitmap_text_tinted(font, "OK", okay_x + 33, 379, Some(ok_col));
        let _ = pack_rgba(0, 0, 0, 0);
    }
}

#[cfg(test)]
mod options_tests {
    use super::{PauseAction, PauseUi};
    use crate::{audio::{AudioMixer, SpeechBank}, gameplay::GameplayState, menu::FrontendAssets, sim::Runtime};

    #[test]
    fn high_primary_ignores_secondary_scene_feedback_and_replays() {
        fn exercise(repo: &std::path::Path, secondary: bool) -> Vec<serde_json::Value> {
            let scratch = crate::TemporaryProfile::new(repo, "sdl-primary-feedback").unwrap();
            let mut rt = Runtime::bootstrap_with_profile(repo, true, scratch.0.clone()).unwrap();
            rt.start_mission(None, false).unwrap();
            for _ in 0..2 {
                rt.toggle_pause().unwrap();
                rt.source_resolution_toggle().unwrap();
            }
            assert_eq!(rt.source_display_state().resolution_mode, 2);
            let mut low = vec![0; 320 * 200];
            let mut high = vec![0; 640 * 480];
            let mut palette = vec![0; 768];
            if secondary { rt.render_indexed_scene(&mut low, &mut palette).unwrap(); }
            rt.render_high_scene(&mut high, &mut palette, false).unwrap();
            rt.toggle_pause().unwrap();
            let initial: serde_json::Value = serde_json::from_slice(&rt.save_replay_json().unwrap()).unwrap();
            assert!(initial["primary_visibility_changes"].as_array().is_some_and(|rows| !rows.is_empty()),
                "the first high scene must supply source animation feedback");
            rt.toggle_pause().unwrap();
            for _ in 0..20 {
                if secondary { rt.render_indexed_scene(&mut low, &mut palette).unwrap(); }
                rt.render_high_scene(&mut high, &mut palette, false).unwrap();
                rt.step_session(&serde_json::json!({})).unwrap();
            }
            rt.toggle_pause().unwrap();
            let save = rt.save_replay_json().unwrap();
            let recorded: serde_json::Value = serde_json::from_slice(&save).unwrap();
            assert!(recorded["primary_visibility_changes"].as_array().is_some_and(|rows| !rows.is_empty()),
                "the real high scene must supply source animation feedback");
            rt.load_replay_json(&save).unwrap();
            rt.toggle_pause().unwrap();
            rt.step_session(&serde_json::json!({})).unwrap();
            rt.toggle_pause().unwrap();
            let continued = serde_json::from_slice(&rt.save_replay_json().unwrap()).unwrap();
            vec![initial, recorded, continued]
        }
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(exercise(&repo, false), exercise(&repo, true),
            "a secondary low scene must not affect high-mode gameplay or replay");
    }

    #[test]
    fn resolution_option_switches_source_modes_and_live_input_geometry() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let generated = repo.join("private/generated");
        let scratch = crate::TemporaryProfile::new(&repo, "sdl-resolution").unwrap();
        let assets = FrontendAssets::load(&generated).unwrap();
        let mixer = AudioMixer::new_headless();
        let mut speech = SpeechBank::open(&generated);
        let mut rt = Runtime::bootstrap_with_profile(&repo, true, scratch.0.clone()).unwrap();
        rt.start_mission(None, false).unwrap();
        let mut game = GameplayState::new();
        game.bind_active_session(crate::gameplay::MissionEntry::New, &mut rt, &assets, &mixer, &mut speech).unwrap();
        let mut fb = crate::gfx::FrameBuf::new(320, 200);
        game.render(&mut rt, &assets, &mut fb);
        assert_eq!((fb.width, fb.height), (640, 480));
        let keys = std::collections::HashSet::new();
        for expected in [1, 2] {
            rt.toggle_pause().unwrap();
            let default_profile = assets.pause.profiles.get("night").unwrap();
            let profile = if rt.source_display_state().resolution_mode == 1 {
                game.pause_ui.low_profile.as_ref().unwrap()
            } else { default_profile };
            let settings = PauseAction::Settings.bitmap(&assets, profile).unwrap();
            let (ix, iy, iw, ih) = PauseUi::icon_rect(PauseAction::Settings, settings.width as i32, settings.height as i32);
            game.on_mouse_button(1, true, ix + iw / 2, iy + ih / 2,
                &keys, &mut rt, &assets, &mixer);
            assert!(game.pause_ui.options_open, "actual source-sized Settings icon accepts input");
            assert!(game.pause_ui.option_supported(15, &rt), "package-bound low fonts and sprites are available");
            let (x, width) = game.pause_ui.options_box_geom(&assets);
            let result = game.on_mouse_button(1, true, x + width / 2, 67 + 15 * 18 + 5,
                &keys, &mut rt, &assets, &mixer);
            assert!(matches!(result, super::PauseResult::ResolutionChanged));
            assert_eq!(rt.mode(), "playing", "source resolution change closes pause");
            assert_eq!(rt.source_display_state().resolution_mode, expected);
            game.on_resolution_changed(expected == 1);
            game.render(&mut rt, &assets, &mut fb);
            if expected == 1 { fb.finish_low_resolution(); }
            assert_eq!((fb.width, fb.height), if expected == 1 { (320, 200) } else { (640, 480) });
            assert!(fb.pixels.iter().any(|pixel| *pixel != fb.pixels[0]), "world and HUD remain visible");
            if expected == 1 {
                rt.toggle_pause().unwrap();
                let saved = rt.save_replay_json().unwrap();
                rt.load_replay_json(&saved).unwrap();
                assert_eq!(rt.mode(), "paused");
                assert_eq!(rt.source_display_state().resolution_mode, 1, "cold candidate retains VGA mode");
                game.bind_active_session(crate::gameplay::MissionEntry::Restored, &mut rt, &assets, &mixer, &mut speech).unwrap();
                rt.toggle_pause().unwrap();
            }
        }
    }

    #[test]
    fn paused_option_clicks_reach_runtime_and_retain_display_on_reload() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let generated = repo.join("private/generated");
        let scratch = crate::TemporaryProfile::new(&repo, "sdl-options").unwrap();
        let profile = scratch.0.clone();
        let assets = FrontendAssets::load(&generated).unwrap();
        let mixer = AudioMixer::new_headless();
        let mut rt = Runtime::bootstrap_with_profile(&repo, true, profile).unwrap();
        let mut prefs = rt.preferences();
        prefs.speech_enabled = false;
        prefs.show_help = false;
        rt.apply_preferences(&prefs).unwrap();
        rt.start_mission(None, false).unwrap();
        rt.toggle_pause().unwrap();
        assert_eq!(rt.mode(), "paused");
        let tick = rt.session_counters().unwrap().1;
        let mut game = GameplayState::new();
        let mut speech = SpeechBank::open(&generated);
        for _ in 0..8 {
            game.tick(33_333, &std::collections::HashSet::new(), &mut rt, &assets, &mixer, &mut speech);
        }
        assert_eq!(rt.session_counters().unwrap().1, tick);
        let mut ui = PauseUi::new();
        ui.options_open = true;
        ui.speech_available = true;
        let (x, width) = ui.options_box_geom(&assets);
        let click = |ui: &mut PauseUi, rt: &mut Runtime, index: i32, button| {
            ui.handle_click(button, x + width / 2, 67 + index * 18 + 5, "night", rt, &assets, &mixer);
        };
        let before = rt.preferences();
        click(&mut ui, &mut rt, 0, 1);
        assert_ne!(rt.preferences().show_help, before.show_help);
        if ui.option_supported(1, &rt) {
            click(&mut ui, &mut rt, 1, 1);
            assert_ne!(rt.preferences().sound_enabled, before.sound_enabled);
        }
        if ui.option_supported(2, &rt) {
            click(&mut ui, &mut rt, 2, 1);
            assert_ne!(rt.preferences().music_enabled, before.music_enabled);
        }
        click(&mut ui, &mut rt, 3, 1);
        assert_ne!(rt.preferences().speech_enabled, before.speech_enabled);
        click(&mut ui, &mut rt, 4, 1);
        assert_ne!(rt.preferences().flight_assistance, before.flight_assistance);
        click(&mut ui, &mut rt, 5, 1);
        assert_ne!(rt.preferences().brightness, before.brightness);
        click(&mut ui, &mut rt, 6, 1);
        assert_ne!(rt.source_speed_index(), 0);
        let viewport = rt.source_display_state().viewport_size;
        click(&mut ui, &mut rt, 7, 1);
        assert_ne!(rt.source_display_state().viewport_size, viewport);
        let display = rt.source_display_state();
        for row in 8..=14 { click(&mut ui, &mut rt, row, 1); }
        click(&mut ui, &mut rt, 16, 1);
        let changed = rt.source_display_state();
        assert_ne!(changed.reflections, display.reflections);
        assert_ne!(changed.sky, display.sky);
        assert_ne!(changed.shadows, display.shadows);
        assert_ne!(changed.dynamic_lighting, display.dynamic_lighting);
        assert_ne!(changed.minimap, display.minimap);
        assert_ne!(changed.panels_opaque, display.panels_opaque);
        assert_ne!(changed.flat_shading, display.flat_shading);
        assert_ne!(changed.player_names, display.player_names);
        assert_eq!(rt.mode(), "paused");
        let saved = rt.save_replay_json().unwrap();
        rt.load_replay_json(&saved).unwrap();
        assert_eq!(rt.mode(), "paused");
        assert_eq!(rt.source_display_state(), changed);
    }
}
