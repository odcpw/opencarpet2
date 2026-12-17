//! Jaleen's objective markers are inside a dead end. The first rooms are
//! too narrow for the castle upgrades needed to use the Crater pickup.
use super::{GameCommand, GameRenderObservation, Point, Position, Scene, Task, aim, cast};

const CRATER_RESERVE: i32 = 100_000;
const CLEARING: Point = (7 * 256, 68 * 256);

#[derive(Default)]
pub(super) struct Expedition {
    arrived: Option<u64>,
}

pub(super) struct Order {
    pub collecting: bool,
    pub founding: bool,
    pub destination: Option<Task>,
    exit: Option<Point>,
    inside: bool,
    approach: bool,
    outer_wall: bool,
    recall: bool,
}

fn clearing((x, y): Point) -> bool {
    matches!((x, y), (235..=255 | 0..=27, 41..=88) | (197..=234, 30..=69))
}

impl Expedition {
    pub fn order(&mut self, scene: &Scene, draining: bool) -> Option<Order> {
        if scene.level != 12 || scene.views.len() != 1 {
            return None;
        }
        let v = &scene.views[0];
        let tick = v.tick;
        let pose = v.player_pose;
        let tile = (pose.x >> 8, pose.y >> 8);
        let castle = v.source_top_status.castle;
        let funded = castle.is_some_and(|c| c.mana >= CRATER_RESERVE);
        let near_site = clearing(tile);
        if near_site {
            self.arrived.get_or_insert(tick);
        }
        let founding = near_site && castle.is_none();
        let possession = v
            .player_spells
            .iter()
            .any(|s| s.acquired && s.id.as_str() == "spell.possession");
        // Alternate collecting with passes through the switches that release
        // the remaining waves. Keep collecting after both markers are visited.
        let collecting = !funded
            && !founding
            && !draining
            && possession
            && self
                .arrived
                .is_some_and(|start| tick.saturating_sub(start) < 11_500 || tick % 8200 < 4650);
        let inside = scene.exit.is_some() && matches!(tile, (125..=148, 159..=183));
        let exit = scene.exit.filter(|_| funded);
        let approach = matches!(tile, (170..=231, 143..=210));
        let destination = if exit.is_some() && !approach {
            Some(Task::Travel((194 * 256 + 128, 193 * 256 + 128)))
        } else if inside && tick % 1250 < 810 {
            Some(Task::Travel((139 * 256 + 128, 174 * 256 + 128)))
        } else if founding {
            Some(Task::Travel(CLEARING))
        } else if !possession && self.arrived.is_some() && tick % 4800 < 2200 {
            // Death can drop the spell jar. Recover it before collecting.
            scene.spell_pickup(pose, 1)
        } else {
            None
        };
        Some(Order {
            collecting,
            founding,
            destination,
            exit,
            inside,
            approach,
            outer_wall: matches!(tile, (190..=218, 219..=240)),
            recall: matches!(tile, (100..=190, 35..=133)),
        })
    }
}

impl Order {
    pub fn leave(&self, v: &GameRenderObservation, cmd: &mut GameCommand, distance: u32) {
        let pose = v.player_pose;
        let tick = v.tick;
        if let Some((x, y)) = self.exit {
            if self.recall && tick.is_multiple_of(20) {
                cast(v, cmd, "spell.teleport");
            }
            // The teleport lands south of a second ridge. The direct line to
            // the portal hits the slope. Cut north across the ridge first.
            if self.outer_wall && tick.is_multiple_of(10) {
                cmd.look_yaw = [0, 32, -32, 0][(tick / 120 % 4) as usize] - pose.yaw;
                cmd.look_pitch =
                    [0, 46, 87, 155, 235, 325][(tick / 80 % 6) as usize] - pose.display_pitch;
                cast(v, cmd, "spell.crater");
            } else if self.approach && tick.is_multiple_of(10) && (651..6700).contains(&distance) {
                aim(cmd, pose, Position { x, y, z: pose.z });
                cmd.look_pitch =
                    [25, 80, 140, 235, 340][(tick / 75 % 5) as usize] - pose.display_pitch;
                cast(v, cmd, "spell.crater");
            }
        }
        if self.inside && tick.is_multiple_of(11) {
            cmd.look_yaw = 1024 - pose.yaw;
            cmd.look_pitch =
                [0, 40, 120, 180, 260, 340, 450][(tick / 55 % 7) as usize] - pose.display_pitch;
            cast(
                v,
                cmd,
                if tick % 1250 < 700 {
                    "spell.crater"
                } else {
                    "spell.tremor"
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jaleen_defers_construction_until_the_open_chamber_across_the_seam() {
        for tile in [(113, 55), (130, 92), (210, 100), (139, 177)] {
            assert!(!clearing(tile));
        }
        for tile in [(210, 64), (249, 69), (7, 68)] {
            assert!(clearing(tile));
        }
    }
}
