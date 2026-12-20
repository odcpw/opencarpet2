use crate::PlayerCommand;
use crate::native_world::{Mc2Simulation, NativeWorldError, PLAYER_SPELL_COUNT, Result};

impl Mc2Simulation {
    /// Bind the source per-player `MenuState_0x3DF` consumed by the dying
    /// callback. This is deliberately not the spell holder's menu-stage byte.
    pub fn set_player_menu_state(&mut self, menu_state: u8) {
        self.session.state.live.player_menu_state = menu_state;
    }

    #[must_use]
    pub const fn player_menu_state(&self) -> u8 {
        self.session.state.live.player_menu_state
    }

    /// ProcessKeyboardPresses writes the local entity directly, before
    /// PlayerEvents and the scheduled player body. No damage is attributed.
    pub(crate) fn apply_source_surrender_input(&mut self) {
        let live = &mut self.session.state.live;
        let slot = usize::from(live.core.runtime.local_player_slot);
        if !matches!(live.player_menu_state, 0 | 1 | 4 | 5 | 6 | 7 | 8)
            || live.level_exit.player_status_flags & 0x20 != 0
            || !live
                .core
                .runtime
                .player_inputs
                .get(slot)
                .is_some_and(|input| input.opcode == 0)
        {
            return;
        }
        let Some(player) = live
            .arena
            .entities
            .get_mut(usize::from(live.core.state.entity_index))
        else {
            return;
        };
        if !player.active {
            return;
        }
        player.set_life(-1);
        live.player_life = -1;
        live.shared_spells.sync_player_entity_from_authority(player);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
    }

    /// Admit a semantic menu input into the same local source input slot used
    /// by PlayerEvents. An occupied slot cannot be replaced by action 29.
    pub(crate) fn prepare_source_menu_action(
        &mut self,
        action: sim_session::AbandonAction,
        command: &mut PlayerCommand,
    ) -> bool {
        use sim_session::AbandonAction;
        let live = &mut self.session.state.live;
        let menu = live.player_menu_state;
        if let Some(destination) = crate::campaign::source_menus::destination(menu, action) {
            live.player_menu_state = destination;
            if crate::campaign::source_menus::hides_objective_textbox(destination) {
                live.core.runtime.clear_objective_textbox();
            }
            return true;
        }
        match action {
            AbandonAction::ConfirmAbandon if matches!(menu, 13 | 14) => {
                let slot = usize::from(live.core.runtime.local_player_slot);
                if slot >= usize::from(live.core.runtime.player_count)
                    || live.source_player_result.source_player_slot() != slot as u16
                {
                    return false;
                }
                let Some(input) = live.core.runtime.player_inputs.get_mut(slot) else {
                    return false;
                };
                if !matches!(input.opcode, 0 | 29) || !matches!(command.opcode, 0 | 29) {
                    return false;
                }
                input.opcode = 29;
                command.opcode = 29;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn finish_source_menu_action(
        &mut self,
        action: Option<sim_session::AbandonAction>,
        admitted: bool,
    ) {
        let live = &mut self.session.state.live;
        live.source_menu_admission = action.map(|action| sim_session::SourceMenuAdmission {
            action,
            admitted,
            map_open: crate::campaign::source_menus::map_open(live.player_menu_state),
            spells_open: crate::campaign::source_menus::spells_open(live.player_menu_state),
            player_information_open: live.player_menu_state == 7,
            tick: live.core.state.tick,
        });
    }

    pub(crate) fn source_menu_admission(&self) -> Option<sim_session::SourceMenuAdmission> {
        self.session.state.live.source_menu_admission
    }

    pub(crate) fn secret_banishment_result(&self) -> bool {
        let live = &self.session.state.live;
        live.source_player_result
            .is_secret_banishment_for(u16::from(live.core.runtime.local_player_slot))
    }

    pub(crate) fn ordinary_banishment_result(&self) -> bool {
        let live = &self.session.state.live;
        live.source_player_result
            .is_ordinary_banishment_for(u16::from(live.core.runtime.local_player_slot))
    }

    pub(crate) fn source_exit_result_byte(&self) -> u8 {
        self.session.state.live.source_player_result.result_byte()
    }

    pub(crate) fn mark_mission_retry_entry(&mut self) {
        // sub_46830: after sub_56D60 has reconstructed this same map, overwrite
        // only byte 2 of the local player's result header. Bit 3 is now clear.
        self.session
            .state
            .live
            .source_player_result
            .record_exit_result(4);
    }

    /// sub_549A0 retains the per-family hand marks through a same-level
    /// reconstruction; InitialiseSpells separately resets the chosen hands.
    pub(crate) fn install_retry_hand_marks(
        &mut self,
        marks: [u8; PLAYER_SPELL_COUNT],
    ) -> Result<()> {
        if self.session.state.live.core.state.tick != 0 || marks.iter().any(|mark| *mark > 2) {
            return Err(NativeWorldError::new("invalid retry hand marks"));
        }
        let live = &mut self.session.state.live;
        let entity_index = live.shared_spells.local_player.entity_index;
        let mut player = live.shared_spells.local_player.clone();
        player.spell_hand_eligibility = marks;
        player.record[398..424].copy_from_slice(&marks);
        for target in live
            .shared_spells
            .players
            .iter_mut()
            .chain(live.core.players.iter_mut())
        {
            if target.entity_index == entity_index {
                target.spell_hand_eligibility = marks;
                target.record[398..424].copy_from_slice(&marks);
            }
        }
        live.shared_spells.local_player = player;
        self.sync_spell_fire_context();
        self.session.rebase();
        Ok(())
    }
}
