//! Original campaign-map movement at the 30 Hz source menu cadence.

const PRESENTATIONS_PER_SECOND: u64 = 30;
const MICROS_PER_SECOND: u64 = 1_000_000;
// MoveAnimIndex_81260 advances after 16 centiseconds.
const SPRITE_HOLD_PRESENTATIONS: u64 = (16 * PRESENTATIONS_PER_SECOND).div_ceil(100);
pub(super) const VIEWPORT_LIMIT: [i32; 2] = [638, 478];

/// CreateAnimObject_7E8D0 / MoveAnimObject_7E9D0. The source divides the
/// initial X-major error by an arithmetic right shift and reports arrival
/// on the next visit, after it has clamped the position to the endpoint.
#[derive(Clone, Copy)]
struct MapLine {
    position: [i32; 2],
    target: [i32; 2],
    doubled_distance: [i32; 2],
    stride: [i32; 2],
    major_axis: usize,
    error: i32,
}

impl MapLine {
    fn new(position: [i32; 2], target: [i32; 2], step: i32) -> Self {
        let delta = [target[0] - position[0], target[1] - position[1]];
        let doubled_distance = delta.map(|distance| distance.abs() * 2);
        let major_axis = usize::from(doubled_distance[0] <= doubled_distance[1]);
        let [dx, dy] = doubled_distance;
        let error = if major_axis == 1 {
            dx - (dy >> 1)
        } else {
            (dy - dx) >> 1
        };
        Self {
            position,
            target,
            doubled_distance,
            stride: delta.map(|axis| axis.signum() * step),
            major_axis,
            error,
        }
    }

    fn advance(&mut self) -> bool {
        let major = self.major_axis;
        let minor = 1 - major;
        if self.position[major] == self.target[major] {
            return true;
        }
        if self.error >= 0 {
            self.position[minor] += self.stride[minor];
            self.error -= self.doubled_distance[major];
        }
        self.position[major] += self.stride[major];
        self.error += self.doubled_distance[minor];
        for (axis, stride) in self.stride.into_iter().enumerate() {
            self.position[axis] = if stride < 0 {
                self.position[axis].max(self.target[axis])
            } else {
                self.position[axis].min(self.target[axis])
            };
        }
        false
    }

    fn interpolate(self, steps: usize, subframe: u64) -> [i32; 2] {
        let mut next = self;
        for _ in 0..steps {
            next.advance();
        }
        std::array::from_fn(|axis| {
            let delta = i64::from(next.position[axis] - self.position[axis]);
            self.position[axis] + (delta * subframe as i64 / MICROS_PER_SECOND as i64) as i32
        })
    }
}

struct PortalTravel {
    level: String,
    line: MapLine,
    first_sprite: usize,
    frame: usize,
    sprite_age: Option<u64>,
}

impl PortalTravel {
    fn update_sprite(&mut self) {
        let [x, y] = self.line.position;
        let [target_x, target_y] = self.line.target;
        let dx = x - target_x;
        let dy = y - target_y;
        // The map uses only the quadrant and axis boundaries of the source
        // tangent lookup. A minor-to-major ratio below 1/256 indexes zero.
        let x_direction = if dx.abs() * 256 < dy.abs() {
            0
        } else {
            dx.signum()
        };
        let y_direction = if dy.abs() * 256 < dx.abs() {
            0
        } else {
            dy.signum()
        };
        let first_sprite = match (x_direction, y_direction) {
            (0, 1) => 1,
            (1, -1) => 5,
            (1, 0) => 9,
            (1, 1) => 13,
            (0, _) => 17,
            (-1, 1) => 21,
            (-1, 0) => 25,
            _ => 29,
        };
        if first_sprite != self.first_sprite {
            self.first_sprite = first_sprite;
            self.frame = 0;
        }
        let age = self
            .sprite_age
            .map_or(SPRITE_HOLD_PRESENTATIONS, |age| age + 1);
        self.sprite_age = if age == SPRITE_HOLD_PRESENTATIONS {
            self.frame = (self.frame + 1) % 4;
            Some(0)
        } else {
            Some(age)
        };
    }
}

#[derive(Default)]
pub(super) struct MapMotion {
    subframe: u64,
    edge_step: i32,
    pan: Option<MapLine>,
    travel: Option<PortalTravel>,
}

impl MapMotion {
    pub(super) fn active(&self) -> bool {
        self.pan.is_some() || self.travel.is_some()
    }

    pub(super) fn pan(&mut self, from: [i32; 2], to: [i32; 2]) {
        if from != to {
            self.pan = Some(MapLine::new(from, to, 4));
        }
    }

    /// Returns whether the source takeoff sound plays. The very first
    /// mission starts on the next presentation without a travel animation.
    pub(super) fn travel(&mut self, level: String, from: Option<[i32; 2]>, to: [i32; 2]) -> bool {
        let from = from.unwrap_or(to);
        let dx = from[0] - to[0];
        let dy = from[1] - to[1];
        self.travel = Some(PortalTravel {
            level,
            line: MapLine::new(from, to, 2),
            first_sprite: 13,
            frame: 0,
            sprite_age: None,
        });
        dx.abs() > 5 && dy.abs() > 6
    }

    pub(super) fn traveler(&self) -> Option<([i32; 2], usize)> {
        let travel = self.travel.as_ref()?;
        travel.sprite_age?;
        Some((travel.line.position, travel.first_sprite + travel.frame))
    }

    pub(super) fn browser_viewport(&self, viewport: [i32; 2]) -> [i32; 2] {
        self.pan.map_or(viewport, |pan| pan.interpolate(1, self.subframe))
    }

    pub(super) fn browser_traveler(&self) -> Option<([i32; 2], usize)> {
        self.traveler().zip(self.travel.as_ref()).map(|((_, sprite), travel)| {
            (travel.line.interpolate(3, self.subframe), sprite)
        })
    }

    pub(super) fn advance(
        &mut self,
        elapsed_us: u64,
        viewport: &mut [i32; 2],
        pointer: Option<[i32; 2]>,
    ) -> Option<String> {
        self.subframe += elapsed_us * PRESENTATIONS_PER_SECOND;
        while self.subframe >= MICROS_PER_SECOND {
            self.subframe -= MICROS_PER_SECOND;
            if let Some(travel) = self.travel.as_mut() {
                // sub_80D40 advances the wizard three times per map frame.
                let mut arrived = false;
                for _ in 0..3 {
                    arrived = travel.line.advance();
                }
                if arrived {
                    return self.travel.take().map(|travel| travel.level);
                }
                travel.update_sprite();
            } else if let Some(pan) = self.pan.as_mut() {
                let arrived = pan.advance();
                *viewport = pan.position;
                if arrived {
                    self.pan = None;
                }
            } else if let Some(pointer) = pointer {
                let mut edge = false;
                for (axis, limit) in VIEWPORT_LIMIT.into_iter().enumerate() {
                    let direction = if pointer[axis] <= 0 {
                        -1
                    } else {
                        i32::from(pointer[axis] >= limit)
                    };
                    edge |= direction != 0;
                    viewport[axis] = (viewport[axis] + direction * self.edge_step).clamp(0, limit);
                }
                self.edge_step = if edge {
                    (self.edge_step + 4).min(24)
                } else {
                    0
                };
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "map_travel_tests.rs"]
mod tests;
