//! Eight-slot scroll shared by the title, campaign map and paused flight.
use super::FrontendAssets;
use crate::gfx::{FrameBuf, wrap_framed_text};
use crate::save_slots::SaveSlots;
use crate::sdl::{Event, SC_BACKSPACE, SC_DELETE, SC_DOWN, SC_ESCAPE, SC_RETURN, SC_UP};
use crate::sim::Runtime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotAction {
    Save,
    Load,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SlotResponse {
    Consumed,
    Saved,
    Load(usize),
}

struct Scroll {
    action: SlotAction,
    title: bool,
    height: i32,
    elapsed_us: u64,
    confirm_on_close: Option<bool>,
    confirm_overwrite: Option<usize>,
    origin: (i32, i32),
    low_resolution: bool,
    names: Vec<Result<Option<String>, String>>,
    selected: Option<usize>,
    draft: String,
    edited: bool,
    error: Option<String>,
}

impl Scroll {
    fn confirm(&mut self) {
        if self.action == SlotAction::Save
            && self.confirm_overwrite.is_none()
            && let Some(slot) = self.selected
            && !matches!(self.names[slot], Ok(None))
        {
            self.confirm_overwrite = Some(slot);
            self.error = None;
        } else {
            self.confirm_on_close = Some(true);
        }
    }

    fn cancel(&mut self) {
        if self.confirm_overwrite.take().is_none() {
            self.confirm_on_close = Some(false);
        }
    }

    fn select(&mut self, slot: usize) {
        self.draft = match (&self.names[slot], self.action) {
            (Ok(Some(name)), _) => name.clone(),
            (_, SlotAction::Save) => String::new(),
            (Err(err), SlotAction::Load) => {
                self.selected = None;
                self.error = Some(err.clone());
                return;
            }
            (Ok(None), SlotAction::Load) => return,
        };
        self.selected = Some(slot);
        self.edited = false;
        self.error = None;
    }

    fn render_at(&self, assets: &FrontendAssets, fb: &mut FrameBuf, mouse: (i32, i32), origin: (i32, i32), cursor: bool) {
        let (x, y) = origin;
        let sprites = if self.title {
            &assets.startup_sprites
        } else {
            &assets.campaign_sprites
        };
        let (scroll, ok, cancel) = if self.title {
            (72, 70, 68)
        } else {
            (254, 257, 255)
        };
        let font = assets
            .campaign_dialog_font
            .as_ref()
            .unwrap_or(&assets.campaign_font);
        fb.fill_rect(x + 10, y + 10, 92, self.height, 168, 144, 116, 255);
        if let Some(roll) = sprites.get(&scroll) {
            fb.blit_rgba(roll, x, y);
            fb.blit_rgba(roll, x, y + self.height);
        }
        let label = assets.text(if self.action == SlotAction::Load {
            421
        } else {
            422
        });
        if self.height > 17 {
            for (i, line) in wrap_framed_text(label, 4, 92, false).iter().enumerate() {
                fb.draw_bitmap_text_tinted(
                    font,
                    line,
                    x + 56 - 2 * line.len() as i32,
                    y + 13 + i as i32 * 9,
                    Some([88, 64, 36]),
                );
            }
        }
        for (i, name) in self.names.iter().enumerate() {
            if self.height <= (i as i32 + 1) * 16 + 21 {
                break;
            }
            let row_y = y + 32 + i as i32 * 16;
            let selected = self.selected == Some(i);
            let row = if selected && self.action == SlotAction::Save {
                format!("{}_", self.draft)
            } else {
                match name {
                    Ok(Some(name)) => name.clone(),
                    Ok(None) => assets.text(414).to_string(),
                    Err(_) => "UNREADABLE".into(),
                }
            };
            let hover =
                (x + 20..x + 110).contains(&mouse.0) && (row_y..row_y + 16).contains(&mouse.1);
            let color = if selected || hover {
                [252, 252, 252]
            } else {
                [88, 64, 36]
            };
            fb.draw_bitmap_text_tinted(
                font,
                &format!("{}. {}", i + 1, row),
                x + 20,
                row_y,
                Some(color),
            );
        }
        if self.height >= 200 {
            for (selector, bx) in [(ok, x + 15), (cancel, x + 63)] {
                let hover = (bx..bx + if selector == ok { 42 } else { 39 }).contains(&mouse.0)
                    && (y + 172..y + 200).contains(&mouse.1);
                if let Some(sprite) = sprites.get(&(selector + usize::from(hover))) {
                    fb.blit_rgba(sprite, bx, y + 172);
                }
            }
        }
        if let Some(slot) = self.confirm_overwrite && self.confirm_on_close.is_none() {
            let label = format!("Replace slot {}?", slot + 1);
            fb.fill_rect(x + 10, y + 123, 92, 40, 34, 24, 18, 255);
            fb.draw_bitmap_text_tinted(font, &label, x + 15, y + 130, Some([252, 236, 200]));
            fb.draw_bitmap_text_tinted(font, "OK to replace", x + 15, y + 146, Some([252, 236, 200]));
        }
        if let Some(error) = &self.error {
            let text: String = error.chars().filter(char::is_ascii).collect();
            let lines = wrap_framed_text(&text, font.advance_x.max(1), fb.width.saturating_sub(32), false);
            let step = font.advance_y.max(10) as i32;
            let height = lines.len().min(3) as i32 * step + 8;
            let top = fb.height as i32 - 4 - height;
            fb.fill_rect(8, top, fb.width.saturating_sub(16) as i32, height, 24, 12, 8, 245);
            for (i, line) in lines.iter().take(3).enumerate() {
                fb.draw_bitmap_text_tinted(
                    font,
                    line,
                    14,
                    top + 4 + i as i32 * step,
                    Some([252, 236, 200]),
                );
            }
        }
        if cursor { fb.blit_rgba(&assets.lang_cursor, mouse.0, mouse.1); }
    }
}

#[derive(Default)]
pub struct SlotPicker {
    store: SaveSlots,
    scroll: Option<Scroll>,
}

impl SlotPicker {
    pub fn at(path: std::path::PathBuf) -> Self {
        Self {
            store: SaveSlots::new(path),
            scroll: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.scroll.is_some()
    }

    pub fn has_saves(&self) -> bool {
        self.store.has_saves()
    }

    pub fn open(&mut self, action: SlotAction, mode: &str) {
        self.open_with_low_resolution(action, mode, false);
    }

    pub fn open_with_low_resolution(&mut self, action: SlotAction, mode: &str, low_resolution: bool) {
        let origin = match (mode, action) {
            ("title", SlotAction::Load) => (448, 160),
            ("campaign", SlotAction::Save) => (29, 60),
            ("campaign", SlotAction::Load) => (510, 60),
            _ => (263, 116),
        };
        self.scroll = Some(Scroll {
            action,
            title: mode == "title",
            height: 0,
            elapsed_us: 0,
            confirm_on_close: None,
            confirm_overwrite: None,
            origin,
            low_resolution,
            names: self.store.list(),
            selected: None,
            draft: String::new(),
            edited: false,
            error: None,
        });
    }

    pub fn gamepad_targets(&self) -> Vec<(i32, i32)> {
        let Some(scroll) = self.scroll.as_ref() else { return Vec::new() };
        let (x, y) = scroll.origin;
        (0..8).filter(|index| scroll.height > (index + 1) * 16 + 21)
            .map(|index| {
                let row = 38 + index * 16;
                if scroll.low_resolution { (320, row * 2) } else { (x + 56, y + row) }
            }).collect()
    }

    pub fn render(&self, assets: &FrontendAssets, fb: &mut FrameBuf, mouse: (i32, i32)) {
        if let Some(scroll) = &self.scroll {
            if scroll.low_resolution {
                // The scroll's compact font and sprites are native 320-pixel
                // assets. Paint them on a temporary logical canvas, then
                // expand to the virtual UI before the 320×200 downsample.
                let mut logical = FrameBuf::new(112, 210);
                logical.clear(0);
                let mapped_mouse = ((mouse.0 - 208) / 2, mouse.1 / 2);
                scroll.render_at(assets, &mut logical, mapped_mouse, (0, 0), false);
                for y in 0..logical.height { for x in 0..logical.width {
                    let pixel = logical.pixels[y * logical.width + x];
                    if pixel >> 24 != 0 {
                        for dy in 0..2 { for dx in 0..2 {
                            fb.put(208 + x as i32 * 2 + dx, y as i32 * 2 + dy, pixel);
                        }}
                    }
                }}
                fb.blit_rgba(&assets.lang_cursor, mouse.0, mouse.1);
            } else {
                scroll.render_at(assets, fb, mouse, scroll.origin, true);
            }
        }
    }

    // One source scroll step per menu presentation (DrawScrollDialog_7BF20).
    // The disk operation runs once, after the closing roll has left the screen.
    pub fn advance(&mut self, elapsed_us: u64, rt: &mut Runtime) -> SlotResponse {
        let Some(scroll) = self.scroll.as_mut() else {
            return SlotResponse::Consumed;
        };
        scroll.elapsed_us += elapsed_us;
        // remc2's default menuFps is 30, independent of the display refresh.
        while scroll.elapsed_us >= 33_333 {
            scroll.elapsed_us -= 33_333;
            if let Some(confirm) = scroll.confirm_on_close {
                scroll.height -= 16;
                if scroll.height < 0 {
                    if confirm && scroll.selected.is_some() {
                        return self.submit(rt);
                    }
                    self.scroll = None;
                    return SlotResponse::Consumed;
                }
            } else {
                scroll.height = match scroll.height {
                    0 => 1,
                    n if n < 200 => n + 16,
                    _ => 200,
                };
            }
        }
        SlotResponse::Consumed
    }

    /// Leaves window, pointer motion and key release with their SDL owners.
    pub fn handle(&mut self, event: &Event) -> bool {
        let Some(scroll) = self.scroll.as_mut() else {
            return false;
        };
        if !matches!(
            event,
            Event::TextInput(_)
                | Event::KeyDown { .. }
                | Event::MouseDown { .. }
                | Event::MouseUp { .. }
                | Event::MouseWheel { .. }
        ) {
            return false;
        }
        if scroll.height < 200 || scroll.confirm_on_close.is_some() {
            return true;
        }
        match event {
            Event::KeyDown {
                scancode: SC_ESCAPE,
                repeat: false,
                ..
            } => scroll.cancel(),
            Event::KeyDown {
                scancode: SC_RETURN,
                repeat: false,
                ..
            } => scroll.confirm(),
            Event::KeyDown {
                scancode: SC_UP | SC_DOWN,
                ..
            } if scroll.confirm_overwrite.is_none() => {
                let down = matches!(
                    event,
                    Event::KeyDown {
                        scancode: SC_DOWN,
                        ..
                    }
                );
                let count = scroll.names.len();
                let mut index = scroll.selected.unwrap_or(if down { count - 1 } else { 0 });
                for _ in 0..count {
                    index = (index + if down { 1 } else { count - 1 }) % count;
                    if scroll.action == SlotAction::Save
                        || matches!(scroll.names[index], Ok(Some(_)))
                    {
                        scroll.select(index);
                        break;
                    }
                }
            }
            Event::KeyDown {
                scancode: SC_BACKSPACE | SC_DELETE,
                ..
            } if scroll.action == SlotAction::Save && scroll.confirm_overwrite.is_none() => {
                scroll.edited = true;
                scroll.draft.pop();
            }
            Event::TextInput(text)
                if scroll.action == SlotAction::Save && scroll.selected.is_some()
                    && scroll.confirm_overwrite.is_none() =>
            {
                for c in text
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
                {
                    if !scroll.edited {
                        scroll.draft.clear();
                        scroll.edited = true;
                    }
                    if scroll.draft.len() < 15 {
                        scroll.draft.push(c.to_ascii_uppercase());
                    }
                }
            }
            Event::MouseDown { button: 1, x, y } => {
                let (dx, dy) = if scroll.low_resolution {
                    ((x - 208).div_euclid(2), y.div_euclid(2))
                } else { (x - scroll.origin.0, y - scroll.origin.1) };
                if scroll.confirm_overwrite.is_none() && (20..110).contains(&dx) && (32..160).contains(&dy) {
                    scroll.select(((dy - 32) / 16) as usize);
                } else if (172..200).contains(&dy) {
                    if (15..57).contains(&dx) {
                        scroll.confirm();
                    }
                    if (63..102).contains(&dx) {
                        scroll.cancel();
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn submit(&mut self, rt: &mut Runtime) -> SlotResponse {
        let Some(scroll) = self.scroll.as_mut() else {
            return SlotResponse::Consumed;
        };
        let Some(index) = scroll.selected else {
            return SlotResponse::Consumed;
        };
        if scroll.action == SlotAction::Load {
            return SlotResponse::Load(index);
        }
        let result = rt.save_game_state().and_then(|bytes| {
            self.store.save(index, &scroll.draft, &bytes, rt.preferences_ref())
        });
        if let Err(error) = &result { rt.report_failure("save", error); }
        if self.finish(result) { SlotResponse::Saved } else { SlotResponse::Consumed }
    }

    pub fn store(&self) -> &SaveSlots {
        &self.store
    }

    pub fn finish(&mut self, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.scroll = None;
                true
            }
            Err(error) => {
                if let Some(scroll) = &mut self.scroll {
                    eprintln!("Save slot {:?} failed: {error}", scroll.action);
                    scroll.height = 0;
                    scroll.confirm_on_close = None;
                    scroll.confirm_overwrite = None;
                    scroll.error = Some(error);
                }
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "slot_dialog_tests.rs"]
mod low_resolution_tests;
