//! Persistent virtual mouse for the original campaign's source flight input.
//!
//! remc2 samples a bounded mouse position every player-input turn, rather
//! than treating each motion event as one frame's steering command.

#[derive(Default)]
pub(super) struct FlightMouse {
    // Hundredths of a source pixel retain low-sensitivity motion.
    x: i32,
    y: i32,
}

impl FlightMouse {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn motion(&mut self, dx: i32, dy: i32, sensitivity: u16, low: bool) {
        let sensitivity = i64::from(sensitivity);
        let half_height = if low { 200_i64 } else { 240_i64 };
        self.x = (i64::from(self.x) + i64::from(dx) * sensitivity)
            .clamp(-32_000, 31_800) as i32;
        self.y = (i64::from(self.y) + i64::from(dy) * sensitivity)
            .clamp(-half_height * 100, (half_height - 2) * 100) as i32;
    }

    /// Source `ComputeMousePlayerMovement_17060` uses 640x400 in low VGA
    /// and the actual 640x480 game resolution in high mode.
    /// Positive screen Y is downward; the default source pitch negates it.
    pub(super) fn axes(&self, invert: bool, low: bool) -> (i8, i8) {
        let roll = (self.x / 100 * 128 / 320).clamp(-127, 127) as i8;
        let half_height = if low { 200 } else { 240 };
        let mut pitch = (-(self.y / 100) * 128 / half_height).clamp(-127, 127) as i8;
        if invert { pitch = -pitch; }
        (roll, pitch)
    }

    /// The assistant compares exact pointer positions, before axis rounding.
    pub(super) fn observation(&self, invert: bool, low: bool) -> [u32; 2] {
        let roll = (self.x as f32 * (128.0 / 32_000.0)).clamp(-127.0, 127.0);
        let half_height = if low { 20_000.0 } else { 24_000.0 };
        let mut pitch = (-(self.y as f32) * (128.0 / half_height)).clamp(-127.0, 127.0);
        if invert { pitch = -pitch; }
        [roll.to_bits(), pitch.to_bits()]
    }
}

#[cfg(test)]
mod tests {
    use super::FlightMouse;

    #[test]
    fn motion_is_persistent_bounded_scaled_and_recentered() {
        let mut mouse = FlightMouse::default();
        assert_eq!(mouse.axes(false, true), (0, 0));
        mouse.motion(80, 50, 100, true);
        assert_eq!(mouse.axes(false, true), (32, -32));
        assert_eq!(mouse.axes(false, true), (32, -32), "each catch-up turn sees the held position");
        assert_eq!(mouse.axes(true, true), (32, 32));
        assert_eq!(mouse.axes(false, false), (32, -26), "high mode uses the 480-pixel source height");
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
