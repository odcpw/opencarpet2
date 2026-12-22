//! Title Settings edits wait in the dialog until Apply publishes them.

use super::{FrontendAssets, FrontendSubscreen, FrontendUi, contains_point};
use crate::gfx::{FrameBuf, pack_rgba};
use crate::sim::Runtime;
use sim_core::game_runtime::preferences::InputDevice;

const APPLY: (i32, i32, i32, i32) = (155, 378, 160, 30);
const CANCEL: (i32, i32, i32, i32) = (325, 378, 160, 30);
const FIRST_ROW_Y: i32 = 108;
const ROW_HEIGHT: i32 = 36;

impl FrontendUi {
    pub(crate) fn open_settings(&mut self, runtime: &Runtime) {
        self.settings_draft = Some(runtime.preferences());
        self.notice = None;
        self.subscreen = FrontendSubscreen::Settings;
    }

    pub(crate) fn cancel_settings(&mut self) {
        self.settings_draft = None;
        self.notice = None;
        self.subscreen = FrontendSubscreen::None;
    }

    pub(crate) fn confirm_settings(&mut self, runtime: &mut Runtime) {
        let Some(draft) = &self.settings_draft else {
            return;
        };
        if draft != runtime.preferences_ref()
            && let Err(error) = runtime.apply_preferences(draft)
        {
            eprintln!("Could not save title settings: {error}");
            self.notice = Some(("COULD NOT SAVE SETTINGS".into(), 3000));
            return;
        }
        self.cancel_settings();
    }

    pub(super) fn click_settings(
        &mut self,
        x: i32,
        y: i32,
        assets: &FrontendAssets,
        runtime: &mut Runtime,
    ) {
        if contains_point(APPLY, x, y) {
            self.confirm_settings(runtime);
            return;
        }
        if contains_point(CANCEL, x, y) {
            self.cancel_settings();
            return;
        }
        if !(155..=485).contains(&x) {
            return;
        }
        let row = (y - FIRST_ROW_Y).div_euclid(ROW_HEIGHT);
        if !(0..7).contains(&row) || (y - FIRST_ROW_Y).rem_euclid(ROW_HEIGHT) >= 30 {
            return;
        }
        if row == 5 {
            self.open_language(assets);
            return;
        }
        let draft = self
            .settings_draft
            .as_mut()
            .expect("open settings owns a draft");
        match row {
            0 => edit_audio_row(x, &mut draft.sound_enabled, &mut draft.sound_volume),
            1 => edit_audio_row(x, &mut draft.music_enabled, &mut draft.music_volume),
            2 => draft.speech_enabled = !draft.speech_enabled,
            3 => draft.show_help = !draft.show_help,
            4 => draft.flight_assistance = !draft.flight_assistance,
            6 if x >= 415 && draft.input_device == InputDevice::Joystick => {
                if x < 450 {
                    draft.joystick_dead_zone = draft.joystick_dead_zone.saturating_sub(5);
                } else {
                    draft.joystick_dead_zone = (draft.joystick_dead_zone + 5).min(75);
                }
            }
            6 => {
                draft.input_device = if draft.input_device == InputDevice::Joystick {
                    InputDevice::MouseKeyboard
                } else {
                    InputDevice::Joystick
                }
            }
            _ => {}
        }
    }

    pub(super) fn render_settings(&self, assets: &FrontendAssets, fb: &mut FrameBuf) {
        self.render_subscreen_shell(
            assets,
            fb,
            (120, 60, 400, 365, 220),
            (assets.text(428), 155, 76),
        );
        let prefs = self
            .settings_draft
            .as_ref()
            .expect("open settings owns a draft");
        let choice =
            |enabled: bool, on: usize, off: usize| assets.text(if enabled { on } else { off });
        let joystick = prefs.input_device == InputDevice::Joystick;
        let rows = [
            (
                choice(prefs.sound_enabled, 390, 391),
                Some(prefs.sound_volume),
            ),
            (
                choice(prefs.music_enabled, 392, 393),
                Some(prefs.music_volume),
            ),
            (choice(prefs.speech_enabled, 469, 470), None),
            (choice(prefs.show_help, 400, 401), None),
            (choice(prefs.flight_assistance, 398, 399), None),
            (assets.text(408), None),
            (
                assets.text(if joystick { 411 } else { 301 }),
                joystick.then_some(prefs.joystick_dead_zone),
            ),
        ];
        for (index, (label, value)) in rows.into_iter().enumerate() {
            let top = FIRST_ROW_Y + index as i32 * ROW_HEIGHT;
            let rect = (155, top, 330, 30);
            let hovered = contains_point(rect, self.mouse_x, self.mouse_y);
            fb.fill_rect(
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                if hovered { 92 } else { 42 },
                32,
                24,
                210,
            );
            fb.draw_rect_outline(rect.0, rect.1, rect.2, rect.3, pack_rgba(160, 125, 65, 255));
            fb.draw_bitmap_text(&assets.startup_font, label, 168, top + 10);
            if let Some(value) = value {
                fb.draw_bitmap_text(&assets.startup_font, &format!("{value:3}"), 380, top + 10);
                fb.draw_bitmap_text(&assets.startup_font, "-", 430, top + 10);
                fb.draw_bitmap_text(&assets.startup_font, "+", 465, top + 10);
            }
        }
        if let Some((message, _)) = &self.notice {
            fb.draw_bitmap_text(&assets.startup_font, message, 165, 360);
        }
        for (rect, label) in [(APPLY, "APPLY"), (CANCEL, "CANCEL")] {
            let (x, y, w, h) = rect;
            let hover = contains_point(rect, self.mouse_x, self.mouse_y);
            fb.fill_rect(x, y, w, h, if hover { 115 } else { 65 }, 48, 24, 235);
            fb.draw_rect_outline(x, y, w, h, pack_rgba(235, 195, 105, 255));
            let font = &assets.campaign_font;
            let width = (label.len() * font.advance_x) as i32;
            fb.draw_bitmap_text(font, label, x + (w - width) / 2, y + 8);
        }
        fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
    }
}

fn edit_audio_row(x: i32, enabled: &mut bool, volume: &mut u8) {
    match x {
        415..=449 => *volume = volume.saturating_sub(16),
        450.. => *volume = volume.saturating_add(16).min(127),
        _ => *enabled = !*enabled,
    }
}
