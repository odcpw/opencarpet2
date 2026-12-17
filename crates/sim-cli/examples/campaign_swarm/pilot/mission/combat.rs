//! Map-aware engagements for the longer missions.
use super::{
    GameCommand, LateralControl, LongitudinalControl, ObjectiveCondition, PlayerPose, Position,
    RuntimeRelation, Scene, Task, distance_squared, point,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Siege {
    Objective(usize),
    TowerFirst,
}

impl Scene<'_> {
    pub(super) fn close_combat(&self) -> bool {
        self.views.len() == 1 && matches!(self.level, 5 | 7..=9 | 13 | 16..=24)
    }

    // Keep the high approach for the opening volley. Move in under
    // hovering targets once we reach the close-range part of the route.
    pub(super) fn dive_attack(&self, tick: u64) -> bool {
        if self.views.len() != 1 {
            return false;
        }
        match self.level {
            // Cross the last wizard's flight path before he recovers
            // at the base of his tower in Perilium.
            7 => tick > 3210,
            8 => tick >= 9850 && matches!(self.stage, Some((4, _))),
            12 => tick >= 1200,
            // Fly the first two Galiphur duels high. Cross the third
            // wizard's tower at close range to stop repeated revivals.
            13 => tick > 3200,
            14 => matches!(self.stage, Some((1.., _))),
            15 | 20 | 22..=25 => true,
            _ => false,
        }
    }

    pub(super) fn needs_shield(&self, task: Option<Task>, distance: u32, tick: u64) -> bool {
        if self.views.len() != 1 {
            return false;
        }
        // The waypoint is on the far side of Malak's ambush. Raise the
        // shield on entry, while the waypoint is still out of range.
        if self.level == 24 && matches!(self.stage, Some((2, _))) {
            let pose = self.views[0].player_pose;
            return malak_approach(pose.x >> 8, pose.y >> 8) && tick.is_multiple_of(16);
        }
        if distance >= 5500 {
            return false;
        }
        match self.level {
            24 => matches!(self.stage, Some((1, _))) && tick.is_multiple_of(50),
            // Cover both the approach and passes between the four buildings.
            8 => matches!(self.stage, Some((5, _))) && tick.is_multiple_of(60),
            // The flying waves beyond Jaleen's eastern gates can kill the
            // pilot in a single pass. Save mana outside those encounters.
            12 => {
                tick.is_multiple_of(50)
                    && matches!(task, Some(Task::Attack(_)))
                    && self
                        .sim
                        .world_objects()
                        .authored_switch_producers()
                        .iter()
                        .any(|s| s.active && !s.fired && matches!(s.stage_tag, 39 | 40))
            }
            _ => false,
        }
    }

    fn bound_slot(&self, stage: usize) -> Option<u16> {
        match self.sim.runtime().stages.get(stage)?.relation {
            RuntimeRelation::LiveEntity(id) | RuntimeRelation::LiveEntityIndex(id) => Some(id),
            _ => None,
        }
    }

    // If the castle survives the revival countdown, the wizard returns.
    // Stay with the same owner across both halves of the fight.
    pub(super) fn siege(&self, order: Siege) -> Option<Task> {
        let active = |id| {
            self.sim.players().iter().any(|p| {
                p.is_ai
                    && p.entity_index == id
                    && p.banishment_state_0x006 != Some(0)
                    && self.sim.participant_flight(usize::from(p.slot)).is_none()
            })
        };
        let map = self.sim.campaign_minimap_owned_inputs().ok()?;
        let towers = || {
            map.iter().filter(|r| {
                r.active
                    && r.class == 3
                    && r.model == 2
                    && r.source_id != self.sim.state.entity_index
                    && active(r.source_id)
            })
        };
        let galiphur = self.level == 13 && self.views.len() == 1;
        let bound = match order {
            Siege::Objective(stage) if !galiphur => self.bound_slot(stage),
            _ => None,
        };
        let owner = bound.or_else(|| {
            let candidates = self
                .rivals()
                .map(|(id, _)| id)
                .filter(|&id| active(id))
                .chain(towers().map(|r| r.source_id));
            // Perilium's outer wizards become much harder to dislodge
            // if we let them build while attacking the first wizard.
            if galiphur {
                // The last wizard can upgrade before we reach him in
                // objective order. Intercept him after the first duel
                // and work back across the remaining two towers.
                let roster = self.sim.players().iter().filter(|p| p.is_ai);
                candidates.min_by_key(|id| {
                    galiphur_priority(roster.clone().position(|p| p.entity_index == *id))
                })
            } else if self.level == 7 || order == Siege::TowerFirst {
                candidates.max()
            } else {
                candidates.min()
            }
        })?;
        let wizard = self.rivals().find_map(|(id, p)| (id == owner).then_some(p));
        let tower = towers().find(|r| r.source_id == owner).map(|r| r.position);
        order.target(wizard, tower).map(Task::Attack)
    }

    pub(super) fn targets_tower(&self, task: Option<Task>) -> bool {
        let Some(Task::Attack(target)) = task else {
            return false;
        };
        self.sim.campaign_minimap_owned_inputs().is_ok_and(|map| {
            map.into_iter()
                .any(|r| r.active && r.class == 3 && r.model == 2 && r.position == target)
        })
    }

    // Only visible heads of this specific hydra take ordinary damage.
    // The root stores the boss lifecycle, not a useful aiming position.
    pub(super) fn hydra_head(&self, stage: usize) -> Option<Task> {
        let root = self.bound_slot(stage)?;
        self.sim
            .entities()
            .iter()
            .filter(|e| {
                e.active
                    && e.source_id == root
                    && (e.class, e.model, e.action) == (5, 27, 233)
                    && e.life >= 0
                    && !e.drawing_disabled()
            })
            .min_by_key(|e| hydra_priority(e.life))
            .map(|e| Task::Attack(e.position))
    }

    pub(super) fn resupply(&self, pose: PlayerPose) -> Option<Task> {
        let v = &self.views[0];
        let siege = matches!(
            self.stage,
            Some((
                _,
                ObjectiveCondition::AllOtherPlayersBanished
                    | ObjectiveCondition::DefeatRivalWizard(_)
            ))
        );
        // The late wyvern and building fights can leave the starter
        // castle empty, with many unclaimable spheres close to the pilot.
        // Break off the attack only for a short resupply pass.
        if matches!(self.level, 20 | 23) && !resupply_pass(v.tick, v.player_vitals.mana) {
            return None;
        }
        if self.level == 22
            && v.tick > 1200
            && (v.player_vitals.mana >= 400 || v.tick % 1200 >= 130)
        {
            return None;
        }
        let limited = siege || matches!(self.level, 9 | 13);
        if v.player_vitals.mana >= if limited { 3200 } else { 2400 }
            || limited && v.tick % 900 >= 640
        {
            return None;
        }
        Self::nearest(pose, self.loose.iter().copied())
            .filter(|p| distance_squared(pose, point(*p)) < 4400 * 4400)
            .map(Task::Gather)
    }
}

fn galiphur_priority(index: Option<usize>) -> usize {
    match index {
        Some(0) => 0,
        Some(i @ 1..=3) => 4 - i,
        _ => usize::MAX,
    }
}

// Heads regrow independently. Weaken the strongest until all visible
// heads are within a few hits, then finish the weakest first.
fn hydra_priority(life: i32) -> (bool, i32) {
    if life > 250 {
        (false, -life)
    } else {
        (true, life)
    }
}

fn resupply_pass(tick: u64, mana: i32) -> bool {
    mana < 650 && tick % 1000 < 90
}

fn malak_approach(x: u16, y: u16) -> bool {
    (38..70).contains(&x) && (35..60).contains(&y)
}

// Orbit a little above the target so the pilot has a clear line of fire
// over ridges and can avoid a direct charge.
pub(super) fn strafe(cmd: &mut GameCommand, pose: PlayerPose, target: Position, distance: u32) {
    let height = i32::from(target.z) + 510 - i32::from(pose.z);
    cmd.pitch_axis = i8::try_from((-(height / 5)).clamp(-125, 125)).unwrap();
    if distance < 1550 {
        cmd.full_stop = false;
        cmd.lateral = LateralControl::Positive;
        cmd.longitudinal = if distance < 950 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Accelerate
        };
    }
}

// Narrow caves leave little room to lead a hovering target. Cross its
// flight path at varying heights, backing off at close range.
pub(super) fn dive(
    cmd: &mut GameCommand,
    pose: PlayerPose,
    target: Position,
    distance: u32,
    tick: u64,
) {
    let altitude = i32::from(target.z) + [100, 500, 20, 240, 900][(tick / 125 % 5) as usize];
    cmd.pitch_axis = ((i32::from(pose.z) - altitude) / 2).clamp(-127, 127) as i8;
    cmd.lateral = if tick % 350 < 200 {
        LateralControl::Positive
    } else {
        LateralControl::Neutral
    };
    cmd.full_stop = false;
    cmd.longitudinal = if distance < 480 {
        LongitudinalControl::Decelerate
    } else {
        LongitudinalControl::Accelerate
    };
}

pub(super) fn dive_aim(base: i16, tick: u64) -> i16 {
    base.saturating_add([0, 50, -40, 100, 150, 20][(tick / 12 % 6) as usize])
}

// A roof can obscure the centre of a building objective. Move
// between approaches and sweep the facade with Fireballs. Lightning
// depletes the pilot's mana without breaking through the outer wall.
pub(super) fn circle_building(
    cmd: &mut GameCommand,
    pose: PlayerPose,
    target: Position,
    distance: u32,
    tick: u64,
) {
    let altitude = i32::from(target.z) + [1100, 400, 200, 800][(tick / 160 % 4) as usize];
    cmd.pitch_axis = ((i32::from(pose.z) - altitude) / 3).clamp(-127, 127) as i8;
    cmd.lateral = if tick % 600 < 130 {
        LateralControl::Positive
    } else {
        LateralControl::Neutral
    };
    cmd.full_stop = false;
    cmd.longitudinal = if distance < 1700 {
        LongitudinalControl::Decelerate
    } else if distance > 2100 {
        LongitudinalControl::Accelerate
    } else {
        LongitudinalControl::Coast
    };
}

// The upper structure is high above the approach. Start wide and
// turn inside its defenders once the first pass has stripped the roof.
// Leave the aim controls free to follow the live replacement below it.
pub(super) fn jathnar_pass(cmd: &mut GameCommand, distance: u32, tick: u64) {
    let radius = if tick < 1320 { 2350 } else { 1720 };
    cmd.pitch_axis = -116;
    cmd.lateral = LateralControl::Positive;
    cmd.longitudinal = if distance < radius {
        LongitudinalControl::Decelerate
    } else {
        LongitudinalControl::Accelerate
    };
    cmd.full_stop = false;
}

impl Siege {
    fn target(self, wizard: Option<Position>, tower: Option<Position>) -> Option<Position> {
        match self {
            Self::Objective(_) => wizard.or(tower),
            Self::TowerFirst => tower.or(wizard),
        }
    }
}

// Keep draining the larger castles until the pilot can finish both
// outer towers without a detour to collect mana.
pub(super) fn lannesh_assault(tick: u64, deposits: i32) -> bool {
    tick >= 85_000 && deposits >= 40_000
}

// A tower changes height as each ring collapses or is rebuilt.
pub(super) fn tower_aim(base: i16, tick: u64) -> i16 {
    base.saturating_add([-1600, -900, -400, 0, 225, 550, 960, 1570][(tick / 155 % 8) as usize])
}

pub(super) fn building_aim(base: i16, tick: u64) -> i16 {
    base.saturating_add([-120, -50, 0, 64, 120, 260][(tick / 12 % 6) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lannesh_stays_on_the_tower_until_it_falls() {
        assert!(!lannesh_assault(84_999, 317_400));
        assert!(!lannesh_assault(85_000, 39_999));
        assert!(lannesh_assault(85_000, 40_000));
        let tower = Some(Position {
            x: 400,
            y: 300,
            z: 150,
        });
        let wizard = Some(Position {
            x: 1300,
            y: 820,
            z: 420,
        });
        assert_eq!(Siege::TowerFirst.target(wizard, tower), tower);
        assert_eq!(Siege::TowerFirst.target(wizard, None), wizard);
        assert_eq!(Siege::Objective(0).target(wizard, tower), wizard);
        assert_eq!(Siege::Objective(0).target(None, tower), tower);
    }

    #[test]
    fn galiphur_intercepts_the_last_rival_while_his_tower_is_small() {
        let mut order = [Some(1), None, Some(3), Some(0), Some(2)];
        order.sort_by_key(|&i| galiphur_priority(i));
        assert_eq!(order, [Some(0), Some(3), Some(2), Some(1), None]);
    }

    #[test]
    fn jathnar_tightens_the_turn_without_overriding_the_aim_at_the_new_floor() {
        let mut cmd = GameCommand {
            look_pitch: 314,
            look_yaw: -93,
            full_stop: true,
            ..Default::default()
        };
        jathnar_pass(&mut cmd, 1900, 1319);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Decelerate);
        jathnar_pass(&mut cmd, 1900, 1320);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Accelerate);
        jathnar_pass(&mut cmd, 1700, 2000);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Decelerate);
        assert_eq!((cmd.look_pitch, cmd.look_yaw), (314, -93));
        assert_eq!(cmd.lateral, LateralControl::Positive);
        assert!(!cmd.full_stop);
    }

    #[test]
    fn tower_pass_tracks_the_live_height_and_repeats_from_below() {
        assert_eq!(tower_aim(3000, 0), 1400);
        assert_eq!(tower_aim(2400, 465), 2400);
        assert_eq!(tower_aim(2400, 1239), 3970);
        assert_eq!(tower_aim(2400, 1240), 800);
    }

    #[test]
    fn hydra_heads_are_weakened_together_before_finishing_the_wave() {
        let mut heads = [250, 440, 80, 900, 251];
        heads.sort_by_key(|&life| hydra_priority(life));
        assert_eq!(heads, [900, 440, 251, 80, 250]);
    }

    #[test]
    fn resupply_returns_to_the_fight_even_if_the_sphere_cannot_be_claimed() {
        assert!(resupply_pass(1089, 100));
        assert!(!resupply_pass(1090, 100));
        assert!(!resupply_pass(2000, 650));
        assert!(resupply_pass(2000, 0));
    }

    #[test]
    fn malak_shield_covers_the_doorway_and_stops_before_the_buildings() {
        assert!(malak_approach(66, 46));
        assert!(malak_approach(49, 49));
        assert!(!malak_approach(24, 48));
        assert!(!malak_approach(81, 47));
    }

    #[test]
    fn building_pass_changes_altitude_and_aim_without_ramming() {
        let pose = PlayerPose {
            z: 1650,
            ..Default::default()
        };
        let wall = Position {
            x: 0,
            y: 0,
            z: 1000,
        };
        let mut cmd = GameCommand::default();
        circle_building(&mut cmd, pose, wall, 2400, 0);
        assert!(cmd.pitch_axis < 0);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Accelerate);
        circle_building(&mut cmd, pose, wall, 1550, 320);
        assert!(cmd.pitch_axis > 0);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Decelerate);
        assert!(building_aim(wall.z, 0) < wall.z);
        assert!(building_aim(wall.z, 60) > wall.z);
    }

    #[test]
    fn orbit_corrects_height_and_separation() {
        let mut cmd = GameCommand {
            full_stop: true,
            ..Default::default()
        };
        let pose = PlayerPose {
            z: 600,
            ..Default::default()
        };
        strafe(
            &mut cmd,
            pose,
            Position {
                x: 0,
                y: 0,
                z: 2200,
            },
            600,
        );
        assert_eq!(cmd.pitch_axis, -125);
        assert!(!cmd.full_stop);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Decelerate);
        strafe(&mut cmd, pose, Position { x: 0, y: 0, z: 0 }, 1300);
        assert!(cmd.pitch_axis > 0);
        assert_eq!(cmd.longitudinal, LongitudinalControl::Accelerate);
    }
}
