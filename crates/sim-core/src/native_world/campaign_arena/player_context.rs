//! Player and Castle spell cleanup context.
use crate::native_world::*;

impl WorldObjectState {
    #[must_use]
    pub fn player_castle_entity_index(&self) -> u16 {
        self.castle_for_owner(self.local_player_entity_index)
            .filter(|castle| castle.source_entity_index == self.player_castle_entity_index)
            .map_or(0, |castle| castle.source_entity_index)
    }

    #[must_use]
    pub fn player_castle_stage(&self) -> u8 {
        if self.player_castle_entity_index() == 0 {
            0
        } else {
            self.player_castle_stage
        }
    }

    #[must_use]
    pub fn player_castle_aux_flags(&self) -> u8 {
        if self.player_castle_entity_index() == 0 {
            0
        } else {
            self.player_castle_aux_flags
        }
    }

    #[must_use]
    pub const fn player_spell_slot_2(&self) -> u16 {
        self.player_spell_slot_2
    }

    #[must_use]
    pub const fn player_spell_holder_action(&self) -> u16 {
        self.player_spell_holder_action
    }

    /// Bind the source conditions used by `sub_605E0` when the final Castle
    /// stage is removed. The reset package normally leaves this disabled; the
    /// setter lets an imported player/terrain projection opt into the exact
    /// model-1, terrain-bit-4 holder cleanup without conflating it with the
    /// economy owner relation.
    pub fn set_player_spell_cleanup_context(
        &mut self,
        player_model: u8,
        terrain_flags: u8,
        holder_slot: u16,
    ) {
        self.player_model = player_model;
        self.player_terrain_flags = terrain_flags;
        self.player_spell_slot_2 = holder_slot;
        self.player_spell_holder_action = 0;
        self.player_spell_holder_max_action = 1;
    }

    /// Bind the preserved holder `word_0x2E`/`word_0x30` pair when a caller
    /// supplies a synthetic player cleanup context.  The ordinary setter
    /// above remains a compact compatibility helper for callers that only
    /// know the holder relation.
    pub fn set_player_spell_holder_counters(&mut self, action: u16, max_action: u16) {
        self.player_spell_holder_action = action;
        self.player_spell_holder_max_action = max_action;
    }

    pub(in crate::native_world) fn initialize_player_spell_cleanup_context(
        &mut self,
        player_model: u8,
        terrain_flags: u8,
        holder_slot: u16,
        action: u16,
        max_action: u16,
    ) {
        self.player_model = player_model;
        self.player_terrain_flags = terrain_flags;
        self.player_spell_slot_2 = holder_slot;
        self.player_spell_holder_action = action;
        self.player_spell_holder_max_action = max_action;
    }

    #[must_use]
    pub const fn free_slot_count(&self) -> usize {
        self.slots.free_slots.len()
    }

    pub(crate) fn free_source_slots(&self) -> &[u16] {
        &self.slots.free_slots
    }

    #[must_use]
    pub fn events(&self) -> &[EconomyEvent] {
        &self.events
    }

    /// A producer may overwrite its freshly constructed sphere's mana before
    /// publishing that same birth. Never amend an older or unrelated event.
    pub(crate) fn update_last_mana_sphere_birth_mana(
        &mut self,
        slot: u16,
        mana: i32,
    ) -> std::result::Result<(), String> {
        match self.events.last_mut() {
            Some(EconomyEvent::ManaSphereSpawned { sphere_id, mana: value, .. })
                if *sphere_id == u32::from(slot) => {
                    *value = mana;
                    Ok(())
                }
            _ => Err(format!("sphere {slot} has no matching current birth to amend")),
        }
    }

    /// Record one source-shaped `PrepareEventSound_6E450` call. The handler
    /// slot and the exact entity argument are separate because house and
    /// switch callbacks prepare sound on an owner/player row rather than on
    /// their triggering source row.
    pub(in crate::native_world) fn prepare_sound(
        &mut self,
        source_entity_index: u16,
        entity_index: u16,
        player_index: i16,
        sound_id: u16,
    ) {
        self.events.push(EconomyEvent::PreparedSound {
            source_entity_index,
            entity_index,
            player_index,
            sound_id,
        });
    }

    /// Start a new source turn's economy event stream. Mutations append to
    /// this stream so one turn can be audited in source order.
    pub fn begin_turn(&mut self) {
        self.events.clear();
    }
}
