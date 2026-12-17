//! The source analogue/digital joystick scroll and button-release calibration.
use super::confirmation::{ConfirmationScroll, Kind};
use super::{FrontendAssets, FrontendSubscreen, FrontendUi};
use crate::gfx::FrameBuf;
use crate::joystick::RawJoystickState;
use crate::sdl::{Event, SC_DOWN, SC_UP};
use crate::sim::Runtime;
use sim_core::game_runtime::preferences::{InputDevice, JoystickCalibration, JoystickResponse};

pub(super) struct JoystickSetup {
    selected: JoystickResponse,
    present: bool,
    minimum: Option<[i16; 2]>,
    maximum: Option<[i16; 2]>,
    center: Option<[i16; 2]>,
    pending: Option<JoystickCalibration>,
    armed: bool,
    button_down: bool,
}

impl FrontendUi {
    pub(crate) fn open_desktop_settings(&mut self, rt: &Runtime) {
        self.joystick_setup = None;
        self.confirmation = None;
        self.open_settings(rt);
    }

    pub(crate) fn open_source_joystick(&mut self, rt: &Runtime) {
        self.settings_draft = None;
        self.subscreen = FrontendSubscreen::Settings;
        self.notice = None;
        self.joystick_setup = Some(JoystickSetup {
            selected: rt.preferences_ref().joystick_response,
            present: false,
            minimum: None,
            maximum: None,
            center: None,
            pending: None,
            armed: false,
            button_down: false,
        });
        self.confirmation = Some(ConfirmationScroll::new(Kind::Joystick));
    }

    pub(crate) fn joystick_setup_open(&self) -> bool {
        self.joystick_setup.is_some()
    }

    pub(crate) fn joystick_calibration_active(&self) -> bool {
        self.confirmation
            .as_ref()
            .is_some_and(|dialog| dialog.kind() == Kind::JoystickCalibration)
    }

    pub(super) fn handle_joystick_selection(
        &mut self,
        event: &Event,
        assets: &FrontendAssets,
    ) -> bool {
        if !self
            .confirmation
            .as_ref()
            .is_some_and(|dialog| dialog.kind() == Kind::Joystick && dialog.ready())
        {
            return false;
        }
        let Some(setup) = self.joystick_setup.as_mut() else {
            return false;
        };
        match event {
            Event::KeyDown {
                scancode: SC_UP | SC_DOWN,
                repeat: false,
                ..
            } => {
                setup.selected = if setup.selected == JoystickResponse::Analogue {
                    JoystickResponse::Digital
                } else {
                    JoystickResponse::Analogue
                };
                true
            }
            Event::MouseDown { button: 1, x, y } if (84..188).contains(x) => {
                let font = assets
                    .campaign_dialog_font
                    .as_ref()
                    .unwrap_or(&assets.campaign_font);
                let line = font.advance_y.max(1) as i32;
                let top = 296 - 2 * line;
                if (top..top + 2 * line).contains(y) {
                    setup.selected = if *y < top + line {
                        JoystickResponse::Analogue
                    } else {
                        JoystickResponse::Digital
                    };
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub(super) fn render_joystick_choices(&self, assets: &FrontendAssets, fb: &mut FrameBuf) {
        if !self
            .confirmation
            .as_ref()
            .is_some_and(|dialog| dialog.kind() == Kind::Joystick && dialog.ready())
        {
            return;
        }
        let Some(setup) = &self.joystick_setup else {
            return;
        };
        let font = assets
            .campaign_dialog_font
            .as_ref()
            .unwrap_or(&assets.campaign_font);
        let line = font.advance_y.max(1) as i32;
        for (index, response) in [JoystickResponse::Analogue, JoystickResponse::Digital]
            .into_iter()
            .enumerate()
        {
            let text = assets.text(437 + index);
            let width = (text.chars().count() * font.advance_x) as i32;
            let color = if response == setup.selected {
                [252, 252, 252]
            } else {
                [44, 32, 20]
            };
            fb.draw_bitmap_text_tinted(
                font,
                text,
                130 - width / 2,
                296 - 2 * line + index as i32 * line,
                Some(color),
            );
        }
        if !setup.present {
            fb.draw_bitmap_text_tinted(font, "NO JOYSTICK", 90, 313, Some([88, 64, 36]));
        }
    }

    /// Sample even when the previous profile used a mouse. A fresh button
    /// press records center, and release accepts only valid two-axis extents.
    pub(crate) fn observe_joystick_setup(&mut self, sample: Option<RawJoystickState>) {
        let Some(setup) = self.joystick_setup.as_mut() else {
            return;
        };
        setup.present = sample.is_some();
        let Some(raw) = sample else {
            setup.armed = false;
            setup.button_down = false;
            setup.minimum = None;
            setup.maximum = None;
            setup.center = None;
            setup.pending = None;
            if self
                .confirmation
                .as_ref()
                .is_some_and(|dialog| dialog.kind() == Kind::JoystickCalibration)
            {
                self.notice = Some(("JOYSTICK DISCONNECTED".into(), 5000));
                self.confirmation = Some(ConfirmationScroll::new(Kind::Joystick));
            }
            return;
        };
        if !self
            .confirmation
            .as_ref()
            .is_some_and(|dialog| dialog.kind() == Kind::JoystickCalibration && dialog.ready())
        {
            return;
        }
        let axes = [raw.roll, raw.pitch];
        setup.minimum = Some(
            setup
                .minimum
                .map_or(axes, |p| [p[0].min(axes[0]), p[1].min(axes[1])]),
        );
        setup.maximum = Some(
            setup
                .maximum
                .map_or(axes, |p| [p[0].max(axes[0]), p[1].max(axes[1])]),
        );
        let down = raw.buttons & 1 != 0;
        if !down && !setup.button_down {
            setup.armed = true;
        }
        if down && !setup.button_down && setup.armed {
            setup.center = Some(axes);
        }
        if !down
            && setup.button_down
            && let (Some(center), Some(minimum), Some(maximum)) =
                (setup.center.take(), setup.minimum, setup.maximum)
        {
            if (0..2).all(|axis| minimum[axis] < center[axis] && center[axis] < maximum[axis]) {
                setup.pending = Some(JoystickCalibration {
                    minimum,
                    center,
                    maximum,
                });
                if let Some(dialog) = &mut self.confirmation {
                    dialog.close(true);
                }
            } else {
                self.notice = Some(("ROTATE BOTH AXES AND RETRY".into(), 5000));
                setup.armed = false;
            }
        }
        setup.button_down = down;
    }

    pub(super) fn finish_joystick_dialog(&mut self, kind: Kind, choice: bool, rt: &mut Runtime) {
        let Some(setup) = self.joystick_setup.as_mut() else {
            self.subscreen = FrontendSubscreen::None;
            return;
        };
        if !choice {
            self.joystick_setup = None;
            self.subscreen = FrontendSubscreen::None;
            return;
        }
        if !setup.present {
            self.notice = Some(("NO JOYSTICK CONNECTED".into(), 5000));
            self.confirmation = Some(ConfirmationScroll::new(Kind::Joystick));
            return;
        }
        if kind == Kind::Joystick && setup.selected == JoystickResponse::Analogue {
            setup.minimum = None;
            setup.maximum = None;
            setup.center = None;
            setup.pending = None;
            setup.armed = false;
            setup.button_down = false;
            self.confirmation = Some(ConfirmationScroll::new(Kind::JoystickCalibration));
            return;
        }
        let mut prefs = rt.preferences();
        prefs.input_device = InputDevice::Joystick;
        prefs.joystick_response = setup.selected;
        if kind == Kind::JoystickCalibration {
            prefs.joystick_calibration = setup.pending;
        }
        match rt.apply_preferences(&prefs) {
            Ok(()) => {
                self.joystick_setup = None;
                self.subscreen = FrontendSubscreen::None;
            }
            Err(error) => {
                self.notice = Some((error, 5000));
                self.confirmation = Some(ConfirmationScroll::new(Kind::Joystick));
            }
        }
    }
}

#[cfg(test)]
#[path = "joystick_setup_tests.rs"]
mod tests;
