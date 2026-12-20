use crate::campaign::source_arena::SourceArena;
#[cfg(test)]
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    CampaignSpellState, FIREBALL_SPELL_FAMILY, Mc2Simulation, POSSESSION_SPELL_FAMILY,
};

impl Mc2Simulation {
    #[cfg(test)]
    pub(super) fn rival_type_str_orientation(&self, owner: u16) -> Option<(i16, i16)> {
        let live = &self.session.state.live;
        rival_type_str_orientation(&live.core, owner)
    }

    pub(super) fn rival_holder_owner(
        &self,
        holder_slot: u16,
        family: usize,
    ) -> Option<(u16, crate::campaign::source_arena::SourceEntityHandle)> {
        let live = &self.session.state.live;
        let holder = live.arena.entities.get(usize::from(holder_slot))?;
        let owner = holder.source_spell_parent_entity_index();
        let player = live
            .core
            .players
            .iter()
            .find(|player| player.is_ai && player.entity_index == owner)?;
        let handle = live.arena.handle(owner)?;
        let bound =
            live.rival_wizards
                .bound_live_holder(handle, player, &live.arena, family)?;
        (bound.source_slot == holder_slot).then_some((owner, handle))
    }

    pub(super) fn is_rival_holder(&self, slot: u16) -> bool {
        let live = &self.session.state.live;
        is_rival_holder(&live.arena, &live.shared_spells, slot)
    }

    /// Apply the queued SetSpell write made by the source holder's terminal
    /// countdown.  Only the canonical fresh Nyphur rows are admitted here;
    /// a malformed queued tier or neighboring family remains untouched.
    pub(in crate::native_world) fn apply_rival_wizard_holder_cleanup(
        &mut self,
        holder_index: u16,
        family: u8,
        action: u8,
    ) {
        let Some(queued_spell) = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(holder_index))
            .filter(|holder| {
                holder.active
                    && holder.class == 15
                    && holder.index == holder_index
                    && holder.model == family
                    && holder.action == action
            })
            .map(|holder| u16::from_le_bytes([holder.record[48], holder.record[49]]))
        else {
            return;
        };
        let Some(tier) = queued_spell
            .checked_sub(1)
            .and_then(|tier| u8::try_from(tier).ok())
            .filter(|tier| *tier <= 2)
        else {
            return;
        };
        let owner = self.session.state.live.arena.entities[usize::from(holder_index)]
            .source_spell_parent_entity_index();
        let profile = if matches!(family, POSSESSION_SPELL_FAMILY | FIREBALL_SPELL_FAMILY) {
            self.session
                .state
                .live
                .source_spell_profile(family, tier, owner)
        } else {
            crate::spell_activation::spell_tier_profile(family, tier)
        };
        let Some(profile) = profile else {
            return;
        };
        if let Some(holder) = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(holder_index))
        {
            holder.apply_nyphur_spell_profile(profile, tier);
            holder.record[48..50].fill(0);
        }
    }
}

/// Identify the raw holder selected for a rival rather than the local player.
/// This intentionally mirrors source-row routing; binding validation for
/// dynamically allocated starting holders is performed separately.
pub(super) fn is_rival_holder(arena: &SourceArena, spells: &CampaignSpellState, slot: u16) -> bool {
    arena.entities.get(usize::from(slot)).is_some_and(|row| {
        row.active
            && row.class == 15
            && matches!(row.model, FIREBALL_SPELL_FAMILY | POSSESSION_SPELL_FAMILY)
            && row.action == row.model.saturating_mul(3)
            && spells.local_player.enabled_spell_holders[usize::from(row.model)] != slot
    })
}

#[cfg(test)]
fn rival_type_str_orientation(core: &CanonicalRuntimeState, owner: u16) -> Option<(i16, i16)> {
    let player = core
        .players
        .iter()
        .find(|player| player.entity_index == owner)?;
    player.type_str_164_auxiliary.as_ref()?;
    let carrier_start = crate::native_world::PLAYER_LEGACY_RECORD_BYTES;
    let next_entity = i16::from_le_bytes(
        player
            .record
            .get(carrier_start + 24..carrier_start + 26)?
            .try_into()
            .ok()?,
    );
    let entity_index2 = i16::from_le_bytes(
        player
            .record
            .get(carrier_start + 26..carrier_start + 28)?
            .try_into()
            .ok()?,
    );
    Some((next_entity, entity_index2))
}
