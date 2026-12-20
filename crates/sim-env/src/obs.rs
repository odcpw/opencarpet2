//! Flat policy observation ABI. Positions are tile-relative, angles use
//! sine/cosine pairs, and normalized features stay in [-1, 1].
//!
//! Spell rows start with Fireball, Lightning, Meteor, Shield, Heal, Speed,
//! Castle and Possess in that order. Rows 8 through 25 are unacquired.
//! Entity kind codes are 0.25 wizard, 0.5 creature, 0.75 mana and 1.0 projectile.
//! Entity allegiance is -1 hostile, 0 neutral or 1 ally. Unused rows are zero.
//! Castle rows are in owner-slot order. Terrain channels are contiguous.

// The observation ABI stores normalized f32 inputs. Counts and grid indices
// are bounded by the fixed entity and terrain dimensions.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::EnvError;
use crate::arena::{
    CREATURE_COUNT, FLIGHT_LIMIT, LIFE, MANA, MANA_COUNT, MANA_GOAL, MAX_WIZARDS, Mode, Outcome,
    PROJECTILE_COUNT, Point, SkirmishArena, Spell, TRIG, UNIT, WORLD, sin_cos,
};

/// Pose and loadout (28 floats).
pub const EGO_OFFSET: usize = 0;
/// 26 rows of acquired, tier, cost, and readiness.
pub const SPELLS_OFFSET: usize = 28;
/// 32 rows of kind, allegiance, relative position and velocity, yaw sine
/// and cosine, life, mana, projectile flag, mana flag, targeting, and distance.
pub const ENTITIES_OFFSET: usize = 132;
/// Eight rows of existence, ally flag, local x and y, stage, life, mana, and distance.
pub const CASTLES_OFFSET: usize = 644;
pub const OBJECTIVE_OFFSET: usize = 708;
/// Relative ground height, hazards (0 dry, 0.5 water, 1 lava), and ceiling clearance.
pub const TERRAIN_OFFSET: usize = 720;
pub const ENTITY_ROWS: usize = 32;
pub const TERRAIN_WIDTH: usize = 17;
pub const OBS_DIM: usize = 1587;

const TILE_COUNT: usize = TERRAIN_WIDTH * TERRAIN_WIDTH;
const MAX_ENTITIES: usize = MAX_WIZARDS - 1 + MANA_COUNT + CREATURE_COUNT + PROJECTILE_COUNT;
const _: () = assert!(TERRAIN_OFFSET + 3 * TILE_COUNT == OBS_DIM);

#[derive(Clone, Copy, Default)]
enum Entity {
    #[default]
    Empty,
    Wizard(usize),
    Ghost(usize),
    Creature(usize),
    Mana(usize),
    Projectile(usize),
}

#[derive(Clone, Copy, Default)]
struct Candidate {
    distance: u32,
    order: usize,
    entity: Entity,
}

#[derive(Default)]
struct EntityFeatures {
    kind: f32,
    hostile: bool,
    ally: bool,
    pos: Point,
    vel: Point,
    facing: (f32, f32),
    life: f32,
    mana: f32,
    targeting: bool,
}

impl SkirmishArena {
    pub(crate) fn visible(&self, slot: usize, pos: Point, audio: bool) -> bool {
        if !self.perception.enabled {
            return true;
        }
        let ego = self.wizards[slot];
        let delta = ego.pos.delta(pos);
        if audio
            && delta.distance_sq()
                <= crate::arena::radius_sq(self.perception.audio_distance.min(127))
        {
            return true;
        }
        let range = if self.config().biome == crate::Biome::Cave {
            self.perception.cave_draw_distance
        } else {
            self.perception.draw_distance
        };
        if delta.distance_sq() > crate::arena::radius_sq(range.min(127)) {
            return false;
        }
        let (sin, cos) = sin_cos(ego.yaw);
        if delta.local(sin, cos).x < 0 {
            return false;
        }
        let steps = (delta.x.abs().max(delta.y.abs()) / (UNIT / 2)).max(1);
        for step in 1..steps {
            let sample = ego.pos.translate(Point {
                x: delta.x * step / steps,
                y: delta.y * step / steps,
                z: delta.z * step / steps,
            });
            let tile = self.tile(sample);
            if sample.z <= tile.floor() || sample.z >= tile.ceiling() {
                return false;
            }
        }
        true
    }

    pub(crate) fn visible_wizard(&self, observer: usize, target: usize) -> bool {
        let pos = self.wizards[target].pos;
        if !self.perception.enabled || self.allied(observer, target) {
            return true;
        }
        if self.cloaked[target]
            && self.wizards[observer].pos.delta(pos).distance_sq()
                > crate::arena::radius_sq(self.perception.audio_distance.min(127))
        {
            return false;
        }
        self.visible(observer, pos, true)
    }

    pub(crate) fn update_perception(&mut self) {
        for observer in 0..self.wizard_slots() {
            for target in 0..self.wizard_slots() {
                if observer == target {
                    continue;
                }
                if self.wizards[target].alive() && self.visible_wizard(observer, target) {
                    self.contacts[observer][target] = crate::arena::Contact {
                        pos: self.wizards[target].pos,
                        tick: self.tick,
                        valid: true,
                    };
                }
                if let Some(castle) = self.castles[target] {
                    if self.allied(observer, target) || self.visible(observer, castle.pos, false) {
                        self.seen_castles[observer][target] = true;
                    }
                } else {
                    self.seen_castles[observer][target] = false;
                }
            }
        }
    }

    /// Write slot zero's observation without allocating.
    ///
    /// # Errors
    /// Returns an error unless the slice has exactly [`OBS_DIM`] elements.
    pub fn write_observation(&self, out: &mut [f32]) -> Result<(), EnvError> {
        self.write_observation_for(0, out)
    }

    /// Write the observation for any configured wizard without allocating.
    ///
    /// # Errors
    /// Returns an error for an invalid slot or output length.
    pub fn write_observation_for(&self, slot: usize, out: &mut [f32]) -> Result<(), EnvError> {
        if slot >= self.wizard_slots() || out.len() != OBS_DIM {
            return Err(EnvError(
                "expected a valid wizard slot and OBS_DIM observation floats",
            ));
        }
        self.observe(slot, out);
        Ok(())
    }

    pub(crate) fn observe(&self, slot: usize, out: &mut [f32]) {
        let ego = &self.wizards[slot];
        let (sin, cos) = sin_cos(ego.yaw);
        let (pitch_sin, pitch_cos) = facing(ego.pitch.cast_unsigned());
        let (roll_sin, roll_cos) = facing(ego.roll.cast_unsigned());
        let castle = self.castles[slot];
        let tile = self.tile(ego.pos);
        // x, y, altitude, yaw/pitch/roll pairs, speed, throttle, strafe,
        // vertical speed, life, mana, castle stage/life/mana, shield, shelter,
        // left spell/ready, right spell/ready, team, alive, boost, respawning.
        out[EGO_OFFSET..SPELLS_OFFSET].copy_from_slice(&[
            ratio(ego.pos.x, WORLD),
            ratio(ego.pos.y, WORLD),
            ratio(ego.pos.z - tile.floor(), FLIGHT_LIMIT),
            ratio(sin, TRIG),
            ratio(cos, TRIG),
            pitch_sin,
            pitch_cos,
            roll_sin,
            roll_cos,
            ratio(ego.speed, 600),
            ratio(ego.throttle, 400),
            ratio(ego.strafe, 180),
            ratio(ego.vel.z, 600),
            fraction(ego.life, LIFE),
            fraction(ego.mana, MANA),
            castle.map_or(0.0, |c| f32::from(c.stage) / 8.0),
            castle.map_or(0.0, |c| fraction(c.life, c.max_life())),
            castle.map_or(0.0, |c| fraction(c.mana, c.max_mana())),
            flag(ego.shield != 0),
            flag(self.sheltered(slot)),
            spell_id(ego.left),
            flag(self.ready(slot, ego.left)),
            spell_id(ego.right),
            flag(self.ready(slot, ego.right)),
            f32::from(ego.team) / 7.0,
            flag(ego.alive()),
            flag(ego.boost != 0),
            flag(ego.respawn != 0),
        ]);

        for (index, row) in out[SPELLS_OFFSET..ENTITIES_OFFSET]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let tier = ego.tier[index];
            let (cost, ready) = Spell::ALL.get(index).map_or((0, false), |&spell| {
                (spell.cost(tier), self.ready(slot, spell))
            });
            row.copy_from_slice(&[
                flag(tier != 0),
                f32::from(tier) / 3.0,
                fraction(cost, MANA),
                flag(ready),
            ]);
        }

        self.observe_entities(slot, sin, cos, &mut out[ENTITIES_OFFSET..CASTLES_OFFSET]);
        for (owner, row) in out[CASTLES_OFFSET..OBJECTIVE_OFFSET]
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .enumerate()
        {
            if let Some(castle) = self.castles[owner].filter(|_| {
                !self.perception.enabled
                    || self.allied(slot, owner)
                    || self.seen_castles[slot][owner]
            }) {
                let delta = ego.pos.delta(castle.pos);
                let local = delta.local(sin, cos);
                row.copy_from_slice(&[
                    1.0,
                    flag(self.allied(slot, owner)),
                    ratio(local.x, WORLD / 2),
                    ratio(local.y, WORLD / 2),
                    f32::from(castle.stage) / 8.0,
                    fraction(castle.life, castle.max_life()),
                    fraction(castle.mana, castle.max_mana()),
                    distance_norm(delta.distance_sq()),
                ]);
            } else {
                row.fill(0.0);
            }
        }

        self.observe_objective(slot, sin, cos, &mut out[OBJECTIVE_OFFSET..TERRAIN_OFFSET]);
        self.observe_terrain(ego.pos, sin, cos, &mut out[TERRAIN_OFFSET..]);
    }

    fn observe_entities(&self, slot: usize, sin: i32, cos: i32, out: &mut [f32]) {
        let ego = &self.wizards[slot];
        let mut candidates = [Candidate::default(); MAX_ENTITIES];
        let mut count = 0;
        let mut add = |entity, pos| {
            candidates[count] = Candidate {
                distance: ego.pos.delta(pos).distance_sq(),
                order: count,
                entity,
            };
            count += 1;
        };
        for (id, wizard) in self.wizards().iter().enumerate() {
            if slot != id && wizard.alive() {
                if self.visible_wizard(slot, id) {
                    add(Entity::Wizard(id), wizard.pos);
                } else {
                    let contact = self.contacts[slot][id];
                    if !self.cloaked[id]
                        && contact.valid
                        && self.tick.saturating_sub(contact.tick) <= self.perception.memory_ticks
                    {
                        add(Entity::Ghost(id), contact.pos);
                    }
                }
            }
        }
        for (id, creature) in self.creatures.iter().enumerate() {
            if creature.life > 0 && self.visible(slot, creature.pos, true) {
                add(Entity::Creature(id), creature.pos);
            }
        }
        for (id, sphere) in self.spheres.iter().enumerate() {
            if let Some(sphere) = sphere.filter(|sphere| self.visible(slot, sphere.pos, false)) {
                add(Entity::Mana(id), sphere.pos);
            }
        }
        for (id, projectile) in self.projectiles.iter().enumerate() {
            if let Some(projectile) =
                projectile.filter(|projectile| self.visible(slot, projectile.pos, true))
            {
                add(Entity::Projectile(id), projectile.pos);
            }
        }
        let rank = |entry: &Candidate| (entry.distance, entry.order);
        if count > ENTITY_ROWS {
            candidates[..count].select_nth_unstable_by_key(ENTITY_ROWS, rank);
        }
        let present = count.min(ENTITY_ROWS);
        candidates[..present].sort_unstable_by_key(rank);
        // A single signed allegiance keeps the entity row at 16 features.
        for (candidate, row) in candidates[..present]
            .iter()
            .zip(out.as_chunks_mut::<16>().0.iter_mut())
        {
            let entity = self.entity_features(slot, candidate.entity);
            let delta = ego.pos.delta(entity.pos).local(sin, cos);
            let velocity = Point {
                x: entity.vel.x - ego.vel.x,
                y: entity.vel.y - ego.vel.y,
                z: entity.vel.z - ego.vel.z,
            }
            .local(sin, cos);
            row.copy_from_slice(&[
                entity.kind,
                flag(entity.ally) - flag(entity.hostile),
                ratio(delta.x, WORLD / 2),
                ratio(delta.y, WORLD / 2),
                ratio(delta.z, FLIGHT_LIMIT),
                ratio(velocity.x, 1560),
                ratio(velocity.y, 1560),
                ratio(velocity.z, 1560),
                entity.facing.0,
                entity.facing.1,
                entity.life,
                entity.mana,
                flag(matches!(candidate.entity, Entity::Projectile(_))),
                flag(matches!(candidate.entity, Entity::Mana(_))),
                flag(entity.targeting),
                distance_norm(candidate.distance),
            ]);
        }
        out[present * 16..].fill(0.0);
    }

    fn entity_features(&self, slot: usize, entity: Entity) -> EntityFeatures {
        let ego = &self.wizards[slot];
        match entity {
            Entity::Wizard(id) => {
                let wizard = &self.wizards[id];
                EntityFeatures {
                    kind: 0.25,
                    hostile: !self.allied(slot, id),
                    ally: self.allied(slot, id),
                    pos: wizard.pos,
                    vel: wizard.vel,
                    facing: facing(wizard.yaw.wrapping_sub(ego.yaw)),
                    life: fraction(wizard.life, LIFE),
                    mana: fraction(wizard.mana, MANA),
                    targeting: self.aimed_hostile(id, 50 * UNIT) == Some(slot),
                }
            }
            Entity::Ghost(id) => {
                let contact = self.contacts[slot][id];
                let age = self.tick.saturating_sub(contact.tick);
                EntityFeatures {
                    kind: 0.25,
                    hostile: true,
                    pos: contact.pos,
                    life: 1.0 - age as f32 / (self.perception.memory_ticks.max(1) + 1) as f32,
                    ..EntityFeatures::default()
                }
            }
            Entity::Creature(id) => {
                let creature = &self.creatures[id];
                let ally = creature.owner.is_some_and(|owner| self.allied(slot, owner));
                let (sin, cos) = sin_cos(ego.yaw);
                let vel = creature.vel.local(sin, cos);
                let speed = (vel.flat_sq() as f32).sqrt().max(1.0);
                EntityFeatures {
                    kind: 0.5,
                    hostile: !ally,
                    ally,
                    pos: creature.pos,
                    vel: creature.vel,
                    facing: (vel.y as f32 / speed, vel.x as f32 / speed),
                    life: fraction(creature.life, 48),
                    targeting: creature.target == Some(slot),
                    ..EntityFeatures::default()
                }
            }
            Entity::Mana(id) => {
                let sphere = self.spheres[id].expect("ranked sphere is present");
                EntityFeatures {
                    kind: 0.75,
                    pos: sphere.pos,
                    mana: fraction(sphere.value, MANA),
                    ..EntityFeatures::default()
                }
            }
            Entity::Projectile(id) => {
                let projectile = self.projectiles[id].expect("ranked projectile is present");
                EntityFeatures {
                    kind: 1.0,
                    hostile: !self.allied(slot, projectile.owner),
                    ally: self.allied(slot, projectile.owner),
                    pos: projectile.pos,
                    vel: projectile.vel,
                    facing: facing(projectile.yaw.wrapping_sub(ego.yaw)),
                    targeting: projectile.target == Some(slot),
                    ..EntityFeatures::default()
                }
            }
            Entity::Empty => unreachable!("only occupied candidate rows are written"),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn observe_objective(&self, slot: usize, sin: i32, cos: i32, out: &mut [f32]) {
        let ego = &self.wizards[slot];
        let coop = matches!(self.config().mode, Mode::Coop { .. });
        let goal = coop && ego.team == 0;
        let exit = self.exit_active() && goal;
        let mut alive = 0_u8;
        let mut alive_allies = 0_u8;
        let mut remaining_rivals = 0_u8;
        let mut initial_rivals = 0_u8;
        let mut enemy_score = 0;
        let mut ally_score = 0;
        for wizard in self.wizards() {
            alive += u8::from(wizard.alive());
            if wizard.team == ego.team {
                alive_allies += u8::from(wizard.in_match());
                ally_score += wizard.score;
            } else {
                initial_rivals += 1;
                remaining_rivals += u8::from(wizard.in_match());
                enemy_score += wizard.score;
            }
        }
        let hostile_creatures = if goal {
            self.creatures
                .iter()
                .filter(|creature| creature.life > 0)
                .count() as u8
        } else {
            0
        };
        let initial_targets = initial_rivals + if goal { CREATURE_COUNT as u8 } else { 0 };
        let remaining_targets = remaining_rivals + hostile_creatures;
        let progress = if self.outcome == Some(Outcome::Win(ego.team)) {
            1.0
        } else {
            fraction(
                u16::from(initial_targets - remaining_targets),
                u16::from(initial_targets),
            )
        };
        let rival = self
            .wizards()
            .iter()
            .enumerate()
            .filter(|(id, wizard)| *id != slot && !self.allied(slot, *id) && wizard.alive())
            .filter_map(|(id, wizard)| {
                if self.visible_wizard(slot, id) {
                    Some(wizard.pos)
                } else {
                    let c = self.contacts[slot][id];
                    (!self.cloaked[id]
                        && c.valid
                        && self.tick.saturating_sub(c.tick) <= self.perception.memory_ticks)
                        .then_some(c.pos)
                }
            })
            .min_by_key(|pos| ego.pos.delta(*pos).distance_sq());
        let target = if exit {
            Some(self.exit)
        } else {
            rival.or_else(|| {
                self.creatures
                    .iter()
                    .filter(|creature| {
                        creature.life > 0
                            && self.visible(slot, creature.pos, true)
                            && creature.owner.is_none_or(|owner| !self.allied(slot, owner))
                    })
                    .min_by_key(|creature| ego.pos.delta(creature.pos).distance_sq())
                    .map(|creature| creature.pos)
            })
        };
        let target = if self.order != sim_ai_policy::SquadOrder::None && ego.team == 0 {
            self.ping.or(target)
        } else {
            target
        };
        let local = target.map_or(Point::default(), |pos| ego.pos.delta(pos).local(sin, cos));
        out.copy_from_slice(&[
            flag(coop),
            progress,
            ratio(local.x, WORLD / 2),
            ratio(local.y, WORLD / 2),
            if goal {
                fraction(self.team_mana(slot), MANA_GOAL)
            } else {
                0.0
            },
            flag(exit),
            f32::from(remaining_rivals) / 8.0,
            f32::from(alive_allies - u8::from(ego.in_match())) / 8.0,
            self.tick as f32 / self.config().max_ticks as f32,
            (ally_score - enemy_score).clamp(-250, 250) as f32 / 250.0,
            self.castles.iter().flatten().count() as f32 / 8.0,
            f32::from(alive) / self.wizard_slots() as f32,
        ]);
        if ego.team == 0 {
            out[8..12].fill(0.0);
            let index = self.order.tag();
            if index > 0 {
                out[usize::from(index) + 7] = 1.0;
            }
        }
    }

    fn observe_terrain(&self, ego: Point, sin: i32, cos: i32, out: &mut [f32]) {
        let (ground, rest) = out.split_at_mut(TILE_COUNT);
        let (hazards, clearance) = rest.split_at_mut(TILE_COUNT);
        let reference = self.tile(ego).floor();
        // The middle row/column intersect at the wizard's tile. Increasing
        // columns moves forward, increasing rows moves right, two tiles apart.
        for y in -8..=8 {
            let dx = -y * sin * (2 * UNIT) / TRIG;
            let dy = y * cos * (2 * UNIT) / TRIG;
            for x in -8..=8 {
                let index = ((y + 8) * 17 + x + 8) as usize;
                let pos = ego.translate(Point {
                    x: dx + x * cos * (2 * UNIT) / TRIG,
                    y: dy + x * sin * (2 * UNIT) / TRIG,
                    z: 0,
                });
                let tile = self.tile(pos);
                ground[index] = ratio(tile.floor() - reference, 20 * UNIT);
                hazards[index] = f32::from(tile.hazard) / 2.0;
                clearance[index] = ratio(tile.ceiling() - ego.z, 24 * UNIT).max(0.0);
            }
        }
    }
}

fn distance_norm(distance: u32) -> f32 {
    ((distance as f32).sqrt() / (WORLD / 2) as f32).min(1.0)
}

fn ratio(value: i32, scale: i32) -> f32 {
    (value as f32 / scale as f32).clamp(-1.0, 1.0)
}

fn fraction(value: u16, max: u16) -> f32 {
    (f32::from(value) / f32::from(max.max(1))).min(1.0)
}

fn flag(value: bool) -> f32 {
    f32::from(u8::from(value))
}

fn facing(yaw: u8) -> (f32, f32) {
    let (sin, cos) = sin_cos(yaw);
    (ratio(sin, TRIG), ratio(cos, TRIG))
}

fn spell_id(spell: Spell) -> f32 {
    (f32::from(spell as u8) + 1.0) / 26.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::Sphere;
    use crate::{ArenaConfig, Biome};

    #[test]
    #[allow(clippy::float_cmp)] // These features have exact binary representations.
    fn ridge_hides_enemy_audio_reveals_and_memory_freezes_position() {
        let mut arena = SkirmishArena::new(ArenaConfig::default(), 123).unwrap();
        arena.terrain.fill(crate::arena::Tile {
            ground: 1,
            roof: 0,
            hazard: 0,
        });
        arena.wizards[0].pos = Point {
            x: 20 * UNIT,
            y: 20 * UNIT,
            z: 8 * UNIT,
        };
        arena.wizards[0].yaw = 0;
        arena.wizards[1].pos = Point {
            x: 40 * UNIT,
            y: 20 * UNIT,
            z: 8 * UNIT,
        };
        for creature in &mut arena.creatures {
            creature.life = 0;
        }
        arena.spheres.fill(None);
        arena.contacts = [[crate::arena::Contact::default(); MAX_WIZARDS]; MAX_WIZARDS];
        arena.terrain[20 * 256 + 30].ground = 20;
        let mut obs = [0.0; OBS_DIM];
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET], 0.0);
        arena.terrain[20 * 256 + 30].ground = 1;
        arena.update_perception();
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET], 0.25);
        let old_x = obs[ENTITIES_OFFSET + 2];
        arena.terrain[20 * 256 + 30].ground = 20;
        arena.wizards[1].pos.x += 3 * UNIT;
        arena.tick += 1;
        arena.update_perception();
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET + 2], old_x);
        assert!(obs[ENTITIES_OFFSET + 10] < 1.0);
        arena.tick += 61;
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET], 0.0);
        arena.wizards[1].pos.x = 25 * UNIT;
        arena.wizards[1].pos.y = 20 * UNIT;
        arena.wizards[0].yaw = 128;
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET], 0.25);
        arena.wizards[1].pos.x = 40 * UNIT;
        arena.terrain[20 * 256 + 30].ground = 1;
        arena.wizards[0].yaw = 0;
        arena.set_wizard_cloaked(1, true).unwrap();
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET], 0.0);
        arena.wizards[1].pos.x = 25 * UNIT;
        arena.write_observation(&mut obs).unwrap();
        assert_eq!(obs[ENTITIES_OFFSET], 0.25);
    }

    #[test]
    #[allow(clippy::float_cmp)] // One-hot and power-of-two ratios are exact.
    fn smart_ping_encodes_order_and_relative_position() {
        let mut arena = SkirmishArena::new(
            ArenaConfig {
                mode: Mode::Coop { allies: 2 },
                ..ArenaConfig::default()
            },
            42,
        )
        .unwrap();
        arena.wizards[0].pos = Point {
            x: 20 * UNIT,
            y: 20 * UNIT,
            z: 8 * UNIT,
        };
        arena.wizards[0].yaw = 0;
        let mut obs = [0.0; OBS_DIM];
        let orders = [
            sim_ai_policy::SquadOrder::Escort,
            sim_ai_policy::SquadOrder::GatherMana,
            sim_ai_policy::SquadOrder::AttackTarget,
            sim_ai_policy::SquadOrder::DefendCastle,
        ];
        for (index, order) in orders.into_iter().enumerate() {
            arena.set_smart_ping(order, Some((24, 23)));
            arena.write_observation(&mut obs).unwrap();
            assert_eq!(obs[OBJECTIVE_OFFSET + 2], 4.0 / 128.0);
            assert_eq!(obs[OBJECTIVE_OFFSET + 3], 3.0 / 128.0);
            for j in 0..4 {
                assert_eq!(obs[716 + j], f32::from(u8::from(index == j)));
            }
        }
    }

    #[test]
    fn rows_are_complete_ranked_and_toroidal() {
        let mut arena = SkirmishArena::new(
            ArenaConfig {
                biome: Biome::Cave,
                ..ArenaConfig::default()
            },
            99,
        )
        .unwrap();
        let start = Point {
            x: WORLD - UNIT,
            y: 0,
            z: 16 * UNIT,
        };
        let sphere = Point { x: UNIT, ..start };
        arena.wizards[0].pos = start;
        arena.wizards[0].yaw = 0;
        arena.wizards[1].pos = Point {
            x: 9 * UNIT,
            ..start
        };
        arena.spheres.fill(None);
        arena.spheres[1] = Some(Sphere {
            pos: sphere,
            value: 17,
            claimed_by: None,
        });
        for creature in &mut arena.creatures {
            creature.life = 0;
        }
        let mut obs = [f32::NAN; OBS_DIM];
        arena.write_observation(&mut obs).unwrap();
        assert!(obs.iter().all(|x| (-1.0..=1.0).contains(x)));
        let entries = obs[ENTITIES_OFFSET..CASTLES_OFFSET].as_chunks::<16>().0;
        assert_eq!(entries[0][0].to_bits(), 0.75_f32.to_bits());
        assert_eq!(entries[0][2].to_bits(), (2.0_f32 / 128.0).to_bits());
        assert_eq!(entries[0][14].to_bits(), 0);
        assert!(entries[0][15] < entries[1][15]);
        assert_eq!(entries[1][1].to_bits(), (-1.0_f32).to_bits());
        assert!(entries[2..].iter().flatten().all(|x| x.to_bits() == 0));
        assert_eq!(obs[TERRAIN_OFFSET + TILE_COUNT / 2].to_bits(), 0);
        assert!(arena.write_observation(&mut obs[..OBS_DIM - 1]).is_err());
    }
}
