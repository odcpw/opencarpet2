use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    CampaignSelection, EntitySnapshot, EntitySpecialRelation, LEVEL2_NYPHUR_ENTITY_INDEX,
    RivalWizardCommonUpkeepSnapshot, RivalWizardDispatchTrace, RivalWizardDispatcher,
    RivalWizardParticipant, RivalWizardVisibility, Mc2Simulation, MissionContentSession,
    NativeWorldError, Result, RivalWizardRoster, RuntimeRelation, rival_wizard_participant,
    rival_wizard_state_hash,
};

impl Mc2Simulation {
    /// Validate and expose the authored Level 2 Nyphur participant chain for
    /// the mutable reset session. The typed view is deliberately fallible so
    /// a stale or cross-player holder relation cannot become authority.
    pub fn nyphur_participant(&self) -> Result<RivalWizardParticipant> {
        let live = &self.session.state.live;
        let upkeep = nyphur_common_upkeep(&live.arena, &live.rival_wizards)?;
        rival_wizard_participant(
            &live.core.players,
            &live.arena.entities,
            &live.core.runtime,
            &self.session.baseline.arena.entities,
            Some((live.arena.objects.map_chains(), upkeep.max_mana)),
            |slot| live.arena.relation_identity(slot),
        )
    }

    pub(super) fn validate_campaign_presentation_selection(
        &self,
        selection: CampaignSelection,
    ) -> Result<()> {
        let live = &self.session.state.live;
        validate_campaign_presentation_selection(&live.mission, selection)
    }

    /// Resolve the second wizard participant used by common campaign
    /// presentation. Bind its current holder chain after runtime transitions;
    /// the reset-only Nyphur census remains available through
    /// `nyphur_participant`, but cannot validate dying/banished live rows.
    pub fn campaign_presentation_opponent(
        &self,
        selection: CampaignSelection,
    ) -> Result<RivalWizardParticipant> {
        self.validate_campaign_presentation_selection(selection)?;
        let human = self.participant_flight(1).map(|(flight, _)| flight);
        if self.session.state.live.core.runtime.player_count <= 1 && human.is_none() {
            return Ok(RivalWizardParticipant {
                player_slot: u8::MAX,
                entity_index: u16::MAX,
                is_ai: false,
                color_index: 0,
                entity_class: 0,
                entity_model: 0,
                entity_action: 0,
                entity_source_id: u16::MAX,
                entity_next_relation: None,
                entity_next_entity: 0,
                entity_control_flags: 0,
                entity_life: 0,
                entity_max_life: 0,
                entity_mana: 0,
                entity_max_mana: 0,
                fireball_holder_index: 0,
                fireball_action: 0,
                fireball_parent_entity_index: 0,
                fireball_next_entity: 0,
                possession_holder_index: 0,
                possession_action: 0,
                possession_parent_entity_index: 0,
                possession_next_entity: 0,
                objective_stage_relation: RuntimeRelation::Null,
            });
        }
        let player = self
            .session
            .state
            .live
            .core
            .players
            .get(1)
            .ok_or_else(|| NativeWorldError::new("campaign opponent player row 1 is absent"))?;
        let entity = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(player.entity_index))
            .ok_or_else(|| NativeWorldError::new("campaign opponent entity row is absent"))?;
        if player.slot != 1
            || player.is_ai != human.is_none()
            || human.is_some_and(|flight| flight.entity_index != entity.index)
            || !entity.active
            || entity.index != player.entity_index
            || entity.class != 3
            || entity.model != u8::from(player.is_ai)
            || entity.source_id != entity.index
            || entity.special_relation != EntitySpecialRelation::PlayerState(1)
        {
            return Err(NativeWorldError::new(
                "campaign opponent player/entity ownership census is invalid",
            ));
        }
        let holder = |raw: i16| -> Result<Option<&EntitySnapshot>> {
            if raw < 0 {
                return Ok(None);
            }
            let family = usize::try_from(raw)
                .map_err(|_| NativeWorldError::new("campaign opponent spell family is invalid"))?;
            let index = *player.enabled_spell_holders.get(family).ok_or_else(|| {
                NativeWorldError::new("campaign opponent spell family is outside the package census")
            })?;
            if index == 0 {
                return Err(NativeWorldError::new(
                    "campaign opponent selected spell has no package holder",
                ));
            }
            // Grounded sub_5E310 releases both local and remote holders.
            // The hidden dead wizard keeps relation 1 as a learned-spell
            // marker, not as a reference to a currently held spell.
            if index == 1 && entity.control_flags & 0x20 != 0 {
                return Ok(None);
            }
            self.session
                .state
                .live
                .arena
                .entities
                .get(usize::from(index))
                .into_iter()
                .chain(self.session.state.live.shared_spells.holders.iter())
                .chain(self.session.state.live.shared_spells.pickups().iter())
                .chain(
                    self.session
                        .state
                        .live
                        .shared_spells
                        .dynamic_pickups()
                        .iter(),
                )
                .find(|holder| holder.index == index && holder.active && holder.class == 15)
                .map(Some)
                .ok_or_else(|| NativeWorldError::new("campaign opponent selected holder is absent"))
        };
        let left = holder(player.left_spell_slot_raw)?;
        let right = holder(player.right_spell_slot_raw)?;
        let holder_fields = |row: Option<&EntitySnapshot>| {
            row.map_or((0, 0, 0, 0), |row| {
                (
                    row.index,
                    row.action,
                    row.source_spell_parent_entity_index(),
                    row.next_entity(),
                )
            })
        };
        let (left_index, left_action, left_parent, left_next) = holder_fields(left);
        let (right_index, right_action, right_parent, right_next) = holder_fields(right);
        if [left_parent, right_parent]
            .into_iter()
            .any(|parent| parent != 0 && parent != entity.index)
        {
            return Err(NativeWorldError::new(
                "campaign opponent selected holder belongs to another entity",
            ));
        }
        let objective_stage_relation = self
            .session
            .state
            .live
            .core
            .runtime
            .objectives
            .get(1)
            .and_then(|objective| {
                self.session
                    .state
                    .live
                    .core
                    .runtime
                    .stages
                    .get(usize::from(objective.text_selector))
            })
            .map_or(RuntimeRelation::Null, |stage| stage.relation);
        Ok(RivalWizardParticipant {
            player_slot: player.slot,
            entity_index: entity.index,
            is_ai: player.is_ai,
            color_index: player.player_color_index(),
            entity_class: entity.class,
            entity_model: entity.model,
            entity_action: entity.action,
            entity_source_id: entity.source_id,
            entity_next_relation: entity.next_relation,
            entity_next_entity: entity.next_entity(),
            entity_control_flags: entity.control_flags,
            entity_life: entity.life,
            entity_max_life: entity.max_life,
            entity_mana: entity.mana,
            entity_max_mana: entity.max_mana,
            fireball_holder_index: left_index,
            fireball_action: left_action,
            fireball_parent_entity_index: left_parent,
            fireball_next_entity: left_next,
            possession_holder_index: right_index,
            possession_action: right_action,
            possession_parent_entity_index: right_parent,
            possession_next_entity: right_next,
            objective_stage_relation,
        })
    }

    /// Focused reset/replay digest for the typed Nyphur participant chain.
    pub fn nyphur_state_hash(&self) -> Result<String> {
        Ok(rival_wizard_state_hash(&self.nyphur_participant()?))
    }

    /// Read the signed one-byte `Type_str_164::byte_0x1C1_449` carrier used by
    /// the production Nyphur dispatcher.
    #[must_use]
    pub fn nyphur_dispatch_state_byte(&self) -> i8 {
        let live = &self.session.state.live;
        live.rival_wizards
            .get_in_arena(&live.arena, LEVEL2_NYPHUR_ENTITY_INDEX)
            .map_or(0, RivalWizardDispatcher::state_byte)
    }

    /// Read the source-owned common upkeep carrier after the Nyphur source
    /// row has run. The phase is read from the live entity because the outer
    /// dispatcher increments byte `0x3E` after the callback returns.
    pub fn nyphur_common_upkeep(&self) -> Result<RivalWizardCommonUpkeepSnapshot> {
        let live = &self.session.state.live;
        nyphur_common_upkeep(&live.arena, &live.rival_wizards)
    }

    /// Ordered `sub_12910` traces emitted by the real Level 2 source pass.
    #[must_use]
    pub fn nyphur_dispatch_traces(&self) -> &[RivalWizardDispatchTrace] {
        &self.session.state.scratch.nyphur_dispatch_traces
    }

    /// Evaluate the pinned `sub_63570` visibility consumer for Nyphur.
    ///
    /// The owner mode is the player record byte at source offset 0x1BF.  The
    /// local family-12 holder's selected tier is the reveal gate: tier 0 does
    /// not reveal an Invisible owner, while tiers 1 and 2 do, subject to the
    /// target's source family-4 active-holder gate for tier 1.
    pub fn nyphur_visibility(&self) -> Result<RivalWizardVisibility> {
        self.campaign_presentation_visibility(CampaignSelection::LEVEL2)
    }

    pub fn campaign_presentation_visibility(
        &self,
        selection: CampaignSelection,
    ) -> Result<RivalWizardVisibility> {
        let participant = self.campaign_presentation_opponent(selection)?;
        self.campaign_player_visibility(selection, participant.player_slot)
    }

    /// GameUI sub_63570 for one current participant, including every live
    /// single-player rival rather than only the opening Nyphur row.
    pub fn campaign_player_visibility(
        &self,
        selection: CampaignSelection,
        player_slot: u8,
    ) -> Result<RivalWizardVisibility> {
        self.validate_campaign_presentation_selection(selection)?;
        let live = &self.session.state.live;
        let local = &live.core.players[usize::from(live.core.runtime.local_player_slot)];
        let target = live
            .core
            .players
            .get(usize::from(player_slot))
            .filter(|player| {
                player.slot == player_slot
                    && (player_slot < live.core.runtime.player_count
                        || (player.entity_index != 0
                            && self.participant_flight(usize::from(player_slot)).is_some()))
            });
        Ok(live
            .player_visibility
            .snapshot(&live.arena, &live.rival_wizards, local, target))
    }
}

fn validate_campaign_presentation_selection(
    mission: &MissionContentSession,
    selection: CampaignSelection,
) -> Result<()> {
    let profile = mission.profile();
    let known_selection = CampaignSelection::ordinary(selection.external_level) == Some(selection)
        || CampaignSelection::secret_destination(selection.internal_level) == Some(selection)
        || CampaignSelection::multiplayer(selection.internal_level) == Some(selection);
    if !known_selection
        || profile.external_level != selection.external_level
        || profile.internal_level != selection.internal_level
        || profile.map_type_id != selection.map_type_id
    {
        return Err(NativeWorldError::new(
            "campaign presentation opponent profile is unknown or mismatched",
        ));
    }
    Ok(())
}

fn nyphur_common_upkeep(
    arena: &SourceArena,
    rivals: &RivalWizardRoster,
) -> Result<RivalWizardCommonUpkeepSnapshot> {
    let dispatcher = rivals
        .get_in_arena(arena, LEVEL2_NYPHUR_ENTITY_INDEX)
        .ok_or_else(|| NativeWorldError::new("Nyphur common upkeep capability is absent"))?;
    let entity = arena
        .entities
        .iter()
        .find(|entity| entity.index == dispatcher.common_upkeep.source_slot)
        .ok_or_else(|| NativeWorldError::new("Level 2 Nyphur common source row is absent"))?;
    Ok(dispatcher.common_upkeep(entity.phase))
}
