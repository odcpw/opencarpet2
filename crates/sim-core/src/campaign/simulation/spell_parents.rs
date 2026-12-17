use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    EntitySnapshot, EntitySpecialRelation, GoatFamily, SettlementState,
    CampaignSpellState, Mc2Simulation, NativeWorldError, Result, RivalWizardRoster,
    area_damage, source_target,
};

impl Mc2Simulation {
    pub(super) fn commit_spell_parent_mana_regen(
        &mut self,
        parent_entity_index: u16,
        mana_regen: i32,
    ) {
        let live = &mut self.session.state.live;
        commit_spell_parent_mana_regen(
            &mut live.arena,
            &mut live.shared_spells,
            &mut live.rival_wizards,
            parent_entity_index,
            mana_regen,
        )
    }

    pub(super) fn validate_status_holder_owner(
        &self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &self.session.state.live;
        validate_status_holder_owner(
            &live.arena,
            &live.core,
            &live.rival_wizards,
            source_slot,
        )
    }

    pub(super) fn commit_support_parent_feedback(&mut self, feedback: Option<(u16, bool)>) {
        let Some((owner, stop_player)) = feedback else {
            return;
        };
        let live = &mut self.session.state.live;
        let Some(handle) = live.arena.handle(owner) else {
            return;
        };
        if let Some(dispatcher) = live.rival_wizards.get_mut(handle)
            && let Some(parent) = live.arena.entities.get(usize::from(owner))
        {
            dispatcher.sync_support_parent_resources(parent, stop_player);
        }
    }

    pub(super) fn commit_source_parent_control(
        &mut self,
        parent: &EntitySnapshot,
        flags: u32,
    ) -> Result<()> {
        let live = &mut self.session.state.live;
        commit_source_parent_control(
            &mut live.arena,
            &mut live.goats,
            &mut live.ordinary,
            &mut live.shared_spells,
            &mut live.core,
            parent,
            flags,
        )
    }
}

fn commit_spell_parent_mana_regen(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    rivals: &mut RivalWizardRoster,
    parent_entity_index: u16,
    mana_regen: i32,
) {
    if spells.player_entity.index == parent_entity_index {
        spells.player_entity.set_mana_regen(mana_regen);
    }
    for entity in &mut spells.player_entities {
        if entity.index == parent_entity_index {
            entity.set_mana_regen(mana_regen);
        }
    }

    let handle = arena.handle(parent_entity_index);
    if let Some(entity) = arena
        .entities
        .iter_mut()
        .find(|entity| entity.index == parent_entity_index)
    {
        entity.set_mana_regen(mana_regen);
        if let Some(dispatcher) = handle.and_then(|handle| rivals.get_mut(handle))
            && dispatcher.sync_spell_target_resources(entity)
        {
            dispatcher.apply_holder_mana_regen(mana_regen);
        }
    }
}

fn validate_status_holder_owner(
    arena: &SourceArena,
    core: &CanonicalRuntimeState,
    rivals: &RivalWizardRoster,
    source_slot: u16,
) -> std::result::Result<(), String> {
    let holder = arena
        .entities
        .get(usize::from(source_slot))
        .filter(|holder| holder.active && holder.class == 15)
        .ok_or_else(|| format!("status holder {source_slot} has no live source row"))?;
    let owner = holder.source_spell_parent_entity_index();
    if owner == core.state.entity_index {
        return Ok(());
    }
    // A vanished parent follows the existing callback's null-parent
    // countdown/cleanup. A different live actor must never inherit it.
    if !arena
        .entities
        .get(usize::from(owner))
        .is_some_and(|parent| parent.active && parent.class == 3)
    {
        return Ok(());
    }
    let handle = arena
        .handle(owner)
        .ok_or_else(|| format!("status holder {source_slot} lost owner {owner}"))?;
    let player = core
        .players
        .iter()
        .find(|player| player.entity_index == owner)
        .ok_or_else(|| format!("status holder {source_slot} has no owner player row"))?;
    let bound = rivals.bound_live_holder(handle, player, arena, usize::from(holder.model));
    if bound.is_some_and(|holder| holder.source_slot == source_slot) {
        Ok(())
    } else {
        Err(format!(
            "status holder {source_slot} is not bound to owner {owner}'s current generation"
        ))
    }
}

fn commit_source_parent_control(
    arena: &mut SourceArena,
    goats: &mut GoatFamily,
    ordinary: &mut SettlementState,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    parent: &EntitySnapshot,
    flags: u32,
) -> Result<()> {
    let mut after = parent.clone();
    after.set_control_flags(flags);

    source_target::commit_status_parent(
        &mut *arena,
        &mut *spells,
        Some(&mut area_damage::ActorDomains::new(
            &mut *goats,
            &mut *ordinary,
        )),
        parent,
        &after,
    )
    .map_err(NativeWorldError::new)?;
    // Only the current player incarnation can update player-only caches.
    if parent.class == 3
        && matches!(parent.model, 0 | 1)
        && arena.objects.live_arena_kind(parent.index).is_none()
        && matches!(parent.special_relation, EntitySpecialRelation::PlayerState(index)
                if spells.players.get(usize::from(index)).is_some_and(|player| player.entity_index == parent.index))
    {
        spells.sync_player_entity_from_authority(&after);
        if parent.index == spells.player_entity.index {
            spells.caster.control_flags = flags;
        }
        if let Some(fire) = core.context.spell_fire.as_mut()
            && fire.caster.entity_index == parent.index
        {
            fire.caster.control_flags = flags;
        }
    }
    Ok(())
}
