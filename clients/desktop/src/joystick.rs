//! Adapt SDL joystick state to the desktop's existing flight and menu inputs.

use crate::keyboard::scancode;
use crate::sdl::{Event, SC_ESCAPE, SC_P, SC_RETURN};
use sim_core::game_runtime::preferences::{
    InputDevice, JoystickCalibration, JoystickResponse, PlayerPreferences,
};
use std::collections::VecDeque;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RawJoystickState {
    pub roll: i16,
    pub pitch: i16,
    pub strafe: i16,
    pub throttle: i16,
    pub menu_x: i16,
    pub menu_y: i16,
    pub buttons: u16,
    pub lt: i16,
    pub rt: i16,
    pub standard: u16,
}

#[derive(Clone, Copy)]
pub struct JoystickFlight {
    pub roll: i8,
    pub pitch: i8,
    pub strafe: i8,
    pub throttle: i8,
}

pub struct InputContext {
    pub focused: bool,
    pub steering: bool,
    pub in_mission: bool,
    pub pointer: (i32, i32),
    pub elapsed_us: u64,
    pub spells: bool,
    pub map: bool,
    pub console: bool,
    pub menu_height: i32,
}

#[derive(Clone, Copy)]
enum Action {
    Key(i32),
    Mouse(u8),
}

impl Action {
    fn event(self, pressed: bool, (x, y): (i32, i32)) -> Event {
        match (self, pressed) {
            (Self::Key(scancode), true) => Event::KeyDown {
                scancode,
                keycode: 0,
                repeat: false,
            },
            (Self::Key(scancode), false) => Event::KeyUp {
                scancode,
                keycode: 0,
            },
            (Self::Mouse(button), true) => Event::MouseDown { button, x, y },
            (Self::Mouse(button), false) => Event::MouseUp { button, x, y },
        }
    }
}

#[derive(Default)]
pub struct JoystickInput {
    active: bool,
    buttons: u16,
    routes: [Option<Action>; 16],
    pub trigger_held: [bool; 2],
    pub trigger_pressed: [bool; 2],
    stick_step: (i32, i32),
    pointer_remainder: (i32, i32),
}

impl JoystickInput {
    pub fn update(
        &mut self,
        raw: Option<RawJoystickState>,
        prefs: &PlayerPreferences,
        input: InputContext,
        events: &mut VecDeque<Event>,
    ) -> Option<JoystickFlight> {
        if let Some(raw) = raw.filter(|state| state.standard != 0) {
            return self.update_standard(raw, prefs, input, events);
        }
        self.trigger_held = [false; 2];
        self.trigger_pressed = [false; 2];
        let active = raw.is_some() && input.focused && prefs.input_device == InputDevice::Joystick;
        let raw = raw.unwrap_or_default();
        let mut pointer = input.pointer;
        let axis = |value, index| configured_axis(value, index, prefs);
        if active && !input.steering {
            self.pointer_remainder.0 += i32::from(axis(raw.menu_x, 0)) * input.elapsed_us as i32;
            self.pointer_remainder.1 += i32::from(axis(raw.menu_y, 1)) * input.elapsed_us as i32;
            const MOUSE_SCALE: i32 = 250_000;
            pointer.0 = (pointer.0 + self.pointer_remainder.0 / MOUSE_SCALE).clamp(0, 639);
            pointer.1 = (pointer.1 + self.pointer_remainder.1 / MOUSE_SCALE).clamp(0, 479);
            self.pointer_remainder.0 %= MOUSE_SCALE;
            self.pointer_remainder.1 %= MOUSE_SCALE;
            let (dx, dy) = (pointer.0 - input.pointer.0, pointer.1 - input.pointer.1);
            if dx != 0 || dy != 0 {
                events.push_back(Event::MouseMotion {
                    x: pointer.0,
                    y: pointer.1,
                    dx,
                    dy,
                });
            }
        } else {
            self.pointer_remainder = (0, 0);
        }

        let routes = [
            Some(Action::Mouse(1)),
            Some(Action::Mouse(3)),
            if input.in_mission {
                scancode(prefs.keys[4]).map(Action::Key)
            } else {
                Some(Action::Key(SC_RETURN))
            },
            input
                .in_mission
                .then(|| scancode(prefs.keys[5]).map(Action::Key))
                .flatten(),
            Some(Action::Key(SC_ESCAPE)),
            input.in_mission.then_some(Action::Key(SC_P)),
        ];
        for (index, route) in routes.into_iter().chain([None; 10]).enumerate() {
            let mask = 1 << index;
            let down = raw.buttons & mask != 0;
            if (!active || !down)
                && let Some(old) = self.routes[index].take()
            {
                events.push_back(old.event(false, pointer));
            }
            if active
                && self.active
                && down
                && self.buttons & mask == 0
                && let Some(action) = route
            {
                self.routes[index] = Some(action);
                events.push_back(action.event(true, pointer));
            }
        }
        self.active = active;
        self.buttons = raw.buttons;
        (active && input.steering).then(|| JoystickFlight {
            roll: axis(raw.roll, 0),
            pitch: -axis(raw.pitch, 1),
            strafe: normalize_axis(raw.strafe, prefs.joystick_dead_zone),
            throttle: -normalize_axis(raw.throttle, prefs.joystick_dead_zone),
        })
    }
}

pub const A: u16 = 1 << 0;
pub const B: u16 = 1 << 1;
pub const X: u16 = 1 << 2;
pub const Y: u16 = 1 << 3;
pub const LB: u16 = 1 << 4;
pub const RB: u16 = 1 << 5;
pub const VIEW: u16 = 1 << 6;
pub const START: u16 = 1 << 7;
pub const L3: u16 = 1 << 8;
pub const R3: u16 = 1 << 9;
pub const UP: u16 = 1 << 10;
pub const DOWN: u16 = 1 << 11;
pub const LEFT: u16 = 1 << 12;
pub const RIGHT: u16 = 1 << 13;
pub const CYCLE_LEFT: i32 = 512;
pub const CYCLE_RIGHT: i32 = 513;
pub const MARK: i32 = 514;
pub const RECOVER: i32 = 515;
pub const SNAP_UP: i32 = 516;
pub const SNAP_DOWN: i32 = 517;
pub const SNAP_LEFT: i32 = 518;
pub const SNAP_RIGHT: i32 = 519;

pub fn snap(
    pointer: (i32, i32),
    direction: (i32, i32),
    targets: &[(i32, i32)],
) -> Option<(i32, i32)> {
    targets
        .iter()
        .copied()
        .filter_map(|point| {
            let delta = (point.0 - pointer.0, point.1 - pointer.1);
            let ahead = delta.0 * direction.0 + delta.1 * direction.1;
            let across = (delta.0 * direction.1 - delta.1 * direction.0).abs();
            (ahead > 0).then_some((ahead + across * 3, point))
        })
        .min_by_key(|(score, _)| *score)
        .map(|(_, point)| point)
}

pub fn direction(key: i32) -> Option<(i32, i32)> {
    match key {
        SNAP_UP => Some((0, -1)),
        SNAP_DOWN => Some((0, 1)),
        SNAP_LEFT => Some((-1, 0)),
        SNAP_RIGHT => Some((1, 0)),
        _ => None,
    }
}

fn stick(x: i16, y: i16) -> (f32, f32) {
    let (x, y) = (f32::from(x) / 32767.0, f32::from(y) / 32767.0);
    let radius = x.hypot(y);
    if radius <= 0.15 {
        return (0.0, 0.0);
    }
    let factor = ((radius - 0.15) / 0.85).min(1.0) / radius;
    (x * factor, y * factor)
}

impl JoystickInput {
    fn update_standard(
        &mut self,
        raw: RawJoystickState,
        prefs: &PlayerPreferences,
        input: InputContext,
        events: &mut VecDeque<Event>,
    ) -> Option<JoystickFlight> {
        use crate::sdl::*;
        let active = input.focused;
        let buttons = if active { raw.buttons } else { 0 };
        let chord = L3 | R3;
        let edge = buttons & !self.buttons;
        let triggers = [active && raw.lt > 6553, active && raw.rt > 6553];
        self.trigger_pressed = [
            triggers[0] && !self.trigger_held[0],
            triggers[1] && !self.trigger_held[1],
        ];
        self.trigger_held = triggers;
        if buttons & chord == chord && self.buttons & chord != chord {
            let action = Action::Key(SC_F10);
            events.push_back(action.event(true, input.pointer));
            events.push_back(action.event(false, input.pointer));
        }
        let (lx, ly) = stick(raw.strafe, raw.throttle);
        let (rx, ry) = stick(raw.roll, raw.pitch);
        let mut pointer = input.pointer;
        let flight = input.steering && !input.console;
        if active && !flight && !input.spells && !input.console {
            let (mx, my) = stick(raw.menu_x, raw.menu_y);
            let us = input.elapsed_us.min(100_000) as i32;
            self.pointer_remainder.0 += (mx * 127.0) as i32 * us;
            self.pointer_remainder.1 += (my * 127.0) as i32 * us;
            const SCALE: i32 = 250_000;
            pointer.0 = (pointer.0 + self.pointer_remainder.0 / SCALE).clamp(0, 639);
            pointer.1 =
                (pointer.1 + self.pointer_remainder.1 / SCALE).clamp(0, input.menu_height - 1);
            self.pointer_remainder.0 %= SCALE;
            self.pointer_remainder.1 %= SCALE;
            let (dx, dy) = (pointer.0 - input.pointer.0, pointer.1 - input.pointer.1);
            if dx != 0 || dy != 0 {
                events.push_back(Event::MouseMotion {
                    x: pointer.0,
                    y: pointer.1,
                    dx,
                    dy,
                });
            }
        }
        let key = |slot: usize| scancode(prefs.keys[slot]).map(Action::Key);
        let routes = [
            if flight {
                Some(Action::Key(RECOVER))
            } else if input.console {
                Some(Action::Key(SC_RETURN))
            } else {
                Some(Action::Mouse(1))
            },
            Some(Action::Key(if flight { SC_BACKSPACE } else { SC_ESCAPE })),
            if input.in_mission && (flight || input.spells) {
                key(5)
            } else {
                Some(Action::Mouse(3))
            },
            if input.spells {
                Some(Action::Key(MARK))
            } else {
                key(4).filter(|_| flight || input.map)
            },
            if input.map {
                key(6)
            } else {
                flight.then_some(Action::Key(CYCLE_LEFT))
            },
            flight.then_some(Action::Key(CYCLE_RIGHT)),
            key(4).filter(|_| flight || input.map),
            input.in_mission.then_some(Action::Key(SC_P)),
            if flight && buttons & chord != chord {
                Some(Action::Key(SC_BACKSPACE))
            } else {
                None
            },
            None,
            Some(Action::Key(if flight && !input.map {
                SC_O
            } else if input.spells || input.console {
                SC_UP
            } else {
                SNAP_UP
            })),
            (!flight || input.map).then_some(Action::Key(if input.spells || input.console {
                SC_DOWN
            } else {
                SNAP_DOWN
            })),
            (!flight || input.map).then_some(Action::Key(if input.spells || input.console {
                SC_LEFT
            } else {
                SNAP_LEFT
            })),
            (!flight || input.map).then_some(Action::Key(if input.spells || input.console {
                SC_RIGHT
            } else {
                SNAP_RIGHT
            })),
            None,
            None,
        ];
        for (index, route) in routes.into_iter().enumerate() {
            let mask = 1 << index;
            if buttons & mask == 0
                && let Some(action) = self.routes[index].take()
            {
                events.push_back(action.event(false, pointer));
            }
            if edge & mask != 0
                && let Some(action) = route
            {
                self.routes[index] = Some(action);
                events.push_back(action.event(true, pointer));
            }
        }
        let step = if input.spells && active {
            (
                if lx.abs() > 0.45 {
                    lx.signum() as i32
                } else {
                    0
                },
                if ly.abs() > 0.45 {
                    ly.signum() as i32
                } else {
                    0
                },
            )
        } else {
            (0, 0)
        };
        for ((step, old), (negative, positive)) in [
            ((step.0, self.stick_step.0), (SC_LEFT, SC_RIGHT)),
            ((step.1, self.stick_step.1), (SC_UP, SC_DOWN)),
        ] {
            if step != 0 && step != old {
                let action = Action::Key(if step < 0 { negative } else { positive });
                events.push_back(action.event(true, pointer));
                events.push_back(action.event(false, pointer));
            }
        }
        self.stick_step = step;
        self.active = active;
        self.buttons = buttons;
        let curve = |axis: f32| (axis * axis.abs().powf(0.4) * 127.0).round() as i8;
        (active && flight && (lx != 0.0 || ly != 0.0 || rx != 0.0 || ry != 0.0)).then(|| {
            JoystickFlight {
                roll: curve(rx),
                pitch: curve(if prefs.invert_mouse { ry } else { -ry }),
                throttle: (-ly * 127.0).round() as i8,
                strafe: (lx * 127.0).round() as i8,
            }
        })
    }
}

fn configured_axis(value: i16, index: usize, prefs: &PlayerPreferences) -> i8 {
    let calibration = prefs.joystick_calibration;
    match (prefs.joystick_response, calibration) {
        (JoystickResponse::Analogue, None) => normalize_axis(value, prefs.joystick_dead_zone),
        (JoystickResponse::Analogue, Some(calibration)) => {
            calibrated_axis(value, index, calibration, prefs.joystick_dead_zone)
        }
        (JoystickResponse::Digital, calibration) => {
            let (min, center, max) = calibration.map_or((-32768, 0, 32767), |c| {
                (
                    i32::from(c.minimum[index]),
                    i32::from(c.center[index]),
                    i32::from(c.maximum[index]),
                )
            });
            let value = i32::from(value);
            if value < ((min + center) >> 1) {
                -127
            } else if value > ((max + center) >> 1) {
                127
            } else {
                0
            }
        }
    }
}

// sub_8BBE0's calibrated analogue axis uses one eighth of each side as
// the center dead region and saturates at the seven-eighths point.
fn calibrated_axis(
    value: i16,
    index: usize,
    calibration: JoystickCalibration,
    dead_zone: u8,
) -> i8 {
    let center = i32::from(calibration.center[index]);
    let delta = i32::from(value) - center;
    let extent = if delta < 0 {
        center - i32::from(calibration.minimum[index])
    } else {
        i32::from(calibration.maximum[index]) - center
    };
    let (dead, span) = if dead_zone == 15 {
        let dead = if delta < 0 {
            (extent + 7) / 8
        } else {
            extent / 8
        };
        (dead, (extent - 2 * dead).max(1))
    } else {
        // An explicitly edited desktop dead zone remains operational after
        // calibration; the untouched default follows the source arithmetic.
        let dead = extent * i32::from(dead_zone) / 100;
        (dead, (extent - dead).max(1))
    };
    (delta.signum() * ((delta.abs() - dead).max(0) * 127 / span).min(127)) as i8
}

#[cfg(test)]
#[path = "joystick_tests.rs"]
mod tests;

fn normalize_axis(value: i16, dead_zone: u8) -> i8 {
    let value = i32::from(value);
    let range = i32::from(i16::MAX);
    let dead_zone = i32::from(dead_zone) * range / 100;
    let magnitude = (value.abs().min(range) - dead_zone).max(0);
    (value.signum() * magnitude * 127 / (range - dead_zone)) as i8
}
