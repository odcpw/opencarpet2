//! Source-timed scrolls for campaign restart, title exit and player name.
use super::{FrontendAssets, FrontendSubscreen, FrontendUi};
use crate::gfx::{FrameBuf, wrap_framed_text};
use crate::sdl::{Event, SC_ESCAPE, SC_RETURN};
use crate::sim::Runtime;
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    CampaignReset,
    Quit,
    PlayerName,
    Joystick,
    JoystickCalibration,
}

struct Recipe {
    x: i32,
    y: i32,
    height: i32,
    text: usize,
    scroll: usize,
    ok: usize,
    cancel: usize,
}

impl Kind {
    fn recipe(self) -> Recipe {
        match self {
            Self::CampaignReset => Recipe {
                x: 37,
                y: 348,
                height: 60,
                text: 467,
                scroll: 254,
                ok: 257,
                cancel: 255,
            },
            Self::Quit => Recipe {
                x: 356,
                y: 26,
                height: 80,
                text: 407,
                scroll: 72,
                ok: 70,
                cancel: 68,
            },
            Self::PlayerName => Recipe {
                x: 356,
                y: 112,
                height: 80,
                text: 420,
                scroll: 72,
                ok: 70,
                cancel: 68,
            },
            Self::Joystick => Recipe {
                x: 74,
                y: 246,
                height: 100,
                text: 411,
                scroll: 72,
                ok: 70,
                cancel: 68,
            },
            Self::JoystickCalibration => Recipe {
                x: 74,
                y: 246,
                height: 100,
                text: 439,
                scroll: 72,
                ok: 70,
                cancel: 68,
            },
        }
    }
}

pub(super) struct ConfirmationScroll {
    kind: Kind,
    height: i32,
    elapsed_us: u64,
    choice: Option<bool>,
}

impl ConfirmationScroll {
    pub(super) fn new(kind: Kind) -> Self {
        Self {
            kind,
            height: 0,
            elapsed_us: 0,
            choice: None,
        }
    }

    pub(super) fn kind(&self) -> Kind {
        self.kind
    }
    pub(super) fn ready(&self) -> bool {
        self.height >= self.kind.recipe().height && self.choice.is_none()
    }
    pub(super) fn close(&mut self, choice: bool) {
        if self.ready() {
            self.choice = Some(choice);
        }
    }

    pub(super) fn handle(&mut self, event: &Event, assets: &FrontendAssets) -> bool {
        if !matches!(
            event,
            Event::KeyDown { .. }
                | Event::TextInput(_)
                | Event::MouseDown { .. }
                | Event::MouseUp { .. }
                | Event::MouseWheel { .. }
        ) {
            return false;
        }
        let recipe = self.kind.recipe();
        if self.height < recipe.height || self.choice.is_some() {
            return true;
        }
        match event {
            Event::KeyDown {
                scancode: SC_RETURN,
                repeat: false,
                ..
            } if self.kind != Kind::JoystickCalibration => self.choice = Some(true),
            Event::KeyDown {
                scancode: SC_ESCAPE,
                repeat: false,
                ..
            } => self.choice = Some(false),
            Event::MouseDown { button: 1, x, y } => {
                let sprites = if self.kind != Kind::CampaignReset {
                    &assets.startup_sprites
                } else {
                    &assets.campaign_sprites
                };
                for (selector, confirm, bx) in [
                    (recipe.ok, true, recipe.x + 15),
                    (recipe.cancel, false, recipe.x + 63),
                ] {
                    if confirm && self.kind == Kind::JoystickCalibration {
                        continue;
                    }
                    if let Some(sprite) = sprites.get(&selector) {
                        let by = recipe.y + recipe.height - sprite.height as i32;
                        if (bx..bx + sprite.width as i32).contains(x)
                            && (by..by + sprite.height as i32).contains(y)
                        {
                            self.choice = Some(confirm);
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn advance(&mut self, elapsed_us: u64) -> Option<bool> {
        self.elapsed_us = self.elapsed_us.saturating_add(elapsed_us);
        let target = self.kind.recipe().height;
        while self.elapsed_us >= 33_333 {
            self.elapsed_us -= 33_333;
            if let Some(choice) = self.choice {
                self.height -= 16;
                if self.height < 0 {
                    return Some(choice);
                }
            } else {
                self.height = match self.height {
                    0 => 1,
                    n if n < target => (n + 16).min(target),
                    _ => target,
                };
            }
        }
        None
    }

    pub(super) fn render(
        &self,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        mouse: (i32, i32),
        name: Option<&str>,
    ) {
        let recipe = self.kind.recipe();
        let sprites = if self.kind != Kind::CampaignReset {
            &assets.startup_sprites
        } else {
            &assets.campaign_sprites
        };
        let (x, y) = (recipe.x, recipe.y);
        fb.fill_rect(x + 10, y + 10, 92, self.height, 168, 144, 116, 255);
        if let Some(roll) = sprites.get(&recipe.scroll) {
            fb.blit_rgba(roll, x, y);
            fb.blit_rgba(roll, x, y + self.height);
        }
        if self.height > 17 {
            let font = assets
                .campaign_dialog_font
                .as_ref()
                .unwrap_or(&assets.campaign_font);
            for (i, line) in wrap_framed_text(assets.text(recipe.text), 4, 92, false)
                .iter()
                .enumerate()
            {
                fb.draw_bitmap_text_tinted(
                    font,
                    line,
                    x + 56 - 2 * line.len() as i32,
                    y + 13 + i as i32 * 9,
                    Some([88, 64, 36]),
                );
            }
        }
        if self.height >= recipe.height {
            for (selector, bx) in [(recipe.ok, x + 15), (recipe.cancel, x + 63)] {
                if selector == recipe.ok && self.kind == Kind::JoystickCalibration {
                    continue;
                }
                if let Some(sprite) = sprites.get(&selector) {
                    let by = y + recipe.height - sprite.height as i32;
                    let hover = (bx..bx + sprite.width as i32).contains(&mouse.0)
                        && (by..by + sprite.height as i32).contains(&mouse.1);
                    fb.blit_rgba(
                        sprites
                            .get(&(selector + usize::from(hover)))
                            .unwrap_or(sprite),
                        bx,
                        by,
                    );
                }
            }
        }
        if self.kind == Kind::PlayerName
            && self.height > recipe.height / 2
            && let Some(name) = name
        {
            let font = assets
                .campaign_dialog_font
                .as_ref()
                .unwrap_or(&assets.campaign_font);
            let text = format!("{name}_");
            let width = (text.chars().count() * font.advance_x) as i32;
            fb.draw_bitmap_text_tinted(
                font,
                &text,
                x + 56 - width / 2,
                y + recipe.height / 2,
                Some([88, 64, 36]),
            );
        }
        fb.blit_rgba(&assets.lang_cursor, mouse.0, mouse.1);
    }
}

impl FrontendUi {
    pub(crate) fn open_quit(&mut self) {
        self.subscreen = FrontendSubscreen::ConfirmQuit;
        self.confirmation = Some(ConfirmationScroll::new(Kind::Quit));
    }
    pub(crate) fn open_player_name(&mut self) {
        self.confirmation = Some(ConfirmationScroll::new(Kind::PlayerName));
    }
    pub(crate) fn confirmation_open(&self) -> bool {
        self.confirmation.is_some()
    }
    pub(crate) fn reset_dialog_open(&self) -> bool {
        self.confirmation
            .as_ref()
            .is_some_and(|dialog| dialog.kind == Kind::CampaignReset)
    }
    pub(crate) fn handle_confirmation(&mut self, event: &Event, assets: &FrontendAssets) -> bool {
        if self.handle_joystick_selection(event, assets) {
            return true;
        }
        let edit_name = self.confirmation.as_ref().is_some_and(|dialog| {
            dialog.kind == Kind::PlayerName
                && dialog.height > dialog.kind.recipe().height / 2
                && dialog.choice.is_none()
        });
        if edit_name {
            match event {
                Event::TextInput(text) => self.edit_player_name(text),
                Event::KeyDown {
                    scancode: crate::sdl::SC_BACKSPACE | crate::sdl::SC_DELETE,
                    ..
                } => self.backspace_player_name(),
                _ => {}
            }
        }
        self.confirmation
            .as_mut()
            .is_some_and(|dialog| dialog.handle(event, assets))
    }
    // Keep the existing non-desktop consumer's map-only adapter compatible;
    // quit uses the common confirmation methods above.
    pub(crate) fn handle_reset_dialog(&mut self, event: &Event, assets: &FrontendAssets) -> bool {
        self.confirmation
            .as_mut()
            .filter(|dialog| dialog.kind == Kind::CampaignReset)
            .is_some_and(|dialog| dialog.handle(event, assets))
    }
    pub(crate) fn advance_reset_dialog(
        &mut self,
        elapsed_us: u64,
        rt: &mut Runtime,
        assets: &FrontendAssets,
    ) {
        if self
            .confirmation
            .as_ref()
            .is_some_and(|dialog| dialog.kind == Kind::CampaignReset)
        {
            self.advance_confirmation(elapsed_us, rt, assets);
        }
    }
    /// Returns true only after a confirmed quit has finished closing.
    pub(crate) fn advance_confirmation(
        &mut self,
        elapsed_us: u64,
        rt: &mut Runtime,
        assets: &FrontendAssets,
    ) -> bool {
        let Some(dialog) = self.confirmation.as_mut() else {
            return false;
        };
        let Some(choice) = dialog.advance(elapsed_us) else {
            return false;
        };
        let kind = dialog.kind;
        self.confirmation = None;
        match (kind, choice) {
            (Kind::Quit, true) => return true,
            (Kind::Quit, false) => self.subscreen = FrontendSubscreen::None,
            (Kind::PlayerName, false) => self.subscreen = FrontendSubscreen::None,
            (Kind::PlayerName, true) => {
                self.commit_player_name(rt);
                if self.subscreen == FrontendSubscreen::PlayerName {
                    self.open_player_name();
                }
            }
            (Kind::CampaignReset, true) => {
                match rt.campaign_menu_cmd(&json!({"action":"reset_campaign"})) {
                    Ok(()) => self.reset_campaign_entry(rt, assets),
                    Err(error) => self.notice = Some((error, 5000)),
                }
            }
            (Kind::CampaignReset, false) => {}
            (Kind::Joystick | Kind::JoystickCalibration, choice) => {
                self.finish_joystick_dialog(kind, choice, rt)
            }
        }
        false
    }
}

#[cfg(test)]
#[path = "confirmation_tests.rs"]
mod tests;
