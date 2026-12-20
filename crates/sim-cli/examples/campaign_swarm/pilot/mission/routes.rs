//! Routes that depend on a live switch before the objective can be reached.
use super::{
    GameCommand, LongitudinalControl, ObjectiveCondition, PlayerPose, Point, Scene, Task,
    distance_squared, hostile, living, point, position,
};

use super::{FlightWorld, GameRenderObservation, LateralControl, Position, steer};

// Fly parallel to the long walls of Phyrydia's second chamber. Turning
// toward a thief to aim would let the whole wave stay in draining range.
// Keep the spell direction independent from the carpet's heading.
pub(super) fn cross_chamber(view: &GameRenderObservation, seed: u32, cmd: &mut GameCommand) {
    let leg = [145, 185, 225][(seed % 3) as usize];
    let x = if (view.tick / leg).is_multiple_of(2) {
        147
    } else {
        239
    };
    let route = steer(
        view.player_pose,
        view.player_motion.target_speed,
        (x * 256, 239 * 256),
        230.,
    );
    cmd.roll_axis = route.roll_axis;
    cmd.longitudinal = route.longitudinal;
    cmd.lateral = LateralControl::Neutral;
    cmd.full_stop = false;
}

#[derive(Clone, Copy)]
pub(super) struct Hunt {
    pub task: Option<Task>,
    pub same_room: bool,
    pub teleport: bool,
}

fn east_hall(x: u16, y: u16) -> bool {
    (179..=198).contains(&x) && (124..=175).contains(&y)
}

fn behind_divider(x: u16, y: u16, goal_y: u16) -> bool {
    (110..=178).contains(&x) && (154..=189).contains(&y) && goal_y <= 152
}

// Strafe across each room independently of the aim direction. The long
// straight runs break contact with mana thieves between Fireball passes.
fn cresidan_leg(x: u16, y: u16, tick: u64) -> Option<Point> {
    let (corners, duration) = match (x, y) {
        // Leave enough time for a full run down the long eastern hall.
        _ if east_hall(x, y) => ([(191, 165), (182, 127), (183, 165), (192, 127)], 278),
        (136..=177, 130..=154) | (145..=166, 90..=129) => {
            ([(157, 109), (158, 143), (138, 143), (174, 147)], 164)
        }
        (145..=168, 158..=175) => ([(134, 180), (153, 170), (164, 170), (153, 165)], 164),
        _ => return None,
    };
    let (x, y) = corners[(tick / duration % 4) as usize];
    Some((x * 256, y * 256))
}

pub(super) fn cross_cresidan(
    view: &GameRenderObservation,
    target: Position,
    cmd: &mut GameCommand,
) {
    let pose = view.player_pose;
    let Some(leg) = cresidan_leg(pose.x >> 8, pose.y >> 8, view.tick) else {
        return;
    };
    let travel = steer(pose, view.player_motion.target_speed, leg, 235.);
    cmd.roll_axis = travel.roll_axis;
    cmd.longitudinal = travel.longitudinal;
    cmd.lateral = LateralControl::Neutral;
    cmd.full_stop = false;
    let clearance = if east_hall(pose.x >> 8, pose.y >> 8) {
        275
    } else {
        280
    };
    cmd.pitch_axis =
        ((i32::from(pose.z) - i32::from(target.z) - clearance) / 4).clamp(-100, 100) as i8;
}

impl Scene<'_> {
    // Two waves can be alive on opposite sides of a wall. Keep firing
    // along the current room and return via the castle once it is clear.
    pub(super) fn cresidan_hunt(&self, fallback: Option<Task>) -> Option<Hunt> {
        if self.level != 21
            || self.views.len() != 1
            || self.exit.is_some()
            || !matches!(self.stage, Some((1, _)))
        {
            return None;
        }
        let view = &self.views[0];
        let pose = view.player_pose;
        let (x, y) = (pose.x >> 8, pose.y >> 8);
        let east = east_hall(x, y);
        let thieves = self
            .actors
            .iter()
            .filter(|a| living(a) && a.kind.as_str() == "creature.creature_26");
        let local = Self::nearest(
            pose,
            thieves
                .clone()
                .filter(|a| east_hall(a.pose.x >> 8, a.pose.y >> 8) == east)
                .map(position),
        );
        // Recover a stolen Fireball once its jar lands. Limit each
        // detour so a jar in an unreachable corner cannot stall the hunt.
        let jar = if east
            && view.tick % 2200 < 500
            && !view
                .player_spells
                .iter()
                .any(|s| s.id.as_str() == "spell.fireball" && s.acquired)
        {
            let spells = self.sim.shared_spells();
            Self::nearest(
                pose,
                spells
                    .pickups()
                    .iter()
                    .chain(spells.dynamic_pickups())
                    .filter(|s| {
                        s.active
                            && (s.class, s.model, s.action) == (15, 0, 1)
                            && east_hall(s.position.x >> 8, s.position.y >> 8)
                    })
                    .map(|s| s.position),
            )
        } else {
            None
        };
        let task = jar
            .map(|p| Task::Travel(point(p)))
            .or_else(|| local.map(Task::Attack))
            .or(fallback);
        let teleport = east && local.is_none()
            || task.is_some_and(|t| behind_divider(x, y, t.target().1 >> 8))
                && thieves.count() == 1;
        Some(Hunt {
            task,
            same_room: local.is_some(),
            teleport,
        })
    }

    pub(super) fn mana_thief(&self, pose: PlayerPose) -> Option<Position> {
        Self::nearest(
            pose,
            self.actors
                .iter()
                .filter(|a| living(a) && a.kind.as_str() == "creature.creature_26")
                .map(position),
        )
        .filter(|p| distance_squared(pose, point(*p)) < 3600 * 3600)
    }

    pub(super) fn escape_heading(&self, pose: PlayerPose, enemy: Position) -> Option<Point> {
        let terrain = self.sim.canonical_terrain();
        let from = PlayerPose {
            x: enemy.x,
            y: enemy.y,
            ..pose
        };
        (-2i16..=2)
            .flat_map(|dx| {
                (-2i16..=2).map(move |dy| {
                    (
                        pose.x.wrapping_add_signed(dx * 2350),
                        pose.y.wrapping_add_signed(dy * 2350),
                    )
                })
            })
            .filter(|&(x, y)| {
                let p = Position { x, y, z: pose.z };
                terrain
                    .ceiling_height(p)
                    .is_none_or(|z| z.saturating_sub(terrain.ground_height(p)) > 1000)
            })
            .max_by_key(|&q| distance_squared(from, q))
    }

    pub(super) fn exit_route(&self, pose: PlayerPose, exit: Point) -> Point {
        if self.level == 6 {
            // The leave switch is still armed while we are on the arena
            // side. Use its return transport, then take the north tunnel.
            if self
                .sim
                .world_objects()
                .authored_switch_producers()
                .iter()
                .any(|s| s.active && !s.fired && s.stage_tag == 15 && s.model == 1)
            {
                return (197 * 256 + 128, 3 * 256 + 128);
            }
            if pose.y >> 8 > 121 && pose.x >> 8 > 140 {
                return (173 * 256, 115 * 256);
            }
        }
        exit
    }

    // The last wave in Zyggogg can be split across two disconnected
    // chambers. Alternate working the switches with hunting the wave,
    // then follow the target through the transport in either direction.
    pub(super) fn zyggogg_route(
        &self,
        pose: PlayerPose,
        mut task: Option<Task>,
        tick: u64,
    ) -> Option<Task> {
        let hunting = matches!(self.stage, Some((1, _)));
        if hunting && tick > 15_000 && tick % 4_600 < 2_950 {
            let gates = self.sim.world_objects().authored_switch_producers();
            task = [22, 13]
                .into_iter()
                .find_map(|tag| {
                    gates
                        .iter()
                        .find(|s| s.active && !s.fired && s.model == 0 && s.stage_tag == tag)
                        .map(|s| Task::Travel(point(s.position)))
                })
                .or(task);
        }
        if tick > 20_000
            && (hunting || self.exit.is_some())
            && let Some(tile) = zyggogg_transport((pose.x, pose.y), task)
            && let Some(portal) = self.sim.entities().iter().find(|e| {
                e.active
                    && e.class == 10
                    && e.model == 34
                    && (e.position.x >> 8, e.position.y >> 8) == tile
            })
        {
            return Some(Task::Travel(point(portal.position)));
        }
        task
    }

    pub(super) fn align_transport(
        &self,
        cmd: &mut GameCommand,
        pose: PlayerPose,
        destination: Point,
        distance: u32,
    ) {
        let Some(portal) = self.sim.entities().iter().find(|e| {
            e.active && e.class == 10 && e.model == 34 && point(e.position) == destination
        }) else {
            return;
        };
        let height = portal.position.z.saturating_sub(pose.z);
        cmd.pitch_axis = if height > 100 {
            -100
        } else if height < -100 {
            100
        } else {
            0
        };
        // Back out for another approach if we passed above or below it.
        if distance < 330 && height.unsigned_abs() > 200 {
            cmd.longitudinal = LongitudinalControl::Decelerate;
        }
    }

    /// Dying can put the pilot on the other side of a closed door.
    /// Approach the switches from the current side, even if the objective
    /// itself is closer than the entrance.
    pub(super) fn chamber_route(&self, pose: PlayerPose, thief: Option<Position>) -> Option<Task> {
        let x = pose.x >> 8;
        let y = pose.y >> 8;
        let (stage, _) = self.stage?;
        let (tx, ty) = match self.level {
            8 if matches!(stage, 4 | 5) => ul_buthnen(x, y, stage == 5)?,
            12 => {
                let switches = self.sim.world_objects().authored_switch_producers();
                jaleen(x, y, |tag| {
                    switches
                        .iter()
                        .any(|s| s.active && !s.fired && s.stage_tag == tag)
                })?
            }
            // In Cresidan leaving the chamber to resupply draws more
            // thieves into the doorway. Regenerate on the crossing instead.
            21 if stage == 1 => return self.objective(pose),
            // In Malak the thieves drain mana faster than the pilot can
            // replenish it. Clear them before pursuing the flying wave.
            24 if stage == 1 => return thief.map(Task::Attack).or_else(|| self.objective(pose)),
            // Crossing the inner threshold releases a second pair and
            // shuts the doors. The waypoint beyond them stays selected.
            24 if stage == 2 && (43..61).contains(&x) && (38..59).contains(&y) => {
                return Self::nearest(
                    pose,
                    self.actors
                        .iter()
                        .filter(|a| living(a) && a.kind.as_str() == "creature.creature_18")
                        .map(position),
                )
                .map(Task::Attack)
                .or_else(|| self.objective(pose));
            }
            25 => return self.uluth_approach(pose, stage),
            _ => return None,
        };
        Some(Task::Travel((tx * 256 + 128, ty * 256 + 128)))
    }

    fn uluth_approach(&self, pose: PlayerPose, stage: usize) -> Option<Task> {
        // The fireflies release an ambush. Follow its population trigger,
        // even if a thief is drawing the pilot back to the entrance.
        if stage == 0
            && self
                .sim
                .world_objects()
                .authored_switch_producers()
                .iter()
                .any(|s| s.active && !s.fired && s.stage_tag == 3)
        {
            return Self::nearest(
                pose,
                self.actors
                    .iter()
                    .filter(|a| living(a) && uluth_ambush(a.kind.as_str()))
                    .map(position),
            )
            .map(Task::Attack);
        }

        // Each destroyed fortress section constructs its successor at the
        // same site. Reacquire the live section until the boss appears.
        self.sim
            .ordinary()
            .houses()
            .iter()
            .find(|h| h.active && (68..=73).contains(&h.building_index))
            .map(|h| Task::Attack(h.position))
            .or_else(|| {
                self.actors
                    .iter()
                    .find(|a| living(a) && a.kind.as_str() == "creature.final_boss")
                    .map(|a| Task::Attack(position(a)))
            })
    }

    pub(super) fn way_through(&self, pose: PlayerPose) -> Option<Task> {
        let (stage, ObjectiveCondition::ReachLocation(tile)) = self.stage? else {
            return None;
        };
        if !matches!(self.level, 6 | 8 | 12 | 25) {
            return None;
        }
        let switches = self.sim.world_objects().authored_switch_producers();
        let waiting = || switches.iter().filter(|s| s.active && !s.fired);
        if self.level == 8 && stage == 2 && waiting().any(|s| matches!(s.stage_tag, 12 | 24 | 25)) {
            // When the skeletons fall, use the new transport to the
            // southern switches before crossing to the next objective.
            if (196..232).contains(&(pose.x >> 8)) && (80..102).contains(&(pose.y >> 8)) {
                return Some(Task::Travel((221 * 256 + 128, 93 * 256 + 128)));
            }
            if !waiting().any(|s| matches!(s.stage_tag, 24 | 25)) {
                return Some(Task::Travel((tile.x << 8, tile.y << 8)));
            }
        }
        if let Some(p) = Self::nearest(pose, waiting().filter(|s| s.model == 0).map(|s| s.position))
        {
            return Some(Task::Travel(point(p)));
        }
        // On these two routes the destination is in another chamber. The
        // transport is only present after its entry switch has fired.
        let entrance = match (self.level, stage) {
            (8, 1)
                if waiting().any(|s| s.stage_tag == 8)
                    && distance_squared(pose, (tile.x << 8, tile.y << 8))
                        > (12 * 256_u32).pow(2) =>
            {
                Some((193, 103))
            }
            (6, 2) if pose.y / 256 > 100 => Some((153, 169)),
            _ => None,
        };
        if let Some((x, y)) = entrance {
            return Some(Task::Travel((x * 256 + 128, y * 256 + 128)));
        }
        // Absence switches map two ranges of switch models to the
        // creature families whose defeat opens the next door.
        if let Some(p) = waiting()
            .filter_map(|s| match s.model {
                13..=29 => Some(s.model - 13),
                33..=44 => Some(s.model - 16),
                _ => None,
            })
            .find_map(|model| {
                Self::nearest(
                    pose,
                    self.sim
                        .campaign_creature_objective_targets(u32::from(model))
                        .ok()?
                        .into_iter()
                        .map(|(_, p)| p),
                )
            })
        {
            return Some(Task::Attack(p));
        }
        // The opening waves in Uluth must fall before the fortress opens.
        if self.level == 25 {
            return Self::nearest(
                pose,
                self.actors
                    .iter()
                    .filter(|a| hostile(a) && a.kind.as_str() != "creature.creature_27")
                    .map(position),
            )
            .map(Task::Attack);
        }
        None
    }
}

fn uluth_ambush(kind: &str) -> bool {
    matches!(
        kind,
        "creature.creature_26" | "creature.skeleton" | "creature.worm"
    )
}

fn zyggogg_transport(pose: Point, task: Option<Task>) -> Option<Point> {
    let inside = |(x, y): Point| (33..73).contains(&(x >> 8)) && (80..111).contains(&(y >> 8));
    let entering = matches!(task, Some(Task::Attack(p)) if inside(point(p)));
    match (inside(pose), entering) {
        (false, true) => Some((29, 107)),
        (true, false) => Some((31, 95)),
        _ => None,
    }
}

// Once the last wave falls the southern room opens into the buildings.
// Stay on that side for the siege, including when flying over the seam.
fn ul_buthnen(x: u16, y: u16, siege: bool) -> Option<Point> {
    match (x, y) {
        (191..=221, 100..=107) | (222, 101..=106) | (223, 102..=106) => Some((193, 103)),
        (196..=231, 80..=99) => Some((221, 93)),
        // A rock wall separates the northern approach from the keep.
        // The strip beside the door still belongs to the approach.
        (175..=223, 109..=136) => None,
        (175.. | 0..=16, 120..=164) if siege => None,
        (224..=232, 109..=136) if !siege => None,
        _ => Some((223, 104)),
    }
}

fn jaleen(x: u16, y: u16, waiting: impl Fn(u16) -> bool) -> Option<Point> {
    // Later encounters reuse the route through the eastern doors.
    // The flying wave on the west side is only reachable over the seam.
    let west = [39, 40, 41, 43].into_iter().any(&waiting);
    let east = west || [22, 34, 35, 38].into_iter().any(&waiting);
    // Aim through the open door. Stopping on its trigger strands the
    // carpet on the threshold, particularly after recovering outside.
    match (x, y) {
        (99..=150, 0..=64) if waiting(5) => Some((130, 70)),
        (101..=149, 65..=77) if waiting(15) => Some((130, 83)),
        (117..=134, 78..=99) if waiting(16) => Some((145, 92)),
        (135..=155, 78..=99) if waiting(12) => Some((163, 92)),
        (156..=176, _) if east && y >= 74 && waiting(20) => Some((169, 67)),
        (156..=179, ..=74) if east => Some((183, 67)),
        (180..=189, ..=89) if west => Some((184, 95)),
        (179..=215, 90..) if west => Some((208, 81)),
        (180..=188, ..=88) if waiting(22) => Some((184, 92)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uluth_clears_the_ambush_before_engaging_the_fortress() {
        for kind in ["creature.creature_26", "creature.skeleton", "creature.worm"] {
            assert!(uluth_ambush(kind));
        }
        assert!(!uluth_ambush("creature.creature_27"));
        assert!(!uluth_ambush("creature.final_boss"));
    }

    #[test]
    fn cresidan_distinguishes_the_east_hall_and_the_west_divider() {
        assert!(east_hall(179, 124));
        assert!(east_hall(198, 175));
        assert!(!east_hall(178, 124));
        assert!(behind_divider(150, 172, 151));
        assert!(!behind_divider(150, 172, 164));
        assert!(!behind_divider(150, 144, 151));
    }

    #[test]
    fn cresidan_changes_legs_without_steering_outside_the_rooms() {
        assert_eq!(cresidan_leg(186, 142, 277), Some((191 * 256, 165 * 256)));
        assert_eq!(cresidan_leg(186, 142, 278), Some((182 * 256, 127 * 256)));
        assert_eq!(cresidan_leg(158, 131, 164), Some((158 * 256, 143 * 256)));
        assert_eq!(cresidan_leg(150, 170, 164), Some((153 * 256, 170 * 256)));
        assert_eq!(cresidan_leg(110, 70, 164), None);
    }

    #[test]
    fn zyggogg_takes_the_correct_transport_and_leaves_after_the_last_kill() {
        let outside = (110 * 256, 195 * 256);
        let inside = (58 * 256, 85 * 256);
        let hunt = Some(Task::Attack(Position {
            x: inside.0,
            y: inside.1,
            z: 2000,
        }));
        assert_eq!(zyggogg_transport(outside, hunt), Some((29, 107)));
        assert_eq!(zyggogg_transport(inside, hunt), None);
        assert_eq!(
            zyggogg_transport(inside, Some(Task::Travel(outside))),
            Some((31, 95))
        );
        assert_eq!(
            zyggogg_transport(outside, Some(Task::Travel(outside))),
            None
        );
    }

    #[test]
    fn ul_buthnen_reenters_after_death_and_stays_in_the_siege_room() {
        assert_eq!(ul_buthnen(96, 5, false), Some((223, 104)));
        assert_eq!(ul_buthnen(223, 104, false), Some((193, 103)));
        assert_eq!(ul_buthnen(202, 88, false), Some((221, 93)));
        assert_eq!(ul_buthnen(186, 112, false), None);
        assert_eq!(ul_buthnen(245, 109, true), Some((223, 104)));
        assert_eq!(ul_buthnen(231, 114, true), Some((223, 104)));
        assert_eq!(ul_buthnen(247, 145, true), None);
        assert_eq!(ul_buthnen(1, 140, true), None);
        assert_eq!(ul_buthnen(96, 5, true), Some((223, 104)));
    }

    #[test]
    fn jaleen_returns_through_the_eastern_passage_after_the_flying_wave_spawns() {
        let armed = |tag| matches!(tag, 20 | 39);
        assert_eq!(jaleen(169, 101, armed), Some((169, 67)));
        assert_eq!(jaleen(166, 69, armed), Some((183, 67)));
        assert_eq!(jaleen(183, 73, armed), Some((184, 95)));
        assert_eq!(jaleen(199, 100, armed), Some((208, 81)));
        assert_eq!(jaleen(210, 74, armed), None);
        assert_eq!(jaleen(169, 101, |t| t == 20), None);
    }

    #[test]
    fn jaleen_uses_armed_doors_only_and_aims_past_the_threshold() {
        for (from, tag, to) in [
            ((143, 61), 5, (130, 70)),
            ((130, 77), 15, (130, 83)),
            ((129, 86), 16, (145, 92)),
            ((145, 92), 12, (163, 92)),
        ] {
            assert_eq!(jaleen(from.0, from.1, |_| false), None);
            assert_eq!(jaleen(from.0, from.1, |t| t == tag), Some(to));
        }
    }
}
