

    #[test]
    fn campaign_backend_carried_fireball_hits_one_real_level_three_dragon_row_through_public_command()
     {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let compatibility = session.backend_mut().campaign.simulation_mut();
        compatibility
            .apply_carried_spell_families(&[0, 2], Some(0))
            .unwrap();
        build_real_level_three_carried_castle_for_test(&mut session);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .unwrap();
        assert_eq!(level_three_dragon_fireball_targets(&session).len(), 34);

        let root_slot = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .min_by_key(|target| target.source_slot)
            .expect("one real guardian root remains current")
            .source_slot;
        let holder = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[0];
        let mut receipt = None;
        let mut observed_player_dodges = BTreeSet::new();
        let body_slots = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .filter(|target| target.root_slot == root_slot && target.source_slot != root_slot)
            .map(|target| target.source_slot)
            .collect::<BTreeSet<_>>();
        assert_eq!(body_slots.len(), 16);
        for _ in 0..4 {
            let outcome = fire_real_player_fireball_at_level_three_dragon_with_boundary_for_test(
                &mut session,
                Some(root_slot),
                &mut observed_player_dodges,
                true,
                true,
            );
            if let DragonFireballCastOutcome::Damage(receipts) = outcome {
                receipt = Some(receipts);
                break;
            }
        }
        let receipt = receipt.expect("one public carried Fireball reaches a real Dragon row");
        assert!(receipt.iter().any(|receipt| body_slots.contains(&receipt.source_slot)),
            "the actual public hit must include a Dragon body row");
        assert!(!receipt.is_empty());
        assert!(receipt.iter().all(|receipt| {
            receipt.life_after
                == receipt
                    .life_before
                    .wrapping_sub(crate::spells::fireball::FIREBALL_PAYLOAD)
        }));
        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.shared_spells().player_entity().life >= 0);
        assert_eq!(
            compatibility
                .shared_spells()
                .local_player()
                .enabled_spell_holders[0],
            holder
        );
        assert!(compatibility.world_objects().player_death_markers().is_empty());

    }

    /// Resume one bounded public-command exchange after the production replay
    /// loader has verified a retained failure state. This is diagnostic only;
    /// the complete guardian driver still owns objective/death/reclaim proof.
    pub(crate) fn continue_guardian_public_exchange_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> bool {
        let root_slot = level_three_dragon_fireball_targets(session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot && target.life >= 0)
            .min_by_key(|target| target.source_slot)
            .expect("retained guardian failure has a current living root")
            .source_slot;
        let outcome = fire_real_player_fireball_at_level_three_dragon_for_test(
            session,
            Some(root_slot),
            &mut BTreeSet::new(),
            false,
        );
        eprintln!(
            "replayed guardian exchange: root={root_slot} tick={} outcome={outcome:?}",
            session.identity().tick,
        );
        matches!(outcome, DragonFireballCastOutcome::Damage(_))
    }

    #[derive(Default)]
    pub(crate) struct GuardianReplayObservationsForTest {
        roots: Vec<crate::native_world::ImportedCreature>,
        mana_by_source: BTreeMap<u16, i32>,
        generation_by_source: BTreeMap<u16, u32>,
        root_by_source: BTreeMap<u16, u16>,
        actions_by_root: BTreeMap<u16, BTreeSet<u8>>,
        damage_by_root: BTreeMap<u16, BTreeSet<u16>>,
        output_event_start: Option<usize>,
        previous_targets: Vec<DragonFireballTarget>,
        player_projectiles: BTreeSet<(u16, u32)>,
        corroborated_player_recipients: BTreeSet<(u16, u32)>,
    }

    pub(crate) struct VerifiedGuardianReplayHistoryForTest {
        pub(super) frontier: CampaignSnapshot,
        pub(super) observations: GuardianReplayObservationsForTest,
    }

    impl GuardianReplayObservationsForTest {
        pub(super) fn observe(&mut self, session: &GameSession<Mc2CampaignBackend>) {
            let compatibility = session.backend().campaign.simulation();
            let economy = compatibility.world_objects();
            let player = compatibility.state.entity_index;
            if self.roots.is_empty() {
                let mut roots = economy
                    .authored_class5()
                    .iter()
                    .filter(|root| root.model == 0 && [141, 142].contains(&root.authored_index))
                    .copied()
                    .collect::<Vec<_>>();
                roots.sort_unstable_by_key(|root| root.authored_index);
                if roots.len() != 2 {
                    return;
                }
                assert_eq!(
                    roots
                        .iter()
                        .map(|root| root.authored_index)
                        .collect::<Vec<_>>(),
                    [141, 142]
                );
                for root in &roots {
                    assert!(root.active && root.life == root.max_life);
                    let root_slot = root.source_entity_index;
                    self.mana_by_source.insert(root_slot, root.mana);
                    self.generation_by_source
                        .insert(root_slot, economy.slot_generation(root_slot));
                    self.root_by_source.insert(root_slot, root_slot);
                    let parts = economy
                        .authored_dragon_parts()
                        .iter()
                        .filter(|part| part.entity_id == root_slot)
                        .collect::<Vec<_>>();
                    assert_eq!(
                        parts.len(),
                        16,
                        "replay must observe the actual complete Dragon constructor"
                    );
                    for part in parts {
                        assert_eq!(part.root_authored_index, root.authored_index);
                        assert!(part.active && part.life == part.max_life);
                        assert!(
                            self.mana_by_source
                                .insert(part.source_entity_index, part.mana)
                                .is_none()
                        );
                        self.generation_by_source.insert(
                            part.source_entity_index,
                            economy.slot_generation(part.source_entity_index),
                        );
                        self.root_by_source
                            .insert(part.source_entity_index, root_slot);
                    }
                }
                assert_eq!(self.mana_by_source.len(), 34);
                self.output_event_start = Some(economy.events().len());
                self.roots = roots;
            }
            for root in &self.roots {
                if let Some(current) = economy.authored_class5().iter().find(|current| {
                    current.authored_index == root.authored_index
                        && current.source_entity_index == root.source_entity_index
                        && economy.slot_generation(current.source_entity_index)
                            == self.generation_by_source[&root.source_entity_index]
                }) {
                    self.actions_by_root
                        .entry(root.source_entity_index)
                        .or_default()
                        .insert(current.action);
                }
            }
            // Use the same live producer/impact/mailbox and source250 delta
            // attribution as the ordinary Guardian exchange. Retain only
            // original generation-qualified recipients, never reused slots.
            self.player_projectiles.extend(
                economy
                    .fireball_projectiles()
                    .iter()
                    .filter(|projectile| {
                        projectile.owner_entity_index == player
                            && projectile.source_subspell_index
                                == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    })
                    .map(|projectile| {
                        (
                            projectile.source_entity_index,
                            economy.slot_generation(projectile.source_entity_index),
                        )
                    }),
            );
            let current_targets = level_three_dragon_fireball_targets_from_economy(economy);
            let mut current_recipients = BTreeSet::new();
            for impact in economy.model17_spawned_children().iter().filter(|impact| {
                impact.source_class == 10
                    && impact.model == 0
                    && impact.parent_entity_id == player
                    && impact.subspell_index == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && self.player_projectiles.contains(&(
                        impact.parent_entity_index,
                        economy.slot_generation(impact.parent_entity_index),
                    ))
            }) {
                current_recipients.extend(
                    level_three_dragon_targets_at_impact(&current_targets, impact.position)
                        .into_iter()
                        .map(|target| (target.source_slot, target.generation)),
                );
            }
            current_recipients.extend(
                economy
                    .authored_class5()
                    .iter()
                    .filter(|root| {
                        root.pending_word_0x62 == player
                            && economy.authored_class5_runtime().iter().any(|runtime| {
                                runtime.source_entity_index == root.source_entity_index
                                    && runtime.pending_damage
                                        == crate::spells::fireball::FIREBALL_PAYLOAD
                            })
                    })
                    .map(|root| {
                        (
                            root.source_entity_index,
                            economy.slot_generation(root.source_entity_index),
                        )
                    }),
            );
            current_recipients.extend(
                economy
                    .authored_dragon_parts()
                    .iter()
                    .filter(|part| {
                        part.pending_word_0x62 == player
                            && part.pending_damage == crate::spells::fireball::FIREBALL_PAYLOAD
                    })
                    .map(|part| {
                        (
                            part.source_entity_index,
                            economy.slot_generation(part.source_entity_index),
                        )
                    }),
            );
            // Corroboration belongs to this consumption boundary, not every
            // later root adoption in the same source-slot generation.
            let recipients = self
                .corroborated_player_recipients
                .union(&current_recipients)
                .copied()
                .collect::<BTreeSet<_>>();
            for prior in &self.previous_targets {
                let Some(current) = current_targets.iter().find(|current| {
                    current.source_slot == prior.source_slot
                        && current.generation == prior.generation
                }) else {
                    continue;
                };
                if self.generation_by_source.get(&current.source_slot) != Some(&current.generation)
                    || !recipients.contains(&(current.source_slot, current.generation))
                {
                    continue;
                }
                if level_three_direct_dragon_damage_attribution_for_test(
                    *prior,
                    *current,
                    &current_targets,
                    player,
                    &recipients,
                ) == Some(DragonDamageAttribution::Player)
                {
                    assert_eq!(
                        current.life,
                        prior
                            .life
                            .wrapping_sub(crate::spells::fireball::FIREBALL_PAYLOAD)
                    );
                    let root_slot = self.root_by_source[&current.source_slot];
                    self.damage_by_root
                        .entry(root_slot)
                        .or_default()
                        .insert(current.source_slot);
                }
            }
            self.corroborated_player_recipients = current_recipients;
            self.previous_targets = current_targets;
        }
    }

    pub(crate) fn resume_verified_level_three_guardians_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        history: VerifiedGuardianReplayHistoryForTest,
    ) {
        assert_eq!(
            session.backend().snapshot(),
            history.frontier,
            "historical Guardian proof belongs only to its verified replay frontier"
        );
        drive_level_three_guardians_with_history_for_test(session, Some(history.observations));
    }

    /// A historical save supplies semantic inputs only here. Its old state
    /// receipts are never accepted, edited or resealed. Execute a new current
    /// session and construct a new save from its actual production snapshot;
    /// only the normal loader may verify and publish that fresh execution.
    pub(crate) fn execute_historical_input_trace_as_current_replay_for_test(
        resolver: &Mc2RuntimePackageResolver,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        runtime_guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<
        (
            crate::game_runtime::RuntimeIdentity,
            VerifiedGuardianReplayHistoryForTest,
        ),
        Mc2CampaignReplaySaveError,
    > {
        use crate::game_runtime::{ReplayOperation, RestorePlayingError};

        runtime
            .preflight_title_transition(runtime_guard)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        if bytes.len() > MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "historical input trace exceeds the existing byte bound".to_owned(),
            });
        }
        let trace: Mc2CampaignReplaySave = serde_json::from_slice(bytes).map_err(|error| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: format!("historical input trace JSON is invalid: {error}"),
            }
        })?;
        // Verify the retained input envelope's integrity, not its old runtime
        // state. Current normal load continues to require every old receipt.
        if !trace.verify() || trace.operations.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "historical input trace contract, digest or operation bound is invalid"
                    .to_owned(),
            });
        }
        trace
            .definition
            .verify_identity()
            .map_err(Mc2CampaignReplaySaveError::Definition)?;
        let flow = trace.definition.runtime_flow().ok_or_else(|| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "historical input trace definition has no semantic runtime flow"
                    .to_owned(),
            }
        })?;
        let package = resolver.package(flow.bound_level_id()).ok_or_else(|| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "historical input trace has no installed current package".to_owned(),
            }
        })?;
        let catalog = default_catalog().map_err(Mc2CampaignReplaySaveError::Definition)?;
        trace
            .definition
            .verify_semantic_variant_of(&package.definition, &catalog)
            .map_err(Mc2CampaignReplaySaveError::Definition)?;
        let mut current = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(trace.definition),
            session_id,
            package.inputs.clone(),
        )
        .map_err(|error| {
            Mc2CampaignReplaySaveError::Restore(RestorePlayingError::Session(error))
        })?;
        current
            .backend_mut()
            .apply_semantic_spell_carry(&trace.semantic_spell_carry)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        current.backend_mut().install_initial_secret_announcement(trace.initial_secret_announcement)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        let mut display_settings = trace.initial_display_settings.resolve(package.selection.map_type_id == 2);
        for (operation_index, operation) in trace.operations.into_iter().enumerate() {
            let guard = current.identity().guard();
            match operation {
                ReplayOperation::DebugCheat { cheat } => {
                    current
                        .backend_mut()
                        .debug_command(cheat)
                        .map_err(|message| {
                            Mc2CampaignReplaySaveError::Runtime(
                                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                                    message,
                                },
                            )
                        })?;
                }
                ReplayOperation::ToggleIconsMap => {
                    display_settings = display_settings.toggled();
                    current.backend_mut().publish_display_notice(display_settings.minimap)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::TogglePanelTransparency => {
                    display_settings.panels_opaque = !display_settings.panels_opaque;
                    current.backend_mut().publish_panel_transparency_notice(display_settings.panels_opaque)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::ToggleFlatShading => {
                    display_settings.flat_shading = !display_settings.flat_shading;
                    current.backend_mut().publish_flat_shading_notice(display_settings.flat_shading)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::PlayerNamesNotice { visible } => {
                    current.backend_mut().publish_player_names_notice(visible)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::SourceAudioNotice { action, enabled } => {
                    current.backend_mut().publish_source_audio_notice(action, enabled)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::FlightAssistanceNotice { enabled } => {
                    current.backend_mut().publish_flight_assistance_notice(enabled)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::HelpModeNotice { enabled } => {
                    current.backend_mut().publish_help_mode_notice(enabled)
                        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::GraphicsNotice {action,enabled}=>{
                    current.backend_mut().publish_graphics_notice(action,enabled).map_err(Mc2CampaignReplaySaveError::Runtime)?;
                }
                ReplayOperation::PresentationFrame { notifications_visible } => {
                    current.presentation_frame(guard, notifications_visible).map_err(|error| {
                        Mc2CampaignReplaySaveError::Restore(RestorePlayingError::Transition(
                            crate::game_runtime::RuntimeTransitionError::SessionGuard(Box::new(error)),
                        ))
                    })?;
                }
                ReplayOperation::Pause => {
                    current.backend_mut().enter_pause();
                    continue;
                }
                ReplayOperation::SpeechPreference {
                    enabled,
                    show_foreign_text,
                } => {
                    current
                        .backend_mut()
                        .set_objective_presentation_preferences(enabled, show_foreign_text);
                    continue;
                }
                ReplayOperation::Step { command } => {
                    current.step(guard, command).map_err(|error| {
                        Mc2CampaignReplaySaveError::Restore(RestorePlayingError::ReplayStep {
                            command_index: operation_index,
                            error,
                        })
                    })?;
                }
                ReplayOperation::PausedFrame {
                    elapsed_centiseconds,
                    show_objective,
                } => {
                    current
                        .paused_frame_timed(guard, elapsed_centiseconds, show_objective)
                        .map_err(|error| {
                            Mc2CampaignReplaySaveError::Restore(
                                RestorePlayingError::ReplayPausedFrame {
                                    operation_index,
                                    error,
                                },
                            )
                        })?;
                }
            }
            let compatibility = current.backend().campaign.simulation();
            if compatibility.shared_spells().player_entity().life < 0
                || compatibility
                    .world_objects()
                    .player_death_markers()
                    .iter()
                    .any(|marker| {
                        marker.trigger_player_entity_index
                            == compatibility.shared_spells().player_entity().index
                    })
                || current.backend().campaign.events().iter().any(|event| {
                    matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                })
            {
                return Err(Mc2CampaignReplaySaveError::InvalidSave {
                    message: format!(
                        "historical input trace produced an unsafe current execution at operation {operation_index}, tick {}, player_life {}, dispatch_errors {:?}",
                        current.identity().tick,
                        compatibility.shared_spells().player_entity().life,
                        current
                            .backend()
                            .campaign
                            .events()
                            .iter()
                            .filter(|event| matches!(
                                event,
                                crate::native_world::Mc2DispatchEvent::Error { .. }
                            ))
                            .take(8)
                            .collect::<Vec<_>>()
                    ),
                });
            }
        }
        let actual = current.backend().snapshot();
        let mut fresh = Mc2CampaignReplaySave::new(
            trace.paused,
            current.definition().as_ref().clone(),
            current
                .backend()
                .initial_semantic_spell_carry()
                .map_err(Mc2CampaignReplaySaveError::Runtime)?,
            trace.completed_levels.clone().unwrap_or_default(),
            current.backend().replay_operations.clone(),
            &actual,
        );
        fresh.hud_admission_changes = current.backend().hud_admission_changes.clone();
        fresh.receipt_sha256 = fresh.compute_receipt_sha256();
        let fresh_bytes = serde_json::to_vec(&fresh).map_err(|error| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: format!("cannot serialize fresh current execution: {error}"),
            }
        })?;
        eprintln!(
            "historical input trace freshly executed: tick={} state_hash={} retained_old_state_hash={} (old receipts were not verified)",
            actual.tick, actual.state_hash, trace.expected_state_hash
        );
        // This performs a second independent current execution, all existing
        // exact final receipt checks and atomic publication. No history from
        // the unverified historical envelope escapes this normal loader.
        resolver.load_replay_observing_guardians_for_test(
            runtime,
            runtime_guard,
            session_id,
            &fresh_bytes,
        )
    }

    #[test]
    fn campaign_backend_historical_inputs_execute_fresh_and_keep_stale_receipts_rejected() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut original = GameSession::open(
            &Mc2CampaignAdapter,
            definition.clone(),
            341,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        for _ in 0..2 {
            original
                .step(
                    guard(&original),
                    GameCommand {
                        longitudinal: LongitudinalControl::Accelerate,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        }
        let expected = original.backend().snapshot();
        let mut save = Mc2CampaignReplaySave::new(
            false,
            definition.as_ref().clone(),
            original.backend().initial_semantic_spell_carry().unwrap(),
            Vec::new(),
            original.backend().replay_operations.clone(),
            &expected,
        );
        // A second actual tiny execution supplies genuine receipts at the
        // same tick for different inputs. Pair those stale receipts with the
        // first trace's commands; no retained capture is edited or resealed.
        let mut alternate = GameSession::open(
            &Mc2CampaignAdapter,
            definition.clone(),
            346,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        for _ in 0..2 {
            alternate
                .step(guard(&alternate), GameCommand::default())
                .unwrap();
        }
        let alternate_snapshot = alternate.backend().snapshot();
        assert_eq!(alternate_snapshot.tick, expected.tick);
        assert_ne!(alternate_snapshot.state_hash, expected.state_hash);
        let mut stale_save = Mc2CampaignReplaySave::new(
            false,
            definition.as_ref().clone(),
            original.backend().initial_semantic_spell_carry().unwrap(),
            Vec::new(),
            original.backend().replay_operations.clone(),
            &alternate_snapshot,
        );
        for candidate in [&mut save, &mut stale_save] {
            candidate.hud_admission_changes = original.backend().hud_admission_changes.clone();
            candidate.receipt_sha256 = candidate.compute_receipt_sha256();
        }
        let stale = serde_json::to_vec(&stale_save).unwrap();
        let valid = serde_json::to_vec(&save).unwrap();
        assert_ne!(stale, valid);
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(&root),
        ])
        .unwrap();
        let assert_old_rejected = |runtime_id| {
            let mut rejected = crate::game_runtime::GameRuntime::title(runtime_id).unwrap();
            let before = rejected.identity();
            assert!(matches!(
                resolver.load_replay(&mut rejected, before.guard(), runtime_id, &stale),
                Err(Mc2CampaignReplaySaveError::Restore(
                    crate::game_runtime::RestorePlayingError::Transition(
                        crate::game_runtime::RuntimeTransitionError::InvalidReplay { .. }
                    )
                ))
            ));
            assert_eq!(rejected.identity(), before);
            assert!(rejected.session().is_none());
        };
        assert_old_rejected(342);
        let mut current = crate::game_runtime::GameRuntime::title(343).unwrap();
        let current_guard = current.identity().guard();
        let (identity, history) = execute_historical_input_trace_as_current_replay_for_test(
            &resolver,
            &mut current,
            current_guard,
            343,
            &stale,
        )
        .unwrap();
        assert_eq!(identity.mode, crate::game_runtime::RuntimeMode::Playing);
        assert_eq!(current.session().unwrap().identity().tick, 2);
        assert_eq!(current.session().unwrap().backend().snapshot(), expected);
        assert_eq!(history.frontier, expected);
        // The normal loader must still reject the original bytes afterward.
        assert_old_rejected(344);
        let fresh_bytes = resolver.save_replay(&current).unwrap();
        let mut restored = crate::game_runtime::GameRuntime::title(345).unwrap();
        let restored_guard = restored.identity().guard();
        resolver
            .load_replay(&mut restored, restored_guard, 345, &fresh_bytes)
            .unwrap();
        assert_eq!(restored.session().unwrap().backend().snapshot(), expected);
    }

    #[test]
    fn campaign_backend_observed_replay_verifies_receipts_before_history_publication() {
        use crate::game_runtime::{CampaignMenuCommand, GameRuntime};
        let root = level_three_descriptor_fixture_path();
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(&root),
        ]).unwrap();
        let level_id = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap()
            .runtime_flow().unwrap().bound_level_id().clone();
        let mut original = GameRuntime::title(337).unwrap();
        let title = original.identity().guard();
        let loading = resolver.new_game(&mut original, title).unwrap();
        let map = resolver.show_new_game_map(&mut original, loading.guard()).unwrap();
        let available = resolver.campaign_menu_command(&mut original, map.guard(), CampaignMenuCommand::UnlockAllMissions).unwrap();
        let selected = resolver.campaign_menu_command(&mut original, available.guard(), CampaignMenuCommand::SelectMission { level_id }).unwrap();
        let loading = resolver.campaign_menu_command(&mut original, selected.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut original, loading.guard(), 337).unwrap();
        let session = original.session_mut().unwrap();
        for _ in 0..2 {
            session.step(guard(session), GameCommand::default()).unwrap();
        }
        let bytes = resolver.save_replay(&original).unwrap();
        let mut normal = crate::game_runtime::GameRuntime::title(337).unwrap();
        let normal_guard = normal.identity().guard();
        resolver
            .load_replay(&mut normal, normal_guard, 337, &bytes)
            .unwrap();
        assert_eq!(
            normal.session().unwrap().backend().snapshot(),
            original.session().unwrap().backend().snapshot()
        );
        let mut observed = crate::game_runtime::GameRuntime::title(338).unwrap();
        let observed_guard = observed.identity().guard();
        let mut ticks = Vec::new();
        resolver
            .load_replay_observed(&mut observed, observed_guard, 338, &bytes, |candidate| {
                ticks.push(candidate.identity().tick)
            })
            .unwrap();
        assert_eq!(ticks, [0, 1, 2]);
        assert_eq!(
            normal.session().unwrap().backend().snapshot(),
            observed.session().unwrap().backend().snapshot()
        );
        let mut rejected = crate::game_runtime::GameRuntime::title(339).unwrap();
        let before = rejected.identity();
        let wrong_receipt = Mc2RuntimePackageResolver::corrupt_save_expected_state_for_test(&bytes);
        assert!(matches!(
            resolver.load_replay_observing_guardians_for_test(
                &mut rejected,
                before.guard(),
                339,
                &wrong_receipt,
            ),
            Err(Mc2CampaignReplaySaveError::Restore(
                crate::game_runtime::RestorePlayingError::Transition(
                    crate::game_runtime::RuntimeTransitionError::InvalidReplay { .. }
                )
            ))
        ));
        assert_eq!(rejected.identity(), before);
        assert!(rejected.session().is_none());
    }

    pub(crate) fn drive_real_level_three_guardian_dragons_to_reveal_entrance_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        drive_level_three_guardians_with_history_for_test(session, None);
    }

    fn drive_level_three_guardians_with_history_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        history: Option<GuardianReplayObservationsForTest>,
    ) {
        const DRAGON_AUTHORED_ROWS: [u16; 2] = [141, 142];
        const DRAGON_MODEL: u8 = 0;
        const DRAGON_PART_COUNT: usize = 16;
        const DRAGON_PRE_KILL_ACTION: u8 = 4;
        const DRAGON_KILL_ACTION: u8 = 5;
        const REQUIRED_PUBLIC_HITS: usize = 17;
        const MAX_PUBLIC_CASTS_PER_DRAGON: usize = REQUIRED_PUBLIC_HITS * 4;

        if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[0] != 2 {
            drive_real_level_three_skeleton_horde_to_guardian_dragons_for_test(session);
        }
        build_real_level_three_carried_castle_for_test(session);
        let dragons_already_materialized = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|source| DRAGON_AUTHORED_ROWS.contains(&source.authored_index))
            .count()
            == DRAGON_AUTHORED_ROWS.len();
        if history.is_none() && !dragons_already_materialized {
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            assert!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(
                        event,
                        crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot: 127,
                            group: 1,
                            authored_indices,
                            ..
                        } if authored_indices.as_ref() == DRAGON_AUTHORED_ROWS
                    ))
            );
        }
        let compatibility = session.backend().campaign.simulation();
        let mut dragon_roots = history.as_ref().map_or_else(
            || {
                compatibility
                    .world_objects()
                    .authored_class5()
                    .iter()
                    .filter(|source| source.model == DRAGON_MODEL)
                    .copied()
                    .collect::<Vec<_>>()
            },
            |history| history.roots.clone(),
        );
        dragon_roots.sort_unstable_by_key(|source| source.authored_index);
        assert_eq!(
            dragon_roots
                .iter()
                .map(|source| source.authored_index)
                .collect::<Vec<_>>(),
            DRAGON_AUTHORED_ROWS
        );
        let dragon_source_slots = dragon_roots
            .iter()
            .map(|source| source.source_entity_index)
            .collect::<Vec<_>>();
        let mut expected_death_sources = BTreeSet::new();
        let mut expected_mana_by_source = BTreeMap::new();
        if let Some(history) = &history {
            assert_eq!(history.generation_by_source.len(), 34);
            assert_eq!(history.root_by_source.len(), 34);
            expected_death_sources.extend(history.mana_by_source.keys().copied());
            expected_mana_by_source = history.mana_by_source.clone();
        } else {
            for root in &dragon_roots {
                let root_slot = root.source_entity_index;
                expected_death_sources.insert(root_slot);
                expected_mana_by_source.insert(root_slot, root.mana);
                let body_rows = compatibility
                    .world_objects()
                    .authored_dragon_parts()
                    .iter()
                    .filter(|part| part.entity_id == root_slot)
                    .copied()
                    .collect::<Vec<_>>();
                assert_eq!(body_rows.len(), DRAGON_PART_COUNT);
                for part in body_rows {
                    expected_death_sources.insert(part.source_entity_index);
                    expected_mana_by_source.insert(part.source_entity_index, part.mana);
                }
            }
        }
        assert_eq!(expected_death_sources.len(), 34);

        let event_count_before = history.as_ref().map_or_else(
            || compatibility.world_objects().events().len(),
            |history| {
                history
                    .output_event_start
                    .expect("replay observed the original constructor")
            },
        );
        let mut actual_damage_sources = history.as_ref().map_or_else(BTreeSet::new, |history| {
            history.damage_by_root.values().flatten().copied().collect()
        });
        let player = compatibility.state.entity_index;
        let kills_before = compatibility.world_objects().authored_bee_kill_census(player);
        let mut observed_player_dodges = BTreeSet::new();
        for (dragon_index, root_slot) in dragon_source_slots.iter().copied().enumerate() {
            let mut observed_root_actions = history
                .as_ref()
                .and_then(|history| history.actions_by_root.get(&root_slot))
                .cloned()
                .unwrap_or_default();
            let mut root_damage_sources = history
                .as_ref()
                .and_then(|history| history.damage_by_root.get(&root_slot))
                .cloned()
                .unwrap_or_default();
            for cast_index in 0..MAX_PUBLIC_CASTS_PER_DRAGON {
                let root_is_terminal = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .authored_class5()
                    .iter()
                    .find(|source| source.source_entity_index == root_slot)
                    .is_none_or(|root| {
                        root.life < 0
                            || matches!(root.action, DRAGON_PRE_KILL_ACTION | DRAGON_KILL_ACTION)
                    });
                if root_is_terminal {
                    break;
                }
                eprintln!(
                    "guardian exchange start: root={root_slot} cast={cast_index} tick={} roots={:?}",
                    session.identity().tick,
                    level_three_dragon_fireball_targets(session)
                        .into_iter()
                        .filter(|target| target.source_slot == target.root_slot)
                        .map(|target| (
                            target.source_slot,
                            target.generation,
                            target.life,
                            target.position
                        ))
                        .collect::<Vec<_>>()
                );
                let exchange_started = std::time::Instant::now();
                let outcome = fire_real_player_fireball_at_level_three_dragon_for_test(
                    session,
                    Some(root_slot),
                    &mut observed_player_dodges,
                    root_damage_sources
                        .iter()
                        .all(|source| dragon_source_slots.contains(source)),
                );
                eprintln!(
                    "guardian exchange complete: root={root_slot} cast={cast_index} tick={} elapsed={:?} outcome={outcome:?}",
                    session.identity().tick,
                    exchange_started.elapsed(),
                );
                let receipts = match outcome {
                    DragonFireballCastOutcome::AllocationRace | DragonFireballCastOutcome::Miss => {
                        continue;
                    }
                    DragonFireballCastOutcome::Damage(receipts) => receipts,
                };
                assert!(receipts.iter().all(|receipt| {
                    expected_death_sources.contains(&receipt.source_slot)
                        && receipt.life_after
                            == receipt
                                .life_before
                                .wrapping_sub(crate::spells::fireball::FIREBALL_PAYLOAD)
                }));
                for receipt in receipts {
                    root_damage_sources.insert(receipt.source_slot);
                    actual_damage_sources.insert(receipt.source_slot);
                }
            }
            assert!(
                !root_damage_sources.is_empty(),
                "public Fireballs never reached Dragon root {root_slot} or its body"
            );
            let terminal_root = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == root_slot)
                .copied();
            assert!(terminal_root.is_none_or(|root| {
                root.life < 0 || matches!(root.action, DRAGON_PRE_KILL_ACTION | DRAGON_KILL_ACTION)
            }));
            if let Some(root) = terminal_root {
                observed_root_actions.insert(root.action);
            }
            // A transition-carried holder changes the free-stack slots used
            // by this multipart allocation. Allow both the root/body death
            // cadence and the following source-boundary reclaim to complete.
            for _ in 0..32 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                let economy = session.backend().campaign.simulation().world_objects();
                if let Some(root) = economy
                    .authored_class5()
                    .iter()
                    .find(|source| source.source_entity_index == root_slot)
                {
                    observed_root_actions.insert(root.action);
                }
                let root_present = economy
                    .authored_class5()
                    .iter()
                    .any(|source| source.source_entity_index == root_slot);
                let body_present = economy
                    .authored_dragon_parts()
                    .iter()
                    .any(|part| part.entity_id == root_slot);
                if !root_present && !body_present {
                    break;
                }
            }
            assert!(observed_root_actions.contains(&DRAGON_PRE_KILL_ACTION));
            assert!(observed_root_actions.contains(&DRAGON_KILL_ACTION));
            let economy = session.backend().campaign.simulation().world_objects();
            assert!(
                economy
                    .authored_class5()
                    .iter()
                    .all(|source| source.source_entity_index != root_slot)
            );
            let remaining_parts = economy
                .authored_dragon_parts()
                .iter()
                .filter(|part| part.entity_id == root_slot)
                .map(|part| {
                    (
                        part.source_entity_index,
                        part.action,
                        part.source_byte_3e,
                        part.active,
                        part.drawing_enabled,
                    )
                })
                .collect::<Vec<_>>();
            assert!(
                remaining_parts.is_empty(),
                "Dragon root {root_slot} retained body rows {remaining_parts:?}"
            );
            assert_eq!(
                session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[1],
                if dragon_index + 1 == dragon_source_slots.len() {
                    2
                } else {
                    1
                }
            );
            if dragon_index + 1 < dragon_source_slots.len() {
                let fireball_holder = session
                    .backend()
                    .campaign
                    .simulation()
                    .shared_spells()
                    .local_player()
                    .enabled_spell_holders[0];
                let mut recovery_chronology = vec![level_three_dragon_survival_snapshot_for_test(
                    session,
                    "root_milestone.recovery.begin",
                    0,
                )];
                recover_at_real_level_three_castle_for_test(
                    session,
                    fireball_holder,
                    &mut recovery_chronology,
                    0,
                );
                let player = session
                    .backend()
                    .campaign
                    .simulation()
                    .shared_spells()
                    .player_entity();
                assert_eq!(player.life, player.max_life);
            }
        }
        assert!(actual_damage_sources.is_subset(&expected_death_sources));
        assert!(
            actual_damage_sources
                .iter()
                .any(|source| !dragon_source_slots.contains(source)),
            "the complete public guardian exchange must damage a real body row"
        );
        if history.is_none() {
            assert_eq!(
                observed_player_dodges,
                dragon_source_slots.iter().copied().collect()
            );
            assert!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .authored_bee_kill_census(player)
                    >= kills_before + u32::try_from(dragon_source_slots.len()).unwrap()
            );
        }

        let compatibility = session.backend().campaign.simulation();
        let economy = compatibility.world_objects();
        let expected_output_count = expected_death_sources.len();
        let output_events = &economy.events()[event_count_before..];
        let sphere_event_sources = output_events
            .iter()
            .filter_map(|event| match event {
                crate::native_world::EconomyEvent::ManaSphereSpawned {
                    source_entity_index,
                    mana,
                    ..
                } => Some((*source_entity_index, *mana)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(sphere_event_sources.len(), expected_output_count);
        for (source_slot, mana) in &sphere_event_sources {
            assert_eq!(Some(mana), expected_mana_by_source.get(source_slot));
        }
        let sphere_event_sources = sphere_event_sources
            .into_iter()
            .map(|(source_slot, _)| source_slot)
            .collect::<BTreeSet<_>>();
        assert!(sphere_event_sources.is_subset(&expected_death_sources));
        assert_eq!(sphere_event_sources, expected_death_sources);
        let burst_event_sources = output_events
            .iter()
            .filter_map(|event| match event {
                crate::native_world::EconomyEvent::DeathBurstSpawned {
                    parent_entity_index,
                    ..
                } => Some(*parent_entity_index),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(burst_event_sources.len(), expected_output_count);
        assert_eq!(
            burst_event_sources.into_iter().collect::<BTreeSet<_>>(),
            sphere_event_sources
        );
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 1, 1, 1]
        );
        assert_eq!(compatibility.runtime().objectives[0].text_selector, 2);
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated { group: 5, .. }
                ))
        );
        let progress = session.snapshot().value.objective_progress;
        assert_eq!(progress.completed_count, 2);
        assert_eq!(
            progress.current_objective.as_ref().map(SemanticId::as_str),
            Some("objective.charge.reveal_entrance")
        );
    }
