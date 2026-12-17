use crate::{FlightEvent, FlightWorld};
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
#[cfg(test)]
use crate::native_world::area_damage;
use crate::native_world::{
    BadStone, BadStoneStep, CampaignSpellState, ENTITY_PARAMETER_BYTES, ImportedResetSpriteTuple,
    MapType, Mc2DispatchEvent, Mc2Simulation, NativeWorldError, ParticleParameter,
    REMC2_SPEC_COMMIT, Result, SessionTerrain, SourceAudioCallTag, SourceSpriteTemplateDisposition,
    campaign_shared_families, cave_features, mark_source_audio_call, source_target,
};
use crate::world::scenery::ballistic as ballistic_scenery;
use sha2::{Digest, Sha256};

impl Mc2Simulation {
    pub(super) fn visit_cave_feature(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let outcome = cave_features::visit_scheduled_source(
            &mut live.arena,
            &mut live.terrain,
            source_slot,
            &self.session.definition.presentation.particles,
        )?;
        if let Some(sound_id) = outcome.sound_id {
            mark_source_audio_call(SourceAudioCallTag::CaveGroundFeatureAction93);
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::CaveGroundFeature,
                entity_index: source_slot,
                player_index: -1,
                sound_id,
            });
        }
        Ok(())
    }

    /// Source58630 runs after159E0 and before60F00/the numeric walk. In
    /// single player the cadence comes from the local player, while the
    /// enabled flag and fixed entity address belong to player-table row0.
    pub(super) fn step_cave_ground_feature_prepass(&mut self) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        if live.terrain.map_type() != MapType::Cave {
            return Ok(());
        }
        let turn = live.shared_spells.local_player.turn;
        let player = live
            .core
            .players
            .iter()
            .find(|player| player.slot == 0)
            .ok_or("Cave ground-feature prepass has no source player-table row0")?;
        let enabled = player
            .banishment_state_0x006
            .ok_or("Cave ground-feature prepass has no source row0 enabled byte")?
            != 0;
        // The source never dereferences the configured address when either
        // admission gate fails, including an unused player-table row.
        if !enabled || turn & 7 != 0 {
            return Ok(());
        }
        let slot = player.entity_index;
        let (position, yaw) = if slot == 0 {
            // Entities[0] is the source's initialized fixed sentinel packet.
            let sentinel = &live.arena.entities[0];
            (sentinel.position, sentinel.yaw)
        } else {
            let state = live.core.state;
            let current = source_target::read(
                &live.arena,
                source_target::Context {
                    spells: Some(&live.shared_spells),
                    collision_shapes: self.session.definition.collision_shapes(),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((state.entity_index, state.position, live.player_life)),
                    player_orientation: Some((state.yaw, state.roll_accumulator)),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                },
                slot,
            )?
            .ok_or_else(|| format!("Cave player0 fixed address {slot} is outside the arena"))?;
            (
                current.position,
                current.yaw.ok_or_else(|| {
                    format!("Cave player0 fixed address {slot} has no current source yaw")
                })?,
            )
        };
        cave_features::produce_ground_feature(
            &mut live.arena,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            cave_features::GroundFeatureSource {
                position,
                yaw,
                turn,
                enabled,
            },
        )?;
        Ok(())
    }

    #[must_use]
    pub fn bad_stone_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        for stone in &self.session.state.live.bad_stones {
            hasher.update(stone.entity.record_bytes());
        }
        format!("{:x}", hasher.finalize())
    }

    #[must_use]
    pub fn bad_stone_presentation(
        &self,
        source_slot: u16,
    ) -> Option<&[u8; ENTITY_PARAMETER_BYTES]> {
        self.session
            .state
            .live
            .bad_stones
            .iter()
            .find(|stone| stone.entity.index == source_slot)
            .and_then(|stone| stone.entity.parameter_relation)
            .and_then(|index| {
                self.session
                    .definition
                    .presentation
                    .entity_parameters
                    .get(usize::from(index))
            })
    }

    #[must_use]
    pub fn bad_stone_particle_presentation(&self, source_slot: u16) -> Option<&ParticleParameter> {
        let index = self
            .session
            .state
            .live
            .bad_stones
            .iter()
            .find(|stone| stone.entity.index == source_slot)
            .and_then(|stone| stone.entity.particle_parameter_index)?;
        self.session
            .definition
            .presentation
            .particles
            .get(usize::from(index))
    }

    #[must_use]
    pub fn bad_stone_sprite_selector(&self, source_slot: u16) -> Option<u8> {
        let particle = self.bad_stone_particle_presentation(source_slot)?;
        self.session
            .definition
            .presentation
            .level_sprite_selectors
            .get(usize::from(particle.base_tmap))
            .copied()
    }

    pub fn bad_stone_sprite_disposition(
        &self,
        source_slot: u16,
    ) -> std::result::Result<SourceSpriteTemplateDisposition, String> {
        let live = &self.session.state.live;
        bad_stone_sprite_disposition(&live.bad_stones, source_slot)
    }

    pub fn step_bad_stone_action_9(&mut self, source_slot: u16) -> Result<BadStoneStep> {
        let Some(stone) = self
            .session
            .state
            .live
            .bad_stones
            .iter_mut()
            .find(|stone| stone.entity.index == source_slot)
        else {
            return Err(NativeWorldError::new(format!(
                "Level 2 bad stone source slot {source_slot} is not active"
            )));
        };
        let terrain = &self.session.state.live.terrain;
        Ok(stone.step_action_9(terrain))
    }

    pub(super) fn step_imported_ballistic_scenery(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        #[cfg(test)]
        let original = live.arena.handle(source_slot);
        let outcome = {
            let source = live
                .arena
                .entities
                .get_mut(usize::from(source_slot))
                .filter(|source| {
                    source.active
                        && source.index == source_slot
                        && source.class == 2
                        && matches!(source.action, 20 | 21)
                })
                .ok_or_else(|| {
                    format!(
                        "ballistic-scenery callback lost class-2/action-20-or-21 source slot {source_slot}"
                    )
                })?;
            ballistic_scenery::step_ballistic_scenery(source, &live.terrain)
        };

        #[cfg(test)]
        if let (Some(target), Some((mailbox, life_before, life_after))) = (original, outcome.damage)
        {
            area_damage::trace_player_damage_consumption(
                area_damage::PlayerDamageConsumptionReceipt {
                    target,
                    mailbox,
                    writer: area_damage::take_player_mailbox_writer(target, mailbox),
                    life_before,
                    life_after,
                    event_cursor: live.arena.events().len(),
                },
            );
        }

        let position = live.arena.entities[usize::from(source_slot)].position;
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            source_slot,
            position,
            true,
            false,
        )?;

        match outcome.spawn {
            Some(ballistic_scenery::BallisticScenerySpawn::Model13Smoke) => {
                let newborn = live
                    .arena
                    .allocate_smoke13_with_terrain(position, &mut live.terrain);
                #[cfg(test)]
                if let (Some(parent), Some(child)) =
                    (original, newborn.and_then(|slot| live.arena.handle(slot)))
                {
                    ballistic_scenery::trace_smoke_birth(parent, child);
                }
                #[cfg(not(test))]
                let _ = newborn;
            }
            Some(ballistic_scenery::BallisticScenerySpawn::Model5WaterSplash) => {
                crate::world::effects::allocate(
                    &mut live.arena,
                    &mut live.terrain,
                    sim_definition::adapter::mc2_effect_definition(
                        crate::level_definition::EffectKind::Ash,
                    ),
                    position,
                    &self.session.definition.presentation.particles,
                )?;
            }
            None => {}
        }
        if outcome.hide {
            live.arena.entities[usize::from(source_slot)].disable_drawing();
        }
        Ok(())
    }

    /// Run remc2 `AddTree02_00_64E20` against the lossless imported source
    /// row. Callback-created class-10 rows use the existing shared arena, so
    /// a higher numeric birth is naturally visible to this pass's cursor.
    pub(super) fn step_imported_tree(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let particles = &self.session.definition.presentation.particles;
        let targets = source_target::Context {
            spells: Some(&live.shared_spells),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            collision_shapes: crate::native_world::ParticleCollisionShapes::from_source(particles),
            map_type: Some(live.terrain.map_type()),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        crate::world::scenery::trees::step_imported(
            &mut live.arena,
            &mut live.terrain,
            targets,
            particles,
            source_slot,
        )
    }

    pub(super) fn step_imported_stone(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        imported_stone(&mut live.arena, &mut live.terrain, source_slot)
    }

    pub(in crate::native_world) fn step_authored_class14(
        &mut self,
        source_slot: u16,
    ) -> bool {
        let live = &mut self.session.state.live;
        authored_class14(
            &mut live.arena,
            &mut live.terrain,
            &mut live.shared_spells,
            &mut live.core,
            source_slot,
        )
    }

    /// Run the source `AddTree02_00_64E20` callback.  The owner/life/sphere
    /// branch is deliberately committed in this order: failed sphere
    /// allocation clears the owner mailbox but does not advance the tree RNG,
    /// while a successful sphere allocation is the only path that consumes
    /// RNG-L2-0464/0465.
    pub(in crate::native_world) fn step_authored_tree(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> bool {
        let particles = &self.session.definition.presentation.particles;
        let live = &mut self.session.state.live;
        let context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        match crate::world::scenery::trees::step(
            &mut live.arena,
            &mut live.terrain,
            context,
            particles,
            source_slot,
        ) {
            Ok(visited) => visited,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                false
            }
        }
    }
}

fn bad_stone_sprite_disposition(
    bad_stones: &[BadStone],
    source_slot: u16,
) -> std::result::Result<SourceSpriteTemplateDisposition, String> {
    let stone = bad_stones
        .iter()
        .find(|stone| stone.entity.index == source_slot)
        .ok_or_else(|| format!("unknown Level 2 bad stone source slot {source_slot}"))?;
    crate::native_world::bad_stone_sprite_disposition(ImportedResetSpriteTuple {
        class: stone.entity.class,
        model: stone.entity.model,
        action: stone.entity.action,
        entity_parameter_index: stone.entity.parameter_relation.unwrap_or_default(),
        particle_parameter_index: stone.entity.particle_parameter_index.unwrap_or_default(),
        animation_frame: stone.entity.animation_frame(),
        control_flags: stone.entity.control_flags,
    })
}

fn imported_stone(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    source_slot: u16,
) -> std::result::Result<(), String> {
    let source = arena
        .entities
        .get_mut(usize::from(source_slot))
        .filter(|source| {
            source.active
                && source.index == source_slot
                && source.class == 2
                && source.model == 1
                && source.action == 3
        })
        .ok_or_else(|| format!("stone callback lost source slot {source_slot}"))?;
    let ground_height = terrain.ground_height(source.position);
    campaign_shared_families::step_stone_action3(source, ground_height)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn authored_class14(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    source_slot: u16,
) -> bool {
    let player = scroll_player(arena, core);
    crate::world::items::visit_authored(arena, terrain, spells, source_slot, player)
}

pub(super) fn scroll_player(arena: &SourceArena, core: &CanonicalRuntimeState) -> crate::world::items::ScrollPlayer {
    let state = core.state;
    crate::world::items::ScrollPlayer {
        slot: core.runtime.local_player_slot,
        source_slot: state.entity_index,
        position: state.position,
        life: arena
            .entities
            .iter()
            .find(|entity| entity.index == state.entity_index)
            .map_or(0, |entity| entity.life),
    }
}
