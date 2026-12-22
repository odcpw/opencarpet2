use super::creature_placements;
use crate::{FlightWorld, Position, native_world::Mc2Simulation};
use sim_session::console::DebugCommand;

impl Mc2Simulation {
    pub(crate) fn apply_debug(&mut self, command: DebugCommand) -> Result<String, String> {
        let message = match command {
            DebugCommand::God { enabled } => {
                self.debug_cheats.god_mode = enabled.unwrap_or(!self.debug_cheats.god_mode);
                let enabled = self.debug_cheats.god_mode;
                self.set_debug_god(enabled);
                self.sync_spell_fire_context();
                format!("God mode {}", if enabled { "on" } else { "off" })
            }
            DebugCommand::GiveAll | DebugCommand::GiveSpells => {
                let count = self
                    .shared_spells
                    .local_player()
                    .enabled_spell_holders
                    .len();
                let families: Vec<_> = (0..count as u8)
                    .filter(|family| {
                        super::mc2_spell_catalog::mc2_spell_kind_for_family(*family).is_some()
                    })
                    .collect();
                self.install_learned_spell_families(&families, None)
                    .map_err(|error| error.to_string())?;
                self.unlock_debug_spell_tiers(&families, command == DebugCommand::GiveAll)
                    .map_err(|error| error.to_string())?;
                self.sync_spell_fire_context();
                if command == DebugCommand::GiveAll {
                    self.restore_debug_vitals(true, None);
                }
                "All spells unlocked".into()
            }
            DebugCommand::GiveMana { amount } => {
                self.restore_debug_vitals(false, amount);
                format!("Mana {}", self.shared_spells.player_mana())
            }
            DebugCommand::Win => {
                let player = usize::from(self.source_player_result.source_player_slot());
                if let Some(row) = self.core.runtime.objectives.get_mut(player) {
                    for stage in &mut row.stage_selectors {
                        if *stage != 0 {
                            *stage = 2;
                        }
                    }
                    row.is_level_end = 1;
                }
                self.source_player_result.record_completed_objectives();
                self.debug_cheats.forced_win = true;
                "Mission completed".into()
            }
            DebugCommand::Teleport { x, y, z } => {
                let mut position = Position {
                    x,
                    y,
                    z: self.core.state.position.z,
                };
                let floor = self.terrain.ground_height(position).saturating_add(128);
                let ceiling = self
                    .terrain
                    .ceiling_height(position)
                    .map_or(i16::MAX, |height| height.saturating_sub(128))
                    .max(floor);
                position.z = z.unwrap_or(position.z).clamp(floor, ceiling);
                self.set_entity_position(self.core.state.entity_index, position)
                    .map_err(|error| error.to_string())?;
                format!("Teleported to {x} {y} {}", position.z)
            }
            DebugCommand::SpawnMana { count } => {
                if !(1..=32).contains(&count) {
                    return Err("Spawn count must be 1 through 32".into());
                }
                let live = &mut self.session.state.live;
                for index in 0..count {
                    let mut position = live.core.state.position;
                    crate::move_entity(
                        &mut position,
                        live.core.state.yaw,
                        0,
                        512 + i16::from(index) * 128,
                    );
                    position.z = live.terrain.ground_height(position);
                    let slot = live
                        .arena
                        .allocate_source_slot_with_terrain(&mut live.terrain)
                        .ok_or("No free mana sphere slots")?;
                    live.arena
                        .objects
                        .initialize_source_mana_sphere(
                            slot,
                            0,
                            position,
                            500,
                            0,
                            crate::world::mana::MANA_SPHERE_NEUTRAL_RENDER_BASE,
                        )
                        .ok_or("Spawned mana lost its carrier")?;
                    crate::world::effects::sync_position(
                        &mut live.arena,
                        &mut live.terrain,
                        slot,
                        position,
                        true,
                        false,
                    )?;
                }
                format!("Spawned {count} mana spheres")
            }
            DebugCommand::SpawnCastle => {
                let live = &mut self.session.state.live;
                let mut position = live.core.state.position;
                crate::move_entity(&mut position, live.core.state.yaw, 0, 512);
                for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints()
                    .map_err(|error| error.to_string())?
                {
                    if !live.arena.objects.has_castle_stage_footprint(stage) {
                        live.arena
                            .objects
                            .set_castle_stage_footprint(stage, footprint);
                    }
                }
                live.arena
                    .objects
                    .build_castle(position, live.core.state.entity_index, &live.terrain)
                    .ok_or("A castle is already owned or no arena slot is free")?;
                live.sync_castle_player_relations();
                "Spawned castle".into()
            }
            DebugCommand::Spawn { kind, count } => {
                if !(1..=32).contains(&count) {
                    return Err("Spawn count must be 1 through 32".into());
                }
                let definition = &self.session.definition;
                let source_features = definition.source_terrain_graphics_flags() as u8;
                let live = &mut self.session.state.live;
                let max_life = kind.constructor_max_life() as i32;
                for index in 0..count {
                    let mut position = live.core.state.position;
                    crate::move_entity(
                        &mut position,
                        live.core.state.yaw,
                        0,
                        512 + i16::from(index) * 128,
                    );
                    position.z = live.terrain.ground_height(position);
                    use crate::level_definition::CreatureKind;
                    let slot = match kind {
                        CreatureKind::Goat => creature_placements::allocate_goat(
                            live, None, position, max_life, None,
                        )?
                        .map(|row| row.source_entity_index),
                        CreatureKind::Bee => {
                            crate::native_world::creatures::bee::mc2::allocate_placed(
                                &mut live.arena,
                                &mut live.terrain,
                                crate::native_world::BeeCreatureOrigin::DebugSpawn,
                                position,
                                max_life,
                            )
                            .map(|row| row.source_entity_index)
                        }
                        _ => creature_placements::allocate_hosted_family(
                            live,
                            &definition.presentation,
                            kind,
                            position,
                            max_life,
                            source_features,
                            None,
                        )?,
                    };
                    let slot = slot.ok_or("No free creature slots")?;
                    if kind == CreatureKind::Bee {
                        let offset = definition
                            .presentation
                            .particles
                            .get(3)
                            .map_or(0, |p| (p.rotation_speed / 2) as i16);
                        crate::native_world::creatures::bee::mc2::bind_placed_profile(
                            &mut live.arena,
                            slot,
                            offset,
                            None,
                        )
                        .ok_or("Spawned Bee lost its carrier")?;
                    } else {
                        live.arena.bind_placed_creature(
                            slot,
                            kind,
                            super::source_arena::CreatureRootOrigin::DebugSpawn,
                        )?;
                    }
                }
                format!("Spawned {count} {}", kind.as_str())
            }
            DebugCommand::UnlockAll => "Campaign atlas unlocked".into(),
        };
        self.debug_cheats.sticky_cheated = true;
        Ok(message)
    }
}
