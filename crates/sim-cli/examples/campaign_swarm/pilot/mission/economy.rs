//! The larger solo mana objectives outgrow a starter castle. Save for a
//! construction spell and fly it home before looking for the next deposit.
use super::{
    PlayerPose, Point, Position, Scene, Task, distance_squared, hostile, living, point, position,
};

#[derive(Default)]
pub(super) struct Collector {
    pursuit: Option<(PlayerPose, u64)>,
    deferred: Vec<(PlayerPose, u64)>,
}

pub(super) struct Order {
    pub task: Option<Task>,
    pub saving: bool,
    pub returning: bool,
    pub building: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Raid {
    Lannesh,
    Jathnar,
}

impl Raid {
    pub(super) fn select(level: usize, stage: Option<usize>) -> Option<Self> {
        match (level, stage) {
            (17, _) => Some(Self::Lannesh),
            // Clear the stacked buildings and switches before breaking
            // off to claim mana in the last two objectives.
            (23, Some(5..)) => Some(Self::Jathnar),
            _ => None,
        }
    }

    pub(super) fn needs_funding(self, tick: u64, deposits: i32) -> bool {
        // The outer defenses in Jathnar can force repeated rebuilds.
        // Keep upgrading until the pilot has a base for the siege.
        let establishing = match self {
            Self::Lannesh => tick < 12_500,
            Self::Jathnar => tick < 29_000 || deposits < 46_000,
        };
        establishing || deposits < 53_000 && tick % 6000 < 2400
    }
}

// Destroyed castles can leave spheres marked with the former owner's
// identity. A basic Possession pulse can claim them if unprotected.
fn claimable(player: u16, owner: u16, mana: i32, flags: u32) -> bool {
    owner != player && mana > 0 && flags & 0x0020_0000 == 0
}

impl Scene<'_> {
    fn claimable_spheres(&self) -> impl Iterator<Item = (i32, Position)> + '_ {
        let owner = self.sim.state.entity_index;
        self.sim
            .world_objects()
            .spheres()
            .iter()
            .filter(move |s| {
                s.active && claimable(owner, s.player_entity_index, s.mana, s.control_flags)
            })
            .map(|s| (s.mana, s.position))
    }

    // Break the richest accessible ring and claim the released spheres
    // before the rival's balloons return them. Fall back to wizard combat
    // when the remaining towers are poor.
    pub(super) fn castle_raid(&self, pose: PlayerPose, tick: u64) -> Option<Task> {
        let value = |&(mana, p): &(i32, Position)| {
            i64::from(mana) * 10 - i64::from(distance_squared(pose, point(p)).isqrt())
        };
        if let Some((_, p)) = self.claimable_spheres().max_by_key(value)
            && (tick % 2100 < 1200
                || distance_squared(pose, point(p)) < 4500 * 4500 && tick % 500 < 390)
        {
            return Some(Task::Gather(p));
        }
        let home = self
            .sim
            .world_objects()
            .castle()
            .filter(|c| c.active)
            .map(|c| point(c.position));
        rival_bank(&self.castles, home, pose).map(Task::Attack)
    }

    // In Gleph the other castles claim nearly all remaining mana just
    // before we reach 25%. Alternate recapturing unprotected spheres with
    // passes over a rival tower to free more. Leave home upgrades alone.
    pub(super) fn gleph_raid(&self, pose: PlayerPose, tick: u64) -> Option<Task> {
        if self.level != 18 || tick <= 15_000 || !self.loose.is_empty() {
            return None;
        }
        let owner = self.sim.state.entity_index;
        if tick % 4000 < 2100 {
            if let Some(p) = Self::nearest(pose, self.claimable_spheres().map(|(_, p)| p)) {
                return Some(Task::Gather(p));
            }
        }
        let map = self.sim.campaign_minimap_owned_inputs().ok()?;
        let towers = map
            .into_iter()
            .filter(|r| r.active && r.class == 3 && r.model == 2 && r.source_id != owner);
        Self::nearest(pose, towers.map(|r| r.position)).map(Task::Attack)
    }

    // Hodor's 85% objective includes mana carried by living creatures.
    // Claim the largest loose deposits first. Let the linked creatures
    // grow while the castle expands, then guide them home with Possession.
    pub(super) fn hodor_harvest(&self, pose: PlayerPose, tick: u64) -> Option<Task> {
        let best = self
            .claimable_spheres()
            .max_by_key(|&(mana, _)| mana)
            .map(|(_, p)| p);
        if tick >= 32_000 {
            if tick % 3400 < 2600 {
                let roots = self.sim.entities().iter().filter(|e| {
                    e.active && !e.drawing_disabled() && unclaimed_root(e.class, e.model, e.action)
                });
                if let Some(p) = Self::nearest(pose, roots.map(|e| e.position)) {
                    return Some(Task::Gather(p));
                }
            }
            if let Some(p) = best.filter(|_| tick % 3200 < 2000) {
                return Some(Task::Gather(p));
            }
            let enemies = self.actors.iter().filter(|a| {
                living(a)
                    && matches!(
                        a.kind.as_str(),
                        "creature.creature_21"
                            | "creature.creature_28"
                            | "creature.goat"
                            | "creature.spider"
                            | "creature.creature_23"
                    )
            });
            if let Some(p) = Self::nearest(pose, enemies.map(position)) {
                return Some(Task::Attack(p));
            }
        }
        // Several hydras can be active after the first objective.
        let heads = self.sim.entities().iter().filter(|e| {
            e.active
                && (e.class, e.model, e.action) == (5, 27, 233)
                && e.life >= 0
                && !e.drawing_disabled()
        });
        let target = Self::nearest(pose, heads.map(|e| e.position));
        if let Some(p) = best.filter(|_| tick % 6000 < 1400 || target.is_none()) {
            return Some(Task::Gather(p));
        }
        target.map(Task::Attack)
    }
}

fn rival_bank(
    castles: &[(i32, Position)],
    home: Option<Point>,
    pose: PlayerPose,
) -> Option<Position> {
    castles
        .iter()
        .copied()
        .filter(|&(_, p)| Some(point(p)) != home)
        .max_by_key(|&(mana, p)| {
            i64::from(mana) - 2 * i64::from(distance_squared(pose, point(p)).isqrt())
        })
        .filter(|&(mana, _)| mana > 26_000)
        .map(|(_, p)| p)
}

fn unclaimed_root(class: u8, model: u8, action: u8) -> bool {
    (class, model, action) == (5, 22, 176)
}

impl Collector {
    // A sphere can sit across an impassable wall. Try another source for a
    // while, then reconsider it as doors open or the target moves.
    fn track(&mut self, anchor: PlayerPose, tick: u64, limit: u64) {
        if let Some((previous, since)) = self.pursuit
            && distance_squared(previous, (anchor.x, anchor.y)) < 1200 * 1200
        {
            if tick.saturating_sub(since) > limit {
                self.deferred.push((anchor, tick + 2200));
                self.pursuit = None;
            }
        } else {
            self.pursuit = Some((anchor, tick));
        }
    }

    fn available(&self, p: &Position) -> bool {
        !self
            .deferred
            .iter()
            .any(|(at, _)| distance_squared(*at, point(*p)) < 1200 * 1200)
    }

    // Karakir has a second source of mana beyond the initial chamber.
    // Clearing the local families opens a sequence of switches and waves.
    fn karakir(scene: &Scene, pose: PlayerPose) -> Option<Task> {
        let switches = scene.sim.world_objects().authored_switch_producers();
        let waiting = || switches.iter().filter(|s| s.active && !s.fired);
        let hunt = |kind| {
            Scene::nearest(
                pose,
                scene
                    .actors
                    .iter()
                    .filter(|a| living(a) && a.kind.as_str() == kind)
                    .map(position),
            )
            .map(Task::Attack)
        };
        hunt("creature.spider")
            .or_else(|| {
                waiting()
                    .find(|s| s.model == 0 && matches!(s.stage_tag, 6 | 13 | 14))
                    .map(|s| Task::Travel(point(s.position)))
            })
            .or_else(|| {
                waiting().find_map(|s| match s.model {
                    22 => hunt("creature.skeleton"),
                    13 => hunt("creature.dragon"),
                    _ => None,
                })
            })
            .or_else(|| hunt("creature.worm"))
            .or_else(|| {
                // After the last wave the remaining approach switches are
                // visible in the arena, outside the producer list. Follow
                // them in map order to reach the last mana deposits.
                scene
                    .sim
                    .entities()
                    .iter()
                    .find(|e| {
                        e.active
                            && (e.class, e.model) == (11, 0)
                            && !e.drawing_disabled()
                            && matches!(e.source_id, 4 | 10 | 11)
                    })
                    .map(|e| Task::Travel(point(e.position)))
            })
    }

    // The starting ledges in Ymbul and Pav Durivium leave too little room
    // for expansion. Fly to open ground before spending the initial mana.
    fn site(level: usize, seed: u32) -> Option<Point> {
        let (x, y) = match level {
            // Ymbul needs more than the third stage's 38,800 capacity.
            // The southern plain also leaves space for the fourth ring.
            27 => (80, 166),
            // The first two clearings cap the castle at stage three.
            // Cross the seam to leave room for the outer ring.
            28 if seed.is_multiple_of(2) => (42, 228),
            28 => (68, 144),
            _ => return None,
        };
        Some((x * 256, y * 256))
    }

    pub fn order(&mut self, scene: &Scene, seed: u32) -> Order {
        let view = &scene.views[0];
        let tick = view.tick;
        let pose = view.player_pose;
        self.deferred.retain(|(_, until)| tick < *until);
        let sphere = Scene::nearest(
            pose,
            scene.loose.iter().copied().filter(|p| self.available(p)),
        );
        let house = Scene::nearest(pose, scene.unclaimed_houses().filter(|p| self.available(p)));
        let enemy = Scene::nearest(
            pose,
            scene
                .actors
                .iter()
                .filter(|a| hostile(a) || living(a) && a.kind.as_str() == "creature.goat")
                .filter(|a| {
                    a.kind.as_str() != "creature.castle_defender"
                        || !scene
                            .sim
                            .world_objects()
                            .castle_defenders()
                            .iter()
                            .any(|d| {
                                d.active
                                    && d.player_entity_index == scene.sim.state.entity_index
                                    && d.position == position(a)
                            })
                })
                .map(position)
                .filter(|p| self.available(p)),
        );
        let local = |p: &Position| distance_squared(pose, point(*p)) < 5600 * 5600;
        let nearby = if tick % 1600 < 900 {
            sphere
                .filter(local)
                .or(house.filter(local))
                .map(Task::Gather)
                .or_else(|| enemy.filter(local).map(Task::Attack))
        } else {
            None
        };
        let task = nearby
            .or_else(|| sphere.or(house).map(Task::Gather))
            .or_else(|| enemy.map(Task::Attack));
        if let Some(t) = task {
            let (x, y) = t.target();
            self.track(
                PlayerPose { x, y, ..pose },
                tick,
                if matches!(t, Task::Attack(_)) {
                    550
                } else {
                    260
                },
            );
        }

        // Use the live spell price. Even with a full bank, an unclaimed
        // sphere can be the extra capacity needed to pay for the next stage.
        let saving = tick % 1800 < 1560
            && view.player_spells.iter().any(|s| {
                s.acquired
                    && s.id.as_str() == "spell.castle"
                    && view.player_vitals.max_mana >= s.mana_cost
            });
        let home = scene
            .sim
            .world_objects()
            .castle()
            .filter(|c| c.active && c.level > 0 && saving);
        let site =
            Self::site(scene.level, seed).filter(|_| view.source_top_status.castle.is_none());
        let route = if let Some(site) = site {
            Some(Task::Travel(site))
        } else if let Some(castle) = home {
            Some(Task::Travel(point(castle.position)))
        } else if scene.level == 26
            && tick > 1800
            && !matches!(task, Some(Task::Gather(p)) if distance_squared(pose,point(p)) < 4500*4500)
        {
            Self::karakir(scene, pose)
        } else {
            None
        };
        Order {
            task: route.or(task),
            saving,
            returning: home.is_some(),
            building: site.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lannesh_raids_value_nearby_castles_across_the_seam_and_exclude_home() {
        let pose = PlayerPose {
            x: 65520,
            ..Default::default()
        };
        let near = Position {
            x: 50,
            y: 0,
            z: 240,
        };
        let far = Position { x: 16_384, ..near };
        let home = Position { x: 65500, ..near };
        let banks = [(110_000, home), (61_000, far), (48_000, near)];
        assert_eq!(rival_bank(&banks, Some(point(home)), pose), Some(near));
        assert_eq!(rival_bank(&[(26_000, near)], None, pose), None);
        assert!(Raid::Lannesh.needs_funding(12_499, 60_000));
        assert!(!Raid::Lannesh.needs_funding(12_500, 60_000));
        assert!(Raid::Lannesh.needs_funding(12_500, 20_000));
        assert!(!Raid::Lannesh.needs_funding(14_400, 20_000));
    }

    #[test]
    fn jathnar_funds_the_siege_after_the_buildings_and_keeps_claiming_after_banishment() {
        assert!(Raid::select(23, Some(4)).is_none());
        let raid = Raid::select(23, Some(5)).unwrap();
        assert!(raid.needs_funding(28_999, 60_000));
        assert!(raid.needs_funding(29_000, 45_999));
        assert!(!raid.needs_funding(29_000, 46_000));
        assert!(raid.needs_funding(30_000, 46_000));
        assert!(Raid::select(23, Some(6)).is_some());
        assert!(Raid::select(23, None).is_none());
    }

    #[test]
    fn possession_accepts_rival_castle_drops_as_well_as_neutral_spheres() {
        assert!(claimable(1, 2, 8_500, 8));
        assert!(claimable(1, 0, 100, 0));
        assert!(!claimable(1, 1, 8_500, 8));
        assert!(!claimable(1, 2, 8_500, 0x0020_0008));
        assert!(!claimable(1, 2, 0, 8));
    }

    #[test]
    fn hodor_ignores_following_segments_and_creatures_already_going_home() {
        assert!(unclaimed_root(5, 22, 176));
        for action in 177..=181 {
            assert!(!unclaimed_root(5, 22, action));
        }
        assert!(!unclaimed_root(5, 27, 176));
    }

    #[test]
    fn unreachable_pickup_is_deferred_across_the_world_seam_then_retried() {
        let mut collector = Collector::default();
        let p = PlayerPose {
            x: 65530,
            y: 25,
            ..Default::default()
        };
        let across = Position { x: 8, y: 25, z: 0 };
        collector.track(p, 0, 260);
        collector.track(p, 260, 260);
        assert!(collector.available(&across));
        collector.track(p, 261, 260);
        assert!(!collector.available(&across));
        assert!(collector.available(&Position { x: 2300, ..across }));
        collector.deferred.retain(|(_, until)| 2461 < *until);
        assert!(collector.available(&across));
    }
}
