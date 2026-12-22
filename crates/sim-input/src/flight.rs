//! Physical controls shared by the native client and the browser input module.
//! Pointer coordinates are hundredths of a source pixel. Reading the axes
//! never consumes motion, including on catch-up turns.

#[derive(Clone, Copy, Default)]
pub struct FlightMouse {
    x: i32,
    y: i32,
}

impl FlightMouse {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn motion(&mut self, dx: i32, dy: i32, sensitivity: u16, low: bool) {
        self.move_by(f64::from(dx), f64::from(dy), sensitivity, low);
    }

    pub fn move_by(&mut self, dx: f64, dy: f64, sensitivity: u16, low: bool) -> bool {
        if !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        let scale = f64::from(sensitivity.clamp(10, 400));
        let step = |pos: i32, delta: f64, half: i32| {
            let value = f64::from(pos) + delta * scale;
            value.round().clamp(f64::from(-half), f64::from(half - 200)) as i32
        };
        let next = (
            step(self.x, dx, 32_000),
            step(self.y, dy, if low { 20_000 } else { 24_000 }),
        );
        let changed = (self.x, self.y) != next;
        (self.x, self.y) = next;
        changed
    }

    #[must_use]
    pub fn axes(&self, invert: bool, low: bool) -> (i8, i8) {
        let axis = |value: i32, half: i32| (value / 100 * 128 / half).clamp(-127, 127) as i8;
        (
            axis(self.x, 320),
            axis(
                if invert { self.y } else { -self.y },
                if low { 200 } else { 240 },
            ),
        )
    }

    /// Preserve sub-pixel motion for idle assistance before rounding to controls.
    #[must_use]
    pub fn observation(&self, invert: bool, low: bool) -> [u32; 2] {
        let bits = |v: i32, half: f32| (v as f32 * (128.0 / half)).clamp(-127.0, 127.0).to_bits();
        [
            bits(self.x, 32000.0),
            bits(
                if invert { self.y } else { -self.y },
                if low { 20000.0 } else { 24000.0 },
            ),
        ]
    }
}

#[must_use]
pub fn press_edges(before: [bool; 2], now: [bool; 2]) -> [bool; 2] {
    [now[0] && !before[0], now[1] && !before[1]]
}

#[must_use]
pub fn trigger(value: i16) -> bool {
    value > 6553
}

#[must_use]
pub fn stick(x: i16, y: i16) -> (f32, f32) {
    stick_with_dead_zone(x, y, 15)
}

#[must_use]
pub fn stick_with_dead_zone(x: i16, y: i16, percent: u8) -> (f32, f32) {
    let dead = f32::from(percent.min(75)) / 100.0;
    let (x, y) = (f32::from(x) / 32767.0, f32::from(y) / 32767.0);
    let radius = x.hypot(y);
    if radius <= dead {
        return (0.0, 0.0);
    }
    let factor = ((radius - dead) / (1.0 - dead)).min(1.0) / radius;
    (x * factor, y * factor)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StickFlight {
    pub roll: i8,
    pub pitch: i8,
    pub strafe: i8,
    pub throttle: i8,
}

impl StickFlight {
    #[must_use]
    pub fn sample((lx, ly): (f32, f32), (rx, ry): (f32, f32), invert: bool) -> Option<Self> {
        let curve = |axis: f32| (axis * axis.abs().powf(0.4) * 127.0).round() as i8;
        (lx != 0.0 || ly != 0.0 || rx != 0.0 || ry != 0.0).then(|| Self {
            roll: curve(rx),
            pitch: curve(if invert { ry } else { -ry }),
            throttle: (-ly * 127.0).round() as i8,
            strafe: (lx * 127.0).round() as i8,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_are_edges_and_independent_of_poll_rate() {
        let off = [false; 2];
        let left = [trigger(6554), trigger(6553)];
        assert_eq!(press_edges(off, left), [true, false]);
        for _ in 0..120 {
            assert_eq!(press_edges(left, left), off);
        }
        assert_eq!(press_edges(left, [true; 2]), [false, true]);
        assert_eq!(press_edges(left, off), off);
    }

    #[test]
    fn radial_dead_zone_and_pitch_direction() {
        assert!(StickFlight::sample(stick(250, 100), stick(0, 4000), false).is_none());
        let axes = |invert| StickFlight::sample(stick(0, -32767), stick(0, 32767), invert).unwrap();
        assert_eq!(axes(false).throttle, 127);
        assert_eq!(axes(false).pitch, -127);
        assert_eq!(axes(true).pitch, 127);
    }

    #[test]
    fn motion_is_persistent_bounded_scaled_and_recentered() {
        let mut mouse = FlightMouse::default();
        assert_eq!(mouse.axes(false, true), (0, 0));
        mouse.motion(80, 50, 100, true);
        assert_eq!(mouse.axes(false, true), (32, -32));
        assert_eq!(
            mouse.axes(false, true),
            (32, -32),
            "each catch-up turn sees the held position"
        );
        assert_eq!(mouse.axes(true, true), (32, 32));
        assert_eq!(
            mouse.axes(false, false),
            (32, -26),
            "high mode uses the 480-pixel source height"
        );
        mouse.motion(-80, -50, 100, true);
        assert_eq!(mouse.axes(false, true), (0, 0));
        mouse.motion(1, 1, 50, true);
        mouse.motion(1, 1, 50, true);
        assert_eq!((mouse.x, mouse.y), (100, 100));
        mouse.motion(i32::MAX, i32::MIN, 400, true);
        assert_eq!(mouse.axes(false, true), (127, 127));
        mouse.reset();
        assert_eq!(mouse.axes(false, true), (0, 0));
    }
}
