use crate::campaign::dispatch::ExistingHandler;
use crate::level_definition::SceneryKind;
use crate::native_world::{
    ArenaCursorRow, ArenaObjectKind, Mc2Simulation, creatures,
};

use super::{
    ResolvedSourcePlan, ResolvedSourceVisit, SourceRoute, creature_dispatch, dynamic_phase,
    spell_dispatch, world_dispatch,
};

impl Mc2Simulation {
    pub(super) fn resolve_source_plan(
        &self,
        source_slot: u16,
        player_entity_index: u16,
    ) -> Option<ResolvedSourcePlan> {
        let player_entity_index = if self.lockstep_tick.is_some()
            && self.human_slot_for_entity(source_slot).is_some()
        {
            source_slot
        } else {
            player_entity_index
        };
        self.source_visit_lookup().resolve(source_slot, player_entity_index)
    }

    /// Read byte 0x3E from a retained tombstone after a callback disables its
    /// row. `UpdateEntities_57730` advances that same numeric row before the
    /// following pass reclaims it, so active-only selector resolution is too
    /// narrow for epilogue verification.
    pub(super) fn retained_source_phase(
        &self,
        source_slot: u16,
        route: SourceRoute,
    ) -> Option<u8> {
        self.source_visit_lookup()
            .retained_phase(source_slot, route)
    }

    pub(super) fn advance_outer_owned_phase(
        &mut self,
        source_slot: u16,
        route: SourceRoute,
    ) -> std::result::Result<(), String> {
        let is_rival_holder = self.is_rival_holder(source_slot);
        let live = &mut self.session.state.live;
        let phase = match route {
            SourceRoute::SpeedPickup | SourceRoute::ImportedSpellSource => live
                .shared_spells
                .pickup_mut(source_slot)
                .map(|row| &mut row.phase),
            SourceRoute::Nyphur
            | SourceRoute::Player
            | SourceRoute::ExitSwitch => live
                .arena
                .entities
                .iter_mut()
                .find(|row| row.index == source_slot)
                .map(|row| &mut row.phase),
            SourceRoute::House => {
                return live
                    .ordinary
                    .advance_house_source_phase(source_slot)
                    .map(|_| ())
                    .ok_or_else(|| {
                        format!(
                            "scheduler cannot resolve House source slot {source_slot} for its common phase epilogue"
                        )
                    });
            }
            SourceRoute::Dolmen => live
                .ordinary
                .dolmens
                .iter_mut()
                .find(|row| row.entity.index == source_slot)
                .map(|row| &mut row.entity.phase),
            SourceRoute::CastleRoot => live
                .arena
                .objects
                .castle_entry_mut(source_slot)
                .map(|row| &mut row.phase),
            SourceRoute::PossessionHolder | SourceRoute::FireballHolder => {
                if is_rival_holder
                {
                    live.arena
                        .entities
                        .iter_mut()
                        .find(|row| row.index == source_slot)
                        .map(|row| &mut row.phase)
                } else {
                    live.shared_spells
                        .pickup_mut(source_slot)
                        .map(|row| &mut row.phase)
                }
            }
            SourceRoute::CastleHolder => live
                .shared_spells
                .pickup_mut(source_slot)
                .map(|row| &mut row.phase),
            SourceRoute::Dynamic(row) => {
                let economy = &mut live.arena.objects;
                match dynamic_phase::retained_mut(economy, source_slot, row.kind) {
                    dynamic_phase::PhaseMut::Row(phase) => phase,
                    dynamic_phase::PhaseMut::Sidecar => {
                        return economy.advance_source_phase_sidecar(source_slot)
                            .map(|_| ())
                            .ok_or_else(|| format!(
                                "scheduler cannot resolve the source byte-0x3E sidecar for {:?} at source slot {source_slot}",
                                row.kind
                            ));
                    }
                }
            }
            SourceRoute::Imported => live
                .arena
                .entities
                .get_mut(usize::from(source_slot))
                // An enabled callback can immediately reclaim its own row.
                // UpdateEntities still advances that fixed address's phase.
                .filter(|row| row.index == source_slot)
                .map(|row| &mut row.phase),
            _ => None,
        }
        .ok_or_else(|| {
            format!(
                "scheduler cannot resolve the current phase carrier for {route:?} at source slot {source_slot}"
            )
        })?;
        *phase = phase.wrapping_add(1);
        let advanced = *phase;
        // Shared effect adapters publish their final hidden packet before
        // the common epilogue. Keep that retained packet's last phase byte
        // current while its typed carrier still owns the address.
        if matches!(route, SourceRoute::Dynamic(row) if matches!(row.kind,
            ArenaObjectKind::DeathBurst | ArenaObjectKind::AuthoredModel1
            | ArenaObjectKind::AuthoredModel5WaterSplash | ArenaObjectKind::AuthoredModel6
            | ArenaObjectKind::AuthoredModel13 | ArenaObjectKind::Model13SpawnedChild
            | ArenaObjectKind::Model59SmokeChild | ArenaObjectKind::AuthoredModel17
            | ArenaObjectKind::Model17SpawnedChild | ArenaObjectKind::AuthoredModel59))
            && let Some(row) = live.arena.entities.get_mut(usize::from(source_slot))
            && row.class == 0
            && row.drawing_disabled()
        {
            row.set_phase(advanced);
        }
        match route {
            SourceRoute::Dynamic(row) if row.kind == ArenaObjectKind::AuthoredModel59 => {
                if let Some(source) = live
                    .arena
                    .objects
                    .authored_model59
                    .iter_mut()
                    .find(|source| source.source_entity_index == source_slot)
                {
                    source.source_byte_3e = advanced;
                }
            }
            SourceRoute::SpeedPickup | SourceRoute::ImportedSpellSource => {
                if let Some(row) = live.shared_spells.pickup_mut(source_slot) {
                    row.record[66] = advanced;
                }
            }
            SourceRoute::Nyphur
            | SourceRoute::Player
            | SourceRoute::ExitSwitch
            | SourceRoute::Imported => {
                if let Some(row) = live
                    .arena
                    .entities
                    .iter_mut()
                    .find(|row| row.index == source_slot)
                {
                    row.record[66] = advanced;
                }
            }
            SourceRoute::Dolmen => {
                if let Some(row) = live
                    .ordinary
                    .dolmens
                    .iter_mut()
                    .find(|row| row.entity.index == source_slot)
                {
                    row.entity.record[66] = advanced;
                }
                if let Some(current) = live
                    .arena
                    .entities
                    .get_mut(usize::from(source_slot))
                    .filter(|row| row.active && (row.class, row.model, row.action) == (2, 2, 6))
                {
                    current.set_phase(advanced);
                }
            }
            SourceRoute::PossessionHolder | SourceRoute::FireballHolder => {
                if is_rival_holder {
                    if let Some(row) = live
                        .arena
                        .entities
                        .iter_mut()
                        .find(|row| row.index == source_slot)
                    {
                        row.record[66] = advanced;
                    }
                } else if let Some(row) = live.shared_spells.pickup_mut(source_slot) {
                    row.record[66] = advanced;
                }
            }
            SourceRoute::CastleHolder => {
                if let Some(row) = live.shared_spells.pickup_mut(source_slot) {
                    row.record[66] = advanced;
                }
            }
            _ => {}
        }
        if route == SourceRoute::Imported
            && let Some(entity) = live
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|entity| entity.index == source_slot)
            && let Some(root) = live
                .imported_switch_roots
                .iter_mut()
                .find(|root| root.source_slot == source_slot)
        {
            // Keep the legacy inspection view isomorphic with the one raw
            // source-row authority after the scheduler-owned epilogue.
            root.phase = advanced;
            root.model = entity.model;
            root.target_group = entity.source_id;
            // The imported raw row reuses word 0x10 as its live rebroadcast
            // cooldown. The package-authored overlap extent remains immutable
            // in the typed root and must not be overwritten by that counter.
            root.position = entity.position;
            root.drawing_enabled = !entity.drawing_disabled();
            root.active = entity.active;
        }
        if route == SourceRoute::Imported
            && live
                .level2_group10_switch25
                .is_some_and(|switch| switch.source_slot == source_slot)
            && let Some((position, drawing_disabled)) = live
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|entity| entity.index == source_slot)
                .map(|entity| (entity.position, entity.drawing_disabled()))
        {
            // Slot 25 is an imported source row. Keep the retained test/UI
            // projection output-only until it can be removed completely.
            // A consumed switch has no live callback projection even though
            // its hidden raw row remains reserved until the next prepass.
            if drawing_disabled {
                live.level2_group10_switch25 = None;
            } else if let Some(switch) = live.level2_group10_switch25.as_mut() {
                switch.phase = advanced;
                switch.position = position;
            }
        }
        // Rival Fireball/Possession handlers mutate the raw row directly.
        // Castle uses the shared holder, so its timer and advanced phase
        // must reach the raw authority before the next wizard's SetSpell.
        let sync_imported_holder = matches!(
            route,
            SourceRoute::PossessionHolder
                | SourceRoute::CastleHolder
                | SourceRoute::FireballHolder
                | SourceRoute::ImportedSpellSource
        ) && (!is_rival_holder || route == SourceRoute::CastleHolder)
            && live
                .arena
                .entities
                .get(usize::from(source_slot))
                .is_some_and(|row| row.index == source_slot && row.class == 15);
        if sync_imported_holder {
            self.commit_imported_spell_source_projection(source_slot)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub(super) fn validate_semantic_source_visit(
        &self,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
    ) -> std::result::Result<(), String> {
        self.semantic_source()
            .validate_semantic_source_visit(source_slot, visit)
    }
}
