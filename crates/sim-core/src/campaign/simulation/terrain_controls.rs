use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    Mc2Simulation, SourceAudioCallTag, mark_source_audio_call, terrain_strip,
};
use crate::{FlightEvent, Position};

impl Mc2Simulation {
    /// Dispatch one reset-imported class-11 switch at its numeric source
    /// slot. This replaces the old pre-dispatch side wrapper: source player
    /// membership is rebuilt before the scan, the live selector is read at
    /// visit time, and the scheduler owns the common phase epilogue.

    pub(super) fn step_imported_terrain_strip(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let selector = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|source| source.active && source.index == source_slot)
            .map(|source| (source.class, source.model, source.action))
            .ok_or_else(|| format!("terrain-strip callback lost source slot {source_slot}"))?;
        match selector {
            (14, 1, 6) => self.step_imported_terrain_strip_controller(source_slot),
            (14, 2, 7) => {
                let definition = &self.session.definition;
                let properties = definition
                    .mechanic_entity_for_initial_source_slot(source_slot)
                    .and_then(|id| definition.semantic_level()?.entity(id)?.cave_corridor());
                let visit = {
                    let live = &mut self.session.state.live;
                    if live.arena.objects.slot_generation(source_slot) == 0
                        && let Some(properties) = properties
                    {
                        terrain_strip::cave_corridors::bind_properties(
                            &mut live.arena.entities[usize::from(source_slot)],
                            properties,
                        );
                    }
                    terrain_strip::cave_corridors::visit(
                        &mut live.arena,
                        &mut live.terrain,
                        source_slot,
                    )
                };
                for effect in visit.effects(source_slot) {
                    self.push_flight_effect(effect);
                }
                Ok(())
            }
            (10, 63, 68) => self.step_imported_terrain_strip_trigger(source_slot, 2),
            (10, 64, 69) => self.step_imported_terrain_strip_trigger(source_slot, 1),
            _ => Err(format!(
                "terrain-strip handler rejects source selector {}/{}/{} at slot {source_slot}",
                selector.0, selector.1, selector.2
            )),
        }
    }

    pub(super) fn step_imported_terrain_strip_controller(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        let source = &mut live.arena.entities[usize::from(source_slot)];
        let life_before = source.life;
        let visit = terrain_strip::visit_source(source, &mut live.terrain);
        match visit.audio {
            Some(terrain_strip::TerrainStripAudioOutcome::Prepare47) => {
                mark_source_audio_call(if life_before == 1 {
                    SourceAudioCallTag::TerrainStripOpening
                } else {
                    SourceAudioCallTag::TerrainStripClosing
                });
                self.push_flight_effect(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::TerrainStrip,
                    entity_index: source_slot,
                    player_index: -1,
                    sound_id: 47,
                });
            }
            Some(terrain_strip::TerrainStripAudioOutcome::EndLoop47) => {
                self.push_flight_effect(FlightEvent::EndLoop {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::TerrainStrip,
                    entity_index: source_slot,
                    player_index: -1,
                    sound_id: 47,
                });
            }
            None => {}
        }
        Ok(())
    }

    pub(super) fn step_imported_terrain_strip_trigger(
        &mut self,
        source_slot: u16,
        target_life: i32,
    ) -> std::result::Result<(), String> {
        let trigger_position =
            self.session.state.live.arena.entities[usize::from(source_slot)].position;
        self.set_terrain_strip_controller_life_at(trigger_position, target_life);
        self.session.state.live.arena.entities[usize::from(source_slot)].disable_drawing();
        Ok(())
    }

    pub(super) fn step_dynamic_terrain_strip_close_trigger(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let trigger_position = self
            .session
            .state
            .live
            .arena
            .objects
            .terrain_strip_close_triggers()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .map(|source| source.position)
            .ok_or_else(|| {
                format!("terrain-strip close callback lost dynamic source slot {source_slot}")
            })?;
        self.set_terrain_strip_controller_life_at(trigger_position, 2);
        if !self
            .session
            .state
            .live
            .arena
            .objects
            .complete_terrain_strip_close_trigger(source_slot)
        {
            return Err(format!(
                "terrain-strip close callback could not retain source slot {source_slot}"
            ));
        }
        Ok(())
    }

    pub(super) fn set_terrain_strip_controller_life_at(
        &mut self,
        trigger_position: Position,
        target_life: i32,
    ) {
        let live = &mut self.session.state.live;
        set_terrain_strip_controller_life_at(&mut live.arena, trigger_position, target_life)
    }
}

fn set_terrain_strip_controller_life_at(
    arena: &mut SourceArena,
    trigger_position: Position,
    target_life: i32,
) {
    let tile_x = trigger_position.x.wrapping_sub(128).to_be_bytes()[0];
    let tile_y = trigger_position.y.wrapping_sub(128).to_be_bytes()[0];
    let chain = arena.objects.map_chains().entity_chain(tile_x, tile_y);
    let target = chain.into_iter().find(|candidate| {
        arena.entities[usize::from(*candidate)].active
            && arena.entities[usize::from(*candidate)].class == 14
            && matches!(arena.entities[usize::from(*candidate)].model, 1 | 2)
    });
    if let Some(target) = target {
        arena.entities[usize::from(target)].set_life(target_life);
    }
}
