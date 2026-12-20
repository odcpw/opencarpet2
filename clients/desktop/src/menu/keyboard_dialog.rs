//! SetKeysDialog_79610: source screen, key rows and defaults/exit controls.
use super::{FrontendAssets, FrontendSubscreen, FrontendUi, contains_point};
use crate::gfx::FrameBuf;
use crate::sim::Runtime;
use serde_json::json;

const RESET: (i32, i32, i32, i32) = (273, 10, 73, 37);
const EXIT: (i32, i32, i32, i32) = (283, 381, 51, 23);
const FIRST_ROW_Y: i32 = 50;
const ROW_HEIGHT: i32 = 33;

impl FrontendUi {
    pub(super) fn click_keyboard(&mut self, x: i32, y: i32, rt: &mut Runtime) {
        if contains_point(RESET, x, y) {
            let locale = rt.identity["player_preferences"]["locale_binding"].clone();
            match rt.preferences_cmd(&json!({"operation":"reset_default_keys_checked", "expected_locale_binding": locale})) {
                Ok(()) => { self.keyboard_row = Some(0); self.keyboard_error = None; }
                Err(error) => self.keyboard_error = Some(error),
            }
        } else if contains_point(EXIT, x, y) {
            self.subscreen = FrontendSubscreen::None;
        } else if (191..601).contains(&x)
            && (FIRST_ROW_Y - 4..FIRST_ROW_Y - 4 + 10 * ROW_HEIGHT).contains(&y)
        {
            self.keyboard_row = Some(((y - (FIRST_ROW_Y - 4)) / ROW_HEIGHT) as usize);
            self.keyboard_error = None;
        }
    }

    pub(super) fn render_keyboard(&self, assets: &FrontendAssets, rt: &Runtime, fb: &mut FrameBuf) {
        fb.blit_rgba(&assets.settings_bg, 0, 0);
        for i in 0..rt.preferences_ref().keys.len() {
            let y = FIRST_ROW_Y + i as i32 * ROW_HEIGHT;
            fb.draw_bitmap_text(&assets.startup_font, assets.text(444 + i), 212, y);
            fb.draw_bitmap_text(
                &assets.startup_font,
                &format!("{:?}", rt.preferences_ref().keys[i]),
                372,
                y,
            );
            if self.keyboard_row == Some(i) {
                if let Some(sprite) = assets.startup_sprites.get(&107) {
                    fb.blit_rgba(sprite, 191, y);
                }
            }
        }
        for (selector, rect) in [(109, RESET), (108, EXIT)] {
            if let Some(sprite) = assets.startup_sprites.get(&selector) {
                fb.blit_rgba(sprite, rect.0, rect.1);
            }
        }
        if let Some(message) = &self.keyboard_error {
            fb.draw_bitmap_text(&assets.startup_font, message, 144, 358);
        }
        if let Some(cursor) = assets.startup_sprites.get(&110) {
            fb.blit_rgba(cursor, self.mouse_x, self.mouse_y);
        }
    }
}

#[cfg(test)]
#[path = "keyboard_dialog_tests.rs"]
mod tests;
