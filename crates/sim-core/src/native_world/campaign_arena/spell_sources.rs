//! Spell and field source construction.
use crate::native_world::*;

impl WorldObjectState {
    /// Allocate the source class-10/model-54 temporary field from an authored
    /// feature. `sub_4A310` binds `dword_0x10` to `(stageTag << 8)^2` and
    /// `maxLife` to `max(8 * stageTag + 16, 128)` before `sub_38D80` runs.
    /// Action 76 is the pinned duplicate dispatch row and is accepted without
    /// changing the source constructor payload.
    pub fn allocate_mana_attraction_field(
        &mut self,
        authored_index: u16,
        position: Position,
        stage_tag: i16,
        action: u8,
    ) -> Option<u16> {
        debug_assert_eq!((MANA_ATTRACTION_CLASS, MANA_ATTRACTION_MODEL), (10, 54));
        if !matches!(
            action,
            MANA_ATTRACTION_ACTION | MANA_ATTRACTION_ALIAS_ACTION
        ) || stage_tag < 0
        {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let stage = u32::try_from(stage_tag).ok()?;
        let radius = stage.checked_mul(256)?;
        let max_life = i16::try_from((8 * stage + 16).max(128)).ok()?;
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        self.mana_attraction_fields.push(ManaAttractionField {
            source_entity_index,
            entity_rng,
            authored_index,
            position,
            radius_squared: radius.saturating_mul(radius),
            max_life,
            life: max_life,
            action,
            active: true,
        });
        self.source_phase_sidecars
            .insert(source_entity_index, source_entity_index as u8);
        self.source_rng.insert(source_entity_index, entity_rng);
        Some(source_entity_index)
    }

    /// Allocate an authored class-15 source row through the shared
    /// `NewEvent_4A050` arena.  The caller supplies the already decoded
    /// `sub_4A310` family/action and terrain-centred position.
    pub fn allocate_spell_pickup(
        &mut self,
        authored_index: u16,
        family: u8,
        action: u8,
        position: Position,
    ) -> Option<SpellPickupSource> {
        if physical_spell_action(family, PhysicalSpellActionRole::OrdinaryPickup) != Some(action) {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        #[cfg(test)]
        let birth_global_rng = self.global_rng;
        let entity_rng = self.new_event_rng(source_entity_index);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = SpellPickupSource {
            source_entity_index,
            entity_rng,
            authored_index,
            family,
            action,
            phase: source_entity_index as u8,
            position,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.spell_pickups.push(source);
        #[cfg(test)]
        PICKUP_BIRTH_RNG.with(|trace| {
            if let Some(rows) = trace.borrow_mut().as_mut() {
                rows.push((authored_index, source_entity_index, birth_global_rng));
            }
        });
        Some(source)
    }

    /// Allocate `NewAdd0A02_4E430` and apply `GetScroll_69DB0`'s immediate
    /// life/owner writes. The constructor does not insert this effect into the
    /// renderable map chain.
    pub(in crate::native_world) fn allocate_speed_trail(
        &mut self,
        position: Position,
        source_id: u16,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_speed_trail_at(source_entity_index, position, source_id);
        Some(source_entity_index)
    }

    /// Complete the same source constructor after SourceArena has performed
    /// NewEvent and published any replacement's map unlink.
    pub(crate) fn initialize_speed_trail_at(
        &mut self,
        source_entity_index: u16,
        position: Position,
        source_id: u16,
    ) {
        let entity_rng = self.new_event_rng(source_entity_index);
        self.speed_trails.push(SpeedTrailEffect {
            source_entity_index,
            entity_rng,
            source_id,
            class: 10,
            model: 2,
            action: 2,
            position,
            phase: source_entity_index as u8,
            max_life: 8,
            life: 32,
            control_flags: 0x0002_0001,
            active: true,
        });
        self.source_rng.insert(source_entity_index, entity_rng);
    }

    /// Dispatch `CastSpeedSpell_31100`. The disabled row remains reserved for
    /// the rest of this pass and is reclaimed by the next source boundary.
    pub(in crate::native_world) fn step_speed_trail(&mut self, source_entity_index: u16) -> bool {
        let Some(trail) = self
            .speed_trails
            .iter_mut()
            .find(|trail| trail.active && trail.source_entity_index == source_entity_index)
        else {
            return false;
        };
        step_speed_trail_effect(trail);
        trail.phase = trail.phase.wrapping_add(1);
        trail.active
    }

    /// Complete remc2 `sub_4F900` after the shared arena has allocated its
    /// slot, including replacement of a raw or typed live row.
    pub(crate) fn initialize_terrain_strip_close_trigger(
        &mut self,
        source_entity_index: u16,
        authored_index: u16,
        position: Position,
    ) -> Option<terrain_strip::TerrainStripCloseTrigger> {
        let entity_rng = self.new_event_rng(source_entity_index);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = terrain_strip::TerrainStripCloseTrigger {
            source_entity_index,
            entity_rng,
            authored_index,
            class: 10,
            model: 63,
            action: 68,
            max_life: 1,
            life: 1,
            control_flags: 5,
            source_byte_3e: source_entity_index as u8,
            position,
            drawing_enabled: true,
            active: true,
        };
        self.source_owner.insert(source_entity_index, 0);
        self.source_rng.insert(source_entity_index, entity_rng);
        self.terrain_strip_close_triggers.push(source);
        Some(source)
    }

    /// Retain the command as a drawing-disabled tombstone until the next
    /// source-boundary reclaim, matching `sub_34390` plus the common epilogue.
    pub(crate) fn complete_terrain_strip_close_trigger(
        &mut self,
        source_entity_index: u16,
    ) -> bool {
        let Some(source) = self
            .terrain_strip_close_triggers
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_entity_index)
        else {
            return false;
        };
        source.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        source.drawing_enabled = false;
        source.active = false;
        true
    }

    /// Allocate the class-15 holder made by `AddSpellXX_XX_51120` during the
    /// isolated `sub_5CF40` pass. These rows use the source action `3*family`
    /// rather than the ordinary pickup action and have no authored pickup id.
    pub(in crate::native_world) fn allocate_starting_spell_holder(
        &mut self,
        family: u8,
        position: Position,
    ) -> Option<StartingSpellHolderSource> {
        if spell_tier_profile(family, 0).is_none() || self.free_slot_count() == 0 {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        self.initialize_starting_spell_holder_at(source_entity_index, family, position)
    }

    /// Initialize the canonical holder after the caller's source allocation.
    pub(in crate::native_world) fn initialize_starting_spell_holder_at(
        &mut self,
        source_entity_index: u16,
        family: u8,
        position: Position,
    ) -> Option<StartingSpellHolderSource> {
        let entity_rng = self.new_event_rng(source_entity_index);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = StartingSpellHolderSource {
            source_entity_index,
            entity_rng,
            family,
            action: family.saturating_mul(3),
            phase: source_entity_index as u8,
            position,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        Some(source)
    }
}
