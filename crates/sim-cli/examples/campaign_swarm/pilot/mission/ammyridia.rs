//! Keep a base between wyvern passes, then recover the jars lost to thieves.
use super::{
    GameCommand, GameRenderObservation, LongitudinalControl, Position, Scene, Task, cast, point,
};

pub(super) struct Patrol<'a> {
    view: &'a GameRenderObservation,
    recovery: Option<Position>,
}

fn provision(tick: u64, deposits: i32) -> bool {
    deposits < 90_000 && tick % 18_000 < 12_800
}

fn dropped_jar(family: u8, action: u8) -> bool {
    // The jar first moves with the thief. Only the resting pickup can be
    // reclaimed. A selected spell on cooldown also retains its holder.
    matches!((family, action), (0, 1) | (1, 4))
}

impl<'a> Patrol<'a> {
    pub fn start(scene: &'a Scene<'_>) -> Option<Self> {
        (scene.level == 20 && scene.views.len() == 1 && scene.exit.is_none()).then(|| Self {
            view: &scene.views[0],
            recovery: None,
        })
    }

    pub fn collecting(&self) -> bool {
        provision(
            self.view.tick,
            self.view.source_top_status.castle.map_or(0, |c| c.mana),
        )
    }

    pub fn intercept(&mut self, scene: &Scene<'_>, task: Option<Task>) -> Option<Task> {
        // Keep the wyverns over the castle through the second collection
        // cycle. Leaving early draws them away from the defenders.
        if self.view.tick < 29_650 {
            return task;
        }
        let acquired = |name| {
            self.view
                .player_spells
                .iter()
                .any(|s| s.id.as_str() == name && s.acquired)
        };
        let fireball = acquired("spell.fireball");
        let missing = if !fireball {
            Some(0)
        } else if !acquired("spell.possession") {
            Some(1)
        } else {
            None
        };
        let pose = self.view.player_pose;
        if let Some(family) = missing {
            let spells = scene.sim.shared_spells();
            let jars = spells
                .pickups()
                .iter()
                .chain(spells.dynamic_pickups())
                .filter(|s| {
                    s.active && s.class == 15 && s.model == family && dropped_jar(family, s.action)
                });
            self.recovery = Scene::nearest(pose, jars.map(|s| s.position));
            if let Some(p) = self.recovery {
                return Some(Task::Travel(point(p)));
            }
        }
        if fireball {
            scene.objective(pose).or(task)
        } else {
            task
        }
    }

    pub fn finish(&self, cmd: &mut GameCommand, distance: u32, returning: bool) {
        if !returning && self.view.tick.is_multiple_of(55) && self.view.player_vitals.mana > 3000 {
            cast(self.view, cmd, "spell.shield");
        }
        if let Some(jar) = self.recovery.filter(|_| distance < 1200) {
            let height = i32::from(self.view.player_pose.z) - i32::from(jar.z) - 50;
            cmd.pitch_axis = (height / 3).clamp(-110, 110) as i8;
            cmd.full_stop = false;
            cmd.longitudinal = if distance < 180 {
                LongitudinalControl::Decelerate
            } else {
                LongitudinalControl::Accelerate
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ammyridia_only_recovers_grounded_fireball_and_possession_jars() {
        assert!(dropped_jar(0, 1));
        assert!(dropped_jar(1, 4));
        for (family, action) in [(0, 78), (1, 78), (0, 4), (1, 5), (2, 7)] {
            assert!(!dropped_jar(family, action));
        }
    }

    #[test]
    fn ammyridia_leaves_the_base_to_engage_between_collection_passes() {
        assert!(provision(12_799, 0));
        assert!(!provision(12_800, 0));
        assert!(provision(18_000, 89_999));
        assert!(!provision(18_000, 90_000));
    }
}
