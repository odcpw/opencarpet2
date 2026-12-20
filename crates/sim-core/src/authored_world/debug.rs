use super::{AuthoredMission, WorldTerrain, spawning::SpawnContext};
use crate::{FlightWorld, Position};
use sim_definition::{
    authored_world::InitialSpell,
    level_definition::{LevelEntityDefinition, LevelEntityId, SpellKind, TilePosition},
};
use sim_session::console::DebugCommand;

impl AuthoredMission {
    pub(super) fn apply_debug(&mut self, command: DebugCommand) -> Result<String, String> {
        let reply = match command {
            DebugCommand::God { enabled } => {
                self.debug_cheats.god_mode = enabled.unwrap_or(!self.debug_cheats.god_mode);
                if self.debug_cheats.god_mode {
                    self.refill_debug();
                }
                format!(
                    "God mode {}",
                    if self.debug_cheats.god_mode {
                        "on"
                    } else {
                        "off"
                    }
                )
            }
            DebugCommand::GiveAll | DebugCommand::GiveSpells => {
                self.loadout = super::loadout::AuthoredLoadout::new(
                    &self.definition,
                    &[
                        InitialSpell {
                            slot: 0,
                            spell: SpellKind::Fireball,
                            tier: 2,
                        },
                        InitialSpell {
                            slot: 1,
                            spell: SpellKind::Heal,
                            tier: 2,
                        },
                    ],
                )?;
                if command == DebugCommand::GiveAll {
                    self.refill_debug();
                }
                "All standalone spells unlocked".into()
            }
            DebugCommand::GiveMana { amount } => {
                let max = self.world.player_mana_capacity;
                self.mana = amount.map_or(max, |n| self.mana.saturating_add(n).min(max));
                format!("Mana {}", self.mana)
            }
            DebugCommand::Win => {
                self.objective = self
                    .definition
                    .level_definition()
                    .expect("validated level")
                    .objectives()
                    .len();
                self.debug_cheats.forced_win = true;
                "Mission completed".into()
            }
            DebugCommand::Teleport { x, y, z } => {
                let mut pos = Position {
                    x,
                    y,
                    z: z.unwrap_or(self.flight.position.z),
                };
                let terrain = WorldTerrain {
                    planes: &self.world.terrain,
                    predicted: &self.predicted,
                };
                let floor = terrain.ground_height(pos).saturating_add(128);
                let ceiling = terrain
                    .ceiling_height(pos)
                    .map_or(i16::MAX, |height| height.saturating_sub(128))
                    .max(floor);
                pos.z = pos.z.clamp(floor, ceiling);
                self.flight.position = pos;
                self.predicted.set(pos);
                format!("Teleported to {x} {y} {}", pos.z)
            }
            DebugCommand::SpawnMana { count } => {
                if !(1..=32).contains(&count) {
                    return Err("Spawn count must be 1 through 32".into());
                }
                if self.slots.free_slots().len() < usize::from(count) {
                    return Err("No free mana sphere slots".into());
                }
                let terrain = WorldTerrain {
                    planes: &self.world.terrain,
                    predicted: &self.predicted,
                };
                for index in 0..count {
                    let mut position = self.flight.position;
                    crate::move_entity(
                        &mut position,
                        self.flight.yaw,
                        0,
                        512 + i16::from(index) * 128,
                    );
                    position.z = terrain.ground_height(position);
                    let handle = self
                        .slots
                        .allocate_with(|handle| {
                            super::Actor::ManaSphere(
                                None,
                                crate::world::mana::ManaSphere::at_rest(
                                    handle.slot,
                                    handle.slot,
                                    position,
                                    500,
                                    0,
                                ),
                            )
                        })
                        .ok_or("No free mana sphere slots")?;
                    super::spatial::link(&mut self.map_chains, handle.slot, position);
                    self.live.insert(handle.slot, handle);
                }
                format!("Spawned {count} mana spheres")
            }
            DebugCommand::SpawnCastle => {
                return Err("This game has no standalone castle constructor".into());
            }
            DebugCommand::Spawn { kind, count } => {
                if !(1..=32).contains(&count) {
                    return Err("Spawn count must be 1 through 32".into());
                }
                if !kind.supports_standalone_placement() {
                    return Err("Creature has no standalone constructor".into());
                }
                if self.slots.free_slots().len() < usize::from(count) * kind.hosted_slot_cost() {
                    return Err("No free creature slots".into());
                }
                let terrain = WorldTerrain {
                    planes: &self.world.terrain,
                    predicted: &self.predicted,
                };
                let mut spawner = SpawnContext {
                    world: &terrain,
                    effective: &self.world,
                    slots: &mut self.slots,
                    live: &mut self.live,
                    map: &mut self.map_chains,
                    goats: &mut self.goats,
                    bees: &mut self.bees,
                    archers: &mut self.archers,
                    fireflies: &mut self.fireflies,
                    dragons: &mut self.dragons,
                    houses: &mut self.houses,
                    skeletons: &mut self.skeletons,
                    cave_creatures: &mut self.cave_creatures,
                    global_rng: self.source_global_rng,
                    legacy_initial_pickup_phase: self.legacy_initial_pickup_phase,
                };
                for index in 0..count {
                    let mut position = self.flight.position;
                    crate::move_entity(
                        &mut position,
                        self.flight.yaw,
                        0,
                        512 + i16::from(index) * 128,
                    );
                    let id = LevelEntityId::parse(&format!(
                        "entity.playtest.spawn_{}_{}",
                        self.debug_history.len(),
                        index
                    ))
                    .map_err(|error| error.to_string())?;
                    let tile = TilePosition {
                        x: position.x >> 8,
                        y: position.y >> 8,
                    };
                    spawner
                        .spawn(&LevelEntityDefinition::runtime_creature(id, kind, tile))?
                        .ok_or("No free creature slots")?;
                }
                format!("Spawned {count} {}", kind.as_str())
            }
            DebugCommand::UnlockAll => "Campaign atlas unlocked".into(),
        };
        self.debug_cheats.sticky_cheated = true;
        self.debug_history.push((self.history.len(), command));
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.receipt);
        self.debug_cheats.hash(&mut hash);
        hash.update(serde_json::to_vec(&command).expect("debug operation serializes"));
        self.receipt = hash.finalize().into();
        Ok(reply)
    }

    pub(super) fn refill_debug(&mut self) {
        self.player_damage = 0;
        self.player_attacker = 0;
        self.player_life = self.world.player_max_life;
        self.mana = self.world.player_mana_capacity;
    }
}
