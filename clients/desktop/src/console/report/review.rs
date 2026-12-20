//! Review the same game frame that will be copied or saved.
use crate::console::screenshot::{Clipboard, Screenshot};
use crate::gfx::FrameBuf;
use crate::sdl::{self, Event};

pub(crate) struct Review {
    url: String,
    shot: Option<Screenshot>,
    notice: String,
    save_instead: bool,
}

impl Review {
    pub(crate) fn new(url: String) -> Self {
        Self {
            url,
            shot: None,
            save_instead: false,
            notice:
                "Check the image before sharing. Keep passwords, invites and game files private."
                    .into(),
        }
    }

    fn buttons(&self) -> [(i32, i32, i32, &'static str); 3] {
        let (key, label) = if self.save_instead {
            (sdl::SC_S, "[S] Save screenshot")
        } else {
            (sdl::SC_C, "[C] Copy screenshot")
        };
        [
            (16, 216, key, label),
            (244, 228, sdl::SC_RETURN, "[Enter] Open GitHub issue"),
            (484, 140, sdl::SC_ESCAPE, "[Esc] Back to game"),
        ]
    }

    pub(crate) fn draw(&mut self, frame: &FrameBuf, panel: &mut FrameBuf, gold: u32, cream: u32) {
        let shot = self.shot.get_or_insert_with(|| Screenshot::capture(frame));
        panel.draw_tiny_text("Report a bug", 16, 14, gold);
        panel.draw_tiny_text("Review the public issue before publishing", 378, 14, cream);
        shot.preview(panel);
        panel.draw_tiny_text(&self.notice, 16, 240, cream);
        let paste = if cfg!(target_os = "macos") {
            "Cmd+V"
        } else {
            "Ctrl+V"
        };
        panel.draw_tiny_text(
            &if self.save_instead {
                "Attach the saved PNG in the issue description on GitHub.".to_owned()
            } else {
                format!("Paste into the issue with {paste}. Pasting uploads the image to GitHub.")
            },
            16,
            255,
            cream,
        );
        for (x, width, key, label) in self.buttons() {
            if key == sdl::SC_RETURN {
                panel.fill_rect(x, 277, width, 26, 132, 92, 34, 255);
                panel.draw_rect_outline(x, 277, width, 26, gold);
            } else {
                panel.fill_rect(x, 277, width, 26, 63, 48, 34, 255);
            }
            panel.draw_tiny_text(label, x + (width - label.len() as i32 * 6) / 2, 286, cream);
        }
    }

    // None keeps the review open, including when the clipboard is unavailable.
    pub(crate) fn handle(
        &mut self,
        event: &Event,
        clipboard: &mut Clipboard,
    ) -> Option<Result<(), String>> {
        let action = match *event {
            Event::KeyDown {
                scancode,
                repeat: false,
                ..
            } => scancode,
            Event::MouseDown {
                button: 1,
                x,
                y: 277..=302,
            } => {
                self.buttons()
                    .iter()
                    .find(|&&(left, w, _, _)| (left..left + w).contains(&x))?
                    .2
            }
            _ => return None,
        };
        if action == sdl::SC_ESCAPE {
            return Some(Ok(()));
        }
        let shot = self.shot.as_ref()?;
        match action {
            sdl::SC_RETURN => return Some(super::open(&self.url).map(|_| ())),
            sdl::SC_C => {
                self.save_instead = clipboard.copy(shot).is_err();
                self.notice = if self.save_instead {
                    "Copy unavailable. Save the PNG in Reports or open GitHub without copying."
                } else {
                    "Copied. Open the GitHub issue when ready."
                }
                .into();
            }
            sdl::SC_S if self.save_instead => {
                self.notice = match shot.save(&super::directory()) {
                    Ok(name) => format!("Saved {name} in Reports."),
                    Err(_) => {
                        "Could not save in Reports. Check disk space and write access.".into()
                    }
                };
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_action_without_a_preview_and_no_copy_on_repeat_or_cancel() {
        let mut console = crate::console::QuakeConsole::new();
        let key = |scancode, repeat| Event::KeyDown {
            scancode,
            repeat,
            keycode: 0,
        };
        console.handle(&key(sdl::SC_F9, false), &[]);
        assert!(console.open && console.reporting());
        console.handle(&key(sdl::SC_RETURN, false), &[]);
        assert!(console.reporting());
        let mut frame = FrameBuf::new(640, 480);
        frame.clear(0xff123456);
        console.render(&[], &mut frame);
        let preview = frame.pixels.clone();
        frame.clear(0xff778899);
        console.render(&[], &mut frame);
        assert_eq!(&frame.pixels[..320 * 640], &preview[..320 * 640]);
        assert_eq!(frame.pixels[100 * 640 + 320], 0xff123456);
        console.handle(&key(sdl::SC_RETURN, true), &[]);
        assert!(console.reporting());
        console.handle(&key(sdl::SC_ESCAPE, false), &[]);
        assert!(!console.open && !console.reporting());
    }
}
