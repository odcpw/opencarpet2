use sim_session::{RuntimeParticipantId, TurnBatch};

use super::{
    ActorObservation, Arc, CampaignBackendError, CampaignDescriptor, CampaignOpenError,
    CampaignRenderObservation, CampaignSelection, CampaignSession, CampaignSnapshot,
    CastleEconomyHistory, DefinitionErrorCode, DefinitionFireballBinding, DefinitionFlightBinding,
    DefinitionGoatPolicyBinding, DefinitionSpeedBinding, EconomyObservation, EffectCursor,
    EffectPageError, EventPage, GameAdapter, GameAudioCommand, GameCommand, GameCompletion,
    GameCompletionStatus, GameDefinition, GameSessionBackend, Mc2CampaignAdapter,
    Mc2CampaignBackend, Mc2CampaignInputs, Mc2DispatchEvent, Mc2PaletteChange,
    ObjectiveObservation, RetrySpellBook, SessionGuard, TerrainSample, TerrainWindowRequest,
    actor_pages, authored_portal_content_base, default_catalog, definition_error,
    economy_observation, fireball_launch_sound_choices, fireball_projectile_asset_reference,
    hex_digest, load_mc2_campaign_inputs, require_catalog_defaults, runtime_catalog,
    selected_fireball_launch_sound, source_objective_input_admitted, with_level_and_runtime_flow,
};

impl GameAdapter for Mc2CampaignAdapter {
    type Backend = Mc2CampaignBackend;
    type OpenInput = Mc2CampaignInputs;
    type Error = CampaignBackendError;

    fn open_backend(
        &self,
        definition: &GameDefinition,
        input: Self::OpenInput,
    ) -> Result<Self::Backend, Self::Error> {
        EntryAdapter { frames: None }.open_backend(definition, input)
    }
}

/// Borrow a verified immutable material bank for one pending transition.
/// The ordinary adapter still reads owner files on every independent open.
pub(super) struct EntryAdapter<'a> {
    pub frames: Option<&'a crate::day_indexed_frame::DayIndexedFrameAssets>,
}

impl GameAdapter for EntryAdapter<'_> {
    type Backend = Mc2CampaignBackend;
    type OpenInput = Mc2CampaignInputs;
    type Error = CampaignBackendError;

    fn open_backend(
        &self,
        definition: &GameDefinition,
        input: Self::OpenInput,
    ) -> Result<Self::Backend, Self::Error> {
        let catalog = default_catalog().map_err(CampaignBackendError::Definition)?;
        let flight_binding = DefinitionFlightBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let fireball_binding = DefinitionFireballBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let speed_binding = DefinitionSpeedBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let goat_policy_binding = DefinitionGoatPolicyBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let fireball_projectile_asset = fireball_projectile_asset_reference(definition)?;
        // Installed material banks contribute no legacy audio nodes to the
        // definition. Check their identities against the same package below.
        let mut package_base = if self.frames.is_some() {
            super::load_mc2_campaign(&input.package_root, &catalog)
        } else {
            load_mc2_campaign_inputs(&input, &catalog)
        }
        .map_err(CampaignBackendError::Definition)?;
        let selection = CampaignDescriptor::declared_selection(&input.package_root)
            .map_err(|error| CampaignBackendError::Open(CampaignOpenError::Preflight(error)))?;
        if let Some(flow) = definition.runtime_flow() {
            let (ordinary_count, secret_indices) =
                runtime_catalog::dimensions(flow).map_err(CampaignBackendError::Definition)?;
            let canonical = runtime_catalog::compose_mc2_source_catalog(selection, ordinary_count, &secret_indices)
                .map_err(CampaignBackendError::Definition)?;
            if flow != &canonical {
                return Err(CampaignBackendError::Definition(definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "mc2_campaign.runtime_flow",
                    "definition does not match its canonical source-selected catalog",
                )));
            }
            let level = package_base
                .level_definition()
                .expect("campaign has a level")
                .clone();
            package_base = with_level_and_runtime_flow(package_base, level, canonical);
        }
        let content_base = authored_portal_content_base(definition, &package_base, &input, &catalog)
            .map_err(CampaignBackendError::Definition)?;
        let authored_portal_variant = content_base.level_definition() != package_base.level_definition();
        package_base = content_base;
        let mut package_campaign = match &input.owner_cache {
            Some(owner_cache) => CampaignSession::open_with_environment(
                &input.package_root,
                owner_cache,
                selection,
                input.dynamic_lighting_enabled,
                self.frames,
            ),
            None => CampaignSession::open_with_dynamic_lighting(
                &input.package_root,
                selection,
                input.dynamic_lighting_enabled,
            ),
        }
        .map_err(CampaignBackendError::Open)?;
        if let Some(cache) = &input.castle_gameplay_cache {
            package_campaign.bind_castle_gameplay_cache(cache)
                .map_err(|error| CampaignBackendError::Open(CampaignOpenError::Materialization(error)))?;
        }
        #[cfg(test)]
        if let Some(configured) = &input.configured_source {
            package_campaign
                .configure_source_variant_for_test(&configured.features, &configured.bindings)
                .map_err(|error| CampaignBackendError::Open(CampaignOpenError::Materialization(error)))?;
        }
        if authored_portal_variant {
            let level = definition.level_definition().ok_or_else(|| {
                CampaignBackendError::Definition(definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "mc2_campaign.authored_portal_variant",
                    "authored portal content must retain its semantic level",
                ))
            })?;
            package_campaign.apply_authored_portal_variant(level).map_err(|error| {
                CampaignBackendError::Open(CampaignOpenError::Materialization(error))
            })?;
        }
        let fireball_launch_sound_choices = fireball_launch_sound_choices(&package_base, &input)?;
        let fireball_launch_sound_id =
            selected_fireball_launch_sound(definition, &fireball_launch_sound_choices)?;
        require_catalog_defaults(
            definition,
            &catalog,
            fireball_binding.is_some(),
            speed_binding.is_some(),
            goat_policy_binding.is_some(),
            fireball_projectile_asset.is_some(),
            fireball_launch_sound_id.is_some(),
        )?;
        // The neutral session is the campaign route: bind the authored
        // campaign entry stage before the first generation is exposed, like
        // the retained `mc_native_campaign_*` opens. The pristine
        // generation-0 state rebases, so reset restores the entry-staged
        // baseline instead of the raw package selector.
        if selection == CampaignSelection::LEVEL2 {
            package_campaign
                .simulation_mut()
                .select_campaign_entry_stage();
        }
        let mut campaign = package_campaign.clone();
        campaign.bind_hosted_world(definition).map_err(|error| {
            CampaignBackendError::Open(CampaignOpenError::Materialization(error))
        })?;
        campaign
            .apply_semantic_level_variant(
                definition
                    .level_definition()
                    .expect("campaign semantic variant retains its level definition"),
            )
            .map_err(|error| {
                CampaignBackendError::Open(CampaignOpenError::Materialization(error))
            })?;
        if let Some(binding) = goat_policy_binding {
            campaign.apply_enemy_goat_policy(binding);
        }
        if let Some(binding) = fireball_binding
            && let Some(binding) = binding.changed_from(&package_base).map_err(CampaignBackendError::Definition)?
        {
            campaign
                .apply_local_player_fireball_mana_cost(binding.mana_cost())
                .map_err(|error| {
                    CampaignBackendError::Open(CampaignOpenError::Materialization(error))
                })?;
        }
        if let Some(binding) = speed_binding {
            campaign.apply_speed_multipliers(binding.multipliers());
        }
        if let Some(source_sound_id) = fireball_launch_sound_id {
            campaign.apply_fireball_launch_sound(source_sound_id);
        }
        Ok(Mc2CampaignBackend {
            campaign,
            package_campaign,
            flight_binding,
            fireball_binding,
            speed_binding,
            fireball_projectile_asset,
            fireball_launch_sound_choices,
            goat_policy_binding,
            package_graph_hash: definition.package_graph_hash().to_owned(),
            artifact_graph_hash: definition.artifact_graph_hash().to_owned(),
            restored_world_origin: false,
            replay_operations: Vec::new(),
            global_context_changes: Vec::new(),
            dynamic_lighting_changes: Vec::new(),
            help_preference_changes: Vec::new(),
            fresh_help_profile_pending: false,
            hand_selection_flash_start_operation: None,
            goat_audio_start_operation: 0,
            wind_audio_start_operation: 0,
            building_audio_start_operation: 0,
            switch_occupancy_start_operation: Some(0),
            worm_body_health_start_operation: Some(0),
            economy_audio_start_operation: 0,
            possession_audio_start_operation: 0,
            source_results_start_operation: 0,
            spell_pickup_source_start_operation: 0,
            objective_result_start_operation: 0,
            authored_effect_tiers_start_operation: 0,
            recovery_admission_start_operation: 0,
            replay_legacy_recovery_admission: false,
            castle_revival_music_start_operation: 0,
            cave_physics_start_operation: 0,
            cave_flight_clearance_start_operation: 0,
            actor_collision_height_start_operation: 0,
            house_demolition_source_order_start_operation: 0,
            castle_economy_history: CastleEconomyHistory::fresh(input.castle_gameplay_cache.is_some()),
            hud_admission_changes: Vec::new(),
            hud_admission: Some(true),
            pending_hud_top_bar: None,
            viewer_slot: None,
            palette_changes: Vec::new(),
            pending_palette_brightness: None,
            primary_visibility_changes: Vec::new(),
            voxel_mode_changes: Vec::new(),
            initial_final_reward: false,
            rebind_carried_placements: false,
            package_base,
        })
    }
}

impl GameSessionBackend for Mc2CampaignBackend {
    type Command = GameCommand;
    type Snapshot = CampaignSnapshot;
    type Error = CampaignBackendError;

    fn debug_command(&mut self, cheat: sim_session::console::DebugCommand) -> Result<String, String> {
        let mut candidate = self.campaign.clone();
        let message = candidate.simulation_mut().apply_debug(cheat)?;
        self.campaign = candidate;
        self.replay_operations.push(crate::game_runtime::ReplayOperation::DebugCheat { cheat });
        Ok(message)
    }

    fn cheats_used(&self) -> bool {
        self.campaign.simulation().debug_cheats.sticky_cheated
    }

    fn tick(&self) -> u64 {
        self.campaign.simulation().campaign_tick()
    }

    fn observe_objectives(&self) -> ObjectiveObservation {
        self.campaign.simulation().observe_semantic_objectives()
    }

    fn observe_actors(
        &self,
        guard: SessionGuard,
        offset: usize,
        count: usize,
    ) -> Vec<ActorObservation> {
        actor_pages::observe(self, guard, offset, count)
    }

    fn observe_economy(
        &self,
        guard: SessionGuard,
        offset: usize,
        count: usize,
    ) -> Vec<EconomyObservation> {
        economy_observation::observe(self, guard, offset, count)
    }

    fn observe_terrain_window(&self, request: TerrainWindowRequest) -> Vec<TerrainSample> {
        self.campaign
            .simulation()
            .canonical_terrain()
            .observe_window(request)
    }

    fn flight_assistance_menu_open(&self) -> bool {
        super::super::source_menus::suppresses_flight_assistance(
            self.campaign.simulation().player_menu_state(),
        )
    }

    fn completion_status(&self) -> GameCompletionStatus {
        use crate::world::portals::OrdinaryExitRoute;

        let simulation = self.campaign.simulation();
        if simulation.debug_cheats.forced_win {
            return GameCompletionStatus::Completed {
                completion: GameCompletion {
                    state_hash: self.campaign.state_hash(),
                    statistics: Some(simulation.completion_statistics()),
                },
            };
        }
        let exit = simulation.level_exit_sequence();
        if !exit.complete {
            return GameCompletionStatus::InProgress;
        }
        let successful_exit = match exit.ordinary_exit_route {
            OrdinaryExitRoute::CampaignMap => exit.result_code == 0x0a,
            OrdinaryExitRoute::UnfinishedSecretContinuation => false,
            OrdinaryExitRoute::SecretReturnFromParentContinuation => {
                exit.result_code == 0x1a
                    && simulation.exit_player_action()
                        == Some(crate::world::portals::EXIT_PLAYER_ACTION)
            }
        };
        if successful_exit && exit.result_code == simulation.source_exit_result_byte() {
            GameCompletionStatus::Completed {
                completion: GameCompletion {
                    state_hash: self.campaign.state_hash(),
                    statistics: Some(simulation.completion_statistics()),
                },
            }
        } else {
            GameCompletionStatus::Invalid {
                message: "completed MC2 exit and source player results do not agree on success"
                    .to_owned(),
            }
        }
    }

    fn snapshot(&self) -> Self::Snapshot {
        self.campaign_snapshot_for(self.viewer_slot)
    }

    fn snapshot_for_participant(&self, viewer: RuntimeParticipantId) -> Self::Snapshot {
        self.campaign_snapshot_for(self.slot_for_participant(viewer))
    }

    fn shared_gameplay_digest(&self) -> Option<[u8; 32]> {
        Some(Mc2CampaignBackend::shared_gameplay_digest(self))
    }

    fn events_after(
        &self,
        guard: SessionGuard,
        cursor: u64,
        limit: usize,
    ) -> Result<EventPage, Self::Error> {
        let head = self.campaign.effect_cursor().next_sequence;
        let requested = EffectCursor {
            generation: self.campaign.generation(),
            next_sequence: cursor,
        };
        let page = match self.campaign.borrow_effects_after(requested, limit.max(1)) {
            Ok(page) => page,
            Err(EffectPageError::FutureCursor { requested, .. }) => {
                return Err(CampaignBackendError::CursorBeyondHead { head, requested });
            }
            Err(EffectPageError::ExpiredCursor {
                first_available,
                requested,
            }) => {
                return Err(CampaignBackendError::CursorExpired {
                    first_available,
                    requested,
                });
            }
            Err(
                EffectPageError::StaleGeneration { .. } | EffectPageError::OutputTooSmall { .. },
            ) => {
                return Err(CampaignBackendError::JournalDesync);
            }
        };
        let events = page
            .iter()
            .take(limit)
            .map(|record| self.game_event(guard, record))
            .collect::<Result<Vec<_>, _>>()?;
        let next_cursor = events.last().map_or(cursor, |event| event.sequence);
        Ok(EventPage {
            requested_cursor: cursor,
            next_cursor,
            event_head: head,
            has_more: next_cursor < head,
            events,
            compatibility: None,
        })
    }

    fn audio_for_event(&self, event_sequence: u64) -> Result<GameAudioCommand, Self::Error> {
        Err(CampaignBackendError::NoAudioSidecar { event_sequence })
    }

    fn prepare_hud_frame(&mut self, top_bar: bool) {
        self.pending_hud_top_bar = Some(top_bar);
    }

    fn prepare_palette_frame(&mut self, brightness: [u8; 3]) {
        self.pending_palette_brightness = Some(brightness);
    }

    fn source_speed_index(&self) -> u8 { self.campaign.simulation().source_speed_index() }

    fn step(&mut self, command: Self::Command) -> Result<(), Self::Error> {
        if self.campaign.simulation().lockstep_tick.is_some() {
            return self.step_turn_batch(TurnBatch::single(command));
        }
        self.step_campaign(command, false)
    }

    fn step_turn_batch(&mut self, batch: TurnBatch<GameCommand>) -> Result<(), Self::Error> {
        let simulation = self.campaign.simulation();
        for (slot, _) in batch.iter() {
            if simulation.participant_flight(slot).is_none() {
                return Err(CampaignBackendError::StepRejected {
                    message: format!("turn command addresses inactive human slot {slot}"),
                });
            }
        }
        if simulation.lockstep_tick.is_none() {
            let slot = usize::from(simulation.runtime().local_player_slot);
            return self.step_campaign(batch.commands.into_iter().nth(slot).flatten().unwrap_or_default(), false);
        }

        let mut commands = TurnBatch::default();
        for (slot, command) in batch.iter() {
            let spells = simulation.participant_spell_view(slot);
            commands.commands[slot] = Some(self.campaign_player_command_for(
                command,
                spells.as_ref().unwrap_or_else(|| simulation.shared_spells()),
            )?);
        }

        let mut candidate = self.campaign.clone();
        let simulation = candidate.simulation_mut();
        // HUD admission and palette requests belong to the presenting peer.
        simulation.configure_source_hud_tail(true, false);
        let mut menu_admission = [false; sim_session::PARTICIPANT_SLOT_COUNT];
        for (slot, command) in batch.iter() {
            simulation.with_human(slot, |simulation| {
                if command.surrender_player {
                    simulation.apply_source_surrender_input();
                }
                if let Some(action) = command.abandon_action {
                    menu_admission[slot] = simulation.prepare_source_menu_action(
                        action, commands.commands[slot].as_mut().expect("admitted command"),
                    );
                }
            });
        }
        simulation.step_outer_turn_batch(
            commands, simulation.source_speed_index(), self.flight_binding.tuning(),
            crate::campaign::TurnRollback::DiscardCampaign,
        );
        if let Some(message) = simulation.dispatch_events().iter().find_map(|event| match event {
            Mc2DispatchEvent::Error { message, .. } => Some(message.clone()),
            _ => None,
        }) {
            return Err(CampaignBackendError::StepRejected { message });
        }
        for (slot, command) in batch.iter() {
            if command.abandon_action.is_some() {
                simulation.with_human(slot, |simulation| {
                    simulation.finish_source_menu_action(command.abandon_action, menu_admission[slot]);
                });
            }
        }
        self.campaign = candidate;
        self.pending_hud_top_bar = None;
        self.pending_palette_brightness = None;
        Ok(())
    }

    fn step_discard_on_error(&mut self, command: Self::Command) -> Result<(), Self::Error> {
        if self.campaign.simulation().lockstep_tick.is_some() {
            return self.step_turn_batch(TurnBatch::single(command));
        }
        self.step_campaign(command, true)
    }

    fn paused_frame(&mut self) -> Result<(), Self::Error> {
        self.paused_frame_timed(0, false)
    }

    fn enter_pause(&mut self) {
        self.campaign.simulation_mut().clear_objective_textbox();
        self.replay_operations
            .push(crate::game_runtime::ReplayOperation::Pause);
    }

    fn presentation_frame(&mut self, notifications_visible: bool) {
        self.campaign
            .simulation_mut()
            .present_player_lifecycle_notifications(notifications_visible);
        self.replay_operations
            .push(crate::game_runtime::ReplayOperation::PresentationFrame {
                notifications_visible,
            });
    }

    fn paused_frame_timed(
        &mut self,
        elapsed_centiseconds: u32,
        show_objective: bool,
    ) -> Result<(), Self::Error> {
        if self.campaign.simulation().lockstep_tick.is_some() {
            // A local pause frame must leave shared time and RNG alone.
            self.pending_hud_top_bar = None;
            self.pending_palette_brightness = None;
            return Ok(());
        }
        let hud_admission = self.pending_hud_top_bar.or(self.hud_admission);
        let brightness = self.pending_palette_brightness;
        let mut candidate = self.campaign.clone();
        let palette_change = self.prepare_palette_candidate(&mut candidate, brightness);
        candidate.simulation_mut().configure_source_hud_tail(hud_admission.is_some(), hud_admission.is_none());
        candidate
            .simulation_mut()
            .advance_elapsed_centiseconds(elapsed_centiseconds);
        let admitted_objective =
            source_objective_input_admitted(candidate.simulation(), show_objective);
        candidate
            .simulation_mut()
            .apply_objective_input(admitted_objective);
        candidate.paused_frame();
        if let Some(message) = candidate.events().iter().find_map(|event| match event {
            Mc2DispatchEvent::Error { message, .. } => Some(message.clone()),
            _ => None,
        }) {
            return Err(CampaignBackendError::StepRejected { message });
        }
        if let Some(top_bar) = hud_admission { candidate.simulation_mut().finish_source_hud_frame(top_bar); }
        self.campaign = candidate;
        if let Some(brightness) = palette_change {
            self.palette_changes.push(Mc2PaletteChange { before_operation: self.replay_operations.len(), brightness, refade: false });
        }
        self.pending_palette_brightness = None;
        self.pending_hud_top_bar = None;
        if let Some(top_bar) = hud_admission { self.record_hud_admission(top_bar); }
        self.replay_operations
            .push(crate::game_runtime::ReplayOperation::PausedFrame {
                elapsed_centiseconds,
                show_objective,
            });
        Ok(())
    }

    fn reset_for_definition(&mut self, definition: &GameDefinition) -> Result<(), Self::Error> {
        if definition.package_graph_hash() != self.package_graph_hash
            || definition.artifact_graph_hash() != self.artifact_graph_hash
        {
            return Err(CampaignBackendError::PackageSubstitution);
        }
        let catalog = default_catalog().map_err(CampaignBackendError::Definition)?;
        let flight_binding = DefinitionFlightBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let fireball_binding = DefinitionFireballBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let speed_binding = DefinitionSpeedBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let goat_policy_binding = DefinitionGoatPolicyBinding::from_definition(definition)
            .map_err(CampaignBackendError::Definition)?;
        let fireball_projectile_asset = fireball_projectile_asset_reference(definition)?;
        definition
            .verify_semantic_variant_of(&self.package_base, &catalog)
            .map_err(CampaignBackendError::Definition)?;
        require_catalog_defaults(
            definition,
            &catalog,
            fireball_binding.is_some(),
            speed_binding.is_some(),
            goat_policy_binding.is_some(),
            fireball_projectile_asset.is_some(),
            !self.fireball_launch_sound_choices.is_empty(),
        )?;
        let fireball_launch_sound_id =
            selected_fireball_launch_sound(definition, &self.fireball_launch_sound_choices)?;
        let next_generation = self.campaign.generation().wrapping_add(1);
        let source_context = self.campaign.source_global_context();
        let hand_selection_flash_ticks = self.campaign.simulation().hand_selection_flash_ticks();
        let dynamic_lighting_enabled = self.dynamic_lighting_enabled();
        let help_enabled = self.help_enabled();
        let secret_announcement = self.campaign.simulation().secret_announcement().after_level_init();
        let retry_spell_book = self.mission_retry_requested().then(|| {
            let mut book = RetrySpellBook::from_campaign(&self.campaign);
            let simulation = self.campaign.simulation();
            let result = simulation.source_exit_result_byte();
            // Older replay prefixes never wrote objective bit 2. A save can
            // already be waiting at 0x0c when loaded, so the ABI retries it
            // before another source turn could publish the missing bit. Read
            // the completed objective without changing the verified old state.
            let player = usize::from(simulation.session.state.live.source_player_result.source_player_slot());
            let historical_completion = self.objective_result_start_operation > 0
                && result & 0x10 == 0
                && simulation.runtime().objectives.get(player).is_some_and(|objective| objective.is_level_end != 0);
            if (result & 2 != 0 || historical_completion) && simulation.mission_rewards().allows_experience() {
                // The outer source loop visits sub_6DB50(1, 0) before it
                // resolves retry bit 4, even when both result bits are set.
                for row in simulation.retry_completion_spell_progression() {
                    let family = usize::from(row.family);
                    book.persistent_experience[family] = row.persistent_experience;
                    book.unlocked_levels[family] = row.unlocked_tier;
                }
            }
            book
        });
        let mut campaign = self.package_campaign.clone();
        if let Some(book) = &retry_spell_book {
            book.install(&mut campaign).map_err(|error| CampaignBackendError::StepRejected { message: error.to_string() })?;
        }
        // The retry entry includes its carried spell book but remains the
        // unmodified package baseline for later reset or definition undo.
        let mut package_campaign = if retry_spell_book.is_some() {
            campaign.clone()
        } else {
            self.package_campaign.clone()
        };
        campaign.bind_hosted_world(definition).map_err(|error| {
            CampaignBackendError::Open(CampaignOpenError::Materialization(error))
        })?;
        campaign
            .apply_semantic_level_variant(
                definition
                    .level_definition()
                    .expect("campaign semantic variant retains its level definition"),
            )
            .map_err(|error| {
                CampaignBackendError::Open(CampaignOpenError::Materialization(error))
            })?;
        if let Some(binding) = goat_policy_binding {
            campaign.apply_enemy_goat_policy(binding);
        }
        if let Some(binding) = fireball_binding
            && let Some(binding) = binding.changed_from(&self.package_base).map_err(CampaignBackendError::Definition)?
        {
            campaign
                .apply_local_player_fireball_mana_cost(binding.mana_cost())
                .map_err(|error| {
                    CampaignBackendError::Open(CampaignOpenError::Materialization(error))
                })?;
        }
        if let Some(binding) = speed_binding {
            campaign.apply_speed_multipliers(binding.multipliers());
        }
        if let Some(source_sound_id) = fireball_launch_sound_id {
            campaign.apply_fireball_launch_sound(source_sound_id);
        }
        campaign.set_runtime_generation(next_generation);
        campaign
            .install_initial_source_global_context(source_context)
            .map_err(|error| {
                CampaignBackendError::Open(CampaignOpenError::Materialization(error))
            })?;
        package_campaign
            .install_initial_source_global_context(source_context)
            .map_err(|error| {
                CampaignBackendError::Open(CampaignOpenError::Materialization(error))
            })?;
        for owner in [&mut campaign, &mut package_campaign] {
            owner.simulation_mut().install_initial_hand_selection_flash(hand_selection_flash_ticks)
                .map_err(|message| CampaignBackendError::StepRejected { message })?;
        }
        campaign.simulation_mut().install_initial_secret_announcement(secret_announcement)
            .map_err(|error| CampaignBackendError::Open(CampaignOpenError::Materialization(error)))?;
        package_campaign.simulation_mut().install_initial_secret_announcement(secret_announcement)
            .map_err(|error| CampaignBackendError::Open(CampaignOpenError::Materialization(error)))?;
        self.rebind_carried_placements = campaign.definition().level_definition()
            != package_campaign.definition().level_definition();
        self.package_campaign = package_campaign;
        self.campaign = campaign;
        self.flight_binding = flight_binding;
        self.fireball_binding = fireball_binding;
        self.speed_binding = speed_binding;
        self.fireball_projectile_asset = fireball_projectile_asset;
        self.goat_policy_binding = goat_policy_binding;
        self.replay_operations.clear();
        self.global_context_changes.clear();
        self.dynamic_lighting_changes.clear();
        self.help_preference_changes.clear();
        self.hud_admission_changes.clear();
        self.palette_changes.clear();
        self.pending_palette_brightness = None;
        self.hud_admission = Some(true);
        self.fresh_help_profile_pending = false;
        self.hand_selection_flash_start_operation = None;
        self.goat_audio_start_operation = 0;
        self.wind_audio_start_operation = 0;
        self.building_audio_start_operation = 0;
        self.switch_occupancy_start_operation = Some(0);
        self.worm_body_health_start_operation = Some(0);
        self.economy_audio_start_operation = 0;
        self.possession_audio_start_operation = 0;
        self.source_results_start_operation = 0;
        self.spell_pickup_source_start_operation = 0;
        self.objective_result_start_operation = 0;
        self.authored_effect_tiers_start_operation = 0;
        self.recovery_admission_start_operation = 0;
        self.replay_legacy_recovery_admission = false;
        self.castle_revival_music_start_operation = 0;
        self.cave_physics_start_operation = 0;
        self.cave_flight_clearance_start_operation = 0;
        self.actor_collision_height_start_operation = 0;
        self.house_demolition_source_order_start_operation = 0;
        self.castle_economy_history = CastleEconomyHistory::fresh(self.castle_economy_history.shared_layouts_from.is_some());
        self.primary_visibility_changes.clear();
        self.voxel_mode_changes.clear();
        // Reset restores the constructor baseline. The persistent source-global
        // option then takes effect at the new replay's operation-zero boundary.
        self.set_dynamic_lighting_enabled(dynamic_lighting_enabled);
        self.set_help_enabled(help_enabled);
        Ok(())
    }
}


use super::{
    SourceProcessContext,
    Mc2GlobalContextChange,
    GlobalSpecialState,
    Mc2DynamicLightingChange,
    Mc2HelpPreferenceChange,
    Mc2HudAdmissionChange,
    Mc2PrimaryVisibilityChange,
    player_notifications,
};

impl Mc2CampaignBackend {
    fn campaign_snapshot_for(&self, slot: Option<usize>) -> CampaignSnapshot {
        let CampaignRenderObservation {
            tick,
            effect_head,
            player_pose,
            player_motion,
            player_vitals,
            source_menu_admission,
            return_to_title_requested,
            source_scoreboard,
            participant_notifications,
            player_wall_contact_counter,
            player_hand_selection_flash_ticks,
            source_top_status,
            player_immobilized_ticks,
            source_camera_pose,
            source_camera_fov,
            player_spells,
            spell_menu_has_any_spell,
            spell_menu_wizard_colors,
            spell_menu_panels_opaque,
            objective_progress,
            objective_textbox_ticks,
            objective_secret_announcement_record,
            exit_sequence_active,
            presentation_entities,
        } = self.render_observation_for(slot);
        let (state_hash, terrain_hash) = self.campaign.state_and_terrain_hashes();
        CampaignSnapshot {
            tick,
            effect_head,
            player_pose,
            player_motion,
            player_vitals,
            source_menu_admission,
            return_to_title_requested,
            source_scoreboard,
            participant_notifications,
            player_wall_contact_counter,
            player_hand_selection_flash_ticks,
            source_top_status,
            player_immobilized_ticks,
            source_camera_pose,
            source_camera_fov,
            player_spells,
            spell_menu_has_any_spell,
            spell_menu_wizard_colors,
            spell_menu_panels_opaque,
            objective_progress,
            objective_textbox_ticks,
            objective_secret_announcement_record,
            exit_sequence_active,
            presentation_entities,
            state_hash,
            terrain_hash,
            effect_journal_sha256: hex_digest(
                self.campaign.simulation.effect_journal().receipt().as_bytes(),
            ),
        }
    }

    /// Shared lockstep receipt for the current accepted turn.
    #[must_use]
    pub fn shared_gameplay_digest(&self) -> [u8; 32] {
        self.campaign.simulation().shared_gameplay_digest()
    }

    /// Bind the initial human roster and retain it across mission resets.
    pub fn configure_human_participants(&mut self, slots: &[u8]) -> Result<(), CampaignBackendError> {
        let mut campaign = self.campaign.clone();
        let mut package = self.package_campaign.clone();
        for owner in [&mut campaign, &mut package] {
            owner.simulation_mut().configure_human_participants(slots)
                .map_err(|message| CampaignBackendError::StepRejected { message })?;
        }
        self.campaign = campaign;
        self.package_campaign = package;
        Ok(())
    }

    /// Resolve an admitted slot to the session's opaque participant identity.
    pub fn human_participant(&self, slot: usize) -> Option<RuntimeParticipantId> {
        self.campaign.simulation().participant_flight(slot)?;
        self.participant(slot as u64)
    }

    fn slot_for_participant(&self, viewer: RuntimeParticipantId) -> Option<usize> {
        (0..sim_session::PARTICIPANT_SLOT_COUNT)
            .find(|&slot| self.human_participant(slot) == Some(viewer))
    }

    /// Select the default snapshot viewer for this peer.
    pub fn set_local_viewer(&mut self, viewer: RuntimeParticipantId) -> Result<(), CampaignBackendError> {
        let slot = self.slot_for_participant(viewer).ok_or_else(|| CampaignBackendError::StepRejected {
            message: "viewer is not an admitted human participant".into(),
        })?;
        self.viewer_slot = Some(slot);
        Ok(())
    }

    /// Select the viewer slot directly for multi-client co-op observation.
    pub fn set_viewer_slot(&mut self, slot: Option<usize>) -> Result<(), CampaignBackendError> {
        if let Some(slot) = slot
            && self.campaign.simulation().participant_flight(slot).is_none()
        {
            return Err(CampaignBackendError::StepRejected {
                message: format!("viewer slot {slot} is not an admitted human participant"),
            });
        }
        self.viewer_slot = slot;
        Ok(())
    }

    /// Configure a 2–4 player roster. Rule 3 assigns each wizard its own team.
    pub fn configure_coop_roster(
        &mut self,
        player_count: u8,
        friendly_fire_mode: u8,
    ) -> Result<Vec<u8>, CampaignBackendError> {
        let friendly_fire = match friendly_fire_mode {
            0 => sim_definition::FriendlyFireMode::Off,
            1 => sim_definition::FriendlyFireMode::Reduced25,
            2 | 3 => sim_definition::FriendlyFireMode::Full,
            other => {
                return Err(CampaignBackendError::StepRejected {
                    message: format!("invalid multiplayer rules {other}; expected 0..=3"),
                });
            }
        };
        let slots = self
            .campaign
            .simulation_mut()
            .configure_multiplayer_roster(player_count, friendly_fire, friendly_fire_mode == 3)
            .map_err(|message| CampaignBackendError::StepRejected { message })?;
        self.viewer_slot = None;
        Ok(slots)
    }


    // Live input uses a staged clone so a rejected step cannot mutate the
    // session. Replay owns an unpublished candidate and discards it on any
    // error, so it can advance the same rules directly in that candidate.
    fn step_campaign(&mut self, command: GameCommand, discard_on_error: bool) -> Result<(), CampaignBackendError> {
        let hud_admission = self.pending_hud_top_bar.or(self.hud_admission);
        let brightness = self.pending_palette_brightness;
        let mut player_command = self.campaign_player_command(&command)?;
        let brightness = brightness.map(|values| values[self.source_brightness_slot()]);
        let tuning = self.flight_binding.tuning();
        let mut staged = (!discard_on_error).then(|| self.campaign.clone());
        let candidate = match staged.as_mut() {
            Some(candidate) => candidate,
            None => &mut self.campaign,
        };
        let palette_change = brightness.and_then(|value| {
            if candidate.simulation().field_palette().source_brightness() == Some(value) {
                None
            } else {
                candidate.simulation_mut().bind_source_brightness(value);
                Some(value)
            }
        });
        candidate.simulation_mut().configure_source_hud_tail(hud_admission.is_some(), hud_admission.is_none());
        let show_objective =
            source_objective_input_admitted(candidate.simulation(), command.show_objective);
        candidate
            .simulation_mut()
            .apply_objective_input(show_objective);
        if command.surrender_player {
            candidate.simulation_mut().apply_source_surrender_input();
        }
        let menu_admitted = command.abandon_action.is_some_and(|action| {
            candidate
                .simulation_mut()
                .prepare_source_menu_action(action, &mut player_command)
        });
        candidate
            .simulation_mut()
            .advance_elapsed_centiseconds(command.elapsed_centiseconds);
        // Both the live transaction and the replay owner discard this
        // candidate on failure. The scheduler needs no second world copy.
        candidate.run_turn(
            player_command,
            candidate.simulation().source_speed_index(),
            tuning,
            crate::campaign::TurnRollback::DiscardCampaign,
        );
        if let Some(message) = candidate.events().iter().find_map(|event| match event {
            Mc2DispatchEvent::Error { message, .. } => Some(message.clone()),
            _ => None,
        }) {
            return Err(CampaignBackendError::StepRejected { message });
        }
        candidate
            .simulation_mut()
            .finish_source_menu_action(command.abandon_action, menu_admitted);
        if let Some(top_bar) = hud_admission { candidate.simulation_mut().finish_source_hud_frame(top_bar); }
        if let Some(candidate) = staged { self.campaign = candidate; }
        if let Some(brightness) = palette_change {
            self.palette_changes.push(Mc2PaletteChange { before_operation: self.replay_operations.len(), brightness, refade: false });
        }
        self.pending_palette_brightness = None;
        self.pending_hud_top_bar = None;
        if let Some(top_bar) = hud_admission { self.record_hud_admission(top_bar); }
        self.fresh_help_profile_pending = false;
        self.replay_operations
            .push(crate::game_runtime::ReplayOperation::Step { command });
        Ok(())
    }

    pub(crate) fn source_speed_action(&mut self, secondary: bool) -> Result<bool, crate::game_runtime::RuntimeTransitionError> {
        let mut candidate = self.campaign.clone();
        let admitted = candidate.simulation_mut().source_speed_action(secondary)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
        if !admitted { return Ok(false); }
        self.campaign = candidate;
        self.global_context_changes.push(Mc2GlobalContextChange {
            before_operation: self.replay_operations.len(), context: self.campaign.source_global_context(),
            hand_selection_flash_ticks: None, source_speed_index: None, speed_action: Some(secondary),
        });
        Ok(true)
    }

    pub(crate) fn source_brightness_slot(&self) -> usize {
        match self.campaign.simulation().canonical_terrain().map_type() {
            crate::native_world::MapType::Day => 0,
            crate::native_world::MapType::Night => 1,
            crate::native_world::MapType::Cave => 2,
        }
    }

    pub(crate) fn source_brightness_admitted(&self) -> bool {
        self.campaign.simulation().field_palette().brightness_admitted()
    }

    pub(super) fn prepare_palette_candidate(&self, candidate: &mut CampaignSession, brightness: Option<[u8; 3]>) -> Option<u8> {
        let value = brightness?[self.source_brightness_slot()];
        if candidate.simulation().field_palette().source_brightness() == Some(value) { return None; }
        candidate.simulation_mut().bind_source_brightness(value);
        Some(value)
    }

    pub(super) fn apply_palette_change(&mut self, change: Mc2PaletteChange) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        if change.brightness > 4 || (change.refade && !self.source_brightness_admitted()) {
            return Err(crate::game_runtime::RuntimeTransitionError::InvalidReplay { message: "source brightness request was not palette-admitted".into() });
        }
        if change.refade { self.campaign.simulation_mut().request_source_brightness(change.brightness); }
        else { self.campaign.simulation_mut().bind_source_brightness(change.brightness); }
        self.palette_changes.push(change);
        Ok(())
    }

    pub(crate) fn request_source_brightness(&mut self, brightness: u8) {
        self.campaign.simulation_mut().request_source_brightness(brightness);
        self.palette_changes.push(Mc2PaletteChange { before_operation: self.replay_operations.len(), brightness, refade: true });
    }

    pub(super) fn record_hud_admission(&mut self, top_bar: bool) {
        self.hud_admission = Some(top_bar);
        if self.hud_admission_changes.last().is_some_and(|change| change.top_bar == top_bar) { return; }
        self.hud_admission_changes.push(Mc2HudAdmissionChange {
            before_operation: self.replay_operations.len(), top_bar,
        });
    }
    pub(super) fn process_context(&self, source_player_names_visible: bool) -> SourceProcessContext {
        SourceProcessContext { shared: self.campaign.source_global_context(),
            hand_selection_flash_ticks: self.campaign.simulation().hand_selection_flash_ticks(),
            source_speed_index: self.campaign.simulation().source_speed_index(), source_player_names_visible }
    }

    pub(super) fn install_initial_hand_selection_flash(&mut self, ticks: [u8; 2])
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        for campaign in [&mut self.campaign, &mut self.package_campaign] {
            campaign.simulation_mut().install_initial_hand_selection_flash(ticks)
                .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
        }
        Ok(())
    }

    pub(super) fn install_initial_process_context(&mut self, context: SourceProcessContext)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        self.install_initial_source_context(context.shared)?;
        self.install_initial_hand_selection_flash(context.hand_selection_flash_ticks)
    }

    pub(crate) fn publish_display_notice(&mut self, minimap: bool)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation_mut().publish_display_notice(minimap)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
        self.replay_operations.push(crate::game_runtime::ReplayOperation::ToggleIconsMap);
        Ok(())
    }

    pub(crate) fn publish_panel_transparency_notice(&mut self, opaque: bool)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation_mut().publish_panel_transparency_notice(opaque)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
        self.replay_operations.push(crate::game_runtime::ReplayOperation::TogglePanelTransparency);
        Ok(())
    }

    pub(crate) fn publish_flat_shading_notice(&mut self, enabled: bool)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation_mut().publish_flat_shading_notice(enabled)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
        self.replay_operations.push(crate::game_runtime::ReplayOperation::ToggleFlatShading);
        Ok(())
    }

    pub(crate) fn publish_player_names_notice(&mut self, visible: bool)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation_mut().publish_player_names_notice(visible)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
        self.replay_operations.push(crate::game_runtime::ReplayOperation::PlayerNamesNotice { visible });
        Ok(())
    }

    pub(crate) fn prepare_graphics_notice(&self,action:crate::game_runtime::SourceGraphicsAction,enabled:bool)
        -> Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
            crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation().prepare_graphics_notice(action,enabled)
            .map_err(|message|crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {message})
    }
    pub(crate) fn commit_graphics_notice(&mut self,action:crate::game_runtime::SourceGraphicsAction,enabled:bool,
        notices:crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications)
    {
        self.campaign.simulation_mut().commit_graphics_notice(notices);
        self.replay_operations.push(crate::game_runtime::ReplayOperation::GraphicsNotice {action,enabled});
    }
    pub(crate) fn publish_graphics_notice(&mut self,action:crate::game_runtime::SourceGraphicsAction,enabled:bool)
        -> Result<(),crate::game_runtime::RuntimeTransitionError>
    {
        let notices=self.prepare_graphics_notice(action,enabled)?;
        self.commit_graphics_notice(action,enabled,notices);Ok(())
    }

    pub(crate) fn prepare_help_mode_notice(&self, enabled: bool)
        -> Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
            crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation().prepare_help_mode_notice(enabled)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })
    }

    pub(crate) fn commit_help_mode_notice(&mut self, enabled: bool,
        notices: crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.campaign.simulation_mut().commit_help_mode_notice(notices);
        self.replay_operations.push(crate::game_runtime::ReplayOperation::HelpModeNotice { enabled });
    }

    pub(crate) fn publish_help_mode_notice(&mut self, enabled: bool)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        let notices = self.prepare_help_mode_notice(enabled)?;
        self.commit_help_mode_notice(enabled, notices);
        Ok(())
    }

    pub(crate) fn prepare_flight_assistance_notice(&self, enabled: bool)
        -> Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
            crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation().prepare_flight_assistance_notice(enabled)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })
    }

    pub(crate) fn commit_flight_assistance_notice(&mut self, enabled: bool,
        notices: crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.campaign.simulation_mut().commit_flight_assistance_notice(notices);
        self.replay_operations.push(crate::game_runtime::ReplayOperation::FlightAssistanceNotice { enabled });
    }

    pub(crate) fn publish_flight_assistance_notice(&mut self, enabled: bool)
        -> Result<(), crate::game_runtime::RuntimeTransitionError>
    {
        let notices = self.prepare_flight_assistance_notice(enabled)?;
        self.commit_flight_assistance_notice(enabled, notices);
        Ok(())
    }

    pub(crate) fn prepare_source_audio_notice(&self,
        action: crate::game_runtime::preferences::SourceAudioAction, enabled: bool,
    ) -> Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
        crate::game_runtime::RuntimeTransitionError>
    {
        self.campaign.simulation().prepare_source_audio_notice(action, enabled)
            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })
    }

    pub(crate) fn commit_source_audio_notice(&mut self,
        action: crate::game_runtime::preferences::SourceAudioAction, enabled: bool,
        notices: crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.campaign.simulation_mut().commit_source_audio_notice(notices);
        self.replay_operations.push(crate::game_runtime::ReplayOperation::SourceAudioNotice { action, enabled });
    }

    pub(crate) fn publish_source_audio_notice(&mut self,
        action: crate::game_runtime::preferences::SourceAudioAction, enabled: bool,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        let notices = self.prepare_source_audio_notice(action, enabled)?;
        self.commit_source_audio_notice(action, enabled, notices);
        Ok(())
    }

    /// A completed native primary frame is a source input, not a client flag
    /// setter. Retain only changed identities at their exact replay boundary.
    pub fn acknowledge_primary_sprite_frame(
        &mut self,
        frame: &crate::day_indexed_frame::DayIndexedFrame,
        generation: u64,
    ) -> std::result::Result<(), String> {
        let (changed, animation_demands) = frame
            .apply_source_feedback(self.campaign.simulation_mut(), generation)
            .map_err(|error| error.to_string())?;
        self.retain_primary_visibility_change(frame.tick, changed, animation_demands);
        Ok(())
    }

    pub(super) fn retain_primary_visibility_change(&mut self, tick: u64, changed: Vec<(u16, u32)>, animation_demands: Vec<u16>) {
        if changed.is_empty() && animation_demands.is_empty() { return; }
        let boundary = self.replay_operations.len();
        if let Some(previous) = self.primary_visibility_changes.last_mut()
            .filter(|change| change.before_operation == boundary && change.tick == tick)
        {
            previous.identities.extend(changed);
            previous.identities.sort_unstable();
            previous.identities.dedup();
            previous.animation_demands.extend(animation_demands);
        } else {
            self.primary_visibility_changes.push(Mc2PrimaryVisibilityChange {
                before_operation: boundary, tick, identities: changed, animation_demands,
            });
        }
    }

    /// Source feedback issued after the most recent input. Older frames have already been consumed.
    pub fn pending_primary_visibility(&self) -> Option<&Mc2PrimaryVisibilityChange> {
        self.primary_visibility_changes.last().filter(|change| change.before_operation == self.replay_operations.len())
    }

    pub fn apply_primary_visibility_change(&mut self, tick: u64, identities: &[(u16, u32)], animation_demands: &[u16]) -> std::result::Result<(), String> {
        let handles = identities.iter().map(|&(source_slot, generation)|
            crate::campaign::source_arena::SourceEntityHandle { source_slot, generation }).collect::<Vec<_>>();
        let (changed, changing_demands) = self.campaign.simulation_mut()
            .apply_source_render_feedback(tick, &handles, animation_demands)?;
        self.retain_primary_visibility_change(tick, changed, changing_demands);
        Ok(())
    }

    #[must_use]
    pub fn dynamic_lighting_enabled(&self) -> bool {
        self.campaign
            .simulation()
            .source_arena()
            .dynamic_lighting_enabled
    }

    /// Retain changes at the boundary where source constructors will observe them.
    pub fn set_dynamic_lighting_enabled(&mut self, enabled: bool) {
        if self.dynamic_lighting_enabled() == enabled {
            return;
        }
        self.campaign.set_dynamic_lighting_enabled(enabled);
        let change = Mc2DynamicLightingChange {
            before_operation: self.replay_operations.len(),
            enabled,
        };
        self.dynamic_lighting_changes.push(change);
    }

    #[must_use]
    pub fn dynamic_lighting_change_count(&self) -> usize {
        self.dynamic_lighting_changes.len()
    }

    /// Restore only the policy and history changed by a rejected caller.
    pub fn restore_dynamic_lighting_after_rejection(&mut self, enabled: bool, change_count: usize) {
        self.campaign.set_dynamic_lighting_enabled(enabled);
        self.dynamic_lighting_changes.truncate(change_count);
    }

    #[must_use]
    pub fn help_enabled(&self) -> bool {
        self.campaign.simulation().help_enabled()
    }

    pub(super) fn initialize_fresh_help_preference(&mut self, enabled: bool) {
        self.set_help_enabled(enabled);
        self.fresh_help_profile_pending = true;
    }

    /// Synchronize the one late initial profile install on a fresh tick0
    /// owner. A cold replay, including v7, never receives this marker.
    pub fn hydrate_fresh_help_preference(&mut self, enabled: bool) {
        if !self.fresh_help_profile_pending || self.campaign.tick() != 0
            || !self.replay_operations.is_empty() { return; }
        self.set_help_enabled(enabled);
        self.fresh_help_profile_pending = false;
    }

    pub fn set_help_enabled(&mut self, enabled: bool) {
        if self.help_enabled() == enabled { return; }
        self.campaign.simulation_mut().set_help_enabled(enabled);
        self.help_preference_changes.push(Mc2HelpPreferenceChange {
            before_operation: self.replay_operations.len(), enabled,
        });
    }

    #[must_use]
    pub fn help_preference_change_count(&self) -> usize {
        self.help_preference_changes.len()
    }

    pub fn restore_help_after_rejection(&mut self, enabled: bool, change_count: usize) {
        self.campaign.simulation_mut().set_help_enabled(enabled);
        self.help_preference_changes.truncate(change_count);
    }

    pub(super) fn install_initial_mission_rewards(
        &mut self,
        policy: super::super::rewards::MissionRewards,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        for campaign in [&mut self.campaign, &mut self.package_campaign] {
            campaign
                .simulation_mut()
                .install_initial_mission_rewards(policy)
                .map_err(|message| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message }
                })?;
        }
        Ok(())
    }

    pub(super) fn install_initial_exit_route(
        &mut self,
        route: crate::world::portals::OrdinaryExitRoute,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        for campaign in [&mut self.campaign, &mut self.package_campaign] {
            campaign
                .simulation_mut()
                .install_initial_ordinary_exit_route(route)
                .map_err(|message| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message }
                })?;
        }
        Ok(())
    }

    pub(super) fn install_initial_secret_announcement(
        &mut self, state: super::super::objective_speech::SecretAnnouncementState,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        for campaign in [&mut self.campaign, &mut self.package_campaign] {
            campaign.simulation_mut().install_initial_secret_announcement(state)
                .map_err(|error| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message: error.to_string() })?;
        }
        Ok(())
    }

    /// Stage actual source main-loop statistics visits. Failed resolver
    /// publication must not consume the player byte or change a read query.
    pub(super) fn secret_announcement_after_statistics(&self) -> super::super::objective_speech::SecretAnnouncementState {
        let simulation = self.campaign.simulation();
        let mut state = simulation.secret_announcement();
        state.collect_statistics(super::super::objective_speech::source_statistics_visits(
            simulation.source_exit_result_byte(), self.campaign.definition().identity.internal_level,
        ));
        state
    }

    pub(super) fn install_initial_source_context(
        &mut self,
        context: GlobalSpecialState,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        self.campaign
            .install_initial_source_global_context(context)
            .map_err(
                |error| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: error.to_string(),
                },
            )?;
        self.package_campaign
            .install_initial_source_global_context(context)
            .map_err(
                |error| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: error.to_string(),
                },
            )?;
        Ok(())
    }

    pub(super) fn apply_source_context_change(&mut self, context: GlobalSpecialState) {
        self.apply_process_context_change(context, None, None);
    }

    pub(super) fn apply_process_context_change(&mut self, context: GlobalSpecialState, hand_selection_flash_ticks: Option<[u8; 2]>, source_speed_index: Option<u8>) {
        let source_speed_index = source_speed_index.filter(|speed| self.campaign.simulation().source_speed_index() != *speed);
        if self.campaign.source_global_context() == context && hand_selection_flash_ticks
            .is_none_or(|ticks| self.campaign.simulation().hand_selection_flash_ticks() == ticks)
            && source_speed_index.is_none_or(|speed| self.campaign.simulation().source_speed_index() == speed) {
            return;
        }
        self.campaign.apply_warm_source_global_context(context);
        if let Some(ticks) = hand_selection_flash_ticks {
            self.campaign.simulation_mut().apply_warm_hand_selection_flash(ticks);
        }
        if let Some(speed) = source_speed_index { self.campaign.simulation_mut().apply_process_speed_index(speed); }
        let mut change = Mc2GlobalContextChange {
            before_operation: self.replay_operations.len(),
            context,
            hand_selection_flash_ticks,
            source_speed_index,
            speed_action: None,
        };
        if self
            .global_context_changes
            .last()
            .is_some_and(|previous| previous.before_operation == change.before_operation && previous.speed_action.is_none())
        {
            let previous = self.global_context_changes.last_mut().expect("matched context boundary");
            if change.hand_selection_flash_ticks.is_none() {
                change.hand_selection_flash_ticks = previous.hand_selection_flash_ticks;
            }
            if change.source_speed_index.is_none() { change.source_speed_index = previous.source_speed_index; }
            *previous = change;
        } else {
            self.global_context_changes.push(change);
        }
    }

    pub fn speech_enabled(&self) -> bool {
        self.campaign.speech_enabled()
    }

    pub fn set_speech_enabled(&mut self, enabled: bool) {
        self.set_objective_presentation_preferences(
            enabled,
            self.campaign.show_foreign_objective_text(),
        );
    }

    pub fn show_foreign_objective_text(&self) -> bool {
        self.campaign.show_foreign_objective_text()
    }

    pub fn set_objective_presentation_preferences(
        &mut self,
        enabled: bool,
        show_foreign_text: bool,
    ) {
        if self.campaign.speech_enabled() != enabled
            || self.campaign.show_foreign_objective_text() != show_foreign_text
        {
            self.campaign.set_speech_enabled(enabled);
            self.campaign
                .set_show_foreign_objective_text(show_foreign_text);
            self.replay_operations
                .push(crate::game_runtime::ReplayOperation::SpeechPreference {
                    enabled,
                    show_foreign_text,
                });
        }
    }

    pub fn replay_operation_count(&self) -> usize {
        self.replay_operations.len()
    }

    pub fn restore_speech_preference_after_rejection(
        &mut self,
        enabled: bool,
        show_foreign_text: bool,
        operation_count: usize,
    ) {
        self.campaign.set_speech_enabled(enabled);
        self.campaign
            .set_show_foreign_objective_text(show_foreign_text);
        self.replay_operations.truncate(operation_count);
    }

    /// Borrow the one live campaign authority for compatibility presentation
    /// adapters.  This never exposes mutation or creates another session; the
    /// neutral [`GameSession`] remains the sole lifecycle and step owner.
    #[doc(hidden)]
    #[must_use]
    pub fn campaign_presentation_source(&self) -> &CampaignSession {
        &self.campaign
    }

    /// InGameLoop_47320 exits on bit 3. The outer source loop then gives
    /// bit 2 precedence over success, ordinary banishment and secret return.
    pub fn mission_retry_requested(&self) -> bool {
        self.campaign.simulation().source_exit_result_byte() & 0x0c == 0x0c
    }

    pub(crate) fn mark_mission_retry_entry(&mut self) {
        self.campaign.simulation_mut().mark_mission_retry_entry();
        self.package_campaign.simulation_mut().mark_mission_retry_entry();
    }

    pub(super) fn install_retry_spell_book(&mut self, book: &RetrySpellBook) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        let mut campaign = self.campaign.clone();
        let mut package = self.package_campaign.clone();
        let entry_definition = Arc::clone(if self.rebind_carried_placements {
            &package.definition
        } else {
            &campaign.definition
        });
        book.install_from(&mut campaign, entry_definition)?;
        book.install(&mut package)?;
        if let Some(binding) = self.fireball_binding
            && let Some(binding) = binding.changed_from(&self.package_base).map_err(|error| {
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message: error.to_string() }
            })?
        {
            campaign.apply_local_player_fireball_mana_cost(binding.mana_cost()).map_err(|error| {
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message: error.to_string() }
            })?;
        }
        self.campaign = campaign;
        self.package_campaign = package;
        Ok(())
    }

    /// Observe only the participant text domain, without projecting the world.
    #[must_use]
    pub fn participant_notifications(&self) -> Vec<sim_session::ParticipantNotification> {
        player_notifications::observe(self)
    }
}

#[cfg(test)]
mod lockstep_tests {
    use super::*;
    use crate::game_session::GameSession;
    use sim_session::{LateralControl, LongitudinalControl, SpellHand};
    use std::path::PathBuf;

    fn open(instance: u64) -> GameSession<Mc2CampaignBackend> {
        let root = std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2",
            ),
            PathBuf::from,
        );
        let definition = Arc::new(
            super::super::load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap(),
        );
        GameSession::open(&Mc2CampaignAdapter, definition, instance, Mc2CampaignInputs::new(root))
            .unwrap()
    }

    fn exercise_lockstep(slots: &[u8]) {
        let mut first = open(111);
        let mut second = open(222);
        for peer in [&mut first, &mut second] {
            peer.backend_mut().campaign.simulation_mut().seed_lockstep_wizards(slots);
        }
        let remote = usize::from(*slots.last().unwrap());
        let local_id = first.backend().human_participant(0).unwrap();
        let remote_id = second.backend().human_participant(remote).unwrap();
        first.backend_mut().set_local_viewer(local_id).unwrap();
        second.backend_mut().set_local_viewer(remote_id).unwrap();

        let digest = first.shared_gameplay_digest().unwrap();
        second.backend_mut().campaign.simulation_mut().perturb_viewer_feedback(remote);
        second.backend_mut().prepare_hud_frame(false);
        second.backend_mut().prepare_palette_frame([4, 3, 2]);
        second.paused_frame_timed(second.identity().guard(), 19, true).unwrap();
        assert_eq!(second.shared_gameplay_digest(), Some(digest));
        assert_ne!(first.snapshot().value.source_camera_pose, second.snapshot().value.source_camera_pose);
        assert_eq!(first.snapshot(), first.snapshot_for_participant(local_id));
        assert_eq!(second.snapshot(), second.snapshot_for_participant(remote_id));
        let mut invalid = TurnBatch::single(GameCommand::default());
        invalid.commands[2] = Some(GameCommand::default());
        assert!(first.step_turn_batch(first.identity().guard(), invalid).is_err());
        assert_eq!(first.shared_gameplay_digest(), Some(digest));

        let before: Vec<_> = slots.iter().map(|&slot| {
            let id = first.backend().human_participant(usize::from(slot)).unwrap();
            first.snapshot_for_participant(id).value
        }).collect();

        let mut fired = std::collections::BTreeSet::new();
        for tick in 1..=9 {
            let mut batch = TurnBatch::default();
            for (ordinal, &slot) in slots.iter().enumerate() {
                batch.commands[usize::from(slot)] = Some(GameCommand {
                    longitudinal: LongitudinalControl::Accelerate,
                    lateral: if ordinal % 2 == 0 { LateralControl::Positive } else { LateralControl::Negative },
                    roll_axis: -28 + ordinal as i8 * 17,
                    look_yaw: i16::from(slot) * 11,
                    cast_left: tick == 2 && ordinal > 0,
                    cast_right: tick == 3 && usize::from(slot) == remote,
                    ..GameCommand::default()
                });
            }
            let primary = first.step_turn_batch(first.identity().guard(), batch.clone()).unwrap();
            let secondary = second.step_turn_batch(second.identity().guard(), batch).unwrap();
            assert_eq!(primary.identity.tick, tick);
            assert_eq!(secondary.identity.tick, tick);
            assert_eq!(first.shared_gameplay_digest(), second.shared_gameplay_digest(), "tick {tick}");

            for (ordinal, &slot) in slots.iter().enumerate() {
                let slot = usize::from(slot);
                let a = first.snapshot_for_participant(first.backend().human_participant(slot).unwrap());
                let b = second.snapshot_for_participant(second.backend().human_participant(slot).unwrap());
                assert_eq!(a.value.player_pose, b.value.player_pose);
                assert_eq!(a.value.player_motion, b.value.player_motion);
                assert_eq!(a.value.player_vitals, b.value.player_vitals);
                assert_eq!(a.value.source_camera_pose, b.value.source_camera_pose);
                assert_eq!(a.value.player_spells, b.value.player_spells);
                let fireball = a.value.player_spells.iter()
                    .find(|spell| spell.id.as_str() == "spell.fireball").unwrap();
                assert_eq!(fireball.hand, SpellHand::Left);
                let shield = a.value.player_spells.iter()
                    .find(|spell| spell.id.as_str() == "spell.shield").unwrap();
                assert_eq!(shield.hand, if slot == remote { SpellHand::Right } else { SpellHand::None });
                if tick == 9 {
                    let pose = a.value.player_pose;
                    let start = before[ordinal].player_pose;
                    assert_ne!((pose.x, pose.y, pose.z), (start.x, start.y, start.z), "slot {slot} moved");
                    assert_ne!(a.value.source_camera_pose, before[ordinal].source_camera_pose);
                }
            }
            let simulation = first.backend().campaign.simulation();
            fired.extend(simulation.world_objects().fireball_projectiles().iter().map(|row| row.owner_entity_index));
            if tick == 3 {
                let spells = simulation.participant_spell_view(remote).unwrap();
                let shield = spells.shield_state();
                assert!(shield.is_some_and(|shield| shield.active_value > 0),
                    "remote Shield after the right-hand cast, mana {}: {shield:?}", spells.player_mana());
            }
            assert_ne!(primary.value.player_pose, secondary.value.player_pose);
            assert_ne!(primary.value.player_vitals, secondary.value.player_vitals);
            assert_ne!(primary.value.player_spells, secondary.value.player_spells);
        }
        let simulation = first.backend().campaign.simulation();
        let expected_casts = slots[1..].iter()
            .map(|&slot| simulation.participant_flight(usize::from(slot)).unwrap().0.entity_index)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(expected_casts.is_subset(&fired), "expected Fireball owners {expected_casts:?}, fired by {fired:?}");
        assert!(!fired.contains(&simulation.state.entity_index));
        second.backend_mut().campaign.simulation_mut().perturb_remote_flight(remote);
        assert_ne!(first.shared_gameplay_digest(), second.shared_gameplay_digest());
    }

    #[test]
    fn multi_human_two_sparse_slots_lockstep() {
        exercise_lockstep(&[0, 7]);
    }

    #[test]
    fn multi_human_four_sparse_slots_lockstep() {
        exercise_lockstep(&[0, 3, 5, 7]);
    }

    #[test]
    fn multi_human_single_slot_batch_preserves_legacy_receipts() {
        let mut legacy = open(333);
        let mut batched = open(333);
        for ordinal in 0..12 {
            let command = GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                cast_left: ordinal == 3,
                ..GameCommand::default()
            };
            assert_eq!(
                legacy.step(legacy.identity().guard(), command.clone()).unwrap(),
                batched.step_turn_batch(batched.identity().guard(), TurnBatch::single(command)).unwrap(),
            );
            assert_eq!(legacy.shared_gameplay_digest(), batched.shared_gameplay_digest());
        }
    }
}
