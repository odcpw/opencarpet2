//! Optional semantic menu cache for standalone games.
use crate::gfx::{FrameBuf, pack_rgba};
use serde::Deserialize;
use std::path::Path;

pub(super) use crate::menu_action::MenuAction as Action;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Button {
    action: Action,
    label: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Screen {
    background: [u8; 4],
    button: [u8; 4],
    hover: [u8; 4],
    text: [u8; 4],
    buttons: Vec<Button>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Menu {
    schema: String,
    startup: Screen,
    campaign: Screen,
    pause: Screen,
}

impl Menu {
    pub(super) fn load(root: &Path) -> Result<Self, String> {
        let path = root.join("manifest.json");
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("read authored menu cache {}: {e}", path.display()))?;
        if bytes.len() > 1024 * 1024 {
            return Err(format!(
                "authored menu cache {} exceeds 1 MiB",
                path.display()
            ));
        }
        let menu: Self = serde_json::from_slice(&bytes)
            .map_err(|e| format!("parse authored menu cache {}: {e}", path.display()))?;
        menu.validate()
            .map_err(|e| format!("authored menu cache {}: {e}", path.display()))?;
        Ok(menu)
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != "authored-menu-cache/v1" {
            return Err(format!("unsupported schema {:?}", self.schema));
        }
        for (name, screen) in [
            ("startup", &self.startup),
            ("campaign", &self.campaign),
            ("pause", &self.pause),
        ] {
            if screen.buttons.is_empty() || screen.buttons.len() > 32 {
                return Err(format!("{name} must contain 1..=32 buttons"));
            }
            for button in &screen.buttons {
                let valid_action = match name {
                    "startup" => matches!(
                        button.action,
                        Action::PlayGame | Action::LoadGame | Action::Quit
                    ),
                    "campaign" => matches!(
                        button.action,
                        Action::LaunchMission | Action::SaveGame | Action::LoadGame | Action::Quit
                    ),
                    _ => matches!(
                        button.action,
                        Action::PlayGame | Action::SaveGame | Action::LoadGame | Action::Quit
                    ),
                };
                if !valid_action {
                    return Err(format!("{name} has unsupported action {:?}", button.action));
                }
                if button.label.is_empty()
                    || !button.label.is_ascii()
                    || button.label.bytes().any(|b| b.is_ascii_control())
                    || button.x < 0
                    || button.y < 0
                    || button.width < 8
                    || button.height < 9
                    || button.x.checked_add(button.width).is_none_or(|x| x > 320)
                    || button.y.checked_add(button.height).is_none_or(|y| y > 200)
                    || button.label.len().saturating_mul(6) > (button.width - 4) as usize
                {
                    return Err(format!(
                        "{name} button {:?} has invalid label or bounds",
                        button.action
                    ));
                }
            }
        }
        Ok(())
    }

    fn screen(&self, mode: &str) -> Option<&Screen> {
        match mode {
            "title" => Some(&self.startup),
            "campaign" => Some(&self.campaign),
            "paused" => Some(&self.pause),
            _ => None,
        }
    }

    fn hit_index(&self, mode: &str, x: i32, y: i32) -> Option<usize> {
        self.screen(mode)?
            .buttons
            .iter()
            .rposition(|b| x >= b.x && y >= b.y && x < b.x + b.width && y < b.y + b.height)
    }

    pub(super) fn press(&self, mode: &str, x: i32, y: i32) -> Option<usize> {
        self.hit_index(mode, x, y)
    }

    pub(super) fn release(&self, mode: &str, pressed: usize, x: i32, y: i32) -> Option<Action> {
        (self.hit_index(mode, x, y) == Some(pressed))
            .then(|| self.screen(mode)?.buttons.get(pressed).map(|b| b.action))?
    }

    #[cfg(test)]
    fn hit(&self, mode: &str, x: i32, y: i32) -> Option<Action> {
        let index = self.hit_index(mode, x, y)?;
        self.screen(mode)?.buttons.get(index).map(|b| b.action)
    }

    pub(super) fn draw(&self, mode: &str, frame: &mut FrameBuf, pointer: (i32, i32)) -> bool {
        let Some(screen) = self.screen(mode) else {
            return false;
        };
        let [r, g, b, a] = screen.background;
        frame.fill_rect(0, 0, 320, 200, r, g, b, a);
        let hovered = self.hit_index(mode, pointer.0, pointer.1);
        for (index, button) in screen.buttons.iter().enumerate() {
            let [r, g, b, a] = if hovered == Some(index) {
                screen.hover
            } else {
                screen.button
            };
            frame.fill_rect(button.x, button.y, button.width, button.height, r, g, b, a);
            let [r, g, b, a] = screen.text;
            frame.draw_tiny_text(
                &button.label,
                button.x + 2,
                button.y + (button.height - 7) / 2,
                pack_rgba(r, g, b, a),
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_menu_draws_bound_colors_and_hits_semantic_actions() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/salt-meadow/menu");
        let menu = Menu::load(&root).unwrap();
        assert_eq!(menu.hit("title", 41, 91), Some(Action::PlayGame));
        assert_eq!(menu.hit("title", 39, 91), None);
        assert_eq!(menu.hit("campaign", 41, 91), Some(Action::LaunchMission));
        assert_eq!(menu.hit("paused", 41, 91), Some(Action::PlayGame));
        assert_eq!(menu.hit("playing", 41, 91), None);
        let pressed = menu.press("title", 41, 91).unwrap();
        assert_eq!(
            menu.release("title", pressed, 41, 91),
            Some(Action::PlayGame)
        );
        assert_eq!(menu.release("title", pressed, 41, 113), None);
        let mut frame = FrameBuf::new(320, 200);
        assert!(menu.draw("title", &mut frame, (41, 91)));
        assert_eq!(frame.pixels[91 * 320 + 41], pack_rgba(116, 153, 103, 255));
        assert_ne!(frame.pixels[95 * 320 + 43], pack_rgba(116, 153, 103, 255));
        frame.clear(pack_rgba(0, 0, 0, 255));
        assert!(menu.draw("paused", &mut frame, (-1, -1)));
        assert_eq!(frame.pixels[0], pack_rgba(7, 16, 13, 255));
    }
    #[test]
    fn explicit_missing_or_invalid_cache_is_rejected() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/salt-meadow");
        assert!(
            Menu::load(&root.join("no-such-menu"))
                .err()
                .unwrap()
                .contains("read authored menu cache")
        );
        let mut menu: Menu = serde_json::from_slice(include_bytes!(
            "../../../games/salt-meadow/menu/manifest.json"
        ))
        .unwrap();
        menu.startup.buttons[0].width = 0;
        assert!(menu.validate().unwrap_err().contains("bounds"));
        menu.startup.buttons[0].width = 200;
        menu.startup.buttons[0].action = Action::SaveGame;
        assert!(menu.validate().unwrap_err().contains("unsupported action"));
    }
}
