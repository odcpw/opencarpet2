use super::{
    CampaignRenderObservation,
    FIREBALL_LOGICAL_HEIGHT,
    LiveBuildingObservation,
    Mc2CampaignBackend,
    PlayerMotion,
    PlayerPose,
    PlayerVitals,
    PresentationEntity,
    PresentationPose,
    SemanticId,
};

use super::{source_scoreboard, spells};

impl Mc2CampaignBackend {
    /// Current source house owners for a presentation adapter. This does not
    /// materialize the legacy campaign presentation snapshot.
    #[must_use]
    pub fn live_building_observations(&self) -> Vec<LiveBuildingObservation> {
        let simulation = self.campaign.simulation();
        let arena = simulation.source_arena();
        simulation
            .ordinary()
            .houses()
            .iter()
            .filter_map(|house| {
                let handle = arena.handle(house.entity_index)?;
                let row = arena.entities().get(usize::from(house.entity_index))?;
                // The carrier may remain briefly after its source slot was
                // retired or reused. Only the current matching owner is visible.
                if !house.active
                    || !row.active
                    || row.class != crate::house::HOUSE_CLASS
                    || row.model != crate::house::HOUSE_MODEL
                    || row.source_id != house.source_id
                    || row.position.x != house.position.x
                    || row.position.y != house.position.y
                {
                    return None;
                }
                Some(LiveBuildingObservation {
                    source_slot: house.entity_index,
                    source_id: house.source_id,
                    slot_generation: handle.generation,
                    building_index: house.building_index,
                    action: house.action,
                    active: house.active,
                    // Bit 0 is ownership for these terrain stamps; only the
                    // source draw-disable bit hides the underlying entity.
                    drawing: house.control_flags & 0x400 == 0,
                    x: house.position.x,
                    y: house.position.y,
                    z: house.position.z,
                })
            })
            .collect()
    }

    /// Project the current boundary without computing diagnostic hashes.
    #[must_use]
    pub fn render_observation(&self) -> CampaignRenderObservation {
        self.render_observation_for(self.viewer_slot)
    }

    pub(super) fn render_observation_for(&self, viewer: Option<usize>) -> CampaignRenderObservation {
        let compatibility = self.campaign.simulation();
        let primary = usize::from(compatibility.runtime().local_player_slot);
        let slot = viewer.unwrap_or(primary);
        let (flight, context) = compatibility.participant_flight(slot)
            .unwrap_or((&compatibility.state, &compatibility.context));
        let projected = compatibility.participant_spell_view(slot);
        let shared_spells = projected.as_ref().unwrap_or_else(|| compatibility.shared_spells());
        let player_entity = shared_spells.player_entity();
        let (exit, menu_admission, banished) = compatibility.participant_exit_and_menu(slot);
        let presentation_entities = self
            .fireball_projectile_asset
            .as_ref()
            .map(|binding| {
                let (asset, player_spell_only) = match binding {
                    super::FireballProjectileVisual::Legacy(asset) => (asset, false),
                    super::FireballProjectileVisual::Published(asset) => (asset, true),
                };
                let kind = SemanticId::parse("spell.fireball.projectile")
                    .expect("compiled semantic Fireball projectile ID");
                self.campaign
                    .simulation()
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .filter(|projectile| {
                        projectile.active
                            && !projectile.drawing_disabled
                            && (!player_spell_only
                                || (projectile.origin == crate::native_world::FireballProjectileOrigin::PlayerSpell
                                    && projectile.control_flags & 0x21 == 0))
                    })
                    .map(|projectile| PresentationEntity {
                        actor: self
                            .actor(u64::from(projectile.source_entity_index))
                            .expect("opaque actor projection is total"),
                        kind: kind.clone(),
                        pose: PresentationPose {
                            x: projectile.position.x,
                            y: projectile.position.y,
                            z: projectile.position.z,
                            yaw: projectile.yaw,
                            pitch: projectile.pitch,
                        },
                        logical_height: FIREBALL_LOGICAL_HEIGHT,
                        asset: asset.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        CampaignRenderObservation {
            tick: compatibility.campaign_tick(),
            source_menu_admission: menu_admission,
            return_to_title_requested: banished,
            effect_head: self.campaign.effect_cursor().next_sequence,
            player_pose: PlayerPose {
                x: flight.position.x,
                y: flight.position.y,
                z: flight.position.z,
                yaw: flight.yaw,
                display_pitch: flight.display_pitch,
                effective_pitch: flight.effective_pitch,
                roll: flight.roll_accumulator,
            },
            source_camera_pose: compatibility.participant_camera(slot).unwrap_or_else(|| compatibility.source_camera_pose()),
            player_motion: PlayerMotion {
                target_speed: flight.target_speed,
                actual_speed: flight.actual_speed,
                strafe_speed: flight.strafe_speed,
            },
            player_vitals: PlayerVitals {
                life: player_entity.life,
                max_life: player_entity.max_life,
                mana: shared_spells.player_mana(),
                max_mana: player_entity.max_mana,
            },
            source_scoreboard: source_scoreboard::observe(
                compatibility,
                &source_scoreboard::source_names(),
            )
            .unwrap_or_else(|error| sim_session::SourceScoreboard {
                players: Vec::new(),
                projection_error: Some(error.to_string()),
            }),
            participant_notifications: self.participant_notifications(),
            player_wall_contact_counter: flight.water_counter,
            player_hand_selection_flash_ticks: context.hand_selection_flash_ticks,
            source_top_status: self.campaign.simulation().source_top_status(),
            player_spells: spells::observe(
                shared_spells,
                |holder| self.spell_holder_actor(holder),
                |holder| {
                    let simulation = self.campaign.simulation();
                    let owner = holder.source_spell_parent_entity_index();
                    spells::emission_availability(
                        holder,
                        simulation.source_arena().entities().get(usize::from(owner)),
                        simulation
                            .world_objects()
                            .castle_for_owner(owner)
                            .map(|castle| castle.mana),
                    )
                },
                |family| self.campaign.simulation().spell_menu_help(family),
            ),
            spell_menu_has_any_spell: shared_spells.local_player().enabled_spell_holders
                .iter().any(|&slot| slot != 0),
            spell_menu_wizard_colors: {
                let colors = crate::native_world::campaign_hud_palette_indices(
                    shared_spells.local_player().player_color_index(),
                    self.campaign.simulation().canonical_terrain().map_type(),
                ).expect("validated local source wizard palette");
                [colors[0], colors[1]]
            },
            // Standalone sessions expose LevelInit's default. The outer
            // runtime publication supplies its retained GAME setting.
            spell_menu_panels_opaque: self.campaign.simulation().canonical_terrain().map_type()
                == crate::native_world::MapType::Cave,
            player_immobilized_ticks: u16::from(flight.immobilize_counter.cast_unsigned()),
            source_camera_fov: {
                if exit.active || exit.complete {
                    exit.camera_fov
                } else {
                    128
                }
            },
            objective_progress: compatibility.semantic_objective_progress(),
            objective_textbox_ticks: compatibility.runtime().objective_textbox_ticks,
            objective_secret_announcement_record: compatibility.secret_announcement().text_record(),
            exit_sequence_active: exit.active,
            presentation_entities,
        }
    }
}


use super::{
    CampaignBackendError,
    GameEvent,
    FlightEvent,
    EffectRecord,
    CampaignEffect,
    EconomyEffect,
    EconomyEventPayload,
    RuntimeActorId,
    RuntimeParticipantId,
    SessionGuard,
    mc2_spell_family,
    semantic_spell_kind,
    Mc2DispatchEvent,
    SpellEvent,
    Sha256,
    Digest,
};

impl Mc2CampaignBackend {
    pub(super) fn opaque_runtime_handle(&self, namespace: &[u8], source_value: u64) -> u64 {
        let mut digest = Sha256::new();
        digest.update(b"mc2-campaign-runtime-handle/v1\0");
        digest.update(self.campaign.definition().package_sha256.as_bytes());
        digest.update([0]);
        digest.update(namespace);
        digest.update([0]);
        digest.update(source_value.to_le_bytes());
        let bytes: [u8; 8] = digest.finalize()[..8]
            .try_into()
            .expect("SHA-256 prefix is eight bytes");
        u64::from_le_bytes(bytes).max(1)
    }

    pub(super) fn actor(&self, source_value: u64) -> Option<RuntimeActorId> {
        Some(RuntimeActorId(
            self.opaque_runtime_handle(b"actor", source_value),
        ))
    }

    pub(super) fn actor_lifetime_id(
        &self,
        guard: SessionGuard,
        handle: crate::campaign::source_arena::SourceEntityHandle,
    ) -> RuntimeActorId {
        let mut digest = Sha256::new();
        digest.update(b"mc2-campaign-actor-lifetime/v1\0");
        digest.update(self.campaign.definition().package_sha256.as_bytes());
        digest.update(guard.session_id.to_le_bytes());
        digest.update(guard.generation.to_le_bytes());
        digest.update(handle.source_slot.to_le_bytes());
        digest.update(handle.generation.to_le_bytes());
        let bytes = digest.finalize()[..8]
            .try_into()
            .expect("SHA-256 prefix is eight bytes");
        RuntimeActorId(u64::from_le_bytes(bytes).max(1))
    }

    pub(super) fn spell_holder_actor(
        &self,
        holder: &crate::native_world::EntitySnapshot,
    ) -> Option<RuntimeActorId> {
        use crate::campaign::source_arena::SourceEntityView;
        use crate::native_world::ArenaObjectKind;

        if holder.model == 12
            && self
                .campaign
                .simulation()
                .current_beyond_sight_holder()
                .is_none_or(|current| current.index != holder.index)
        {
            return None;
        }
        let arena = self.campaign.simulation().source_arena();
        let handle = arena.handle(holder.index)?;
        match arena.resolve(handle)? {
            SourceEntityView::Imported(_) => {}
            SourceEntityView::Dynamic(
                ArenaObjectKind::SpellPickup | ArenaObjectKind::SpellReplacement,
            ) => {}
            SourceEntityView::Dynamic(_) => return None,
        }
        let source = arena.entities().get(usize::from(holder.index))?;
        if !source.active
            || source.class != 15
            || source.model != holder.model
            || source.source_spell_parent_entity_index()
                != holder.source_spell_parent_entity_index()
        {
            return None;
        }
        let source_value = (u64::from(handle.generation) << 16) | u64::from(holder.index);
        Some(RuntimeActorId(
            self.opaque_runtime_handle(b"spell-holder", source_value),
        ))
    }

    pub(super) fn validate_spell_holder_actor_for(
        &self,
        shared: &crate::native_world::CampaignSpellState,
        spell_id: &SemanticId,
        expected: Option<RuntimeActorId>,
    ) -> Result<(), CampaignBackendError> {
        let kind = semantic_spell_kind(spell_id).ok_or_else(|| {
            CampaignBackendError::StepRejected {
                message: format!("unknown spell {}", spell_id.as_str()),
            }
        })?;
        let family = mc2_spell_family(kind).ok_or_else(|| CampaignBackendError::StepRejected {
            message: "unbound spell family".to_owned(),
        })?;
        if spells::acquired_holder(shared, family).is_none() {
            return Err(CampaignBackendError::StepRejected {
                message: format!("spell {} has not been acquired", spell_id.as_str()),
            });
        }
        let holder = spells::current_holder(shared, family, |holder| self.spell_holder_actor(holder));
        if holder.is_none_or(|(_, actor)| expected.is_some_and(|expected| actor != expected)) {
            return Err(CampaignBackendError::StepRejected {
                message: format!(
                    "spell {} holder binding is stale or unavailable",
                    spell_id.as_str()
                ),
            });
        }
        Ok(())
    }

    pub(super) fn participant(&self, source_value: u64) -> Option<RuntimeParticipantId> {
        Some(RuntimeParticipantId(
            self.opaque_runtime_handle(b"participant", source_value),
        ))
    }

    pub(super) fn game_event(
        &self,
        guard: SessionGuard,
        record: &EffectRecord,
    ) -> Result<GameEvent, CampaignBackendError> {
        let lifetime = |handle| self.actor_lifetime_id(guard, handle);
        let economy = record.economy.as_deref().and_then(|record| {
            let tick = record.tick;
            Some(match record.effect {
                EconomyEffect::CastleConstructionStarted {
                    castle,
                    owner_slot,
                    stage,
                } => EconomyEventPayload::CastleConstructionStarted {
                    tick,
                    castle: lifetime(castle),
                    owner: self.participant(owner_slot.into())?,
                    stage,
                },
                EconomyEffect::ManaSphereCollected {
                    collector,
                    sphere,
                    mana,
                } => EconomyEventPayload::ManaSphereCollected {
                    tick,
                    collector: lifetime(collector),
                    sphere: lifetime(sphere),
                    mana,
                },
                EconomyEffect::ManaDeposited {
                    collector,
                    castle,
                    mana,
                } => EconomyEventPayload::ManaDeposited {
                    tick,
                    collector: lifetime(collector),
                    castle: lifetime(castle),
                    mana,
                },
            })
        });
        let (event_id, actor, participant) = match (economy, &record.effect) {
            (
                Some(
                    payload @ EconomyEventPayload::CastleConstructionStarted {
                        castle, owner, ..
                    },
                ),
                _,
            ) => (payload.event_id(), Some(castle), Some(owner)),
            (
                Some(
                    payload @ (EconomyEventPayload::ManaSphereCollected { collector, .. }
                    | EconomyEventPayload::ManaDeposited { collector, .. }),
                ),
                _,
            ) => (payload.event_id(), Some(collector), None),
            (None, CampaignEffect::Dispatch(event)) => match event {
                Mc2DispatchEvent::Error { .. } => ("session.dispatch_fault", None, None),
                Mc2DispatchEvent::Economy {
                    event:
                        crate::native_world::EconomyEvent::CastleConstructionSound { .. }
                        | crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                            ..
                        }
                        | crate::native_world::EconomyEvent::CastleDefenderArrived { .. },
                    ..
                } => ("actor.behavior_dispatched", None, None),
                _ => {
                    let (_, _, _, _, source_slot) = event.campaign_projection();
                    (
                        "actor.behavior_dispatched",
                        self.actor(source_slot.into()),
                        None,
                    )
                }
            },
            (None, CampaignEffect::SharedSpell(event)) => match *event {
                SpellEvent::SpellCollected {
                    source_slot,
                    player_entity_index,
                    ..
                } => (
                    "spell.collected",
                    self.actor(source_slot.into()),
                    self.participant(player_entity_index.into()),
                ),
                SpellEvent::SpellAcquired {
                    source_slot,
                    player_entity_index,
                    ..
                } => (
                    "spell.acquired",
                    self.actor(source_slot.into()),
                    self.participant(player_entity_index.into()),
                ),
                SpellEvent::ShieldDamageApplied {
                    target_entity_index,
                    ..
                } => (
                    "combat.actor_damaged",
                    self.actor(target_entity_index.into()),
                    None,
                ),
                SpellEvent::ExperienceScrollCollected {
                    source_slot,
                    player_entity_index,
                } => (
                    "progression.experience_collected",
                    self.actor(source_slot.into()),
                    self.participant(player_entity_index.into()),
                ),
                SpellEvent::AbilityImproved { .. } => ("ability.improved", None, None),
            },
            (None, CampaignEffect::Flight(event)) => match *event {
                FlightEvent::PrepareSound {
                    entity_index,
                    player_index,
                    ..
                } => (
                    "audio.sound_prepared",
                    (entity_index != 0)
                        .then(|| self.actor(entity_index.into()))
                        .flatten(),
                    (player_index >= 0)
                        .then(|| self.participant(player_index.cast_unsigned().into()))
                        .flatten(),
                ),
                FlightEvent::EndLoop {
                    entity_index,
                    player_index,
                    ..
                } => (
                    "audio.loop_ended",
                    (entity_index != 0)
                        .then(|| self.actor(entity_index.into()))
                        .flatten(),
                    (player_index >= 0)
                        .then(|| self.participant(player_index.cast_unsigned().into()))
                        .flatten(),
                ),
                FlightEvent::UpdateMusic { .. } => ("audio.music_updated", None, None),
                FlightEvent::RequestSpellActivation {
                    holder_entity_index,
                    ..
                } => (
                    "spell.activation_requested",
                    self.actor(holder_entity_index.into()),
                    None,
                ),
                FlightEvent::ShowHelpHint { .. } => ("ui.help_hint_requested", None, None),
                FlightEvent::CloseHelpPopup => ("ui.help_popup_closed", None, None),
            },
            (None, CampaignEffect::SceneChange { .. }) => ("session.scene_changed", None, None),
            (None, CampaignEffect::ObjectivePresentation { .. }) => {
                ("ui.objective_presented", None, None)
            }
        };
        Ok(GameEvent {
            sequence: record.sequence.wrapping_add(1),
            // The journal retains exact effect content, not per-effect state
            // fingerprints; the authoritative state hash lives on the
            // snapshot, so this field stays at its unbound zero value.
            state_hash: 0,
            event_id: SemanticId::parse(event_id).map_err(CampaignBackendError::Definition)?,
            actor,
            participant,
            asset: None,
            economy,
        })
    }
}
