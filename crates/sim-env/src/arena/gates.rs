//! The Five Gates. The route, objectives and topography are independent of
//! installed game content. Co-op shares progress, PvP uses the same ground.
use super::*;

#[derive(Clone, Copy, Debug, Hash)]
pub(super) struct Voyage {
    pub(super) island: u8,
    reached: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub position: WorldPosition,
    pub reached: u8,
    pub gates: u8,
    pub gathered: u16,
    pub quota: u16,
    pub tower: u8,
    pub required_tower: u8,
    pub guardians_left: u8,
    pub remaining_ticks: u32,
    pub victor: Option<u8>,
}

struct Island {
    biome: Biome,
    // The launch terrace is at (32, 128), facing east.
    waypoints: &'static [(u8, u8)],
    mana: u16,
    stage: u8,
    guards: usize,
}

const ISLANDS: [Island; 5] = [
    Island {
        biome: Biome::Day,
        waypoints: &[(82, 128), (142, 116), (194, 145)],
        mana: 36,
        stage: 0,
        guards: 0,
    },
    Island {
        biome: Biome::Day,
        waypoints: &[(88, 128), (108, 73), (170, 68), (210, 124)],
        mana: 0,
        stage: 1,
        guards: 2,
    },
    Island {
        biome: Biome::Night,
        waypoints: &[(80, 128), (104, 191), (177, 194), (202, 133)],
        mana: 84,
        stage: 0,
        guards: 3,
    },
    Island {
        biome: Biome::Cave,
        waypoints: &[(94, 128), (136, 80), (206, 108), (172, 172), (116, 184)],
        mana: 48,
        stage: 1,
        guards: 5,
    },
    Island {
        biome: Biome::FireNight,
        waypoints: &[
            (76, 128),
            (108, 62),
            (180, 64),
            (206, 140),
            (165, 196),
            (82, 192),
        ],
        mana: 96,
        stage: 2,
        guards: 6,
    },
];

impl Voyage {
    fn map(self) -> &'static Island {
        &ISLANDS[usize::from(self.island - 1)]
    }
}

fn point((x, y): (u8, u8)) -> Point {
    Point {
        x: i32::from(x) * UNIT,
        y: i32::from(y) * UNIT,
        z: 0,
    }
}

const TERRACES: [(u8, u8); 4] = [(32, 128), (224, 128), (128, 32), (128, 224)];

// Integer periodic noise keeps terrain bytes identical in native and WASM runs.
// Each basin has its own large-scale shape. Flatten a full foundation around
// every launch and gate so a player can always build there.
fn landscape(island: u8, cells: &mut [u8], water: &mut [u8]) {
    let mut rng = Lcg(0x6a09_e667 ^ u64::from(island));
    let rock = noise_grid(&mut rng);
    let sand = noise_grid(&mut rng);
    let sites = ISLANDS[usize::from(island - 1)].waypoints;
    for (i, (h, wet)) in cells.iter_mut().zip(water.iter_mut()).enumerate() {
        let (x, y) = (i % 256, i / 256);
        let a = noise(&rock, x, y, 4) - 128;
        let b = noise(&sand, x, y, 3) - 128;
        let fine = noise(&rock, x, y, 2) - 128;
        let (dx, dy) = (x as i32 - 128, y as i32 - 128);
        let radius = (dx * dx + dy * dy).isqrt();
        let ridge = (a + 2 * b / 5 + fine / 9).max(0);
        let mut height = match island {
            1 => 36 + a * 3 / 5 + b / 5 + fine / 15 + ridge / 3,
            2 => 50 + a / 3 + b / 7 + (dy - a / 3).abs().min(55) + ridge / 2,
            3 => 44 + (a.abs() - 58) * 2 + b / 4 + fine / 10,
            4 => 38 + (a - 8).abs() + b / 3 + fine / 7,
            _ => 106 - (radius - 76).abs() * 3 + a / 2 + b / 4 + ridge / 2,
        };
        // Grade paths between successive gates. Break up the perimeter without
        // closing off cross-country flight through the middle of the map.
        let mut last = TERRACES[0];
        for &site in sites {
            let (u, v) = (i32::from(last.0), i32::from(last.1));
            let (vx, vy) = (i32::from(site.0) - u, i32::from(site.1) - v);
            let (px, py) = (x as i32 - u, y as i32 - v);
            let len = vx * vx + vy * vy;
            let t = (px * vx + py * vy).clamp(0, len);
            let dist = ((px - vx * t / len).pow(2) + (py - vy * t / len).pow(2)).isqrt();
            let mix = (dist - 4).clamp(0, 14);
            height = (height * mix + 56 * (14 - mix)) / 14;
            last = site;
        }
        for &site in TERRACES.iter().chain(sites) {
            let d = point(site)
                .delta(Point {
                    x: x as i32 * UNIT,
                    y: y as i32 * UNIT,
                    z: 0,
                })
                .flat_sq()
                .isqrt() as i32
                / UNIT;
            let mix = (d - if site == TERRACES[0] { 16 } else { 11 }).clamp(0, 9);
            height = (height * mix + 56 * (9 - mix)) / 9;
        }
        *wet = u8::from(height <= 32);
        *h = height.clamp(32, 230) as u8;
    }
    let mut previous = cells.to_vec();
    for _ in 0..4 {
        previous.copy_from_slice(cells);
        for (index, value) in cells.iter_mut().enumerate() {
            let x = index % 256;
            let y = index / 256;
            let at = |u: usize, v: usize| u16::from(previous[(u & 255) + 256 * (v & 255)]);
            if water[index] == 0 {
                *value = ((at(x, y) * 2
                    + at(x + 1, y)
                    + at(x + 255, y)
                    + at(x, y + 1)
                    + at(x, y + 255)
                    + 3)
                    / 6) as u8;
            }
        }
    }
}

impl SkirmishArena {
    /// Start one of five authored routes and copy its complete 256² height and
    /// liquid planes into the renderer's buffer. Valid only before the first tick.
    pub fn start_voyage(&mut self, island: u8, planes: &mut [u8]) -> bool {
        let Some(map) = island
            .checked_sub(1)
            .and_then(|i| ISLANDS.get(usize::from(i)))
        else {
            return false;
        };
        if planes.len() != 2 * TERRAIN_SIDE * TERRAIN_SIDE
            || self.tick != 0
            || self.voyage.is_some()
            || map.biome != self.config.biome
            || self.wizard_slots() > 4 && self.config.mode == Mode::Pvp
            || matches!(self.config.mode, Mode::Coop { allies } if allies > 4 || allies + 1 != self.config.wizard_slots)
        {
            return false;
        }
        let (heights, water) = planes.split_at_mut(TERRAIN_SIDE * TERRAIN_SIDE);
        landscape(island, heights, water);
        if self.set_custom_terrain(heights, water).is_err() {
            return false;
        }
        if matches!(self.config.mode, Mode::Coop { .. }) {
            self.config.max_ticks = 20 * 60 * 5;
        }
        self.voyage = Some(Voyage { island, reached: 0 });
        self.reset(self.seed);
        true
    }

    pub(super) fn place_voyage(&mut self, mut voyage: Voyage) {
        voyage.reached = 0;
        self.voyage = Some(voyage);
        let map = voyage.map();
        self.exit = self.at_altitude(point(map.waypoints[0]), 5 * UNIT);
        for slot in 0..self.wizard_slots() {
            let (site, yaw) = match self.config.mode {
                Mode::Coop { allies } if slot < usize::from(allies) => {
                    ([(32, 128), (32, 138), (32, 118), (22, 128)][slot], 0)
                }
                Mode::Coop { .. } => {
                    if voyage.island != 5 {
                        self.wizards[slot].life = 0;
                    }
                    (TERRACES[1], 128)
                }
                Mode::Pvp => (TERRACES[slot], [0, 128, 64, 192][slot]),
            };
            self.wizards[slot].pos = self.at_altitude(point(site), 5 * UNIT);
            self.wizards[slot].yaw = yaw;
        }
        if matches!(self.config.mode, Mode::Coop { .. }) {
            // A trail of mana follows the route. Leave spare spheres in the wild.
            let mut from = point(TERRACES[0]);
            for (leg, &site) in map.waypoints.iter().enumerate() {
                let to = point(site);
                for step in 1..=4 {
                    let pos = Point {
                        x: from.x + (to.x - from.x) * step / 5,
                        y: from.y + (to.y - from.y) * step / 5,
                        z: 0,
                    };
                    self.spheres[leg * 4 + step as usize - 1] = Some(Sphere {
                        pos: self.at_altitude(pos, 5 * UNIT),
                        value: 12,
                        claimed_by: None,
                    });
                }
                from = to;
            }
        } else {
            // Give each starting terrace the same opening supply.
            for slot in 0..self.wizard_slots() {
                let w = self.wizards[slot];
                for step in 0..3 {
                    let pos = w
                        .pos
                        .translate(thrust(w.yaw, 0, (5 + step as i32 * 3) * UNIT, 0));
                    self.spheres[slot * 3 + step] = Some(Sphere {
                        pos,
                        value: 12,
                        claimed_by: None,
                    });
                }
            }
        }
        for i in 0..CREATURE_COUNT {
            if i >= map.guards {
                self.creatures[i].life = 0;
                continue;
            }
            let pos = point(map.waypoints[i % map.waypoints.len()]);
            self.creatures[i].pos = self.at_altitude(pos, 5 * UNIT);
        }
        self.update_perception();
    }

    pub fn voyage_progress(&self) -> Option<Progress> {
        let voyage = self.voyage?;
        let map = voyage.map();
        Some(Progress {
            position: self.exit.world_position(),
            reached: voyage.reached,
            gates: map.waypoints.len() as u8,
            gathered: self.team_mana(0),
            quota: map.mana,
            tower: self
                .castles
                .iter()
                .zip(self.wizards())
                .filter(|(_, w)| w.team == 0)
                .filter_map(|(c, _)| c.map(|c| c.stage))
                .max()
                .unwrap_or(0),
            required_tower: map.stage,
            guardians_left: u8::from(
                matches!(voyage.island, 3 | 5)
                    && self.creatures[..map.guards]
                        .iter()
                        .all(|guard| guard.life != 0),
            ),
            remaining_ticks: self.config.max_ticks.saturating_sub(self.tick),
            victor: if let Some(Outcome::Win(team)) = self.outcome {
                Some(team)
            } else {
                None
            },
        })
    }

    pub(super) fn check_voyage(&mut self, teams: u16) {
        let progress = self.voyage_progress().expect("voyage in progress");
        if teams & 1 == 0 {
            self.outcome = Some(Outcome::Win(1));
            return;
        }
        let near = self.wizards().iter().any(|w| {
            w.team == 0 && w.alive() && w.pos.delta(self.exit).distance_sq() <= radius_sq(8)
        });
        if near && progress.reached + 1 < progress.gates {
            let mut v = self.voyage.expect("voyage in progress");
            v.reached += 1;
            self.exit =
                self.at_altitude(point(v.map().waypoints[usize::from(v.reached)]), 5 * UNIT);
            self.voyage = Some(v);
        } else if near
            && progress.guardians_left == 0
            && progress.gathered >= progress.quota
            && progress.tower >= progress.required_tower
        {
            self.outcome = Some(Outcome::Win(0));
        } else if self.tick >= self.config.max_ticks {
            self.outcome = Some(Outcome::Draw);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arena(map: &Island, players: u8, coop: bool) -> SkirmishArena {
        SkirmishArena::new(
            ArenaConfig {
                wizard_slots: players + u8::from(coop),
                mode: if coop {
                    Mode::Coop { allies: players }
                } else {
                    Mode::Pvp
                },
                frame_skip: 1,
                biome: map.biome,
                ..Default::default()
            },
            42,
        )
        .unwrap()
    }

    #[test]
    fn gates_and_terraces_are_playable_and_reset_deterministically() {
        let mut planes = vec![0; 2 * 256 * 256];
        let mut terrains = std::collections::BTreeSet::new();
        for (i, map) in ISLANDS.iter().enumerate() {
            for players in 1..=4 {
                for coop in [true, false] {
                    if players == 1 && !coop {
                        continue;
                    }
                    let mut game = arena(map, players, coop);
                    let id = i as u8 + 1;
                    assert!(!game.start_voyage(id, &mut planes[1..]));
                    assert!(game.start_voyage(id, &mut planes));
                    terrains.insert(game.terrain_digest);
                    for slot in 0..usize::from(players) {
                        assert!(
                            game.castle_available(slot),
                            "map {id} players {players} slot {slot} coop {coop}"
                        );
                    }
                    let initial = game.state_digest();
                    let input = vec![PlayerCommand::default(); game.wizard_slots()];
                    for _ in 0..10 {
                        assert!(!game.step_commands(&input).unwrap().done);
                    }
                    assert!(!game.start_voyage(id, &mut planes));
                    game.reset(42);
                    assert_eq!(initial, game.state_digest());
                    if !coop {
                        continue;
                    }
                    // The second pilot can fly gates for the first. The last
                    // gate stays shut until both construction and mana goals hold.
                    let pilot = usize::from(players - 1);
                    for _ in 0..map.waypoints.len() {
                        game.wizards[pilot].pos = game.exit;
                        game.check_outcome();
                    }
                    assert!(!game.is_done());
                    game.wizards[0].collected = map.mana;
                    game.creatures[0].life = 0;
                    let mut events = [RewardEvents::default(); MAX_WIZARDS];
                    for _ in 0..map.stage {
                        game.build_castle(0, &mut events);
                    }
                    game.check_outcome();
                    assert_eq!(game.voyage_progress().unwrap().victor, Some(0));
                }
            }
        }
        assert_eq!(terrains.len(), 5);
    }

    #[test]
    fn first_leg_can_be_flown_with_forward_input_alone() {
        let mut game = arena(&ISLANDS[0], 1, true);
        let mut planes = vec![0; 2 * 256 * 256];
        assert!(!game.start_voyage(0, &mut planes));
        assert!(!game.start_voyage(3, &mut planes));
        assert!(game.start_voyage(1, &mut planes));
        let mut inputs = [PlayerCommand::default(); 2];
        inputs[0].flags = 1;
        for _ in 0..40 {
            game.step_commands(&inputs).unwrap();
        }
        let progress = game.voyage_progress().unwrap();
        assert_eq!(progress.reached, 1);
        assert!(progress.gathered >= progress.quota);
    }
}
