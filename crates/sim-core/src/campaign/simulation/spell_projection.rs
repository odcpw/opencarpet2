use super::publish_spell_progression;
use super::spell_dispatch::HolderStorage;
use crate::Position;
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    ArenaObjectKind, AuthoredFeature, BEYOND_SIGHT_FAMILY, CASTLE_SPELL_FAMILY, CampaignSpellState,
    EntitySnapshot, FIREBALL_SPELL_FAMILY, INVISIBLE_FAMILY, Mc2DispatchEvent, Mc2LiveState,
    Mc2Simulation, NativeWorldError, ParticleParameter, PhysicalSpellActionRole, RenderableMapSeed,
    Result, SHIELD_FAMILY, SpellHolderAcquisitionOutcome, physical_spell_action, support_spells,
};

impl Mc2LiveState {
    /// Group activation can allocate below the current cursor. Publish the new
    /// packet now so other callbacks see the jar before its first visit.
    pub(super) fn materialize_group_spell(
        &mut self,
        feature: AuthoredFeature,
        particles: &[ParticleParameter],
    ) -> Result<Option<u16>> {
        let previous = self
            .shared_spells
            .authored_pickup_slots()
            .get(&feature.index)
            .and_then(|&slot| self.arena.handle(slot));
        let Some(slot) = self.shared_spells.materialize_authored_spell_pickup(
            &mut self.arena,
            feature,
            &self.terrain,
            particles,
        )?
        else {
            return Ok(None);
        };
        if previous.is_some() && previous == self.arena.handle(slot) {
            return Ok(Some(slot));
        }
        let source = self.shared_spells.pickup_mut(slot).ok_or_else(|| {
            NativeWorldError::new(format!("authored spell {slot} has no shared packet"))
        })?;
        source.set_map_links(
            self.arena.map_chains.old_map_entity(slot),
            self.arena.map_chains.next_entity(slot),
        );
        self.arena.entities[usize::from(slot)].clone_from(source);
        Ok(Some(slot))
    }
}

fn advance_spell_phase(spells: &mut CampaignSpellState, slot: u16) {
    if let Some(holder) = spells.pickup_mut(slot) {
        holder.set_phase(holder.phase.wrapping_add(1));
    }
}

fn dynamic_starting_holder(holder: &EntitySnapshot) -> Option<(u8, u16)> {
    (holder.active
        && holder.class == 15
        && matches!(holder.model, 0 | 1)
        && physical_spell_action(holder.model, PhysicalSpellActionRole::Active)
            == Some(holder.action))
    .then(|| (holder.model, holder.source_spell_parent_entity_index()))
}

enum DynamicPickupAction {
    Castle,
    Speed,
    Morph,
    Pickup,
}

fn dynamic_pickup_action(holder: &EntitySnapshot) -> DynamicPickupAction {
    match (holder.model, holder.action) {
        (CASTLE_SPELL_FAMILY, action) if action == CASTLE_SPELL_FAMILY.saturating_mul(3) => {
            DynamicPickupAction::Castle
        }
        (3, 9) => DynamicPickupAction::Speed,
        (4, 12) => DynamicPickupAction::Morph,
        _ => DynamicPickupAction::Pickup,
    }
}

impl Mc2Simulation {
    /// A dynamic holder can belong to a rival even when its current family
    /// falls through to a different handler; refresh before that selection.
    pub(super) fn visit_dynamic_starting_holder(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: ArenaObjectKind,
        player_entity_index: u16,
    ) -> std::result::Result<bool, String> {
        let family = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|holder| holder.active && holder.class == 15)
            .map(|holder| usize::from(holder.model));
        if family.is_some_and(|family| self.rival_holder_owner(source_slot, family).is_some()) {
            self.refresh_imported_spell_source_projection(source_slot)
                .map_err(|error| error.to_string())?;
        }
        let Some((family, parent)) = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .and_then(dynamic_starting_holder)
        else {
            return Ok(false);
        };
        if parent != player_entity_index {
            if self
                .rival_holder_owner(source_slot, usize::from(family))
                .is_none()
            {
                return Err(format!(
                    "dynamic starting spell {source_slot} has no caster adapter for owner {parent}"
                ));
            }
            if family == FIREBALL_SPELL_FAMILY {
                self.step_rival_wizard_fireball_holder_source_slot(source_slot);
            } else {
                self.step_rival_wizard_possession_holder_source_slot(source_slot);
            }
            let live = &mut self.session.state.live;
            let source = live.arena.entities[usize::from(source_slot)].clone();
            if let Some(holder) = live.shared_spells.pickup_mut(source_slot) {
                holder.clone_from(&source);
            }
        } else if family == FIREBALL_SPELL_FAMILY {
            self.step_fireball_holder_source_slot(source_slot);
        } else {
            self.step_possession_holder_source_slot(source_slot);
        }
        let live = &mut self.session.state.live;
        live.shared_spells
            .finish_dynamic_starting_spell_holder(&mut live.arena.objects, source_slot)
            .map_err(|error| error.to_string())?;
        self.commit_imported_spell_source_projection(source_slot)
            .map_err(|error| error.to_string())?;
        self.append_new_economy_events(pass, source_slot);
        self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
            pass,
            source_slot,
            kind,
        });
        Ok(true)
    }

    /// SpellPickup's active holders have dedicated callbacks; all other
    /// entries retain the acquisition path at the current numeric slot.
    pub(super) fn step_dynamic_pickup_or_holder(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: Position,
        source_player_order: &[usize],
    ) -> bool {
        let action = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .map(dynamic_pickup_action)
            .unwrap_or(DynamicPickupAction::Pickup);
        match action {
            DynamicPickupAction::Castle => self.step_dynamic_castle_holder(pass, source_slot),
            DynamicPickupAction::Speed => self.step_dynamic_speed_holder(pass, source_slot),
            DynamicPickupAction::Morph => self.step_dynamic_morph_holder(pass, source_slot),
            DynamicPickupAction::Pickup => self.step_dynamic_spell_pickup(
                pass,
                source_slot,
                player_entity_index,
                player_position,
                source_player_order,
            ),
        }
    }

    pub(super) fn visit_speed_pickup(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
    ) -> std::result::Result<(), String> {
        let terrain = &self.session.state.live.terrain;
        let result = self.session.state.live.shared_spells.step_shared_pickup(
            source_slot,
            player_entity_index,
            *player_position,
            terrain,
        );
        match result {
            Ok(result) => {
                if !self.session.replay_policy.legacy_source_results
                    && result.as_ref().is_some_and(|step| step.collected)
                {
                    // The reset-imported Speed callback writes its local
                    // player projection. Publish the same acquisition
                    // fields as the ordinary class-15 callback before
                    // later player/source visits consume the roster.
                    let live = &mut self.session.state.live;
                    let owner = live.shared_spells.local_player.clone();
                    let shared = live
                        .shared_spells
                        .players
                        .iter_mut()
                        .find(|player| player.entity_index == owner.entity_index)
                        .ok_or_else(|| "Speed pickup owner missing from spell roster".to_owned())?;
                    shared.sync_spell_acquisition_from(&owner);
                    let core = live
                        .core
                        .players
                        .iter_mut()
                        .find(|player| player.entity_index == owner.entity_index)
                        .ok_or_else(|| {
                            "Speed pickup owner missing from player roster".to_owned()
                        })?;
                    core.sync_spell_acquisition_from(&owner);
                    // Publish before the scheduler resolves the same
                    // source address again for its common epilogue.
                    self.commit_imported_spell_source_projection(source_slot)
                        .map_err(|error| error.to_string())?;
                }
                self.push_dispatch_effect(Mc2DispatchEvent::SharedPickup {
                    pass,
                    source_slot,
                    result,
                });
            }
            Err(error) => self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            }),
        }
        Ok(())
    }

    pub(super) fn visit_imported_spell(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        source_player_order: &[usize],
    ) -> std::result::Result<(), String> {
        if self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .is_some_and(|holder| holder.action == 78)
        {
            let live = &mut self.session.state.live;
            support_spells::step_detached_source_slot(
                &mut live.shared_spells,
                &mut live.arena,
                &mut live.terrain,
                source_slot,
            )?;
            advance_spell_phase(&mut live.shared_spells, source_slot);
            self.commit_imported_spell_source_projection(source_slot)
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
        self.refresh_imported_spell_source_projection(source_slot)
            .map_err(|error| error.to_string())?;
        if self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .is_some_and(super::morph::is_morph_holder_action)
        {
            self.step_morph_holder_source_slot(source_slot)
                .map_err(|error| error.to_string())?;
            advance_spell_phase(&mut self.session.state.live.shared_spells, source_slot);
            self.commit_imported_spell_source_projection(source_slot)
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
        if self.visit_active_effect_holder(pass, source_slot, HolderStorage::Imported)? {
            return Ok(());
        }
        if self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .is_some_and(|holder| holder.model == 3 && holder.action == 9)
        {
            if !self.step_speed_holder_source_slot(source_slot) {
                return Err(format!(
                    "imported Speed holder {source_slot} lost its carrier"
                ));
            }
            advance_spell_phase(&mut self.session.state.live.shared_spells, source_slot);
            self.commit_imported_spell_source_projection(source_slot)
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
        let family = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .filter(|pickup| pickup.active)
            .map(|pickup| pickup.model)
            .ok_or_else(|| {
                format!(
                    "generic spell pickup source slot {source_slot} lost its authoritative carrier"
                )
            })?;
        let terrain = &self.session.state.live.terrain;
        let acquisition = self.session.state.live.shared_spells.step_spell_source_acquisition_in_source_order(
            &mut self.session.state.live.arena,
            source_slot,
            family,
            player_entity_index,
            *player_position,
            terrain,
            source_player_order,
        );
        match acquisition {
            Ok(result) => {
                if let Some(outcome) = result {
                    self.bind_rival_acquisition(outcome)
                        .map_err(|error| error.to_string())?;
                }
                self.push_dispatch_effect(Mc2DispatchEvent::SpellAcquisition {
                    pass,
                    source_slot,
                    family,
                    result,
                });
            }
            Err(error) => self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            }),
        }
        // The outer entity dispatcher advances byte_0x3E after
        // the action-bearing handler returns; keep the live
        // pickup record in that source cadence rather than
        // relying on test-only phase mutation.
        advance_spell_phase(&mut self.session.state.live.shared_spells, source_slot);
        self.commit_imported_spell_source_projection(source_slot)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Project the canonical imported row into the typed spell view before
    /// dispatch. The family view is a convenience carrier, never a second
    /// independently mutable entity authority.
    pub(super) fn refresh_imported_spell_source_projection(
        &mut self,
        source_slot: u16,
    ) -> Result<()> {
        let live = &mut self.session.state.live;
        refresh_imported_spell_source_projection(
            &mut live.arena,
            &mut live.shared_spells,
            source_slot,
        )
    }

    /// Commit a typed spell callback back into the imported arena row and
    /// refresh the canonical player record. Scheduler cleanup and later
    /// source slots consume these canonical rows.
    pub(super) fn bind_rival_acquisition(
        &mut self,
        outcome: SpellHolderAcquisitionOutcome,
    ) -> Result<()> {
        if outcome.family == BEYOND_SIGHT_FAMILY
            && outcome.parent_entity_index
                == self
                    .session
                    .state
                    .live
                    .shared_spells
                    .local_player
                    .entity_index
        {
            self.commit_imported_spell_source_projection(outcome.source_slot)?;
            let live = &mut self.session.state.live;
            live.player_visibility
                .bind_beyond_sight(&live.arena, &live.shared_spells.local_player);
        }
        let Some(player) = self
            .session
            .state
            .live
            .shared_spells
            .players()
            .iter()
            .find(|player| player.is_ai && player.entity_index == outcome.parent_entity_index)
            .cloned()
        else {
            return Ok(());
        };
        // The acquisition owner publishes the actual holder before the roster
        // binds this generation, including an allocation that reused a slot.
        self.commit_imported_spell_source_projection(outcome.source_slot)?;
        let live = &mut self.session.state.live;
        if let Some(core_player) = live
            .core
            .players
            .iter_mut()
            .find(|row| row.entity_index == player.entity_index)
        {
            core_player.sync_spell_acquisition_from(&player);
        }
        let handle = live
            .arena
            .handle(player.entity_index)
            .ok_or_else(|| NativeWorldError::new("acquiring rival lost its source handle"))?;
        if !live.rival_wizards.bind_acquired_holder(
            handle,
            &player,
            &live.arena,
            usize::from(outcome.family),
        ) {
            return Err(NativeWorldError::new(
                "acquired rival holder did not bind its source generation",
            ));
        }
        Ok(())
    }

    pub(super) fn commit_imported_spell_source_projection(
        &mut self,
        source_slot: u16,
    ) -> Result<()> {
        let source = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .cloned()
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "generic spell pickup source slot {source_slot} lost its typed projection"
                ))
            })?;
        let live = &mut self.session.state.live;
        let target = live
            .arena
            .entities
            .get_mut(usize::from(source_slot))
            .filter(|entity| entity.index == source_slot)
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "generic spell pickup source slot {source_slot} lost its imported row"
                ))
            })?;
        target.clone_from(&source);
        live.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .map_err(NativeWorldError::new)?;

        if source.drawing_disabled() {
            live.arena.objects.retire_hidden_spell_source(source_slot);
        }

        // These active typed callbacks own parent upkeep/status writes. The
        // next player visit reloads the numeric carrier before consuming them.
        // Publish only the changed fields; pose and life remain authoritative
        // in their existing gameplay owners.
        let status_mask = match (source.model, source.action) {
            (SHIELD_FAMILY, 18) => Some(
                crate::spell_activation::SHIELD_MANA_STATUS_BIT
                    | crate::spell_activation::SHIELD_INVULNERABLE_STATUS_BIT,
            ),
            (INVISIBLE_FAMILY, 33) => Some(crate::spell_activation::INVISIBLE_STATUS_BIT),
            (BEYOND_SIGHT_FAMILY, 36) => Some(0),
            _ => None,
        };
        if let Some(mask) = status_mask {
            let parent_slot = source.source_spell_parent_entity_index();
            let owner_handle = live.arena.handle(parent_slot);
            if let Some(parent) = live
                .shared_spells
                .player_entities
                .iter()
                .find(|parent| parent.index == parent_slot)
                && let Some(target) = live
                    .arena
                    .entities
                    .get_mut(usize::from(parent_slot))
                    .filter(|target| {
                        target.active && target.class == 3 && target.index == parent_slot
                    })
            {
                target.set_mana_regen(parent.mana_regen);
                target.set_mana(parent.mana);
                target.set_control_flags(
                    (target.control_flags & !mask) | (parent.control_flags & mask),
                );
                if let Some(dispatcher) =
                    owner_handle.and_then(|handle| live.rival_wizards.get_mut(handle))
                    && dispatcher.sync_spell_target_resources(target)
                {
                    dispatcher.apply_holder_mana_regen(target.mana_regen);
                }
            }
            publish_spell_progression(live, parent_slot, source.model);
        }

        let shared_players = live.shared_spells.players().to_vec();
        for player in &mut live.core.players {
            if let Some(source_player) = shared_players
                .iter()
                .find(|source_player| source_player.entity_index == player.entity_index)
            {
                player.sync_spell_acquisition_from(source_player);
            }
        }
        Ok(())
    }

    pub(in crate::native_world) fn step_dynamic_spell_pickup(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: Position,
        source_player_order: &[usize],
    ) -> bool {
        let Some(family) = self
            .session
            .state
            .live
            .arena
            .spell_pickups()
            .iter()
            .find(|source| source.source_entity_index == source_slot && source.active)
            .map(|source| source.family)
        else {
            return false;
        };
        let terrain = &self.session.state.live.terrain;
        match self
            .session
            .state
            .live
            .shared_spells
            .step_spell_source_acquisition_in_source_order(
                &mut self.session.state.live.arena,
                source_slot,
                family,
                player_entity_index,
                player_position,
                terrain,
                source_player_order,
            ) {
            Ok(result) => {
                if let Some(outcome) = result
                    && let Err(error) = self.bind_rival_acquisition(outcome)
                {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message: error.to_string(),
                    });
                    return false;
                }
                self.push_dispatch_effect(Mc2DispatchEvent::SpellAcquisition {
                    pass,
                    source_slot,
                    family,
                    result,
                });
            }
            Err(error) => self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            }),
        }
        advance_spell_phase(&mut self.session.state.live.shared_spells, source_slot);
        let Some((action, position)) = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .map(|pickup| (pickup.action, pickup.position))
        else {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: "dynamic spell pickup lost its shared entity projection".to_owned(),
            });
            return false;
        };
        if !self
            .session
            .state
            .live
            .arena
            .sync_spell_pickup_projection(source_slot, action, position)
        {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: "dynamic spell pickup lost its source-arena projection".to_owned(),
            });
            return false;
        }
        let remains_live = self
            .session
            .state
            .live
            .arena
            .step_spell_pickup_slot(source_slot);
        if let Err(error) = self.commit_imported_spell_source_projection(source_slot) {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            });
            return false;
        }
        remains_live
    }

    pub(in crate::native_world) fn step_dynamic_spell_replacement(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: Position,
        source_player_order: &[usize],
    ) -> bool {
        let Some(family) = self
            .session
            .state
            .live
            .arena
            .spell_replacements()
            .iter()
            .find(|replacement| {
                replacement.active && replacement.source_entity_index == source_slot
            })
            .map(|replacement| replacement.family)
        else {
            return false;
        };
        // The dynamic source remains the same class-15 row after pickup; its
        // live action selects either another persistent-pickup transition or
        // the family's active callback. The source-specific wrapper preserves
        // that row's cadence/lifecycle state for both roles.
        let terrain = &self.session.state.live.terrain;
        match self
            .session
            .state
            .live
            .shared_spells
            .step_spell_replacement_acquisition_with_economy_in_source_order(
                &mut self.session.state.live.arena,
                source_slot,
                family,
                player_entity_index,
                player_position,
                terrain,
                source_player_order,
            ) {
            Ok(result) => {
                if let Some(outcome) = result
                    && let Err(error) = self.bind_rival_acquisition(outcome)
                {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message: error.to_string(),
                    });
                    return false;
                }
                self.push_dispatch_effect(Mc2DispatchEvent::SpellAcquisition {
                    pass,
                    source_slot,
                    family,
                    result,
                });
            }
            Err(error) => self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            }),
        }
        advance_spell_phase(&mut self.session.state.live.shared_spells, source_slot);
        let remains_live = self
            .session
            .state
            .live
            .arena
            .step_spell_replacement_slot(source_slot);
        if let Err(error) = self.commit_imported_spell_source_projection(source_slot) {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            });
            return false;
        }
        remains_live
    }
}

fn refresh_imported_spell_source_projection(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    source_slot: u16,
) -> Result<()> {
    let source = arena
        .entities
        .get(usize::from(source_slot))
        .filter(|entity| entity.active && entity.index == source_slot)
        .cloned()
        .ok_or_else(|| {
            NativeWorldError::new(format!(
                "imported spell pickup source slot {source_slot} is not live"
            ))
        })?;
    spells.sync_pickup_from_authority(&source);
    Ok(())
}
