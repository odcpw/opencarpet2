use crate::native_world::{
    BeyondSightState, EntitySnapshot, Mc2Simulation, NativeWorldError, Result,
};

impl Mc2Simulation {
    pub(crate) fn current_beyond_sight_holder(&self) -> Option<&EntitySnapshot> {
        let live = &self.session.state.live;
        live.player_visibility.local_holder(
            &live.arena,
            &live.core.players[usize::from(live.core.runtime.local_player_slot)],
        )
    }

    /// Read the current bound physical row, including after expiry or reuse.
    pub fn beyond_sight_state(&self) -> Option<BeyondSightState> {
        let live = &self.session.state.live;
        live.player_visibility.status_snapshot(
            &live.arena,
            &live.core.players[usize::from(live.core.runtime.local_player_slot)],
            live.shared_spells.beyond_sight_state(),
        )
    }

    /// The retained C ABI activation shares the source holder authority with
    /// normal input; its next scheduled callback must see this exact timer.
    pub fn activate_beyond_sight_holder(
        &mut self,
        direction_mask: u16,
        help_enabled: bool,
    ) -> Result<bool> {
        let Some(state) = self.beyond_sight_state() else {
            return Ok(false);
        };
        let slot = state.holder_entity_index;
        self.refresh_imported_spell_source_projection(slot)?;
        let accepted = {
            let live = &mut self.session.state.live;
            let player = &live.core.players[usize::from(live.core.runtime.local_player_slot)];
            let parent = live
                .arena
                .entities
                .get_mut(usize::from(state.parent_entity_index))
                .ok_or_else(|| NativeWorldError::new("current Beyond Sight parent is absent"))?;
            live.shared_spells.activate_current_beyond_sight(
                state,
                parent,
                player,
                direction_mask,
                help_enabled,
            )
        };
        self.commit_imported_spell_source_projection(slot)?;
        self.sync_spell_fire_context();
        Ok(accepted)
    }
}
