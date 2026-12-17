//! Wind interaction adapter over participating economy actors.

use crate::native_world::*;

impl crate::world::fields::wind::Arena for WorldObjectState {
    fn available(&self) -> usize {
        self.slots.free_slots.len()
    }

    fn allocate(&mut self) -> Option<(u16, u16)> {
        let slot = self.allocate_slot()?;
        Some((slot, self.new_event_rng(slot)))
    }

    fn release(&mut self, slot: u16, rng: u16) {
        self.release_slot(slot, Some(rng));
    }

    fn position(&mut self, slot: u16, position: Position) -> bool {
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_ok()
    }

    fn rng(&mut self, slot: u16, rng: u16) {
        self.source_rng.insert(slot, rng);
    }
}

impl WorldObjectState {
    /// sub_33710's Castle lane always adds the payload, independently of
    /// sub_11900's Contact replacement policy. The root's existing damage
    /// callback consumes these same pending words on its source visit.
    pub(crate) fn apply_wind_castle_contact(
        &mut self,
        slot: u16,
        _parent_slot: u16,
        owner: u16,
        payload: u16,
    ) -> bool {
        let Some(castle) = self.castle_at_mut(slot) else {
            return false;
        };
        castle.source_word_30 = 30;
        castle.timer = 30;
        castle.pending_damage = castle.pending_damage.wrapping_add(i32::from(payload));
        castle.pending_attacker_entity_index = owner;
        true
    }

    /// Whether a typed carrier currently owns this numeric source slot.
    pub(crate) fn has_live_typed_slot(&self, slot: u16) -> bool {
        self.live_arena_cursor_row(slot).is_some()
    }

    /// Resolve a current typed actor before consulting the common source row.
    /// The supplied row owns descriptor/word30 fields which these carriers do
    /// not duplicate. Family-owned movement, RNG and flags override it here.
    pub(crate) fn wind_actor(
        &self,
        slot: u16,
        mut base: crate::world::fields::wind::Actor,
    ) -> Option<crate::world::fields::wind::Actor> {
        if let Some(actor) = self
            .authored_class5_archer_children
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = actor.source_class;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags | if actor.drawing_enabled { 0 } else { 0x400 };
            return Some(base);
        }
        if let Some(actor) = self
            .model59_smoke_children
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = actor.source_class;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags | if actor.drawing_enabled { 0 } else { 0x400 };
            base.move_heading = actor.source_word_30 as i16;
            return Some(base);
        }
        if let Some(actor) = self
            .model13_spawned_children
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = actor.source_class;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags | if actor.drawing_enabled { 0 } else { 0x400 };
            base.move_heading = actor.source_word_30 as i16;
            return Some(base);
        }
        if let Some(actor) = self
            .bee_creatures
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = 5;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags;
            base.move_heading = actor.stage_duration;
            return Some(base);
        }
        if let Some(actor) = self
            .house_residents
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = 5;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags;
            base.move_heading = actor.stage.duration;
            return Some(base);
        }
        if let Some(actor) = self
            .authored_dragon_parts
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = 5;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags;
            return Some(base);
        }
        if let Some(actor) = self
            .authored_class5_model3_children
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = 5;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags;
            return Some(base);
        }
        if let Some(actor) = self
            .authored_class5
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = 5;
            base.model = actor.model;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            if let Some(state) = self
                .authored_class5_archer
                .iter()
                .find(|s| s.source_entity_index == slot)
            {
                base.flags = state.control_flags;
                base.move_heading = state.stage.duration;
            } else if let Some(state) = self
                .authored_fireflies
                .iter()
                .find(|s| s.source_entity_index == slot)
            {
                base.flags = state.control_flags;
            } else if let Some(state) = self
                .authored_dragons
                .iter()
                .find(|s| s.source_entity_index == slot)
            {
                base.flags = state.control_flags;
            } else if let Some(state) = self
                .authored_class5_model3
                .iter()
                .find(|s| s.source_entity_index == slot)
            {
                base.flags = state.control_flags;
            }
            return Some(base);
        }
        if let Some(actor) = self
            .spheres
            .iter()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            base.position = actor.position;
            base.class = 10;
            base.model = 39;
            base.yaw = actor.yaw;
            base.rng = actor.entity_rng;
            base.flags = actor.control_flags;
            return Some(base);
        }
        None
    }

    /// Commit to the actual dynamic authority. The root publishes the common
    /// record/map projection in the same source visit after this succeeds.
    pub(crate) fn apply_wind_motion(
        &mut self,
        slot: u16,
        motion: crate::world::fields::wind::Motion,
    ) -> bool {
        if let Some(actor) = self
            .authored_class5_archer_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
            if let Some(speed) = motion.actual_speed {
                actor.actual_speed = speed;
            }
        } else if let Some(actor) = self
            .model59_smoke_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
            actor.source_word_30 = motion.actor.move_heading as u16;
        } else if let Some(actor) = self
            .model13_spawned_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
            actor.source_word_30 = motion.actor.move_heading as u16;
        } else if let Some(actor) = self
            .bee_creatures
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
            actor.stage_duration = motion.actor.move_heading;
            if let Some(speed) = motion.actual_speed {
                actor.actual_speed = speed;
            }
        } else if let Some(actor) = self
            .house_residents
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
            actor.stage.duration = motion.actor.move_heading;
            if let Some(speed) = motion.actual_speed {
                actor.actual_speed = speed;
            }
        } else if let Some(actor) = self
            .authored_dragon_parts
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
        } else if let Some(actor) = self
            .authored_class5_model3_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
            if let Some(speed) = motion.actual_speed {
                actor.actual_speed = speed;
            }
        } else if let Some(actor) = self
            .authored_class5
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            if let Some(speed) = motion.actual_speed {
                actor.actual_speed = speed;
            }
            if let Some(state) = self
                .authored_class5_archer
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = motion.actor.flags;
                state.stage.duration = motion.actor.move_heading;
            } else if let Some(state) = self
                .authored_fireflies
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = motion.actor.flags;
            } else if let Some(state) = self
                .authored_dragons
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = motion.actor.flags;
            } else if let Some(state) = self
                .authored_class5_model3
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = motion.actor.flags;
            }
        } else if let Some(actor) = self
            .spheres
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.position = motion.actor.position;
            actor.yaw = motion.actor.yaw;
            actor.entity_rng = motion.actor.rng;
            actor.control_flags = motion.actor.flags;
        } else {
            return false;
        }
        self.source_rng.insert(slot, motion.actor.rng);
        true
    }

    pub(crate) fn clear_wind_flags(&mut self, slot: u16) -> bool {
        let clear = crate::world::fields::wind::clear_flags;
        if let Some(actor) = self
            .model59_smoke_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .model13_spawned_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self.castle_at_mut(slot) {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .castle_defenders
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .house_residents
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .authored_dragon_parts
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .authored_class5_model3_children
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .bee_creatures
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if let Some(actor) = self
            .spheres
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == slot)
        {
            actor.control_flags = clear(actor.control_flags);
        } else if self
            .authored_class5
            .iter()
            .any(|s| s.active && s.source_entity_index == slot)
        {
            if let Some(state) = self
                .authored_class5_archer
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = clear(state.control_flags);
            } else if let Some(state) = self
                .authored_fireflies
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = clear(state.control_flags);
            } else if let Some(state) = self
                .authored_dragons
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = clear(state.control_flags);
            } else if let Some(state) = self
                .authored_class5_model3
                .iter_mut()
                .find(|s| s.source_entity_index == slot)
            {
                state.control_flags = clear(state.control_flags);
            }
        } else {
            return false;
        }
        true
    }
}
