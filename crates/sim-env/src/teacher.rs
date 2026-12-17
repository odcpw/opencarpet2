//! Deterministic rule-based demonstrations and sparring opponents.

use crate::arena::{LIFE, MANA, Mode, Point, Spell, TRIG, UNIT, Wizard, radius_sq, sin_cos};
use crate::{EnvError, FactoredAction, SkirmishArena};

/// Reads the current arena and emits the same masked controls as a learned
/// policy. The teacher has no hidden state or private random stream.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScriptedTeacher;

impl ScriptedTeacher {
    /// # Errors
    /// Returns an error for an invalid wizard slot.
    pub fn action(&self, arena: &SkirmishArena, slot: usize) -> Result<FactoredAction, EnvError> {
        if slot >= arena.wizard_slots() {
            return Err(EnvError("invalid wizard slot"));
        }
        Ok(Self::choose(arena, slot))
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn choose(arena: &SkirmishArena, slot: usize) -> FactoredAction {
        let wizard = &arena.wizards[slot];
        if !wizard.alive() || arena.is_done() {
            return FactoredAction::default();
        }

        let (sin, cos) = sin_cos(wizard.yaw);
        let enemy = target_enemy(arena, slot, wizard.pos);
        let nearby_enemy = enemy.filter(|&pos| wizard.pos.delta(pos).distance_sq() < radius_sq(22));
        let mana = arena
            .spheres
            .iter()
            .flatten()
            .filter(|sphere| {
                sphere.claimed_by.is_none_or(|owner| owner == slot)
                    && arena.visible(slot, sphere.pos, false)
            })
            .min_by_key(|sphere| wizard.pos.delta(sphere.pos).distance_sq())
            .map(|sphere| sphere.pos);
        let support = arena
            .wizards()
            .iter()
            .enumerate()
            .filter(|(id, ally)| {
                *id != slot && arena.allied(slot, *id) && ally.alive() && ally.life < 75
            })
            .min_by_key(|(_, ally)| wizard.pos.delta(ally.pos).distance_sq())
            .map(|(_, ally)| ally.pos);
        let wants_heal = wizard.life < 65
            || support.is_some_and(|pos| wizard.pos.delta(pos).distance_sq() < radius_sq(12));
        let in_danger = arena.projectiles.iter().flatten().any(|shot| {
            !arena.allied(slot, shot.owner)
                && arena.visible(slot, shot.pos, true)
                && (shot.target == Some(slot)
                    || wizard.pos.delta(shot.pos).distance_sq() < radius_sq(9))
        });
        let castle = arena.castles[slot];
        let ready_castle = arena.ready(slot, Spell::Castle);
        let wants_castle = (castle.is_none() && wizard.mana >= 68)
            || (castle.is_some_and(|c| c.stage < 8) && wizard.mana >= 83);
        let can_castle = ready_castle && wants_castle && nearby_enemy.is_none();
        let escape = matches!(arena.config().mode, Mode::Coop { .. })
            && wizard.team == 0
            && arena.exit_active();
        let bank = castle
            .filter(|_| wizard.life < 32 || wizard.mana < 18 || (wants_castle && !ready_castle));
        let mut target = if escape {
            Some(arena.exit)
        } else if can_castle {
            Some(wizard.pos)
        } else if bank.is_some() {
            bank.map(|c| c.pos)
        } else if nearby_enemy.is_some() {
            nearby_enemy
        } else if support.is_some() && wizard.mana >= 20 {
            support
        } else if wizard.mana < 85 || castle.is_none() {
            mana.or(enemy)
        } else {
            enemy.or(mana)
        };
        if !escape && wants_castle && castle.is_none() && !ready_castle && nearby_enemy.is_none() {
            let tile = arena.tile(wizard.pos);
            if tile.hazard == 0 && wizard.pos.z > tile.floor() + 10 * UNIT {
                target = Some(wizard.pos.translate(Point {
                    x: cos * 5 * UNIT / TRIG,
                    y: sin * 5 * UNIT / TRIG,
                    z: -4 * UNIT,
                }));
            }
        }
        if matches!(arena.config().mode, Mode::Coop { .. })
            && wizard.team == 0
            && arena.order != sim_ai_policy::SquadOrder::None
        {
            let ping = arena.ping.unwrap_or(arena.wizards[0].pos);
            target = match arena.order {
                sim_ai_policy::SquadOrder::Escort => {
                    support.or(Some(arena.wizards[usize::from(slot == 0)].pos))
                }
                sim_ai_policy::SquadOrder::GatherMana => arena
                    .spheres
                    .iter()
                    .flatten()
                    .filter(|sphere| {
                        sphere.claimed_by.is_none_or(|owner| owner == slot)
                            && arena.visible(slot, sphere.pos, false)
                    })
                    .min_by_key(|sphere| ping.delta(sphere.pos).distance_sq())
                    .map(|sphere| sphere.pos)
                    .or(Some(ping)),
                sim_ai_policy::SquadOrder::AttackTarget => {
                    target_enemy(arena, slot, ping).or(Some(ping))
                }
                sim_ai_policy::SquadOrder::DefendCastle => {
                    let home = arena
                        .castles
                        .iter()
                        .enumerate()
                        .find_map(|(owner, castle)| {
                            castle.filter(|_| arena.allied(slot, owner)).map(|c| c.pos)
                        })
                        .unwrap_or(ping);
                    target_enemy(arena, slot, home)
                        .filter(|enemy| home.delta(*enemy).distance_sq() < radius_sq(25))
                        .or(Some(home))
                }
                sim_ai_policy::SquadOrder::None => target,
            };
        }
        let (mut action, turn) = steer(wizard, target, bank.is_some());
        let aiming = nearby_enemy.is_some_and(|pos| aimed_at(wizard, pos));
        let attack = [Spell::Meteor, Spell::Lightning, Spell::Fireball]
            .into_iter()
            .find(|&spell| arena.ready(slot, spell));
        let desired = if wants_heal && arena.ready(slot, Spell::Heal) {
            Some(Spell::Heal)
        } else if can_castle {
            Some(Spell::Castle)
        } else if nearby_enemy.is_some() && (aiming || wizard.mana >= MANA / 3) {
            attack
        } else {
            None
        };
        if let Some(spell) = desired {
            if wizard.left != spell {
                action.spell_op = spell as u8 + 1;
            } else if aiming || matches!(spell, Spell::Heal | Spell::Castle) {
                action.cast_left = 1;
            }
        }
        if wizard.shield == 0
            && (in_danger || wizard.life < LIFE / 2)
            && arena.ready(slot, wizard.right)
        {
            action.cast_right = 1;
        }
        if in_danger && turn.abs() <= 70 {
            action.lateral = if slot.is_multiple_of(2) { 1 } else { 2 };
        }

        avoid_terrain(arena, wizard, &mut action);
        action
    }
}

fn target_enemy(arena: &SkirmishArena, slot: usize, pos: Point) -> Option<Point> {
    let rival = arena
        .wizards()
        .iter()
        .enumerate()
        .filter(|(id, wizard)| {
            *id != slot
                && wizard.alive()
                && !arena.allied(slot, *id)
                && arena.visible_wizard(slot, *id)
        })
        .filter(|(_, wizard)| pos.delta(wizard.pos).distance_sq() < radius_sq(65))
        .min_by_key(|(_, wizard)| pos.delta(wizard.pos).distance_sq())
        .map(|(_, wizard)| wizard.pos);
    let creature = arena
        .creatures
        .iter()
        .filter(|creature| {
            creature.life > 0
                && arena.visible(slot, creature.pos, true)
                && creature
                    .owner
                    .is_none_or(|owner| !arena.allied(slot, owner))
        })
        .min_by_key(|creature| pos.delta(creature.pos).distance_sq())
        .map(|creature| creature.pos);
    rival.or(creature)
}

fn steer(wizard: &Wizard, target: Option<Point>, banking: bool) -> (FactoredAction, i32) {
    let (sin, cos) = sin_cos(wizard.yaw);
    let offset = wizard
        .pos
        .delta(target.unwrap_or(wizard.pos))
        .local(sin, cos);
    let planar = offset.x.abs().max(offset.y.abs());
    let turn = heading_error(offset);
    let roll_bin = axis_bin((turn * 2 - i32::from(wizard.roll) / 2).clamp(-31, 31));
    let pitch_bin = axis_bin((offset.z * 44 / (planar + offset.z.abs()).max(UNIT)).clamp(-31, 31));
    let longitudinal = if planar < 2 * UNIT || turn.abs() >= 36 {
        if wizard.throttle > 90 { 2 } else { 0 }
    } else if planar < 5 * UNIT && wizard.throttle > 185 {
        2
    } else {
        1
    };
    let spell_op = 0;
    let _ = banking;
    let lateral = if turn.abs() > 70 && planar < 8 * UNIT {
        if turn < 0 { 1 } else { 2 }
    } else {
        0
    };
    (
        FactoredAction {
            longitudinal,
            lateral,
            roll_bin,
            pitch_bin,
            spell_op,
            ..FactoredAction::default()
        },
        turn,
    )
}

fn aimed_at(wizard: &Wizard, pos: Point) -> bool {
    let (sin, cos) = sin_cos(wizard.yaw);
    let relative = wizard.pos.delta(pos).local(sin, cos);
    let max_error = (relative.x / 7).max(UNIT);
    let (pitch_sin, pitch_cos) = sin_cos(wizard.pitch.cast_unsigned());
    relative.x > 0
        && relative.y.abs() < max_error
        && (relative.z - relative.x * pitch_sin / pitch_cos.max(1)).abs() < max_error
}

fn avoid_terrain(arena: &SkirmishArena, wizard: &Wizard, action: &mut FactoredAction) {
    let (sin, cos) = sin_cos(wizard.yaw);
    let look_ahead = wizard.pos.translate(Point {
        x: cos * 3 * UNIT / TRIG,
        y: sin * 3 * UNIT / TRIG,
        z: 0,
    });
    let tile = arena.tile(look_ahead);
    let climb = wizard.pos.z < tile.floor() + (2 + i32::from(tile.hazard != 0) * 3) * UNIT;
    if climb {
        action.pitch_bin = 8;
        action.longitudinal = 1;
    } else if wizard.pos.z > tile.ceiling() - 2 * UNIT {
        action.pitch_bin = 0;
        action.longitudinal = 1;
    }
}

fn heading_error(local: Point) -> i32 {
    let denominator = (local.x.abs() + local.y.abs()).max(1);
    let sideways = local.y * 64 / denominator;
    if local.x >= 0 {
        sideways
    } else if local.y >= 0 {
        128 - sideways
    } else {
        -128 - sideways
    }
}

#[allow(clippy::cast_sign_loss)] // The result is clamped to a nonnegative bin.
fn axis_bin(magnitude: i32) -> u8 {
    (4 + (magnitude + 4 * magnitude.signum()) / 8).clamp(0, 8) as u8
}
