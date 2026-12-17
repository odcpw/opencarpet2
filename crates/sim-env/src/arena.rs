//! Fixed-tick arena with integer motion, seeded terrain and bounded entity pools.
// Angle, terrain and pool indices are reduced to their bounded ranges before narrowing.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

pub mod gates;

use std::hash::{Hash, Hasher};

use sim_input::PlayerCommand;

use crate::action::{LEFT_ON, RIGHT_ON, SPELL_COUNT, SPELL_OFFSET};
use crate::reward::RewardEvents;
use crate::{ACTION_LOGITS, EnvError, FactoredAction, RewardProfile};

pub const MAX_WIZARDS: usize = 8;
pub const TERRAIN_SIDE: usize = 256;
pub const TERRAIN_SNAPSHOT_SIDE: usize = 64;
pub(crate) const UNIT: i32 = 256;
pub(crate) const WORLD: i32 = 256 * UNIT;
pub(crate) const TRIG: i32 = 1024;
pub(crate) const LIFE: u16 = 100;
pub(crate) const MANA: u16 = 120;
pub(crate) const MANA_GOAL: u16 = 120;
pub(crate) const FLIGHT_LIMIT: i32 = 72 * UNIT;
const RESPAWN_COST: u16 = 16;
const RESPAWN_DELAY: u8 = 30;
const MAX_FORWARD: i32 = 400;
const MAX_STRAFE: i32 = 180;
const CREATURE_LIFE: u16 = 48;
pub(crate) const CREATURE_COUNT: usize = 6;
pub(crate) const MANA_COUNT: usize = 28;
pub(crate) const PROJECTILE_COUNT: usize = 48;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Biome {
    #[default]
    Day,
    Night,
    Cave,
    FireNight,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Mode {
    #[default]
    Pvp,
    /// The first `allies` slots form a team, with any extra slots as rivals.
    Coop { allies: u8 },
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ArenaConfig {
    pub wizard_slots: u8,
    pub biome: Biome,
    pub mode: Mode,
    pub frame_skip: u8,
    pub max_ticks: u32,
    pub reward_profile: RewardProfile,
}

impl Default for ArenaConfig {
    fn default() -> Self {
        Self {
            wizard_slots: 2,
            biome: Biome::Day,
            mode: Mode::Pvp,
            frame_skip: 3,
            max_ticks: 1800,
            reward_profile: RewardProfile::AggressiveDuelist,
        }
    }
}

impl ArenaConfig {
    pub(crate) fn validate(self) -> Result<(), EnvError> {
        if !(2..=8).contains(&self.wizard_slots) || self.frame_skip == 0 || self.max_ticks == 0 {
            return Err(EnvError(
                "expected 2–8 wizards, positive frame skip and positive tick limit",
            ));
        }
        if let Mode::Coop { allies } = self.mode
            && (!(1..=7).contains(&allies) || allies > self.wizard_slots)
        {
            return Err(EnvError(
                "co-op requires 1–7 allied wizards within the configured slots",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepOutcome {
    pub rewards: [f32; MAX_WIZARDS],
    pub done: bool,
    pub ticks: u8,
}

/// Sampled in row-major order at world coordinates (4*x, 4*y).
/// Heights are world units. Hazard values are 0 (clear), 1 (water), and 2 (lava).
pub struct TerrainSnapshot {
    pub heights: Vec<u8>,
    pub hazards: Vec<u8>,
}

/// World coordinates. The map wraps on x and y, and z is altitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldPosition {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WizardSnapshot {
    pub slot: usize,
    pub team: u8,
    pub alive: bool,
    pub position: WorldPosition,
    /// Yaw, pitch and roll use radians, with yaw zero pointing along +x.
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub life: u16,
    pub max_life: u16,
    pub mana: u16,
    pub max_mana: u16,
    /// Remaining shield ticks.
    pub shield: u8,
    pub selected_spell: u8,
    pub score: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastleSnapshot {
    pub slot: usize,
    pub team: u8,
    pub position: WorldPosition,
    pub stage: u8,
    pub life: u16,
    pub mana: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereSnapshot {
    pub position: WorldPosition,
    pub mana: u16,
    pub owner: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureSnapshot {
    /// Kind 0 is the arena's roaming creature.
    pub kind: u8,
    pub position: WorldPosition,
    pub life: u16,
    pub max_life: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileSnapshot {
    pub spell: u8,
    pub owner: usize,
    pub position: WorldPosition,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmartPingSnapshot {
    pub order: u8,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, Hash)]
pub(crate) struct Point {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Point {
    fn world_position(self) -> WorldPosition {
        #[allow(clippy::cast_precision_loss)] // Arena coordinates fit exactly in f32.
        const SCALE: f32 = 1.0 / UNIT as f32;
        #[allow(clippy::cast_precision_loss)]
        WorldPosition {
            x: self.x as f32 * SCALE,
            y: self.y as f32 * SCALE,
            z: self.z as f32 * SCALE,
        }
    }

    pub(crate) fn delta(self, target: Self) -> Self {
        Self {
            x: wrap_delta(target.x - self.x),
            y: wrap_delta(target.y - self.y),
            z: target.z - self.z,
        }
    }

    pub(crate) fn translate(self, vel: Self) -> Self {
        Self {
            x: (self.x + vel.x).rem_euclid(WORLD),
            y: (self.y + vel.y).rem_euclid(WORLD),
            z: self.z + vel.z,
        }
    }

    pub(crate) fn flat_sq(self) -> u32 {
        let x = self.x.unsigned_abs();
        let y = self.y.unsigned_abs();
        x * x + y * y
    }

    pub(crate) fn distance_sq(self) -> u32 {
        self.flat_sq() + self.z.unsigned_abs().pow(2)
    }

    pub(crate) fn local(self, sin: i32, cos: i32) -> Self {
        Self {
            x: (self.x * cos + self.y * sin) / TRIG,
            y: (self.y * cos - self.x * sin) / TRIG,
            z: self.z,
        }
    }
}

fn wrap_delta(delta: i32) -> i32 {
    (delta + WORLD / 2).rem_euclid(WORLD) - WORLD / 2
}

// One turn is 256 angle units. The integer sine table uses quarter-wave
// symmetry and a rational approximation on [0, pi].
const SINE: [i32; 256] = {
    let mut values = [0; 256];
    let mut angle = 0;
    while angle < 256 {
        let phase = (angle as i32) & 127;
        let product = phase * (128 - phase);
        let sign = if angle < 128 { 1 } else { -1 };
        values[angle] = sign * (16 * TRIG * product) / (5 * 128 * 128 - 4 * product);
        angle += 1;
    }
    values
};

pub(crate) fn sin_cos(angle: u8) -> (i32, i32) {
    (
        SINE[usize::from(angle)],
        SINE[usize::from(angle.wrapping_add(64))],
    )
}

fn thrust(yaw: u8, pitch: i8, forward: i32, strafe: i32) -> Point {
    let (sin, cos) = sin_cos(yaw);
    let (vertical, horizontal) = sin_cos(pitch.cast_unsigned());
    let pace = forward * horizontal / TRIG;
    Point {
        x: (pace * cos - strafe * sin) / TRIG,
        y: (pace * sin + strafe * cos) / TRIG,
        z: forward * vertical / TRIG,
    }
}

#[derive(Clone, Copy, Debug, Default, Hash)]
pub(crate) struct Tile {
    pub ground: u8,
    pub roof: u8,
    pub hazard: u8,
}

/// Collision heights at a fixed-point position, including the local terrain slope.
pub(crate) struct Surface {
    floor: i32,
    ceiling: i32,
    pub hazard: u8,
}

impl Surface {
    pub(crate) fn floor(&self) -> i32 {
        self.floor
    }
    pub(crate) fn ceiling(&self) -> i32 {
        self.ceiling
    }
}

/// External height samples are eighths of a horizontal tile.
pub const HEIGHT_SAMPLES_PER_UNIT: u8 = 8;
pub const CUSTOM_CAVE_CLEARANCE: u8 = 24;

#[derive(Clone, Copy, Debug, Default, Hash)]
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: u16) -> i32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        i32::from((self.0 >> 48) as u16 % bound)
    }
}

fn noise_grid(rng: &mut Lcg) -> [[i32; 16]; 16] {
    std::array::from_fn(|_| std::array::from_fn(|_| rng.next(256)))
}

fn noise(grid: &[[i32; 16]; 16], x: usize, y: usize, scale: usize) -> i32 {
    let (gx, gy) = ((x >> scale) & 15, (y >> scale) & 15);
    let span = 1 << scale;
    let (fx, fy) = ((x & (span - 1)) as i32, (y & (span - 1)) as i32);
    let span = span as i32;
    let next_x = (gx + 1) & 15;
    let next_y = (gy + 1) & 15;
    let top = grid[gy][gx] * (span - fx) + grid[gy][next_x] * fx;
    let bottom = grid[next_y][gx] * (span - fx) + grid[next_y][next_x] * fx;
    (top * (span - fy) + bottom * fy) / (span * span)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub(crate) enum Spell {
    Fireball,
    Lightning,
    Meteor,
    Shield,
    Heal,
    Speed,
    Castle,
    Possess,
}

impl Spell {
    pub(crate) const ALL: [Self; 8] = [
        Self::Fireball,
        Self::Lightning,
        Self::Meteor,
        Self::Shield,
        Self::Heal,
        Self::Speed,
        Self::Castle,
        Self::Possess,
    ];

    pub(crate) fn cost(self, tier: u8) -> u16 {
        let base = match self {
            Self::Fireball => 7,
            Self::Lightning => 12,
            Self::Meteor | Self::Castle => 18,
            Self::Shield => 8,
            Self::Heal => 10,
            Self::Speed => 5,
            Self::Possess => 6,
        };
        base + u16::from(tier.saturating_sub(1)) * 3
    }

    fn cooldown(self) -> u8 {
        match self {
            Self::Fireball => 12,
            Self::Lightning => 17,
            Self::Meteor => 24,
            Self::Shield | Self::Heal => 30,
            Self::Speed | Self::Castle => 22,
            Self::Possess => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash)]
pub(crate) struct Wizard {
    pub pos: Point,
    pub vel: Point,
    pub yaw: u8,
    pub pitch: i8,
    pub roll: i8,
    pub speed: i32,
    pub throttle: i32,
    pub strafe: i32,
    pub life: u16,
    pub mana: u16,
    pub collected: u16,
    pub team: u8,
    pub left: Spell,
    pub right: Spell,
    pub shield: u8,
    pub shield_owner: u8,
    pub boost: u8,
    pub respawn: u8,
    pub tier: [u8; SPELL_COUNT],
    pub cooldown: [u8; SPELL_COUNT],
    pub score: i64,
}

impl Default for Wizard {
    fn default() -> Self {
        Self {
            pos: Point::default(),
            vel: Point::default(),
            yaw: 0,
            pitch: 0,
            roll: 0,
            speed: 0,
            throttle: 0,
            strafe: 0,
            life: LIFE,
            mana: 58,
            collected: 0,
            team: 0,
            left: Spell::Fireball,
            right: Spell::Shield,
            shield: 0,
            shield_owner: 0,
            boost: 0,
            respawn: 0,
            tier: [
                1, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            cooldown: [0; SPELL_COUNT],
            score: 0,
        }
    }
}

impl Wizard {
    pub(crate) fn alive(self) -> bool {
        self.life != 0
    }
    pub(crate) fn in_match(self) -> bool {
        self.alive() || self.respawn != 0
    }
}

#[derive(Clone, Copy, Debug, Hash)]
pub(crate) struct Castle {
    pub pos: Point,
    pub stage: u8,
    pub life: u16,
    pub mana: u16,
}

impl Castle {
    pub(crate) fn max_life(self) -> u16 {
        55 + 18 * u16::from(self.stage)
    }
    pub(crate) fn max_mana(self) -> u16 {
        30 + 15 * u16::from(self.stage)
    }
}

#[derive(Clone, Copy, Debug, Hash)]
pub(crate) struct Sphere {
    pub pos: Point,
    pub value: u16,
    pub claimed_by: Option<usize>,
}

#[derive(Clone, Copy, Debug, Hash)]
pub(crate) struct Creature {
    pub pos: Point,
    pub vel: Point,
    pub life: u16,
    pub target: Option<usize>,
    pub owner: Option<usize>,
    pub possession: u8,
    pub attack_delay: u8,
}

#[derive(Clone, Copy, Debug, Hash)]
pub(crate) struct Projectile {
    pub pos: Point,
    pub vel: Point,
    pub yaw: u8,
    pub owner: usize,
    pub spell: Spell,
    pub power: u16,
    pub ttl: u8,
    pub target: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Outcome {
    Win(u8),
    Draw,
}

/// One complete match. Only construction allocates the terrain and all
/// Limits information available to a policy. Distances are in terrain tiles.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PerceptionConfig {
    pub enabled: bool,
    pub draw_distance: u32,
    pub cave_draw_distance: u32,
    pub audio_distance: u32,
    pub memory_ticks: u32,
}
impl Default for PerceptionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            draw_distance: 42,
            cave_draw_distance: 30,
            audio_distance: 10,
            memory_ticks: 60,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash)]
pub(crate) struct Contact {
    pub pos: Point,
    pub tick: u32,
    pub valid: bool,
}

/// per-tick entity slots reuse fixed-capacity storage.
pub struct SkirmishArena {
    config: ArenaConfig,
    pub(crate) terrain: Box<[Tile]>,
    pub(crate) perception: PerceptionConfig,
    pub(crate) contacts: [[Contact; MAX_WIZARDS]; MAX_WIZARDS],
    pub(crate) seen_castles: [[bool; MAX_WIZARDS]; MAX_WIZARDS],
    pub(crate) cloaked: [bool; MAX_WIZARDS],
    pub(crate) order: sim_ai_policy::SquadOrder,
    pub(crate) ping: Option<Point>,
    voyage: Option<gates::Voyage>,
    custom_terrain: bool,
    terrain_digest: u64,
    seed: u64,
    rng: Lcg,
    pub(crate) wizards: [Wizard; MAX_WIZARDS],
    pub(crate) castles: [Option<Castle>; MAX_WIZARDS],
    pub(crate) spheres: [Option<Sphere>; MANA_COUNT],
    pub(crate) creatures: [Creature; CREATURE_COUNT],
    pub(crate) projectiles: [Option<Projectile>; PROJECTILE_COUNT],
    pub(crate) tick: u32,
    pub(crate) exit: Point,
    pub(crate) outcome: Option<Outcome>,
    invulnerable_slot: Option<usize>,
}

impl SkirmishArena {
    /// # Errors
    /// Returns an error for unsupported slot counts or episode settings.
    pub fn new(config: ArenaConfig, seed: u64) -> Result<Self, EnvError> {
        config.validate()?;
        let mut arena = Self {
            config,
            terrain: vec![Tile::default(); TERRAIN_SIDE * TERRAIN_SIDE].into_boxed_slice(),
            perception: PerceptionConfig::default(),
            contacts: [[Contact::default(); MAX_WIZARDS]; MAX_WIZARDS],
            seen_castles: [[false; MAX_WIZARDS]; MAX_WIZARDS],
            cloaked: [false; MAX_WIZARDS],
            order: sim_ai_policy::SquadOrder::None,
            ping: None,
            voyage: None,
            custom_terrain: false,
            terrain_digest: 0,
            seed,
            rng: Lcg(seed),
            wizards: [Wizard::default(); MAX_WIZARDS],
            castles: [None; MAX_WIZARDS],
            spheres: [None; MANA_COUNT],
            creatures: [Creature {
                pos: Point::default(),
                vel: Point::default(),
                life: 0,
                target: None,
                owner: None,
                possession: 0,
                attack_delay: 0,
            }; CREATURE_COUNT],
            projectiles: [None; PROJECTILE_COUNT],
            tick: 0,
            exit: Point::default(),
            outcome: None,
            invulnerable_slot: None,
        };
        arena.reset(seed);
        Ok(arena)
    }

    #[must_use]
    pub fn config(&self) -> ArenaConfig {
        self.config
    }

    #[must_use]
    pub fn wizard_slots(&self) -> usize {
        usize::from(self.config.wizard_slots)
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.outcome.is_some()
    }

    #[must_use]
    pub fn tick(&self) -> u32 {
        self.tick
    }

    #[must_use]
    pub fn terrain_snapshot(&self) -> TerrainSnapshot {
        let stride = TERRAIN_SIDE / TERRAIN_SNAPSHOT_SIDE;
        let (rows, _) = self.terrain.as_chunks::<TERRAIN_SIDE>();
        let (heights, hazards) = rows
            .iter()
            .step_by(stride)
            .flat_map(|row| row.iter().step_by(stride))
            .map(|tile| {
                (
                    if self.custom_terrain {
                        tile.ground / HEIGHT_SAMPLES_PER_UNIT
                    } else {
                        tile.ground
                    },
                    tile.hazard,
                )
            })
            .unzip();
        TerrainSnapshot { heights, hazards }
    }

    /// Include every configured wizard so the viewer remains addressable after death.
    pub fn wizard_snapshots(&self) -> impl Iterator<Item = WizardSnapshot> + '_ {
        const RADIANS: f32 = std::f32::consts::TAU / 256.0;
        self.wizards()
            .iter()
            .enumerate()
            .map(|(slot, wizard)| WizardSnapshot {
                slot,
                team: wizard.team,
                alive: wizard.alive(),
                position: wizard.pos.world_position(),
                yaw: f32::from(wizard.yaw) * RADIANS,
                pitch: f32::from(wizard.pitch) * RADIANS,
                roll: f32::from(wizard.roll) * RADIANS,
                life: wizard.life,
                max_life: LIFE,
                mana: wizard.mana,
                max_mana: MANA,
                shield: wizard.shield,
                selected_spell: wizard.left as u8,
                score: wizard.score,
            })
    }

    pub fn castle_snapshots(&self) -> impl Iterator<Item = CastleSnapshot> + '_ {
        self.castles
            .iter()
            .enumerate()
            .filter_map(|(slot, castle)| {
                castle.map(|castle| CastleSnapshot {
                    slot,
                    team: self.wizards[slot].team,
                    position: castle.pos.world_position(),
                    stage: castle.stage,
                    life: castle.life,
                    mana: castle.mana,
                })
            })
    }

    pub fn sphere_snapshots(&self) -> impl Iterator<Item = SphereSnapshot> + '_ {
        self.spheres.iter().flatten().map(|sphere| SphereSnapshot {
            position: sphere.pos.world_position(),
            mana: sphere.value,
            owner: sphere.claimed_by,
        })
    }

    pub fn creature_snapshots(&self) -> impl Iterator<Item = CreatureSnapshot> + '_ {
        self.creatures
            .iter()
            .filter(|creature| creature.life != 0)
            .map(|creature| CreatureSnapshot {
                kind: 0,
                position: creature.pos.world_position(),
                life: creature.life,
                max_life: CREATURE_LIFE,
            })
    }

    pub fn projectile_snapshots(&self) -> impl Iterator<Item = ProjectileSnapshot> + '_ {
        self.projectiles
            .iter()
            .flatten()
            .map(|projectile| ProjectileSnapshot {
                spell: projectile.spell as u8,
                owner: projectile.owner,
                position: projectile.pos.world_position(),
            })
    }

    #[must_use]
    pub fn smart_ping_snapshot(&self) -> Option<SmartPingSnapshot> {
        let position = self.ping?.world_position();
        let order = self.order.tag();
        (order != 0).then_some(SmartPingSnapshot {
            order,
            x: position.x,
            y: position.y,
        })
    }

    /// Enable or disable the solo player's invulnerability and unlimited mana.
    /// An invalid slot is ignored.
    pub fn set_god_mode(&mut self, slot: usize, enabled: bool) {
        if slot < self.wizard_slots() {
            self.invulnerable_slot = enabled.then_some(slot);
            if enabled && self.wizards[slot].alive() {
                self.wizards[slot].life = LIFE;
                self.wizards[slot].mana = MANA;
            }
        }
    }

    /// Set information limits for subsequent observations and simulation ticks.
    pub fn set_perception_config(&mut self, config: PerceptionConfig) {
        self.perception = config;
        self.contacts = [[Contact::default(); MAX_WIZARDS]; MAX_WIZARDS];
        self.seen_castles = [[false; MAX_WIZARDS]; MAX_WIZARDS];
        self.update_perception();
    }

    /// Set the visibility state supplied by the gameplay owner for a wizard.
    ///
    /// # Errors
    /// Returns an error for an invalid wizard slot.
    pub fn set_wizard_cloaked(&mut self, slot: usize, cloaked: bool) -> Result<(), EnvError> {
        if slot >= self.wizard_slots() {
            return Err(EnvError("invalid wizard slot"));
        }
        self.cloaked[slot] = cloaked;
        Ok(())
    }

    /// Set a team order and an optional map position in tile coordinates.
    pub fn set_smart_ping(
        &mut self,
        order: sim_ai_policy::SquadOrder,
        location: Option<(i32, i32)>,
    ) {
        self.order = order;
        self.ping = location.map(|(x, y)| Point {
            x: x.rem_euclid(256) * UNIT,
            y: y.rem_euclid(256) * UNIT,
            z: 0,
        });
    }

    /// Install a row-major toroidal surface before the first tick and place all entities again.
    /// Subsequent episode resets retain the supplied terrain.
    ///
    /// # Errors
    /// Requires two complete planes, a binary hazard mask, and at least one dry cell.
    pub fn set_custom_terrain(&mut self, heights: &[u8], hazards: &[u8]) -> Result<(), EnvError> {
        let count = self.terrain.len();
        if self.tick != 0
            || self.voyage.is_some()
            || heights.len() != count
            || hazards.len() != count
            || hazards.iter().any(|&value| value > 1)
            || !hazards.contains(&0)
        {
            return Err(EnvError("invalid custom terrain or match already started"));
        }
        let liquid = if matches!(self.config.biome, Biome::Cave | Biome::FireNight) {
            2
        } else {
            1
        };
        let mut digest = StateHasher::new();
        true.hash(&mut digest);
        for ((tile, &ground), &wet) in self.terrain.iter_mut().zip(heights).zip(hazards) {
            *tile = Tile {
                ground,
                hazard: wet * liquid,
                roof: 0,
            };
            tile.hash(&mut digest);
        }
        self.custom_terrain = true;
        self.terrain_digest = digest.finish();
        self.reset(self.seed);
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    pub fn reset(&mut self, seed: u64) {
        self.seed = seed;
        self.rng = Lcg(seed);
        self.tick = 0;
        self.outcome = None;
        self.invulnerable_slot = None;
        self.contacts = [[Contact::default(); MAX_WIZARDS]; MAX_WIZARDS];
        self.seen_castles = [[false; MAX_WIZARDS]; MAX_WIZARDS];
        self.order = sim_ai_policy::SquadOrder::None;
        self.ping = None;
        self.cloaked.fill(false);
        self.castles.fill(None);
        self.projectiles.fill(None);
        self.wizards.fill(Wizard::default());
        if !self.custom_terrain {
            self.generate_terrain();
        }

        self.exit = self.random_spawn();
        let anchor = self.random_spawn();
        for slot in 0..self.config.wizard_slots {
            let team = match self.config.mode {
                Mode::Coop { allies } if slot < allies => 0,
                Mode::Coop { .. } => 1,
                Mode::Pvp => slot,
            };
            let grouped =
                matches!(self.config.mode, Mode::Coop { allies } if slot != 0 && slot < allies);
            let pos = if grouped {
                let offset = i32::from(slot) * 4 * UNIT;
                self.spawn_at(
                    anchor.translate(Point {
                        x: offset,
                        y: offset,
                        z: 0,
                    }),
                    5 * UNIT,
                )
            } else if slot == 0 {
                anchor
            } else {
                self.random_spawn()
            };
            self.wizards[usize::from(slot)] = Wizard {
                pos,
                yaw: self.rng.next(256) as u8,
                team,
                ..Wizard::default()
            };
        }

        for index in 0..MANA_COUNT {
            let near_wizard = index < self.wizard_slots() * 2;
            let pos = if near_wizard {
                let wizard = self.wizards[index % self.wizard_slots()];
                let offset = thrust(
                    wizard
                        .yaw
                        .wrapping_add(self.rng.next(33) as u8)
                        .wrapping_sub(16),
                    0,
                    (6 + self.rng.next(8)) * UNIT,
                    0,
                );
                self.spawn_at(wizard.pos.translate(offset), 4 * UNIT)
            } else {
                self.random_spawn()
            };
            self.spheres[index] = Some(Sphere {
                pos,
                value: (9 + self.rng.next(10)) as u16,
                claimed_by: None,
            });
        }
        for index in 0..CREATURE_COUNT {
            self.creatures[index] = Creature {
                pos: self.random_spawn(),
                vel: Point::default(),
                life: CREATURE_LIFE,
                target: None,
                owner: None,
                possession: 0,
                attack_delay: 0,
            };
        }
        if matches!(self.config.mode, Mode::Coop { .. })
            && self.config.reward_profile == RewardProfile::CoopWingman
        {
            let orders = [
                sim_ai_policy::SquadOrder::Escort,
                sim_ai_policy::SquadOrder::GatherMana,
                sim_ai_policy::SquadOrder::AttackTarget,
                sim_ai_policy::SquadOrder::DefendCastle,
            ];
            let order = orders[(seed % 4) as usize];
            let target = match order {
                sim_ai_policy::SquadOrder::Escort | sim_ai_policy::SquadOrder::DefendCastle => {
                    self.wizards[0].pos
                }
                sim_ai_policy::SquadOrder::GatherMana => {
                    self.spheres[0].map_or(self.wizards[0].pos, |sphere| sphere.pos)
                }
                _ => self.creatures[0].pos,
            };
            self.order = order;
            self.ping = Some(target);
        }
        if let Some(voyage) = self.voyage {
            self.place_voyage(voyage);
        } else {
            self.update_perception();
        }
    }

    fn generate_terrain(&mut self) {
        let hills = noise_grid(&mut self.rng);
        let detail = noise_grid(&mut self.rng);
        let pools = noise_grid(&mut self.rng);
        let cover = noise_grid(&mut self.rng);
        let mut digest = StateHasher::new();
        for (index, tile) in self.terrain.iter_mut().enumerate() {
            let (x, y) = (index % TERRAIN_SIDE, index / TERRAIN_SIDE);
            let hill = noise(&hills, x, y, 4);
            let pool = noise(&pools, x, y, 4);
            let detail_height = noise(&detail, x, y, 3);
            let cover_height = noise(&cover, x, y, 4);
            let (hazard, ground) = match self.config.biome {
                Biome::Day if pool < 66 => (1, 5),
                Biome::Night if pool < 58 => (1, 5),
                Biome::Cave if pool < 77 => (2, 5),
                Biome::FireNight if pool < 72 => (2, 5),
                Biome::FireNight => (0, 5 + (hill - 128).abs() / 7 + detail_height / 48),
                _ => (0, 5 + hill / 24 + detail_height / 64),
            };
            let roof = if self.config.biome == Biome::Cave {
                ground + 12 + cover_height / 14
            } else {
                0
            };
            *tile = Tile {
                ground: ground as u8,
                roof: roof as u8,
                hazard,
            };
            tile.hash(&mut digest);
        }
        self.terrain_digest = digest.finish();
    }

    fn random_spawn(&mut self) -> Point {
        let mut candidate = Point::default();
        for _ in 0..12 {
            candidate.x = self.rng.next(256) * UNIT;
            candidate.y = self.rng.next(256) * UNIT;
            if self.tile(candidate).hazard == 0 {
                break;
            }
        }
        let lift = (4 + self.rng.next(4)) * UNIT;
        self.spawn_at(candidate, lift)
    }

    fn spawn_at(&self, mut pos: Point, lift: i32) -> Point {
        if self.custom_terrain && self.tile(pos).hazard != 0 {
            // A dry cell was required on import. Search the torus in expanding rings.
            'search: for radius in 1..=128 {
                for offset in -radius..=radius {
                    for (dx, dy) in [
                        (offset, -radius),
                        (radius, offset),
                        (offset, radius),
                        (-radius, offset),
                    ] {
                        let candidate = pos.translate(Point {
                            x: dx * UNIT,
                            y: dy * UNIT,
                            z: 0,
                        });
                        if self.tile(candidate).hazard == 0 {
                            pos = candidate;
                            break 'search;
                        }
                    }
                }
            }
        }
        self.at_altitude(pos, lift)
    }

    fn at_altitude(&self, mut pos: Point, lift: i32) -> Point {
        pos.z = self.tile(pos).floor() + lift;
        pos
    }

    pub(crate) fn tile(&self, pos: Point) -> Surface {
        let x = ((pos.x >> 8) & 255) as usize;
        let y = ((pos.y >> 8) & 255) as usize;
        let tile = self.terrain[y * TERRAIN_SIDE + x];
        if !self.custom_terrain {
            return Surface {
                floor: i32::from(tile.ground) * UNIT,
                ceiling: if tile.roof == 0 {
                    FLIGHT_LIMIT
                } else {
                    i32::from(tile.roof) * UNIT
                },
                hazard: tile.hazard,
            };
        }
        let height = |dx: usize, dy: usize| {
            i32::from(
                self.terrain[((y + dy) % TERRAIN_SIDE) * TERRAIN_SIDE + (x + dx) % TERRAIN_SIDE]
                    .ground,
            )
        };
        let (mut fx, fy) = (pos.x.rem_euclid(UNIT), pos.y.rem_euclid(UNIT));
        let (mut a, mut b, mut c, mut d) = (
            i32::from(tile.ground),
            height(1, 0),
            height(0, 1),
            height(1, 1),
        );
        // Alternate diagonals. Reflect even cells onto the same reference triangle.
        if (x + y).is_multiple_of(2) {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut c, &mut d);
            fx = UNIT - fx;
        }
        let ground = if fx + fy <= UNIT {
            a * UNIT + (b - a) * fx + (c - a) * fy
        } else {
            d * UNIT + (c - d) * (UNIT - fx) + (b - d) * (UNIT - fy)
        } / i32::from(HEIGHT_SAMPLES_PER_UNIT);
        Surface {
            floor: ground,
            ceiling: if self.config.biome == Biome::Cave {
                ground + i32::from(CUSTOM_CAVE_CLEARANCE) * UNIT
            } else {
                FLIGHT_LIMIT
            },
            hazard: tile.hazard,
        }
    }

    fn castle_footprint(&self, pos: Point, ground: i32) -> bool {
        // Check the foundation and its corners against dry, near-level ground.
        (-5..=5).all(|dy: i32| {
            (-5..=5).all(|dx: i32| {
                if dx * dx + dy * dy > 30 {
                    return true;
                }
                let surface = self.tile(pos.translate(Point {
                    x: dx * UNIT,
                    y: dy * UNIT,
                    z: 0,
                }));
                surface.hazard == 0 && (surface.floor - ground).abs() <= UNIT
            })
        })
    }

    pub(crate) fn wizards(&self) -> &[Wizard] {
        &self.wizards[..self.wizard_slots()]
    }

    pub(crate) fn allied(&self, a: usize, b: usize) -> bool {
        self.wizards[a].team == self.wizards[b].team
    }

    pub(crate) fn sheltered(&self, slot: usize) -> bool {
        self.castles.iter().enumerate().any(|(owner, castle)| {
            self.allied(slot, owner)
                && castle.is_some_and(|castle| {
                    self.wizards[slot].pos.delta(castle.pos).distance_sq() <= radius_sq(5)
                })
        })
    }

    pub(crate) fn team_mana(&self, slot: usize) -> u16 {
        self.wizards()
            .iter()
            .enumerate()
            .filter(|(other, _)| self.allied(slot, *other))
            .fold(0_u16, |sum, (_, wizard)| {
                sum.saturating_add(wizard.collected)
            })
    }

    pub(crate) fn exit_active(&self) -> bool {
        matches!(self.config.mode, Mode::Coop { .. }) && self.team_mana(0) >= MANA_GOAL
    }

    fn castle_available(&self, slot: usize) -> bool {
        let pos = self.wizards[slot].pos;
        match self.castles[slot] {
            None => {
                let tile = self.tile(pos);
                tile.hazard == 0
                    && pos.z - tile.floor() <= 10 * UNIT
                    && (!self.custom_terrain || self.castle_footprint(pos, tile.floor()))
                    && self
                        .castles
                        .iter()
                        .flatten()
                        .all(|castle| pos.delta(castle.pos).flat_sq() > radius_sq(8))
            }
            Some(castle) => castle.stage < 8 && pos.delta(castle.pos).distance_sq() <= radius_sq(8),
        }
    }

    pub(crate) fn ready(&self, slot: usize, spell: Spell) -> bool {
        let wizard = &self.wizards[slot];
        let tier = wizard.tier[spell as usize];
        wizard.alive()
            && !self.is_done()
            && tier != 0
            && wizard.cooldown[spell as usize] == 0
            && wizard.mana >= spell.cost(tier)
            && (spell != Spell::Castle || self.castle_available(slot))
    }

    /// Mask for slot zero, ordered by policy head.
    #[must_use]
    pub fn action_mask(&self) -> [u8; ACTION_LOGITS] {
        self.mask_for(0)
    }

    /// # Errors
    /// Returns an error if the wizard slot is outside the match.
    pub fn action_mask_for(&self, slot: usize) -> Result<[u8; ACTION_LOGITS], EnvError> {
        if slot >= self.wizard_slots() {
            return Err(EnvError("invalid wizard slot"));
        }
        Ok(self.mask_for(slot))
    }

    pub(crate) fn mask_for(&self, slot: usize) -> [u8; ACTION_LOGITS] {
        let wizard = &self.wizards[slot];
        let mut mask = [1; ACTION_LOGITS];
        mask[SPELL_OFFSET + 1..SPELL_OFFSET + 1 + SPELL_COUNT].fill(0);
        mask[LEFT_ON] = u8::from(self.ready(slot, wizard.left));
        mask[RIGHT_ON] = u8::from(self.ready(slot, wizard.right));
        for spell in Spell::ALL {
            mask[SPELL_OFFSET + 1 + spell as usize] = u8::from(self.ready(slot, spell));
        }
        mask
    }

    /// Advance every wizard with an action, all sampled from the same state.
    /// Finished episodes keep their final state until reset.
    ///
    /// # Errors
    /// Returns an error for an incorrect action count or any invalid head value.
    pub fn step(&mut self, actions: &[FactoredAction]) -> Result<StepOutcome, EnvError> {
        if actions.len() != self.wizard_slots() {
            return Err(EnvError("expected one action per wizard"));
        }
        if !actions.iter().copied().all(FactoredAction::is_valid) {
            return Err(EnvError("action head value out of range"));
        }
        Ok(self.step_valid(actions))
    }

    pub(crate) fn step_valid(&mut self, actions: &[FactoredAction]) -> StepOutcome {
        let mut commands = [PlayerCommand::default(); MAX_WIZARDS];
        for (slot, action) in actions.iter().enumerate() {
            commands[slot] = action.masked_command(&self.mask_for(slot));
        }
        self.step_commands_valid(&commands)
    }

    /// Advance a full set of already masked controller commands.
    ///
    /// # Errors
    /// Returns an error if there is not one command per wizard.
    pub fn step_commands(&mut self, commands: &[PlayerCommand]) -> Result<StepOutcome, EnvError> {
        if commands.len() != self.wizard_slots() {
            return Err(EnvError("expected one command per wizard"));
        }
        let mut all = [PlayerCommand::default(); MAX_WIZARDS];
        all[..commands.len()].copy_from_slice(commands);
        Ok(self.step_commands_valid(&all))
    }

    #[allow(clippy::cast_precision_loss)] // Reward distances are normalized for shaping.
    fn step_commands_valid(&mut self, commands: &[PlayerCommand; MAX_WIZARDS]) -> StepOutcome {
        let mut result = StepOutcome {
            done: self.is_done(),
            ..StepOutcome::default()
        };
        if result.done {
            return result;
        }
        let before = self.wizards.map(|wizard| wizard.pos);
        let mut events = [RewardEvents::default(); MAX_WIZARDS];
        for frame in 0..self.config.frame_skip {
            self.advance(commands, frame == 0, &mut events);
            result.ticks += 1;
            if self.is_done() {
                break;
            }
        }
        for (slot, wizard) in self.wizards().iter().enumerate() {
            let terminal = match self.outcome {
                Some(Outcome::Win(team)) if team == wizard.team => 4.0,
                Some(Outcome::Win(_)) => -4.0,
                _ => 0.0,
            };
            result.rewards[slot] = self.config.reward_profile.score(events[slot], terminal);
            if self.config.reward_profile == RewardProfile::CoopWingman
                && wizard.team == 0
                && self.order != sim_ai_policy::SquadOrder::None
            {
                if let Some(target) = self.ping {
                    let old = (before[slot].delta(target).flat_sq() as f32).sqrt();
                    let new = (wizard.pos.delta(target).flat_sq() as f32).sqrt();
                    result.rewards[slot] += ((old - new) / UNIT as f32).clamp(-2.0, 2.0) * 0.01;
                }
                let event_bonus = match self.order {
                    sim_ai_policy::SquadOrder::Escort => {
                        f32::from(events[slot].healing + events[slot].protection) * 0.01
                    }
                    sim_ai_policy::SquadOrder::GatherMana => f32::from(events[slot].mana) * 0.01,
                    sim_ai_policy::SquadOrder::AttackTarget
                    | sim_ai_policy::SquadOrder::DefendCastle => {
                        f32::from(events[slot].damage) * 0.01
                    }
                    sim_ai_policy::SquadOrder::None => 0.0,
                };
                result.rewards[slot] += event_bonus;
            }
        }
        result.done = self.is_done();
        result
    }

    fn advance(
        &mut self,
        commands: &[PlayerCommand; MAX_WIZARDS],
        first: bool,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) {
        self.tick += 1;
        for (slot, command) in commands
            .iter()
            .copied()
            .take(self.wizard_slots())
            .enumerate()
        {
            self.update_wizard(slot, command, first, events);
        }
        self.collect_mana(events);
        for (slot, command) in commands.iter().take(self.wizard_slots()).enumerate() {
            if !self.wizards[slot].alive() {
                continue;
            }
            // A left-hand equip takes effect immediately. Casting with that
            // hand starts on the next decision so the published mask agrees.
            if command.flags & 0x50 != 0 && command.opcode != 40 {
                self.cast(slot, self.wizards[slot].left, events);
            }
            if command.flags & 0x20 != 0 {
                self.cast(slot, self.wizards[slot].right, events);
            }
        }
        self.advance_creatures(events);
        self.advance_projectiles(events);
        self.check_outcome();
        self.update_perception();
    }

    fn update_wizard(
        &mut self,
        slot: usize,
        command: PlayerCommand,
        first: bool,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) {
        let wizard = &mut self.wizards[slot];
        if !wizard.alive() {
            if wizard.respawn > 0 {
                wizard.respawn -= 1;
                if wizard.respawn == 0
                    && let Some(castle) = self.castles[slot]
                {
                    wizard.pos = Point {
                        z: castle.pos.z + 2 * UNIT,
                        ..castle.pos
                    };
                    wizard.life = LIFE;
                    wizard.mana = MANA / 3;
                    wizard.shield = 30;
                    wizard.shield_owner = slot as u8;
                    wizard.vel = Point::default();
                    wizard.speed = 0;
                    wizard.throttle = 0;
                    wizard.strafe = 0;
                    wizard.pitch = 0;
                    wizard.roll = 0;
                    wizard.boost = 0;
                }
            }
            return;
        }
        events[slot].ticks_alive += 1;
        wizard.shield = wizard.shield.saturating_sub(1);
        wizard.boost = wizard.boost.saturating_sub(1);
        for cooldown in &mut wizard.cooldown[..Spell::ALL.len()] {
            *cooldown = cooldown.saturating_sub(1);
        }
        if first && command.opcode == 40 {
            wizard.left = Spell::ALL[usize::from(command.argument_1.cast_unsigned())];
        }
        let stop = false;
        let longitudinal = match command.flags & 3 {
            1 => 54,
            2 => -72,
            _ => 0,
        };
        let lateral = match command.flags & 0x0c {
            4 => -48,
            8 => 48,
            _ => 0,
        };
        wizard.throttle = if stop {
            0
        } else {
            (wizard.throttle + longitudinal).clamp(-150, MAX_FORWARD)
        };
        let target = if wizard.boost > 0 {
            wizard.throttle * 3 / 2
        } else {
            wizard.throttle
        };
        wizard.speed += (target - wizard.speed).clamp(-104, 76);
        wizard.strafe = if lateral == 0 || stop {
            wizard.strafe * 2 / 3
        } else {
            (wizard.strafe + lateral).clamp(-MAX_STRAFE, MAX_STRAFE)
        };
        let roll = if stop { 0 } else { command.roll / 4 };
        let pitch = if stop { 0 } else { command.pitch / 4 };
        wizard.roll = smooth(wizard.roll, roll);
        wizard.pitch = smooth(wizard.pitch, pitch);
        wizard.yaw = wizard.yaw.wrapping_add((wizard.roll / 6).cast_unsigned());
        wizard.vel = thrust(wizard.yaw, wizard.pitch, wizard.speed, wizard.strafe);
        wizard.pos = wizard.pos.translate(wizard.vel);
        let tile = self.tile(self.wizards[slot].pos);
        let sheltered = self.sheltered(slot);
        let wizard = &mut self.wizards[slot];
        let floor = tile.floor() + UNIT;
        let roof = tile.ceiling() - UNIT;
        let impact = wizard.pos.z < floor - UNIT / 2 || wizard.pos.z > roof + UNIT / 2;
        let hazard = wizard.pos.z < floor + UNIT && tile.hazard != 0;
        let clamped_z = wizard.pos.z.clamp(floor, roof);
        wizard.vel.z += clamped_z - wizard.pos.z;
        wizard.pos.z = clamped_z;
        if sheltered {
            wizard.life = (wizard.life + 1).min(LIFE);
            wizard.mana = (wizard.mana + 2).min(MANA);
        } else if self.tick.is_multiple_of(10) {
            wizard.mana = (wizard.mana + 1).min(MANA);
        }
        if hazard || impact {
            self.damage_wizard(
                slot,
                None,
                if hazard {
                    u16::from(tile.hazard) * 2
                } else {
                    1
                },
                events,
            );
        }
    }

    fn collect_mana(&mut self, events: &mut [RewardEvents; MAX_WIZARDS]) {
        for index in 0..MANA_COUNT {
            let Some(mut sphere) = self.spheres[index] else {
                continue;
            };
            if let Some(owner) = sphere.claimed_by {
                let wizard = self.wizards[owner];
                if wizard.alive() {
                    let offset = sphere.pos.delta(wizard.pos);
                    sphere.pos = sphere.pos.translate(Point {
                        x: offset.x.clamp(-UNIT, UNIT),
                        y: offset.y.clamp(-UNIT, UNIT),
                        z: offset.z.clamp(-UNIT, UNIT),
                    });
                    self.spheres[index] = Some(sphere);
                } else {
                    sphere.claimed_by = None;
                    self.spheres[index] = Some(sphere);
                }
            }
            let collector = self
                .wizards()
                .iter()
                .enumerate()
                .filter(|(slot, wizard)| {
                    wizard.alive() && sphere.claimed_by.is_none_or(|owner| owner == *slot)
                })
                .map(|(slot, wizard)| (wizard.pos.delta(sphere.pos).distance_sq(), slot))
                .min()
                .filter(|&(distance, _)| distance <= radius_sq(3));
            if let Some((_, slot)) = collector {
                self.spheres[index] = None;
                let wizard = &mut self.wizards[slot];
                wizard.mana = (wizard.mana + sphere.value).min(MANA);
                wizard.collected = wizard.collected.saturating_add(sphere.value);
                wizard.score = wizard.score.saturating_add(i64::from(sphere.value) / 3);
                events[slot].mana += sphere.value;
                if let Some(castle) = &mut self.castles[slot] {
                    castle.mana = (castle.mana + sphere.value).min(castle.max_mana());
                }
            }
        }
        if self.tick.is_multiple_of(45)
            && let Some(index) = self.spheres.iter().position(Option::is_none)
        {
            self.spheres[index] = Some(Sphere {
                pos: self.random_spawn(),
                value: (9 + self.rng.next(10)) as u16,
                claimed_by: None,
            });
        }
    }

    fn cast(&mut self, slot: usize, spell: Spell, events: &mut [RewardEvents; MAX_WIZARDS]) {
        if !self.ready(slot, spell) {
            return;
        }
        let wizard = self.wizards[slot];
        let tier = wizard.tier[spell as usize];
        match spell {
            Spell::Castle => self.build_castle(slot, events),
            Spell::Shield | Spell::Heal => self.support(slot, spell, tier, events),
            Spell::Speed => self.wizards[slot].boost = 65,
            _ => {
                if !self.launch(slot, spell, tier) {
                    return;
                }
            }
        }
        if self.invulnerable_slot != Some(slot) {
            self.wizards[slot].mana -= spell.cost(tier);
        }
        self.wizards[slot].cooldown[spell as usize] = spell.cooldown();
    }

    fn build_castle(&mut self, slot: usize, events: &mut [RewardEvents; MAX_WIZARDS]) {
        let pos = self.at_altitude(
            self.wizards[slot].pos,
            if self.custom_terrain { 0 } else { UNIT },
        );
        let castle = self.castles[slot].get_or_insert(Castle {
            pos,
            stage: 0,
            life: 0,
            mana: 0,
        });
        castle.stage += 1;
        castle.life = castle.max_life();
        castle.mana = (castle.mana + RESPAWN_COST + 4).min(castle.max_mana());
        let wizard = &mut self.wizards[slot];
        wizard.score = wizard.score.saturating_add(12);
        wizard.tier[Spell::Lightning as usize] = if castle.stage >= 2 {
            castle.stage.min(3)
        } else {
            0
        };
        wizard.tier[Spell::Meteor as usize] =
            u8::from(castle.stage >= 3) * (castle.stage / 2).min(3);
        wizard.tier[Spell::Fireball as usize] = (1 + castle.stage / 3).min(3);
        events[slot].castle_stages += 1;
    }

    fn support(
        &mut self,
        slot: usize,
        spell: Spell,
        tier: u8,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) {
        let caster = self.wizards[slot];
        for target in 0..self.wizard_slots() {
            let wizard = &mut self.wizards[target];
            if wizard.team != caster.team
                || !wizard.alive()
                || caster.pos.delta(wizard.pos).distance_sq() > radius_sq(12)
            {
                continue;
            }
            if spell == Spell::Shield {
                let duration = 24 + tier * 8;
                if duration >= wizard.shield {
                    wizard.shield = duration;
                    wizard.shield_owner = slot as u8;
                }
            } else {
                let healing = (LIFE - wizard.life).min(14 + u16::from(tier) * 4);
                wizard.life += healing;
                if target != slot {
                    events[slot].healing += healing;
                }
            }
        }
    }

    fn launch(&mut self, slot: usize, spell: Spell, tier: u8) -> bool {
        let Some(index) = self.projectiles.iter().position(Option::is_none) else {
            return false;
        };
        let wizard = self.wizards[slot];
        let (speed, power, ttl) = match spell {
            Spell::Fireball => (640, 13, 24),
            Spell::Lightning => (960, 19, 20),
            Spell::Meteor => (480, 26, 32),
            Spell::Possess => (700, 0, 22),
            _ => unreachable!("only projectile spells reach launch"),
        };
        let target = self.aimed_hostile(slot, speed * i32::from(ttl));
        self.projectiles[index] = Some(Projectile {
            pos: wizard.pos,
            vel: thrust(wizard.yaw, wizard.pitch, speed, 0),
            yaw: wizard.yaw,
            owner: slot,
            spell,
            power: power + 4 * u16::from(tier),
            ttl,
            target,
        });
        true
    }

    pub(crate) fn closest_hostile(&self, slot: usize, pos: Point, max_sq: u32) -> Option<usize> {
        self.wizards()
            .iter()
            .enumerate()
            .filter(|(target, wizard)| !self.allied(slot, *target) && wizard.alive())
            .map(|(target, wizard)| (pos.delta(wizard.pos).distance_sq(), target))
            .min()
            .filter(|&(distance, _)| distance <= max_sq)
            .map(|(_, target)| target)
    }

    pub(crate) fn aimed_hostile(&self, slot: usize, range: i32) -> Option<usize> {
        let wizard = &self.wizards[slot];
        let (sin, cos) = sin_cos(wizard.yaw);
        let (pitch_sin, pitch_cos) = sin_cos(wizard.pitch.cast_unsigned());
        self.wizards()
            .iter()
            .enumerate()
            .filter(|(target, other)| {
                if self.allied(slot, *target) || !other.alive() {
                    return false;
                }
                let local = wizard.pos.delta(other.pos).local(sin, cos);
                let vertical_error = (local.z - local.x * pitch_sin / pitch_cos).abs();
                (1..=range).contains(&local.x)
                    && local.y.abs() <= 3 * UNIT
                    && vertical_error <= 3 * UNIT
            })
            .min_by_key(|(_, other)| wizard.pos.delta(other.pos).distance_sq())
            .map(|(slot, _)| slot)
    }

    fn advance_creatures(&mut self, events: &mut [RewardEvents; MAX_WIZARDS]) {
        for index in 0..CREATURE_COUNT {
            let mut creature = self.creatures[index];
            if creature.life == 0 {
                continue;
            }
            creature.attack_delay = creature.attack_delay.saturating_sub(1);
            creature.possession = creature.possession.saturating_sub(1);
            if creature.possession == 0 {
                creature.owner = None;
            }
            creature.target = self
                .wizards()
                .iter()
                .enumerate()
                .filter(|(slot, wizard)| {
                    wizard.alive()
                        && creature
                            .owner
                            .is_none_or(|owner| !self.allied(owner, *slot))
                })
                .map(|(slot, wizard)| (creature.pos.delta(wizard.pos).distance_sq(), slot))
                .min()
                .map(|(_, slot)| slot);
            if let Some(target) = creature.target {
                let offset = creature.pos.delta(self.wizards[target].pos);
                let speed = if self.config.biome == Biome::Night {
                    154
                } else {
                    120
                };
                let largest = offset
                    .x
                    .abs()
                    .max(offset.y.abs())
                    .max(offset.z.abs())
                    .max(speed);
                creature.vel = Point {
                    x: offset.x * speed / largest,
                    y: offset.y * speed / largest,
                    z: offset.z * speed / largest,
                };
                creature.pos = creature.pos.translate(creature.vel);
                let tile = self.tile(creature.pos);
                creature.pos.z = creature
                    .pos
                    .z
                    .clamp(tile.floor() + UNIT, tile.ceiling() - UNIT);
                if creature.attack_delay == 0 && offset.distance_sq() <= radius_sq(3) {
                    self.damage_wizard(target, creature.owner, 7, events);
                    creature.attack_delay = 12;
                }
            } else {
                creature.vel = Point::default();
            }
            self.creatures[index] = creature;
        }
    }

    fn advance_projectiles(&mut self, events: &mut [RewardEvents; MAX_WIZARDS]) {
        for index in 0..PROJECTILE_COUNT {
            let Some(mut projectile) = self.projectiles[index].take() else {
                continue;
            };
            projectile.pos = projectile.pos.translate(projectile.vel);
            projectile.ttl -= 1;
            let tile = self.tile(projectile.pos);
            let hit_terrain =
                projectile.pos.z <= tile.floor() || projectile.pos.z >= tile.ceiling();
            let hit_entity = !hit_terrain && self.projectile_contact(projectile, events);
            if projectile.spell == Spell::Meteor
                && (hit_entity || hit_terrain || projectile.ttl == 0)
            {
                self.meteor_impact(projectile, events);
            } else if !hit_entity && !hit_terrain && projectile.ttl != 0 {
                self.projectiles[index] = Some(projectile);
            }
        }
    }

    fn projectile_contact(
        &mut self,
        shot: Projectile,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) -> bool {
        let radius = radius_sq(3);
        if shot.spell == Spell::Possess {
            if let Some(sphere) = self
                .spheres
                .iter_mut()
                .flatten()
                .find(|sphere| shot.pos.delta(sphere.pos).distance_sq() <= radius)
            {
                sphere.claimed_by = Some(shot.owner);
                return true;
            }
        } else {
            if let Some(target) = self.closest_hostile(shot.owner, shot.pos, radius) {
                if shot.spell != Spell::Meteor {
                    self.damage_wizard(target, Some(shot.owner), shot.power, events);
                }
                return true;
            }
            if let Some(owner) = self.castles.iter().enumerate().position(|(owner, castle)| {
                !self.allied(shot.owner, owner)
                    && castle.is_some_and(|castle| {
                        shot.pos.delta(castle.pos).distance_sq() <= radius_sq(4)
                    })
            }) {
                if shot.spell != Spell::Meteor {
                    self.damage_castle(owner, shot.owner, shot.power, events);
                }
                return true;
            }
        }
        if let Some(index) = self.creatures.iter().position(|creature| {
            creature.life > 0
                && creature
                    .owner
                    .is_none_or(|owner| !self.allied(shot.owner, owner))
                && shot.pos.delta(creature.pos).distance_sq() <= radius
        }) {
            if shot.spell == Spell::Possess {
                self.creatures[index].owner = Some(shot.owner);
                self.creatures[index].possession = 150;
            } else if shot.spell != Spell::Meteor {
                self.damage_creature(index, shot.owner, shot.power, events);
            }
            return true;
        }
        false
    }

    fn meteor_impact(&mut self, shot: Projectile, events: &mut [RewardEvents; MAX_WIZARDS]) {
        let radius = radius_sq(7);
        for slot in 0..self.wizard_slots() {
            if self.allied(shot.owner, slot) {
                continue;
            }
            if shot.pos.delta(self.wizards[slot].pos).distance_sq() <= radius {
                self.damage_wizard(slot, Some(shot.owner), shot.power, events);
            }
            if self.castles[slot]
                .is_some_and(|castle| shot.pos.delta(castle.pos).distance_sq() <= radius)
            {
                self.damage_castle(slot, shot.owner, shot.power, events);
            }
        }
        for index in 0..CREATURE_COUNT {
            let creature = self.creatures[index];
            if creature
                .owner
                .is_none_or(|owner| !self.allied(shot.owner, owner))
                && shot.pos.delta(creature.pos).distance_sq() <= radius
            {
                self.damage_creature(index, shot.owner, shot.power, events);
            }
        }
    }

    fn damage_wizard(
        &mut self,
        slot: usize,
        source: Option<usize>,
        power: u16,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) {
        if self.invulnerable_slot == Some(slot) {
            return;
        }
        let sheltered = self.sheltered(slot);
        let wizard = &mut self.wizards[slot];
        if !wizard.alive() {
            return;
        }
        let shielded = wizard.shield > 0;
        let mitigated = if shielded {
            power / 2
        } else if sheltered {
            power / 4
        } else {
            0
        };
        if shielded && usize::from(wizard.shield_owner) != slot {
            events[usize::from(wizard.shield_owner)].protection += mitigated.min(wizard.life);
        }
        let damage = (power - mitigated).min(wizard.life);
        wizard.life -= damage;
        events[slot].damage_taken += damage;
        if let Some(owner) = source {
            events[owner].damage += damage;
        }
        if wizard.life == 0 {
            events[slot].deaths += 1;
            if let Some(owner) = source {
                events[owner].kills += 1;
                self.wizards[owner].score = self.wizards[owner].score.saturating_add(44);
            }
            if let Some(castle) = &mut self.castles[slot]
                && castle.mana >= RESPAWN_COST
            {
                castle.mana -= RESPAWN_COST;
                self.wizards[slot].respawn = RESPAWN_DELAY;
            }
        }
    }

    fn damage_castle(
        &mut self,
        slot: usize,
        source: usize,
        power: u16,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) {
        if let Some(castle) = &mut self.castles[slot] {
            let damage = castle.life.min(power);
            castle.life -= damage;
            events[source].damage += damage;
            if castle.life == 0 {
                self.castles[slot] = None;
                self.wizards[slot].respawn = 0;
                self.wizards[source].score = self.wizards[source].score.saturating_add(20);
            }
        }
    }

    fn damage_creature(
        &mut self,
        index: usize,
        source: usize,
        power: u16,
        events: &mut [RewardEvents; MAX_WIZARDS],
    ) {
        let creature = &mut self.creatures[index];
        let damage = creature.life.min(power);
        creature.life -= damage;
        events[source].damage += damage;
        if damage != 0 && creature.life == 0 {
            events[source].kills += 1;
            self.wizards[source].score = self.wizards[source].score.saturating_add(15);
            if let Some(sphere) = self.spheres.iter_mut().find(|sphere| sphere.is_none()) {
                *sphere = Some(Sphere {
                    pos: creature.pos,
                    value: 15,
                    claimed_by: None,
                });
            }
        }
    }

    fn check_outcome(&mut self) {
        let remaining = self
            .wizards()
            .iter()
            .filter(|wizard| wizard.in_match())
            .fold(0_u16, |bits, wizard| bits | 1 << wizard.team);
        if self.voyage.is_some() && matches!(self.config.mode, Mode::Coop { .. }) {
            return self.check_voyage(remaining);
        }
        let escaped = self.exit_active()
            && self.wizards().iter().any(|wizard| {
                wizard.team == 0
                    && wizard.alive()
                    && wizard.pos.delta(self.exit).distance_sq() <= radius_sq(5)
            });
        self.outcome = if remaining == 0 {
            Some(Outcome::Draw)
        } else if escaped {
            Some(Outcome::Win(0))
        } else if remaining.is_power_of_two()
            && (self.config.mode == Mode::Pvp
                || remaining != 1
                || self.creatures.iter().all(|creature| creature.life == 0))
        {
            Some(Outcome::Win(remaining.trailing_zeros() as u8))
        } else if self.tick == self.config.max_ticks {
            Some(Outcome::Draw)
        } else {
            None
        };
    }

    /// Hash all mutable gameplay state and the generated terrain.
    #[must_use]
    pub fn state_digest(&self) -> u64 {
        let mut digest = StateHasher::new();
        self.seed.hash(&mut digest);
        self.config.hash(&mut digest);
        self.terrain_digest.hash(&mut digest);
        if let Some(voyage) = self.voyage {
            voyage.hash(&mut digest);
        }
        self.rng.hash(&mut digest);
        self.wizards().hash(&mut digest);
        self.castles.hash(&mut digest);
        self.spheres.hash(&mut digest);
        self.creatures.hash(&mut digest);
        self.projectiles.hash(&mut digest);
        self.tick.hash(&mut digest);
        self.exit.hash(&mut digest);
        self.outcome.hash(&mut digest);
        self.perception.hash(&mut digest);
        self.contacts.hash(&mut digest);
        self.seen_castles.hash(&mut digest);
        self.cloaked.hash(&mut digest);
        self.order.tag().hash(&mut digest);
        self.ping.hash(&mut digest);
        if let Some(slot) = self.invulnerable_slot {
            slot.hash(&mut digest);
        }
        digest.finish()
    }
}

pub(crate) fn radius_sq(radius: u32) -> u32 {
    (radius * 256).pow(2)
}

fn smooth(value: i8, target: i8) -> i8 {
    let change = target - value;
    if change.abs() < 3 {
        target
    } else {
        value + change / 3
    }
}

struct StateHasher(u64);

impl StateHasher {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for StateHasher {
    // Preserve the native 64-bit representation of slot IDs, lengths and discriminants.
    fn write_usize(&mut self, value: usize) {
        self.write(&(value as u64).to_le_bytes());
    }

    fn write_isize(&mut self, value: isize) {
        self.write(&(value as i64).to_le_bytes());
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OBS_DIM, ScriptedTeacher};

    fn fixture(mode: Mode) -> SkirmishArena {
        let wizard_slots = if mode == Mode::Pvp { 2 } else { 3 };
        let mut arena = SkirmishArena::new(
            ArenaConfig {
                mode,
                wizard_slots,
                frame_skip: 1,
                ..ArenaConfig::default()
            },
            14,
        )
        .unwrap();
        arena.terrain.fill(Tile {
            ground: 6,
            roof: 0,
            hazard: 0,
        });
        arena.spheres.fill(None);
        for creature in &mut arena.creatures {
            creature.life = 0;
        }
        for (index, wizard) in arena
            .wizards
            .iter_mut()
            .take(usize::from(wizard_slots))
            .enumerate()
        {
            wizard.pos = Point {
                x: (32 + index as i32 * 12) * UNIT,
                y: 32 * UNIT,
                z: 9 * UNIT,
            };
            wizard.yaw = 0;
        }
        arena
    }

    #[test]
    fn two_wizard_coop_can_fight_creatures_without_rivals() {
        let mut arena = SkirmishArena::new(
            ArenaConfig {
                mode: Mode::Coop { allies: 2 },
                ..ArenaConfig::default()
            },
            0,
        )
        .unwrap();
        assert!(arena.allied(0, 1));
        assert!(!arena.step(&[FactoredAction::default(); 2]).unwrap().done);
        for creature in &mut arena.creatures {
            creature.life = 0;
        }
        let result = arena.step(&[FactoredAction::default(); 2]).unwrap();
        assert!(result.done && result.rewards[..2].iter().all(|&reward| reward >= 4.0));
    }

    #[test]
    fn external_surface_reseats_entities_and_samples_wrapped_slopes() {
        let mut arena = fixture(Mode::Coop { allies: 2 });
        let mut heights = vec![16; TERRAIN_SIDE.pow(2)];
        let mut hazards = vec![1; heights.len()];
        // A little island across the world seam is the only possible landfall.
        for y in 0..12 {
            hazards[y * TERRAIN_SIDE..y * TERRAIN_SIDE + 12].fill(0);
        }
        heights[255] = 0;
        heights[256] = 32;
        arena.set_custom_terrain(&heights, &hazards).unwrap();
        let surface = arena.tile(Point {
            x: -UNIT / 2,
            y: UNIT / 2,
            z: 0,
        });
        assert_eq!(surface.floor(), 2 * UNIT);
        let surface = arena.tile(Point {
            x: -UNIT / 4,
            y: 3 * UNIT / 4,
            z: 0,
        });
        assert_eq!(surface.floor(), 3 * UNIT);
        for pos in arena
            .wizards()
            .iter()
            .map(|w| w.pos)
            .chain(arena.spheres.iter().flatten().map(|s| s.pos))
            .chain(arena.creatures.iter().map(|c| c.pos))
            .chain([arena.exit])
        {
            let surface = arena.tile(pos);
            assert_eq!(surface.hazard, 0);
            assert!(pos.z > surface.floor() && pos.z < surface.ceiling());
        }
        assert!(!arena.castle_footprint(Point::default(), 2 * UNIT));
        assert!(arena.castle_footprint(
            Point {
                x: 6 * UNIT,
                y: 6 * UNIT,
                z: 0
            },
            2 * UNIT
        ));
        let initial = arena.state_digest();
        assert!(arena.set_custom_terrain(&heights, &[]).is_err());
        assert!(
            arena
                .set_custom_terrain(&heights, &vec![1; heights.len()])
                .is_err()
        );
        arena.reset(14);
        assert_eq!(arena.state_digest(), initial);
        heights[128] += 1;
        arena.set_custom_terrain(&heights, &hazards).unwrap();
        assert_ne!(arena.state_digest(), initial);
        arena.tick = 1;
        assert!(arena.set_custom_terrain(&heights, &hazards).is_err());
    }

    #[test]
    fn seeded_reset_restores_observation_and_digest_in_every_biome() {
        for biome in [Biome::Day, Biome::Night, Biome::Cave, Biome::FireNight] {
            let config = ArenaConfig {
                wizard_slots: 8,
                mode: Mode::Coop { allies: 4 },
                biome,
                ..ArenaConfig::default()
            };
            let mut arena = SkirmishArena::new(config, u64::MAX).unwrap();
            let mut obs = [0.0; OBS_DIM];
            arena.write_observation(&mut obs).unwrap();
            let digest = arena.state_digest();
            arena
                .step(
                    &[FactoredAction {
                        longitudinal: 1,
                        cast_right: 1,
                        ..FactoredAction::default()
                    }; 8],
                )
                .unwrap();
            assert_ne!(arena.state_digest(), digest);
            arena.reset(u64::MAX);
            let mut reset = [0.0; OBS_DIM];
            arena.write_observation(&mut reset).unwrap();
            assert_eq!(obs.map(f32::to_bits), reset.map(f32::to_bits));
            assert_eq!(arena.state_digest(), digest);
            let hazard = if matches!(biome, Biome::Cave | Biome::FireNight) {
                2
            } else {
                1
            };
            assert!(arena.terrain.iter().any(|tile| tile.hazard == hazard));
            assert!(
                arena
                    .terrain
                    .iter()
                    .all(|tile| (tile.roof != 0) == (biome == Biome::Cave))
            );
            arena.reset(0);
            assert_ne!(arena.state_digest(), digest);
        }
    }

    #[test]
    fn projectile_hits_across_torus_and_unavailable_actions_are_masked() {
        let mut arena = fixture(Mode::Pvp);
        arena.wizards[0].pos.x = WORLD - 4 * UNIT;
        arena.wizards[1].pos.x = 2 * UNIT;
        assert_eq!(
            arena.action_mask()[SPELL_OFFSET + 1 + Spell::Meteor as usize],
            0
        );
        let unavailable = FactoredAction {
            spell_op: Spell::Meteor as u8 + 1,
            ..FactoredAction::default()
        };
        arena
            .step(&[unavailable, FactoredAction::default()])
            .unwrap();
        assert_eq!(arena.wizards[0].left, Spell::Fireball);
        let fire = FactoredAction {
            cast_left: 1,
            ..FactoredAction::default()
        };
        arena.step(&[fire, FactoredAction::default()]).unwrap();
        assert_eq!(arena.action_mask()[LEFT_ON], 0);
        let result = arena.step(&[fire, FactoredAction::default()]).unwrap();
        assert!(arena.wizards[1].life < LIFE);
        assert!(result.rewards[0] > 0.2);
        assert!(result.rewards[1] < 0.0);
        assert_eq!(arena.wizards[0].mana, 58 - Spell::Fireball.cost(1));
    }

    #[test]
    fn castle_upgrades_unlock_spells_shelter_and_respawn() {
        let mut arena = fixture(Mode::Pvp);
        let mut events = [RewardEvents::default(); MAX_WIZARDS];
        for stage in 1..=8 {
            arena.wizards[0].mana = MANA;
            arena.wizards[0].cooldown[Spell::Castle as usize] = 0;
            assert!(arena.ready(0, Spell::Castle));
            arena.cast(0, Spell::Castle, &mut events);
            assert_eq!(arena.castles[0].unwrap().stage, stage);
        }
        assert!(!arena.ready(0, Spell::Castle));
        assert!(arena.sheltered(0));
        assert_eq!(arena.wizards[0].tier[Spell::Meteor as usize], 3);
        let mana = arena.wizards[0].mana;
        arena.step(&[FactoredAction::default(); 2]).unwrap();
        assert!(arena.wizards[0].mana > mana);

        arena.damage_wizard(0, Some(1), 200, &mut events);
        assert!(!arena.wizards[0].alive());
        assert_eq!(arena.wizards[0].respawn, RESPAWN_DELAY);
        for _ in 0..RESPAWN_DELAY {
            assert!(!arena.step(&[FactoredAction::default(); 2]).unwrap().done);
        }
        assert_eq!(arena.wizards[0].life, LIFE);
    }

    #[test]
    fn coop_teacher_heals_and_ally_shield_earns_protection() {
        let mut arena = fixture(Mode::Coop { allies: 2 });
        arena.wizards[1].pos.x = arena.wizards[0].pos.x + 5 * UNIT;
        arena.wizards[1].life = 30;
        let teacher = ScriptedTeacher;
        for _ in 0..2 {
            let action = teacher.action(&arena, 0).unwrap();
            arena
                .step(&[action, FactoredAction::default(), FactoredAction::default()])
                .unwrap();
        }
        assert_eq!(arena.wizards[0].left, Spell::Heal);
        assert!(arena.wizards[1].life > 30);
        let mut events = [RewardEvents::default(); MAX_WIZARDS];
        arena.cast(0, Spell::Shield, &mut events);
        arena.damage_wizard(1, Some(2), 20, &mut events);
        assert_eq!(events[0].protection, 10);
        assert_eq!(events[1].damage_taken, 10);
        assert!(
            RewardProfile::CoopWingman.score(events[0], 0.0)
                > RewardProfile::AggressiveDuelist.score(events[0], 0.0)
        );
    }

    #[test]
    fn co_op_exit_rewards_the_team_once_and_freezes_the_match() {
        let mut arena = fixture(Mode::Coop { allies: 2 });
        arena.exit = arena.wizards[1].pos;
        arena.wizards[0].collected = MANA_GOAL - 10;
        arena.spheres[0] = Some(Sphere {
            pos: arena.wizards[0].pos,
            value: 10,
            claimed_by: None,
        });
        let result = arena.step(&[FactoredAction::default(); 3]).unwrap();
        assert!(result.done);
        assert!(result.rewards[0] > 4.0 && result.rewards[1] >= 4.0 && result.rewards[2] < -3.0);
        let digest = arena.state_digest();
        let after_done = arena.step(&[FactoredAction::default(); 3]).unwrap();
        assert!(after_done.done);
        assert_eq!(after_done.ticks, 0);
        assert!(
            after_done
                .rewards
                .iter()
                .all(|reward| reward.to_bits() == 0)
        );
        assert_eq!(arena.state_digest(), digest);
    }

    #[test]
    fn teacher_flights_collect_mana_build_and_engage() {
        let mut totals = [0_u32; 3];
        for seed in 0..6 {
            let mut arena = SkirmishArena::new(ArenaConfig::default(), seed).unwrap();
            let mut built = false;
            let mut attacked = false;
            for _ in 0..300 {
                let actions = [
                    ScriptedTeacher::choose(&arena, 0),
                    ScriptedTeacher::choose(&arena, 1),
                ];
                let result = arena.step(&actions).unwrap();
                built |= arena.castles.iter().any(Option::is_some);
                attacked |= arena
                    .projectiles
                    .iter()
                    .flatten()
                    .any(|shot| shot.spell == Spell::Fireball);
                if result.done {
                    break;
                }
            }
            totals[0] += arena
                .wizards()
                .iter()
                .map(|wizard| u32::from(wizard.collected))
                .sum::<u32>();
            totals[1] += u32::from(built);
            totals[2] += u32::from(attacked);
        }
        assert!(totals.iter().all(|&total| total > 0), "{totals:?}");
    }
}
