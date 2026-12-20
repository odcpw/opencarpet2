//! Retained source carrier views.
use crate::native_world::*;

impl WorldObjectState {
    #[must_use]
    pub fn spheres(&self) -> &[ManaSphere] {
        &self.spheres
    }

    pub(crate) fn spheres_mut(&mut self) -> &mut [ManaSphere] {
        &mut self.spheres
    }

    /// A fixed-address source write targets the current typed occupant, not
    /// the raw row which preceded a successful NewEvent replacement.
    pub(crate) fn set_mana_sphere_action(&mut self, slot: u16, action: u8) -> bool {
        let Some(sphere) = self
            .spheres
            .iter_mut()
            .find(|sphere| sphere.active && sphere.source_entity_index == slot)
        else {
            return false;
        };
        sphere.action = action;
        true
    }

    #[must_use]
    pub fn death_bursts(&self) -> &[DeathBurstRow] {
        &self.death_bursts
    }

    #[must_use]
    pub fn player_death_markers(&self) -> &[PlayerDeathMarkerRow] {
        &self.player_death_markers
    }

    #[must_use]
    pub fn spell_replacements(&self) -> &[SpellReplacement] {
        &self.spell_replacements
    }

    #[must_use]
    pub fn spell_pickups(&self) -> &[SpellPickupSource] {
        &self.spell_pickups
    }

    #[must_use]
    pub fn speed_trails(&self) -> &[SpeedTrailEffect] {
        &self.speed_trails
    }

    #[must_use]
    pub(crate) fn terrain_strip_close_triggers(
        &self,
    ) -> &[terrain_strip::TerrainStripCloseTrigger] {
        &self.terrain_strip_close_triggers
    }

    #[must_use]
    pub fn authored_model45(&self) -> &[AuthoredModel45Source] {
        &self.authored_model45
    }

    #[must_use]
    pub fn authored_model1(&self) -> &[AuthoredModel1Source] {
        &self.authored_model1
    }

    #[must_use]
    pub fn authored_model13(&self) -> &[AuthoredModel13Source] {
        &self.authored_model13
    }

    #[must_use]
    pub fn bee_creatures(&self) -> &[BeeCreatureRuntime] {
        &self.bee_creatures
    }

    /// Stage the terminal hide of already-proven authored Bee roots for a
    /// downstream objective/gate test. Bee combat and death outputs are not
    /// claimed here; the next production source boundary still owns unlink,
    /// slot release, the frozen model-2 census, and objective service.
    #[cfg(test)]
    pub(in crate::native_world) fn stage_authored_bee_terminal_hide_for_test(
        &mut self,
        authored_indices: &[u16],
    ) -> usize {
        let mut hidden = 0;
        for source in &mut self.bee_creatures {
            if source.active
                && source
                    .authored_index()
                    .is_some_and(|index| authored_indices.contains(&index))
            {
                source.action = 21;
                source.drawing_enabled = false;
                source.active = false;
                source.life = -1;
                source.target_entity_index = None;
                self.deferred_bee_reclaims
                    .insert(source.source_entity_index);
                hidden += 1;
            }
        }
        hidden
    }

    #[must_use]
    pub fn authored_switch_producers(&self) -> &[AuthoredSwitchProducer] {
        &self.authored_switch_producers
    }

    #[must_use]
    pub fn authored_trees(&self) -> &[AuthoredTreeSource] {
        &self.authored_trees
    }

    pub(crate) fn authored_tree_mut(&mut self, slot: u16) -> Option<&mut AuthoredTreeSource> {
        if !self
            .live_arena_cursor_row(slot)
            .is_some_and(|row| row.kind == ArenaObjectKind::AuthoredTree)
        {
            return None;
        }
        self.authored_trees
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
    }

    pub(crate) fn authored_model5_water_splash_mut(
        &mut self,
        slot: u16,
    ) -> Option<&mut AuthoredModel5WaterSplashSource> {
        if !self
            .live_arena_cursor_row(slot)
            .is_some_and(|row| row.kind == ArenaObjectKind::AuthoredModel5WaterSplash)
        {
            return None;
        }
        self.authored_model5_water_splashes
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
    }

    pub(crate) fn authored_model6_mut(
        &mut self,
        slot: u16,
    ) -> Option<&mut AuthoredModel6Source> {
        if !self
            .live_arena_cursor_row(slot)
            .is_some_and(|row| row.kind == ArenaObjectKind::AuthoredModel6)
        {
            return None;
        }
        self.authored_model6
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
    }

    pub(crate) fn set_source_rng(&mut self, slot: u16, rng: u16) {
        self.source_rng.insert(slot, rng);
    }

    /// Apply terrain burial only to the current typed occupant of this slot.
    pub(crate) fn hide_tree_for_terrain(&mut self, slot: u16, owner: u16) -> bool {
        if !self
            .live_arena_cursor_row(slot)
            .is_some_and(|row| row.kind == ArenaObjectKind::AuthoredTree)
        {
            return false;
        }
        let Some(tree) = self
            .authored_trees
            .iter_mut()
            .find(|tree| tree.active && tree.source_entity_index == slot)
        else {
            return false;
        };
        crate::world::scenery::trees::hide_tree(tree, owner);
        true
    }

    #[must_use]
    pub fn authored_model32(&self) -> &[AuthoredModel32Source] {
        &self.authored_model32
    }

    #[must_use]
    pub fn authored_model59(&self) -> &[AuthoredModel59Source] {
        &self.authored_model59
    }

    #[must_use]
    pub fn model59_smoke_children(&self) -> &[Model59SmokeChild] {
        &self.model59_smoke_children
    }

    #[must_use]
    pub fn authored_model53(&self) -> &[AuthoredModel53Source] {
        &self.authored_model53
    }

    #[must_use]
    pub fn authored_model5_water_splashes(&self) -> &[AuthoredModel5WaterSplashSource] {
        &self.authored_model5_water_splashes
    }

    #[must_use]
    pub fn model13_spawned_children(&self) -> &[Model13SpawnedChild] {
        &self.model13_spawned_children
    }

    #[must_use]
    pub fn authored_model6(&self) -> &[AuthoredModel6Source] {
        &self.authored_model6
    }

    #[must_use]
    pub fn model6_spawned_children(&self) -> &[Model6SpawnedChild] {
        &self.model6_spawned_children
    }

    #[must_use]
    pub fn authored_model17(&self) -> &[AuthoredModel17Source] {
        &self.authored_model17
    }

    #[must_use]
    pub fn model17_spawned_children(&self) -> &[Model17SpawnedChild] {
        &self.model17_spawned_children
    }

    #[must_use]
    pub fn authored_model22(&self) -> &[AuthoredModel22Source] {
        &self.fields.authored_model22
    }

    #[must_use]
    pub fn model22_spawned_children(&self) -> &[Model22SpawnedChild] {
        &self.fields.model22_spawned_children
    }

    #[must_use]
    pub fn authored_model76(&self) -> &[AuthoredModel76Source] {
        &self.authored_model76
    }

    #[must_use]
    pub fn model76_children(&self) -> &[Model76Child] {
        &self.model76_children
    }

    pub(crate) fn effect_sphere_roots_mut(&mut self) -> &mut [AuthoredModel76Source] {
        &mut self.authored_model76
    }

    pub(crate) fn effect_sphere_children_mut(&mut self) -> &mut [Model76Child] {
        &mut self.model76_children
    }

    /// Bind the exact `array_0x52_82` collision selectors copied by the
    /// source `SetEntityIndexAndRot_49CD0` constructor. The orbit words are
    /// intentionally not overwritten: they are a separate callback state.
    pub fn bind_model76_collision_axes(
        &mut self,
        parent_entity_index: u16,
        collision_yaw: i16,
        collision_pitch: i16,
        collision_roll: i16,
        collision_fov: i16,
    ) -> bool {
        let mut bound = false;
        for child in self
            .model76_children
            .iter_mut()
            .filter(|child| child.parent_entity_index == parent_entity_index)
        {
            child.collision_yaw = collision_yaw;
            child.collision_pitch = collision_pitch;
            child.collision_roll = collision_roll;
            child.collision_fov = collision_fov;
            child.shift_rot_x = collision_pitch;
            child.shift_rot_y = collision_fov;
            bound = true;
        }
        bound
    }

    #[must_use]
    pub fn model76_tail_spawns(&self) -> &[Model76TailSpawn] {
        &self.model76_tail_spawns
    }

    #[must_use]
    pub fn authored_class14(&self) -> &[AuthoredItemSource] {
        &self.authored_class14
    }

    pub(crate) fn authored_class14_mut(
        &mut self,
        slot: u16,
    ) -> Option<&mut AuthoredItemSource> {
        self.authored_class14
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
    }

    #[must_use]
    pub fn authored_class5(&self) -> &[ImportedCreature] {
        &self.authored_class5
    }

    /// Stage an already-proven class-5 root as hidden for a downstream
    /// scheduler test. This is test-only prerequisite injection: the next
    /// production prepass still owns unlinking, slot release, and rebuilt
    /// family membership.
    #[cfg(test)]
    pub(in crate::native_world) fn hide_authored_class5_rows_for_test(&mut self, authored_indices: &[u16]) -> usize {
        let mut hidden = 0;
        for source in &mut self.authored_class5 {
            if source.active
                && source.drawing_enabled
                && authored_indices.contains(&source.authored_index)
            {
                source.drawing_enabled = false;
                hidden += 1;
            }
        }
        hidden
    }

    /// Stage the disappearance of one already-proven authored multipart
    /// family for a downstream countdown test. Combat is deliberately not
    /// claimed here; the next production source boundary still owns unlink,
    /// slot release, membership rebuild, and all subsequent callbacks.
    #[cfg(test)]
    pub(in crate::native_world) fn retire_authored_multipart_prerequisite_for_test(
        &mut self,
        authored_index: u16,
    ) -> bool {
        let Some(root) = self.authored_class5.iter_mut().find(|source| {
            source.active && source.authored_index == authored_index && source.model == 3
        }) else {
            return false;
        };
        let root_slot = root.source_entity_index;
        root.active = false;
        root.drawing_enabled = false;
        for child in &mut self.authored_class5_model3_children {
            if child.active && child.parent_entity_index == root_slot {
                child.active = false;
                child.drawing_enabled = false;
            }
        }
        true
    }

    /// Stage one source-authored Worm body mailbox for a focused scheduler
    /// lifecycle test. The ordinary action-232 callback still owns following,
    /// damage consumption, attacker propagation, and its common epilogue.
    #[cfg(test)]
    pub(in crate::native_world) fn stage_authored_worm_child_mailbox_for_test(
        &mut self,
        authored_index: u16,
        child_ordinal: u8,
        attacker_slot: u16,
        damage: i32,
    ) -> Option<(u16, u16)> {
        let root = self.authored_class5.iter_mut().find(|source| {
            source.active && source.authored_index == authored_index && source.model == 3
        })?;
        root.action = 25;
        root.pending_word_0x62 = 0;
        root.word_0x26 = 0;
        root.source_byte_3e = 1;
        root.phase = 1;
        let root_slot = root.source_entity_index;
        let mut child_slot = self
            .authored_class5_model3
            .iter()
            .find(|state| state.source_entity_index == root_slot)?
            .word_0x34;
        for _ in 0..child_ordinal {
            child_slot = self
                .authored_class5_model3_children
                .iter()
                .find(|child| child.active && child.source_entity_index == child_slot)?
                .word_0x34;
        }
        let child = self
            .authored_class5_model3_children
            .iter_mut()
            .find(|child| child.active && child.source_entity_index == child_slot)?;
        child.action = 232;
        child.pending_word_0x62 = attacker_slot;
        child.damage_dword_0x5e_94 = damage;
        child.word_0x26 = 0;
        Some((root_slot, child.source_entity_index))
    }

    /// Stage the already-constructed Worm root on its source action-26
    /// cadence beside a real live target. The production callback still owns
    /// guidance, allocation, feedback, sound, and the common epilogue.
    #[cfg(test)]
    pub(in crate::native_world) fn stage_authored_worm_attack_for_test(
        &mut self,
        authored_index: u16,
        target: EntitySnapshot,
    ) -> Option<u16> {
        if !target.active || target.life < 0 {
            return None;
        }
        let root = self.authored_class5.iter_mut().find(|source| {
            source.active && source.authored_index == authored_index && source.model == 3
        })?;
        root.action = 26;
        root.word_0x96_150 = target.index;
        root.word_0x26 = target.index;
        root.source_byte_3e = 0;
        root.phase = 0;
        root.position = target.position;
        root.position.x = root.position.x.wrapping_sub(0x0100);
        let root_slot = root.source_entity_index;
        let _ = self.map_chains.sync_entity(RenderableMapSeed {
            entity_index: root_slot,
            active: true,
            x: root.position.x,
            y: root.position.y,
        });
        Some(root_slot)
    }

    /// Remove every currently modeled `NewEvent` allocation candidate for a
    /// production failure-path test. The group callback still owns authored
    /// row consumption, producer hiding, and following-pass cleanup.
    #[cfg(test)]
    pub(crate) fn exhaust_new_event_capacity_for_test(&mut self) -> Option<u16> {
        let removed_free_slot = self.slots.free_slots.last().copied();
        self.slots.free_slots.clear();
        for child in &mut self.castle_children {
            child.control_flags &= !SOURCE_REPLACEABLE_FLAG;
        }
        for child in &mut self.castle_defenders {
            child.control_flags &= !SOURCE_REPLACEABLE_FLAG;
        }
        macro_rules! make_nonreplaceable {
            ($rows:expr) => {
                for row in &mut $rows {
                    row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
                }
            };
        }
        make_nonreplaceable!(self.spheres);
        make_nonreplaceable!(self.death_bursts);
        make_nonreplaceable!(self.authored_model1);
        make_nonreplaceable!(self.model59_smoke_children);
        make_nonreplaceable!(self.authored_model5_water_splashes);
        make_nonreplaceable!(self.authored_model13);
        make_nonreplaceable!(self.authored_model6);
        make_nonreplaceable!(self.model13_spawned_children);
        make_nonreplaceable!(self.model17_spawned_children);
        make_nonreplaceable!(self.model76_tail_spawns);
        removed_free_slot
    }

    #[cfg(test)]
    pub(in crate::native_world) fn restore_new_event_slot_for_test(&mut self, source_slot: u16) -> bool {
        if source_slot == 0
            || self
                .live_arena_cursor_rows()
                .iter()
                .any(|row| row.source_slot == source_slot)
        {
            return false;
        }
        if !self.slots.free_slots.contains(&source_slot) {
            self.slots.free_slots.push(source_slot);
        }
        true
    }

    #[must_use]
    pub fn authored_class5_runtime(&self) -> &[ImportedCreatureRuntime] {
        &self.authored_class5_runtime
    }

    #[must_use]
    pub fn authored_fireflies(&self) -> &[AuthoredFireflyRuntime] {
        &self.authored_fireflies
    }

    #[must_use]
    pub fn authored_dragons(&self) -> &[AuthoredDragonRuntime] {
        &self.authored_dragons
    }

    #[must_use]
    pub fn authored_dragon_parts(&self) -> &[AuthoredDragonPart] {
        &self.authored_dragon_parts
    }

    #[must_use]
    pub fn authored_class5_model3(&self) -> &[WormRuntime] {
        &self.authored_class5_model3
    }

    #[must_use]
    pub fn authored_class5_model3_children(&self) -> &[WormSegment] {
        &self.authored_class5_model3_children
    }

    #[must_use]
    pub fn authored_class5_archer(&self) -> &[ArcherRuntime] {
        &self.authored_class5_archer
    }

    #[must_use]
    pub fn authored_class5_archer_children(&self) -> &[ArcherProjectile] {
        &self.authored_class5_archer_children
    }

    pub(in crate::native_world) fn authored_class5_runtime_mut(
        &mut self,
        source_entity_index: u16,
    ) -> Option<&mut ImportedCreatureRuntime> {
        self.authored_class5_runtime
            .iter_mut()
            .find(|state| state.source_entity_index == source_entity_index)
    }

    #[must_use]
    pub const fn class14_model3_handle(&self) -> u16 {
        self.class14_model3_handle
    }

    #[must_use]
    pub fn beyond_sight_effects(&self) -> &[BeyondSightPulseEffect] {
        &self.beyond_sight_effects
    }

    #[must_use]
    pub fn mana_attraction_fields(&self) -> &[ManaAttractionField] {
        &self.mana_attraction_fields
    }
}
