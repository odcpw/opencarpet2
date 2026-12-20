use crate::campaign::state::digest_level_exit_sequence;
use crate::native_world::{Mc2Simulation, REMC2_SPEC_COMMIT};
use crate::{FlightWorld, state_hash};
use sha2::{Digest, Sha256};

impl Mc2Simulation {
    /// Stable only as a session observability digest, not as a conformance
    /// hash: the typed event stream is the authoritative A4.1 evidence.
    #[must_use]
    pub fn dispatch_observability_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        hasher.update(b"level2-campaign-events-v1");
        for (ordinal, event) in self
            .session
            .state
            .scratch
            .dispatch_events
            .iter()
            .enumerate()
        {
            let (pass, kind, family, flags, source_slot) = event.campaign_projection();
            hasher.update(u32::try_from(ordinal).unwrap_or(u32::MAX).to_le_bytes());
            hasher.update([pass, kind, family, flags]);
            hasher.update(source_slot.to_le_bytes());
        }
        // This digest is the stable typed event/dispatch-trace contract. The
        // mutable common-upkeep carrier belongs to campaign_state_hash; adding
        // it here makes the C ABI dispatch digest depend on unrelated movement
        // and regeneration fields that are not present in its canonical ledger.
        hasher.update(b"level2-nyphur-dispatch-traces-v1");
        for trace in &self.session.state.scratch.nyphur_dispatch_traces {
            hasher.update([trace.pass]);
            hasher.update(trace.source_slot.to_le_bytes());
            hasher.update(trace.state_byte.to_le_bytes());
            hasher.update(
                u32::try_from(trace.calls.len())
                    .expect("sub_12910 trace call count is bounded")
                    .to_le_bytes(),
            );
            for call in &trace.calls {
                hasher.update([call.hash_tag()]);
            }
        }
        format!("{:x}", hasher.finalize())
    }

    /// Composite Level 2 state fingerprint for the additive campaign ABI.
    /// The legacy `state_hash()` remains the flight-only Level 1-compatible
    /// value; this hash binds the flight state to every mutable Level 2
    /// subsystem and the exported player/entity/runtime records.
    #[must_use]
    pub fn campaign_state_hash(&self) -> u64 {
        self.campaign_hashes().0
    }

    /// Return the production state fingerprint and the exact terrain hash it
    /// incorporates. Audio and full snapshots use the same computation.
    pub(crate) fn campaign_hashes(&self) -> (u64, u64) {
        self.campaign_hashes_with_parallelism(parallel_encoding_available())
    }

    pub(super) fn campaign_hashes_with_parallelism(&self, parallel: bool) -> (u64, u64) {
        let live = &self.session.state.live;
        // Spells and the arena depend on terrain. The remaining receipts can
        // be produced concurrently from the same immutable turn.
        let ((terrain_hash, spells, arena), [settlement, goats, stones, mission]) = digest_pair(
            parallel,
            || {
                let terrain = self.terrain_hash();
                (
                    terrain,
                    live.shared_spells.reset_hash_with_terrain_hash(terrain),
                    live.arena.reset_hash_with_terrain_hash(terrain),
                )
            },
            || {
                [
                    live.ordinary.reset_hash(),
                    self.goat_hash(),
                    self.bad_stone_hash(),
                    live.mission.state_hash(),
                ]
            },
        );
        // The order of these length-prefixed hex strings is part of v1.
        let components = [spells, arena, settlement, goats, stones, mission];
        (
            self.finish_campaign_hash(terrain_hash, components),
            terrain_hash,
        )
    }

    fn finish_campaign_hash(&self, terrain_hash: u64, components: [String; 6]) -> u64 {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        hasher.update(b"level2-campaign-state-v1");
        self.debug_cheats.hash(&mut hasher);
        self.core.hash_coop(&mut hasher);
        hasher.update(state_hash(&self.session.state.live.core.state).to_le_bytes());
        hasher.update(terrain_hash.to_le_bytes());
        hasher.update(b"source-motion-v1");
        let predicted = self.canonical_terrain().source_predicted_position();
        hasher.update(predicted.x.to_le_bytes());
        hasher.update(predicted.y.to_le_bytes());
        hasher.update(predicted.z.to_le_bytes());
        for component in components {
            hasher.update(
                u32::try_from(component.len())
                    .unwrap_or(u32::MAX)
                    .to_le_bytes(),
            );
            hasher.update(component.as_bytes());
        }
        hasher.update(b"level2-mana-attraction-activation-v1");
        for authored_index in &self.session.state.live.activation.mana_attraction {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model13-activation-v1");
        for authored_index in &self.session.state.live.activation.model13 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-bee-activation-v1");
        for authored_index in &self.session.state.live.activation.bees {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-switch-producer-activation-v1");
        for authored_index in &self.session.state.live.activation.switch_producers {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model32-activation-v1");
        for authored_index in &self.session.state.live.activation.model32 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-imported-switch-root-v1");
        for root in &self.session.state.live.imported_switch_roots {
            hasher.update(root.source_slot.to_le_bytes());
            hasher.update(root.authored_index.to_le_bytes());
            hasher.update([
                root.model,
                root.phase,
                root.cooldown,
                u8::from(root.drawing_enabled),
                u8::from(root.active),
            ]);
            hasher.update(root.target_group.to_le_bytes());
            hasher.update(root.word_10.to_le_bytes());
            hasher.update(root.position.x.to_le_bytes());
            hasher.update(root.position.y.to_le_bytes());
            hasher.update(root.position.z.to_le_bytes());
        }
        hasher.update(b"level2-model76-activation-v1");
        for authored_index in &self.session.state.live.activation.model76 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model22-activation-v1");
        for authored_index in &self.session.state.live.activation.model22 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model39-activation-v1");
        for authored_index in &self.session.state.live.activation.model39 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model6-activation-v1");
        for authored_index in &self.session.state.live.activation.model6 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model59-activation-v1");
        for authored_index in &self.session.state.live.activation.model59 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model53-activation-v1");
        for authored_index in &self.session.state.live.activation.model53 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model1-activation-v1");
        for authored_index in &self.session.state.live.activation.model1 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model17-activation-v1");
        for authored_index in &self.session.state.live.activation.model17 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"campaign-authored-feature-consumption-v1");
        for authored_index in &self.session.state.live.activation.consumed {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-group10-switch25-v1");
        match self.session.state.live.level2_group10_switch25 {
            Some(switch) => {
                hasher.update([1, switch.phase]);
                hasher.update(switch.source_slot.to_le_bytes());
                hasher.update(switch.authored_index.to_le_bytes());
                hasher.update(switch.target_group.to_le_bytes());
                hasher.update(switch.position.x.to_le_bytes());
                hasher.update(switch.position.y.to_le_bytes());
                hasher.update(switch.position.z.to_le_bytes());
            }
            None => hasher.update([0]),
        }
        hasher.update(b"level2-class14-activation-v1");
        for authored_index in &self.session.state.live.activation.class14 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-tree-activation-v1");
        for authored_index in &self.session.state.live.activation.tree {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-class5-activation-v1");
        for authored_index in &self.session.state.live.activation.class5 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-model45-activation-v1");
        for authored_index in &self.session.state.live.activation.model45 {
            hasher.update(authored_index.to_le_bytes());
        }
        hasher.update(b"level2-objective-switch-state-v1");
        self.session
            .state
            .live
            .source_animations
            .hash_into(&mut hasher);
        if self.session.state.live.source_setting_30.value() != 0 {
            hasher.update(b"source-setting-30-v1");
            hasher.update([self.session.state.live.source_setting_30.value()]);
        }
        if self.session.state.live.source_frame_timing_index != 0 {
            hasher.update(b"level2-source-frame-timing-index-v1");
            hasher.update([self.session.state.live.source_frame_timing_index]);
        }
        let hand_flash = self
            .session
            .state
            .live
            .core
            .context
            .hand_selection_flash_ticks;
        if hand_flash != [0; 2] {
            hasher.update(b"source-hand-selection-flash-v1");
            hasher.update(hand_flash);
        }
        let rebuilt_model45 = self
            .session
            .state
            .live
            .arena
            .rebuilt_model45_building_selectors();
        if self.session.state.live.source_model45_building_selectors != rebuilt_model45 {
            hasher.update(b"level2-source-model45-building-selectors-v1");
            hasher.update(
                u64::try_from(
                    self.session
                        .state
                        .live
                        .source_model45_building_selectors
                        .len(),
                )
                .unwrap_or(u64::MAX)
                .to_le_bytes(),
            );
            hasher.update(&self.session.state.live.source_model45_building_selectors);
        }
        hasher.update([
            self.session
                .state
                .live
                .selected_objective_stage_state,
            self.session.state.live.objective_pause,
            u8::from(self.session.state.live.objective_done),
        ]);
        digest_level_exit_sequence(&mut hasher, self.session.state.live.level_exit);
        if self.session.state.live.player_menu_state != 0 {
            hasher.update(b"source-menu-state-v1");
            hasher.update([self.session.state.live.player_menu_state]);
        }
        crate::campaign::state::digest_source_menu_state(&mut hasher, &self.session.state.live);
        self.session
            .state
            .live
            .rival_wizards
            .hash_into(&mut hasher, &self.session.state.live.arena.entities);
        for trace in &self.session.state.scratch.nyphur_dispatch_traces {
            hasher.update([trace.pass]);
            hasher.update(trace.source_slot.to_le_bytes());
            hasher.update(trace.state_byte.to_le_bytes());
            hasher.update(
                u32::try_from(trace.calls.len())
                    .expect("sub_12910 trace call count is bounded")
                    .to_le_bytes(),
            );
            for call in &trace.calls {
                hasher.update([call.hash_tag()]);
            }
        }
        hasher.update(b"level2-player-contact-mailbox-v1");
        if self.session.state.live.player_protection_ticks != 0 {
            hasher.update(b"source-player-protection-v1");
            hasher.update(
                self.session
                    .state
                    .live
                    .player_protection_ticks
                    .to_le_bytes(),
            );
        }
        if self.session.state.live.elapsed_centiseconds != 0 {
            hasher.update(b"campaign-elapsed-centiseconds-v1");
            hasher.update(self.session.state.live.elapsed_centiseconds.to_le_bytes());
        }
        if let Some((available, true)) = self.session.state.live.source_spell_census_override {
            hasher.update(b"source-spell-census-v1");
            hasher.update(available.map(u8::from));
        }
        hasher.update(self.session.state.live.player_pending_damage.to_le_bytes());
        hasher.update(
            self.session
                .state
                .live
                .player_pending_attacker
                .to_le_bytes(),
        );
        hasher.update(self.session.state.live.player_life.to_le_bytes());
        hasher.update(b"level2-day-hud-frame-state-v1");
        hasher.update([
            self.session.state.scratch.day_hud_color_phase_1,
            self.session.state.scratch.day_hud_color_phase_2,
        ]);
        hasher.update(
            self.session
                .state
                .scratch
                .day_hud_player_panel_selector
                .to_le_bytes(),
        );
        let status = [
            self.session.state.scratch.source_castle_panel_selector,
            self.session.state.scratch.source_balloon_panel_selector,
        ];
        if status != [0; 2] {
            hasher.update(b"source-top-status-draw-v1");
            for selector in status {
                hasher.update(selector.to_le_bytes());
            }
        }
        hasher.update(self.session.state.live.core.runtime.bytes());
        self.session
            .state
            .live
            .core
            .runtime
            .objective_state
            .append_collected_entity_hash(&mut hasher);
        for entity in &self.session.state.live.arena.entities {
            hasher.update(entity.record_bytes());
        }
        for player in &self.session.state.live.core.players {
            hasher.update(player.record_bytes());
        }
        // The byte at offset 662 is decoded into an authoritative mutable
        // carrier rather than read back from ActPlayerIndex's compact record.
        // Hash its presence as well as its value so an inspection-only v4 row
        // cannot collide with a qualified v5 session and ordinary mutations
        // are reset/replay-visible.
        hasher.update(b"level2-player-banishment-state-v1");
        for player in &self.session.state.live.core.players {
            hasher.update([
                player.slot,
                u8::from(player.banishment_state_0x006.is_some()),
            ]);
            if let Some(value) = player.banishment_state_0x006 {
                hasher.update([value]);
            }
        }
        let digest = hasher.finalize();
        u64::from_le_bytes(
            digest[..8]
                .try_into()
                .expect("SHA-256 prefix is eight bytes"),
        )
    }

    #[must_use]
    pub fn state_hash(&self) -> u64 {
        state_hash(&self.session.state.live.core.state)
    }

    #[must_use]
    pub fn terrain_hash(&self) -> u64 {
        self.canonical_terrain().deterministic_hash()
    }
}

impl Mc2Simulation {
    /// Hash shared simulation authority at a turn boundary.
    ///
    /// This receipt is independent of the compatibility reset/replay hash,
    /// which also binds local presentation and its event history.
    #[must_use]
    pub fn shared_gameplay_digest(&self) -> [u8; 32] {
        self.gameplay_digest_with_parallelism(parallel_encoding_available())
    }

    pub(super) fn gameplay_digest_with_parallelism(&self, parallel: bool) -> [u8; 32] {
        let live = &self.session.state.live;
        let core = &live.core;
        let mut hash = Sha256::new();
        hash.update(b"campaign-shared-gameplay-v1");
        core.hash_coop(&mut hash);
        hash.update(self.campaign_tick().to_le_bytes());
        hash.update(live.elapsed_centiseconds.to_le_bytes());

        // Hash lossless source and typed carriers, including allocator, map
        // chains, RNG streams, and ownership. The event list is an outbox.
        let terrain = &live.terrain;
        let (_, terrain_bytes) = digest_pair(
            parallel,
            || {
                let mut arena = live.arena.clone();
                arena.objects.events.clear();
                arena.objects.player_castle_aux_flags = 0;
                append_shared(&mut hash, &arena);
            },
            || {
                // Keep the plane scan on the same worker as its encoding.
                encode_shared(&(
                    terrain.map_type(),
                    &terrain.planes,
                    terrain.legacy_cave_interpolation,
                    terrain.terrain_rng(),
                    terrain.mutation_sequence(),
                    terrain.deterministic_hash(),
                ))
            },
        );
        append_encoded(&mut hash, &terrain_bytes);
        drop(terrain_bytes);

        let mut runtime = core.runtime.clone();
        runtime.local_player_slot = 0;
        runtime.maptype_music = 0;
        runtime.clear_objective_textbox();
        runtime.objective_presentation_phase = 0;
        // Strip the corresponding compatibility-record mirrors as well.
        runtime.bytes[16..18].fill(0);
        runtime.bytes[32..36].fill(0);
        runtime.bytes[67] = 0;
        runtime.objective_presentation_palette_mod = 0;
        runtime.secret_announcement = Default::default();
        append_shared(&mut hash, &runtime);

        let mut players = core.players.clone();
        for player in &mut players {
            clear_player_feedback(player);
        }
        append_shared(&mut hash, &players);

        for slot in 0..sim_session::PARTICIPANT_SLOT_COUNT {
            let Some((flight, context)) = core.participant_flight(slot) else { continue };
            hash.update([slot as u8]);
            let mut flight = flight.clone();
            flight.ambient_loop_5_distance = 0;
            flight.ambient_loop_31_distance = 0;
            flight.music_countdown = 0;
            let mut context = context.clone();
            context.events.clear();
            context.chat_clear_requested = false;
            context.hand_selection_flash_ticks = [0; 2];
            if let Some(fire) = context.spell_fire.as_mut() {
                fire.help_enabled = false;
            }
            append_shared(&mut hash, &(flight, context));

            let (life, pending, attacker, protection, result, mut exit, visibility) =
                if let Some(row) = &live.human_participants[slot] {
                    (row.player_life, row.player_pending_damage, row.player_pending_attacker,
                        row.player_protection_ticks, &row.source_player_result, row.level_exit,
                        &row.player_visibility)
                } else {
                    (live.player_life, live.player_pending_damage, live.player_pending_attacker,
                        live.player_protection_ticks, &live.source_player_result, live.level_exit,
                        &live.player_visibility)
                };
            exit.camera_fov = 128;
            exit.display_blank = false;
            exit.blur_mode = 0;
            append_shared(&mut hash, &(life, pending, attacker, protection, result, exit, visibility));
        }

        let mut spells = live.shared_spells.clone();
        spells.events.clear();
        spells.pickup_events.clear();
        spells.pending_effects.clear();
        spells.pending_audio_cues.clear();
        clear_player_feedback(&mut spells.local_player);
        for player in &mut spells.players {
            clear_player_feedback(player);
        }
        for row in spells.participant_spells.iter_mut().flatten() {
            clear_player_feedback(&mut row.local_player);
        }
        append_shared(&mut hash, &spells);
        append_shared(&mut hash, &(
            &live.ordinary,
            &live.goats,
            &live.bad_stones,
            &live.rival_wizards,
            &live.player_spawn_positions,
            &live.activation,
            &live.mission,
            &live.imported_switch_roots,
            &live.level2_group10_switch25,
            &live.source_model45_building_selectors,
            live.selected_objective_stage_state,
            live.objective_pause,
            live.objective_done,
            live.source_frame_timing_index,
            &live.source_setting_30,
            &live.debug_cheats,
        ));
        hash.finalize().into()
    }
}

fn clear_player_feedback(player: &mut crate::native_world::PlayerSnapshot) {
    player.hit_frame_time = 0;
    player.balloon_hit_frame_time = 0;
    player.source_music_countdown = None;
}

/// Borrow two independent inputs for the duration of a digest. Only the
/// caller writes the enclosing hash. One worker at most, with the same
/// sequential computation when spawning is unavailable or fails.
fn digest_pair<A, B: Send>(
    parallel: bool,
    local: impl FnOnce() -> A,
    independent: impl Fn() -> B + Sync,
) -> (A, B) {
    if !parallel {
        return (local(), independent());
    }
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new().spawn_scoped(scope, &independent);
        let first = local();
        let second = match worker {
            Ok(worker) => worker.join().expect("campaign digest worker"),
            Err(_) => independent(),
        };
        (first, second)
    })
}

fn parallel_encoding_available() -> bool {
    !cfg!(target_family = "wasm")
        && std::thread::available_parallelism().is_ok_and(|count| count.get() > 1)
}

fn encode_shared(value: &impl serde::Serialize) -> Vec<u8> {
    serde_cbor::to_vec(value).expect("shared gameplay has a lossless representation")
}

fn append_shared(hasher: &mut Sha256, value: &impl serde::Serialize) {
    append_encoded(hasher, &encode_shared(value));
}

fn append_encoded(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}
