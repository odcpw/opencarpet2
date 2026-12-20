//! Source effect rows with authored, optional presentation bindings.
use sim_definition::SemanticAudioEvent;
use crate::{Position, level_definition::{EffectDefinition, EffectKind}, native_world::EntitySnapshot};

/// Construct the same source class/action and lifetime before the slot owner
/// publishes it. Authored indexed art supplies no MC2 particle table, so the
/// shared initial collision axes use the neutral 128-unit authored geometry.
pub(super) fn construct(
    slot: u16,
    rng: u16,
    position: Position,
    kind: EffectKind,
    owner: u16,
    yaw: i16,
) -> EntitySnapshot {
    let (definition, particle) = match kind {
        EffectKind::Impact => (EffectDefinition::IMPACT, 7_u16),
        EffectKind::RadialExplosion => (EffectDefinition::RADIAL_EXPLOSION, 41_u16),
        _ => unreachable!("only admitted authored effects are constructed"),
    };
    let mut row = crate::world::effects::initialize_effect_row(slot, rng, position, definition);
    row.source_id = owner;
    row.record[30..32].copy_from_slice(&owner.to_le_bytes());
    row.set_yaw(yaw);
    row.set_life(row.max_life);
    row.particle_parameter_index = Some(particle);
    row.record[94..96].copy_from_slice(&particle.to_le_bytes());
    row.record[96] = 0;
    row.record[97] = 1;
    for offset in [86, 88, 90, 92] {
        row.record[offset..offset + 2].copy_from_slice(&128_i16.to_le_bytes());
    }
    if kind == EffectKind::Impact {
        row.set_source_overlap_half_extents(128, 128);
        row.record[92..94].copy_from_slice(&128_i16.to_le_bytes());
    }
    row.set_control_flags(row.control_flags | 4);
    row
}

impl super::AuthoredMission {
    /// A summoned ally's expiry creates a short ground visual first, then the
    /// ordinary terrain/damage impact at the actor's own position.
    pub(super) fn spawn_summon_expiry(&mut self, position: Position) {
        use super::{Actor, EffectOrigin, WorldTerrain, spatial};
        use crate::FlightWorld;
        let terrain = WorldTerrain {
            planes: &self.world.terrain,
            predicted: &self.predicted,
        };
        let grounded = Position {
            z: terrain.ground_height(position),
            ..position
        };
        if let Some(handle) = self.slots.allocate_with(|address| {
            let rng = address.slot.wrapping_add(self.source_global_rng as u16);
            let mut row =
                crate::world::terrain::cave_features::new_event(address.slot, rng, grounded);
            crate::world::effects::summon_expiry::init_visual(
                &mut row,
                address.slot,
                rng,
                grounded,
                128,
                128,
            );
            Actor::SummonExpiryVisual(Box::new(row))
        }) {
            terrain.set_source_predicted_position(grounded);
            spatial::link(&mut self.map_chains, handle.slot, grounded);
            self.live.insert(handle.slot, handle);
        }
        if let Some(handle) = self.slots.allocate_with(|address| {
            let rng = address.slot.wrapping_add(self.source_global_rng as u16);
            Actor::Effect(
                EffectKind::Impact,
                Box::new(construct(
                    address.slot,
                    rng,
                    position,
                    EffectKind::Impact,
                    address.slot,
                    0,
                )),
                EffectOrigin::SummonExpiry,
            )
        }) {
            spatial::link(&mut self.map_chains, handle.slot, position);
            self.live.insert(handle.slot, handle);
        }
    }

    /// Visit one effect at its numeric source cursor. New children are
    /// published synchronously; lower addresses wait for the next pass.
    pub(super) fn visit_authored_effect(
        &mut self,
        handle: crate::slot_arena::SlotHandle,
        sounds: &mut Vec<(SemanticAudioEvent, crate::slot_arena::SlotHandle, Position)>,
    ) -> Result<(), String> {
        use super::{Actor, area_damage, impact_terrain::AuthoredImpactTerrain, spatial};
        use crate::world::effects::{apply_damage, step_impact_row, step_radial_explosion};
        let (kind, mut row, origin) = match self.slots.get(handle) {
            Some(Actor::Effect(kind, row, origin)) => (*kind, (**row).clone(), *origin),
            _ => return Err("authored effect lost its source slot".into()),
        };
        match kind {
            EffectKind::RadialExplosion => {
                let source_rng = self.source_global_rng;
                let played = step_radial_explosion(&mut row, |parent, position| {
                    if let Some(child) = self.slots.allocate_with(|address| {
                        let seed = address.slot.wrapping_add(source_rng as u16);
                        let mut effect = construct(
                            address.slot,
                            seed,
                            position,
                            EffectKind::Impact,
                            parent.source_id,
                            parent.yaw,
                        );
                        effect.set_control_flags(effect.control_flags | 0x80);
                        Actor::Effect(
                            EffectKind::Impact,
                            Box::new(effect),
                            super::EffectOrigin::CreatureDeath,
                        )
                    }) {
                        spatial::link(&mut self.map_chains, child.slot, position);
                        self.live.insert(child.slot, child);
                    }
                    Ok(())
                })?;
                if played {
                    sounds.push((SemanticAudioEvent::DeathBurst, handle, row.position));
                }
            }
            EffectKind::Impact => {
                let targets = self.effect_collision_targets();
                let mut terrain = AuthoredImpactTerrain {
                    base: &self.world.terrain,
                    changed: None,
                    predicted: &self.predicted,
                    environment: self.package.environment,
                    rng: self.effect_terrain_rng,
                };
                let mut damage = area_damage::Targets {
                    god_mode: self.debug_cheats.god_mode,
                    map: &self.map_chains,
                    targets: &targets,
                    player_damage: &mut self.player_damage,
                    player_attacker: &mut self.player_attacker,
                    goats: &mut self.goats,
                    bees: &mut self.bees,
                    archers: &mut self.archers,
                    skeletons: &mut self.skeletons,
                    cave_creatures: &mut self.cave_creatures,
                    fireflies: &mut self.fireflies,
                    houses: &mut self.houses,
                    dragons: &mut self.dragons,
                };
                let played = step_impact_row(&mut row, &mut terrain, |pulse| {
                    apply_damage(&mut damage, pulse)
                })?;
                let next_rng = terrain.rng;
                let changed = terrain.changed;
                self.effect_terrain_rng = next_rng;
                if let Some(changed) = changed {
                    self.world.terrain = changed;
                    self.presentation
                        .refresh_terrain_planes(&self.world.terrain);
                    self.effect_terrain_revision = self.effect_terrain_revision.wrapping_add(1);
                    self.effect_terrain_digest = terrain_digest(&self.world.terrain);
                }
                if played {
                    let event = match origin {
                        super::EffectOrigin::CreatureShot(shooter) => {
                            let event = shooter.impact_audio();
                            if self.bound_presentation.sounds.contains_key(
                                &sim_definition::SemanticId::parse(event.as_str()).expect("semantic slot"),
                            ) {
                                event
                            } else {
                                SemanticAudioEvent::Impact
                            }
                        }
                        super::EffectOrigin::CreatureDeath | super::EffectOrigin::SummonExpiry => SemanticAudioEvent::Impact,
                    };
                    sounds.push((event, handle, row.position));
                }
            }
            _ => return Err("unsupported authored effect".into()),
        }
        row.set_phase(row.phase.wrapping_add(1));
        if row.drawing_disabled() {
            self.map_chains.set_map_entity_unlink(handle.slot);
        } else {
            spatial::link(&mut self.map_chains, handle.slot, row.position);
        }
        let Some(Actor::Effect(_, target, _)) = self.slots.get_mut(handle) else {
            return Err("authored effect changed identity during its visit".into());
        };
        **target = row;
        Ok(())
    }
}

pub(super) fn terrain_digest(terrain: &sim_definition::authored_world::AuthoredTerrain) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"authored-impact-terrain/v1");
    hash.update(&terrain.ground);
    hash.update(&terrain.material);
    for plane in [
        &terrain.shade,
        &terrain.angles,
        &terrain.water,
        &terrain.ceiling,
    ] {
        hash.update([u8::from(plane.is_some())]);
        if let Some(plane) = plane {
            hash.update(plane);
        }
    }
    hash.finalize().into()
}
