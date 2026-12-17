//! Creature source construction.
use crate::native_world::*;

impl WorldObjectState {
    /// Allocate an authored Day Bee from the class-5/model-2 constructor
    /// `sub_4B590`.  The caller has already proved the authored kind/subtype
    /// and producer group; this method owns the real source arena slot, RNG,
    /// map link, and constructor defaults.
    pub(in crate::native_world) fn allocate_authored_bee(
        &mut self,
        authored_index: u16,
        position: Position,
        stage_route: Option<BeeStageRoute>,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<BeeCreatureRuntime> {
        let (action, stage_var1, stage_var2, stage_target) =
            stage_route.map_or((17, 0, 0, None), |route| {
                (
                    8 * 2 + 7,
                    route.stage_var1,
                    route.stage_var2,
                    Some(route.stage_target),
                )
            });
        let mut position = position;
        position.z = terrain.ground_height(position);
        self.allocate_bee_creature(
            BeeCreatureOrigin::AuthoredRecord { authored_index },
            position,
            0,
            0,
            action,
            stage_var1,
            stage_var2,
            stage_target,
            max_life,
            terrain,
        )
    }

    /// Allocate the Day Bee body created by one successful Morph pulse.
    /// Unlike an authored group row, `sub_6A030` spawns at the caster's exact
    /// 3-D position and installs the caster relationship after `sub_4B590`.
    pub(in crate::native_world) fn allocate_morph_bee(
        &mut self,
        holder_slot: u16,
        parent_entity_index: u16,
        parent_entity_id: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<BeeCreatureRuntime> {
        self.allocate_bee_creature(
            BeeCreatureOrigin::MorphSpell { holder_slot },
            position,
            parent_entity_index,
            parent_entity_id,
            23,
            0,
            12,
            None,
            i32::from(crate::level_definition::BEE_CLASS_PROPERTIES.max_life),
            terrain,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn allocate_bee_creature(
        &mut self,
        origin: BeeCreatureOrigin,
        position: Position,
        parent_entity_index: u16,
        parent_entity_id: u16,
        action: u8,
        stage_var1: u8,
        stage_var2: u8,
        stage_target: Option<Position>,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<BeeCreatureRuntime> {
        if terrain.map_type != MapType::Day || max_life <= 0 {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        self.initialize_bee_creature_at_slot(
            source_entity_index,
            origin,
            position,
            parent_entity_index,
            parent_entity_id,
            action,
            stage_var1,
            stage_var2,
            stage_target,
            max_life,
            terrain,
        )
    }

    /// Initialize an already allocated shared SourceArena slot. The source
    /// allocator, rather than this packet initializer, chooses replacements.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn initialize_bee_creature_at_slot(
        &mut self,
        source_entity_index: u16,
        origin: BeeCreatureOrigin,
        position: Position,
        parent_entity_index: u16,
        parent_entity_id: u16,
        action: u8,
        stage_var1: u8,
        stage_var2: u8,
        stage_target: Option<Position>,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<BeeCreatureRuntime> {
        let initial_rng = self.new_event_rng(source_entity_index);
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
        let mut source = creatures::bee::construct(
            source_entity_index,
            initial_rng,
            self.bee_model2_constructor_phase,
            origin,
            position,
            max_life,
            terrain.map_type,
        )?;
        self.bee_model2_constructor_phase = self.bee_model2_constructor_phase.wrapping_add(1);
        source.entity_id = if parent_entity_id == 0 {
            source_entity_index
        } else {
            parent_entity_id
        };
        source.parent_entity_index = parent_entity_index;
        source.control_flags |= u32::from(parent_entity_index != 0);
        source.action = action;
        source.stage_var1 = stage_var1;
        source.stage_var2 = stage_var2;
        source.stage_target = stage_target;
        self.source_rng
            .insert(source_entity_index, source.entity_rng);
        self.bee_creatures.push(source);
        Some(source)
    }

    /// Bind the source `word_0x96` target mailbox for the bounded Bee action
    /// tests and the future objective/AI owner.  The target is intentionally
    /// explicit; no player or objective is inferred here.
    pub fn set_authored_bee_target(&mut self, source_slot: u16, target: Option<u16>) -> bool {
        let Some(source) = self
            .bee_creatures
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        source.target_entity_index = target;
        true
    }

    /// Apply Morph holder expiry to its related Bee. The disabled row stays
    /// allocated until the following source-boundary reclaim.
    pub(in crate::native_world) fn disable_morph_bee(&mut self, source_slot: u16) -> bool {
        let Some(source) = self.bee_creatures.iter_mut().find(|source| {
            source.active
                && source.source_entity_index == source_slot
                && matches!(source.origin, BeeCreatureOrigin::MorphSpell { .. })
        }) else {
            return false;
        };
        source.drawing_enabled = false;
        self.deferred_bee_reclaims.insert(source_slot);
        true
    }

    #[cfg(test)]
    pub(in crate::native_world) fn replace_authored_bee_for_test(&mut self, updated: BeeCreatureRuntime) -> bool {
        let Some(source) = self
            .bee_creatures
            .iter_mut()
            .find(|source| source.source_entity_index == updated.source_entity_index)
        else {
            return false;
        };
        *source = updated;
        true
    }
}
