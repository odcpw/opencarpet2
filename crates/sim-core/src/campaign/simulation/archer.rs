use super::{award_source_spell_experience, creature_dispatch};
use crate::native_world::{ArenaObjectKind, Mc2Simulation};

impl Mc2Simulation {
    pub(super) fn visit_archer(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: ArenaObjectKind,
        frozen_models: &[Vec<u16>; 29],
        frozen_players: &[u16],
    ) -> std::result::Result<(), String> {
        crate::native_world::creatures::archer::mc2::validate_dynamic_carrier(source_slot, kind)?;
        if self.step_archer_source(source_slot, frozen_models, frozen_players)? {
            self.append_new_economy_events(pass, source_slot);
            self.push_dispatch_effect(crate::native_world::Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind,
            });
        }
        Ok(())
    }

    pub(super) fn step_archer_source(
        &mut self,
        source_slot: u16,
        frozen_models: &[Vec<u16>; 29],
        frozen_players: &[u16],
    ) -> std::result::Result<bool, String> {
        let live = &mut self.session.state.live;
        let step = creature_dispatch::ArcherVisit {
            arena: &mut live.arena,
            terrain: &mut live.terrain,
            runtime: &mut live.core.runtime,
            player: &mut live.core.state,
            rivals: &mut live.rival_wizards,
            particles: &self.session.definition.presentation.particles,
        }
        .step(source_slot, frozen_models, frozen_players)?;
        // The Archer's already-tracked class-10 row is a fixed source
        // address, including the hidden remainder of a demolition pass.
        // Commit its raw count write to the House owner before that owner
        // publishes the row again on a later callback.
        if step.effects.target_dword_0x10_incremented
            && let Some(target) = step.target
            && (target.class, target.model) == (10, 45)
            && let Some(house) = live
                .ordinary
                .houses
                .commit_resident_count(target.entity_index, target.dword_0x10)
        {
            house.publish_source(&mut live.arena.entities[usize::from(target.entity_index)]);
        }
        if let Some((owner, family)) = step.effects.experience_award {
            award_source_spell_experience(live, owner, family, 1);
        }
        Ok(step.map_synced)
    }
}
