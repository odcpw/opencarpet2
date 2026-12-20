//! Rust-owned title/loading/playing runtime transport.
//!
//! A runtime remains behind one handle for its entire lifetime. Once it
//! reaches `playing`, the existing `mc_game_session_*_v1` exports operate on
//! the nested `GameSession`; this module does not create a second gameplay
//! authority or a parallel step API.

use super::secret_transition_abi::BoundaryTransitionReceipt;
use super::*;
#[path = "authored_runtime_abi.rs"]
pub(super) mod authored_runtime_abi;
use sim_core::game_packages;
#[path = "indexed_frame_abi.rs"]
mod indexed_frame_abi;
#[path = "authored_audio_abi.rs"]
mod authored_audio_abi;
#[path = "authored_hud_abi.rs"]
mod authored_hud_abi;
#[path = "game_manifest_abi.rs"]
mod game_manifest_abi;
#[path = "debug_abi.rs"]
mod debug_abi;
pub use debug_abi::mc_game_session_debug_command_json_v1;
#[path = "voxel_abi.rs"]
mod voxel_abi;
#[path = "render_observation.rs"]
mod render_observation;
#[path = "building_observation.rs"]
mod building_observation;
use serde::Deserialize;
use std::cell::Cell;
use sim_core::{
    campaign::backend::{
        MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, Mc2CampaignBackend,
        Mc2CampaignInputs, Mc2CampaignReplaySaveError, Mc2RuntimePackageResolver,
    },
    game_runtime::{
        COMPLETION_TRANSITION_RECEIPT, CompletionTransitionReceipt, GameRuntime, OpenLevelError,
        PausedFrameError, RuntimeGuard, RuntimeGuardError, RuntimeGuardErrorCode, RuntimeMode,
        RuntimeTransitionError,
    },
    world::portals::OrdinaryExitRoute,
};
use sim_session::{GameSession, OpenSessionError, SessionGuard};

const GAME_RUNTIME_TRANSPORT_CONTRACT: &str = "carpet-flight-native-game-runtime-json/v12";
const INSTALLED_PACKAGE_SET_CONTRACT: &str = "carpet-flight-installed-package-set-bootstrap/v1";
const MAX_INSTALLED_PACKAGE_SET_JSON_BYTES: u32 = 64 * 1024;
// The canonical MC2 campaign contains 25 ordinary and five secret missions.
const MAX_INSTALLED_PACKAGE_COUNT: usize = 30;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstalledPackageSetRequest {
    request_contract: String,
    packages: Vec<InstalledPackageLocation>,
    #[serde(default)]
    defer_environment: bool,
    #[serde(default)]
    authored_game_workspace_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstalledPackageLocation {
    package_dir: String,
    owner_cache_path: Option<String>,
    presentation_cache_path: Option<String>,
    authored_workspace_path: Option<String>,
    gameplay_cache_path: Option<String>,
}

#[derive(Clone)]
struct InstalledCampaignInput {
    campaign: Mc2CampaignInputs,
    defer_environment: bool,
    presentation_cache: Option<std::path::PathBuf>,
    sound_bank: Option<super::campaign_sound_bank::CampaignSoundBank>,
    music_available: Cell<Option<bool>>,
    prepared: Option<PreparedEntry>,
}

/// One validated snapshot for the current installed mission. A new entry
/// reopens the files. The live music clock and per-player frames are separate.
#[derive(Clone)]
struct PreparedEntry {
    frames: Arc<DayIndexedFrameAssets>,
    music: Option<CampaignDayMusicLifecycle>,
}

impl InstalledCampaignInput {
    fn prepare_entry(&mut self, resolver: &mut Mc2RuntimePackageResolver) -> AbiResult<()> {
        let invalid = |message| AbiError::new(MC_STATUS_VALIDATION_FAILED, message);
        let root = self.campaign.owner_cache.as_deref()
            .ok_or_else(|| invalid("missing installed environment"))?;
        let selection = sim_core::campaign::spec::CampaignDefinition::declared_selection(
            &self.campaign.package_root,
        ).map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        let (owner, campaign) = resolver.installed_audio_identity(selection)
            .ok_or_else(|| invalid("missing installed package identity"))?;
        // The standalone format has one root for frames, sound and music.
        // Validate every material once, then check both audio descriptors and
        // their pinned source payloads against that same environment profile.
        let frames = DayIndexedFrameAssets::load(root)
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        super::validation::validate_frame_assets_binding(&frames, selection, owner, Some(campaign))?;
        let resources = frames.environment_resources();
        if resources.profile.is_none() {
            return Err(invalid("missing installed environment profile"));
        }
        let bank = super::campaign_sound_bank::CampaignSoundBank::load_bound(
            root, selection, owner, campaign, None, Some(resources),
        )?;
        let music = super::campaign_audio::load_bound_music(
            Some(root), selection, owner, campaign, Some(resources),
        )?;
        resolver.bind_installed_sound_bank_slots(&[(selection, bank.slot_count())]);
        self.sound_bank = Some(bank);
        self.music_available.set(Some(music.is_some()));
        self.prepared = Some(PreparedEntry { frames: Arc::new(frames), music });
        Ok(())
    }
}

fn preflight_sound_banks(
    inputs: &mut [InstalledCampaignInput],
    resolver: &mut Mc2RuntimePackageResolver,
) -> AbiResult<()> {
    // Validate every candidate before replacing any retained binding. A bad
    // destination must leave the current session and voice bank intact.
    let targets: Vec<_> = inputs
        .iter()
        .map(|input| {
            (
                input.campaign.package_root.as_path(),
                input.campaign.owner_cache.as_deref(),
                input.presentation_cache.as_deref(),
            )
        })
        .collect();
    let resources: &Mc2RuntimePackageResolver = resolver;
    // Audio has its own qualification pass. Recheck its inputs independently
    // and release the references before the installed session starts.
    let shared = (targets.len() > 1)
        .then(sim_core::presentation::environment_materials::SharedBanks::default);
    let load_bank = |(package_root, owner_cache, presentation_cache): &(
        &std::path::Path,
        Option<&std::path::Path>,
        Option<&std::path::Path>,
    )|
     -> AbiResult<Option<super::campaign_sound_bank::CampaignSoundBank>> {
        let selection =
            sim_core::campaign::spec::CampaignDefinition::declared_selection(package_root)
                .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        let (owner_hash, campaign_hash) = resources
            .installed_audio_identity(selection)
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_VALIDATION_FAILED,
                    "sound bank has no exact installed source identity",
                )
            })?;
        let mut bank = None;
        for root in owner_cache.iter().chain(presentation_cache.iter()).copied() {
            if let Some(candidate) = super::campaign_sound_bank::CampaignSoundBank::load_if_present(
                root,
                selection,
                owner_hash,
                campaign_hash,
                shared.as_ref(),
            )? {
                bank = Some(candidate);
                break;
            }
        }
        Ok(bank)
    };
    let banks = if cfg!(target_arch = "wasm32") || targets.len() <= 1 {
        targets.iter().map(load_bank).collect::<AbiResult<Vec<_>>>()?
    } else {
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(targets.len());
        let chunk_size = targets.len().div_ceil(workers);
        let mut results: Vec<Option<Option<super::campaign_sound_bank::CampaignSoundBank>>> =
            (0..targets.len()).map(|_| None).collect();
        std::thread::scope(|s| -> AbiResult<()> {
            let mut handles = Vec::new();
            for (in_chunk, out_chunk) in targets.chunks(chunk_size).zip(results.chunks_mut(chunk_size)) {
                handles.push(s.spawn(move || -> AbiResult<()> {
                    for (inp, out) in in_chunk.iter().zip(out_chunk.iter_mut()) {
                        *out = Some(load_bank(inp)?);
                    }
                    Ok(())
                }));
            }
            for h in handles {
                h.join().expect("sound preflight thread")?;
            }
            Ok(())
        })?;
        results.into_iter().map(|r| r.expect("sound bank result")).collect()
    };
    if inputs.iter().zip(&banks).any(|(input, bank)| input.defer_environment && bank.is_none()) {
        return Err(AbiError::new(MC_STATUS_VALIDATION_FAILED, "installed environment sound bank missing"));
    }
    let bank_slots = banks.iter().flatten()
        .map(|bank| (bank.selection(), bank.slot_count()))
        .collect::<Vec<_>>();
    resolver.bind_installed_sound_bank_slots(&bank_slots);
    for (input, bank) in inputs.iter_mut().zip(banks) {
        input.sound_bank = bank;
        input.music_available.set(None);
        input.prepared = None;
    }
    Ok(())
}

pub(super) struct RuntimeRecord {
    runtime: GameRuntime<Mc2CampaignBackend>,
    resolver: Option<Mc2RuntimePackageResolver>,
    installed_inputs: Vec<InstalledCampaignInput>,
    campaign_presentation: Option<super::campaign_abi::CampaignSessionRecord>,
    // A presentation read borrows a snapshot. Rebuild it after authoritative
    // mutation, not once per frame-plane, palette, entity and HUD query.
    campaign_presentation_dirty: bool,
    presentation_slot: Option<usize>,
    campaign_presentation_slot: usize,
    audio: super::campaign_audio_state::CampaignRuntimeAudio,
    completion_transition_receipt: Option<BoundaryTransitionReceipt>,
    closed: bool,
}

impl RuntimeRecord {
    fn source_audio_input(&self) -> Option<&InstalledCampaignInput> {
        let session = self.runtime.session()?;
        let package = &session.backend().campaign_presentation_source().definition().package_root;
        self.installed_inputs.iter().find(|input| &input.campaign.package_root == package)
    }

    fn source_music_available(&self) -> AbiResult<bool> {
        let Some(input) = self.source_audio_input() else { return Ok(false); };
        if let Some(available) = input.music_available.get() { return Ok(available); }
        let campaign = self.session()?.backend().campaign_presentation_source();
        let available = super::campaign_audio::load_campaign_music(
            input.presentation_cache.as_deref().or(input.campaign.owner_cache.as_deref()),
            campaign.definition().identity, campaign.inspection().package_sha256(),
            &campaign.definition().package_sha256,
        )?.is_some();
        // Resource memo only: the outer RuntimeRecord mutex serializes this
        // read, and neither gameplay nor the retained music clock is touched.
        // Failed validation is never cached as an absent device.
        input.music_available.set(Some(available));
        Ok(available)
    }

    fn source_audio_capabilities(&self) -> AbiResult<(bool, bool)> {
        let sound = self.source_audio_input().is_some_and(|input| input.sound_bank.is_some());
        Ok((sound, self.source_music_available()?))
    }

    fn public_identity(&self) -> AbiResult<serde_json::Value> {
        let snapshot = self.runtime.identity();
        let mut identity = serde_json::to_value(&snapshot)
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        if let Some(result) = self.runtime.session().and_then(|session| {
            session.backend().campaign_presentation_source().simulation().arena_result()
        }) {
            identity["arena_result"] = serde_json::json!(result);
        }
        if let Some((sound_available, music_available)) = self.cached_source_audio_capabilities() {
            identity["source_audio_capabilities"] = serde_json::json!({
                "sound_available": sound_available, "music_available": music_available,
            });
        }
        if let Some(briefing) = self
            .resolver
            .as_ref()
            .and_then(|resolver| resolver.campaign_map_briefing(&snapshot))
        {
            identity["campaign_menu"]["briefing_text_level_id"] = briefing.level_id.as_str().into();
            if let Some(speech) = briefing.speech {
                identity["campaign_menu"]["briefing_speech"] = serde_json::to_value(speech)
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            }
        }
        Ok(identity)
    }

    fn cached_source_audio_capabilities(&self) -> Option<(bool, bool)> {
        let input = self.source_audio_input()?;
        Some((input.sound_bank.is_some(), input.music_available.get()?))
    }

    fn source_audio_command(&mut self, handle: u64, generation: u64,
        session_guard: SessionGuard, action: sim_core::game_runtime::preferences::SourceAudioAction,
        speech_available: Option<bool>,
    ) -> AbiResult<()> {
        use sim_core::game_runtime::preferences::SourceAudioAction;
        let mode = self.runtime.presentation_identity().2;
        self.validate_transition(handle, generation, mode)?;
        if !matches!(mode, RuntimeMode::Playing | RuntimeMode::Paused) {
            return Err(map_transition_error(RuntimeTransitionError::InvalidMode {
                expected: RuntimeMode::Playing, actual: mode,
            }));
        }
        self.session()?.completion_status(session_guard).map_err(|error|
            map_transition_error(RuntimeTransitionError::SessionGuard(Box::new(error))))?;
        let available = match action {
            SourceAudioAction::Sound => self.source_audio_input().is_some_and(|input| input.sound_bank.is_some()),
            SourceAudioAction::Music => self.source_music_available()?,
            SourceAudioAction::Speech => speech_available == Some(true),
        };
        // Prepare the existing music owner before CONFIG publication, without
        // advancing its timer/fade. Resource failures cannot commit a toggle.
        if action == SourceAudioAction::Music && available {
            let presentation = self.take_campaign_presentation_record()?;
            self.retain_campaign_presentation_record(presentation);
        }
        let result = self.runtime.source_audio_preferences(
            RuntimeGuard { runtime_id: handle, generation }, session_guard, action, available,
        ).map_err(map_transition_error)?;
        match result.source_audio_admitted {
            Some(false) => return Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED,
                "source audio is unavailable or owned by an active dialog preview")),
            Some(true) => {},
            None => return Err(AbiError::new(MC_STATUS_VALIDATION_FAILED,
                "source audio returned no admission result")),
        }
        match action {
            SourceAudioAction::Sound => self.reset_audio(),
            SourceAudioAction::Music => {
                if let Some(music) = self.campaign_presentation.as_mut().and_then(|record| record.day_music.as_mut()) {
                    if result.preferences.music_enabled { music.restart(); } else { music.stop(); }
                }
            }
            // Source Speech changes later admission, never the current CD.
            SourceAudioAction::Speech => {},
        }
        self.campaign_presentation_dirty = true;
        Ok(())
    }

    fn title(runtime_id: u64) -> AbiResult<Self> {
        let runtime = GameRuntime::title(runtime_id).map_err(map_transition_error)?;
        Ok(Self {
            runtime,
            resolver: None,
            installed_inputs: Vec::new(),
            campaign_presentation: None,
            campaign_presentation_dirty: true,
            presentation_slot: None,
            campaign_presentation_slot: 0,
            audio: super::campaign_audio_state::CampaignRuntimeAudio::default(),
            completion_transition_receipt: None,
            closed: false,
        })
    }

    fn ensure_open(&self) -> AbiResult<()> {
        if self.closed {
            return Err(AbiError::new(
                MC_STATUS_UNKNOWN_HANDLE,
                "game runtime is closed",
            ));
        }
        Ok(())
    }

    pub(super) fn session(&self) -> AbiResult<&GameSession<Mc2CampaignBackend>> {
        self.ensure_open()?;
        self.runtime.session().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!(
                    "INVALID_RUNTIME_MODE: gameplay session is unavailable while runtime is {}",
                    self.runtime.identity().mode.as_str()
                ),
            )
        })
    }

    pub(super) fn campaign_snapshot(
        &self,
    ) -> AbiResult<sim_session::SessionObservation<sim_session::CampaignSnapshot>> {
        let session = self.session()?;
        let mut observation = session.snapshot();
        observation.value.spell_menu_panels_opaque = self.runtime.display_settings().panels_opaque;
        self.apply_local_presentation_name(
            &mut observation.value.source_scoreboard,
            &mut observation.value.participant_notifications,
        )?;
        Ok(observation)
    }

    fn apply_local_presentation_name(
        &self,
        scoreboard: &mut sim_session::SourceScoreboard,
        notifications: &mut [sim_session::ParticipantNotification],
    ) -> AbiResult<()> {
        let session = self.session()?;
        let local_slot = session
            .backend()
            .campaign_presentation_source()
            .simulation()
            .shared_spells()
            .local_player()
            .slot;
        let local_name = self.runtime.presentation_player_name();
        if let Some(local) = scoreboard
            .players
            .iter_mut()
            .find(|player| player.source_slot == local_slot)
        {
            local.display_name = local_name.to_owned();
        }
        for notice in notifications {
            if notice.is_local {
                notice.display_name = local_name.to_owned();
            }
        }
        Ok(())
    }

    fn participant_notifications(
        &self,
    ) -> AbiResult<sim_session::SessionObservation<Vec<sim_session::ParticipantNotification>>> {
        let session = self.session()?;
        let mut value = session.backend().participant_notifications();
        let local_name = self.runtime.presentation_player_name();
        for notice in &mut value {
            if notice.is_local {
                notice.display_name = local_name.to_owned();
            }
        }
        Ok(sim_session::SessionObservation { identity: session.identity(), value })
    }

    pub(super) fn session_mut(&mut self) -> AbiResult<&mut GameSession<Mc2CampaignBackend>> {
        self.ensure_open()?;
        self.campaign_presentation_dirty = true;
        let mode = self.runtime.presentation_identity().2;
        self.runtime.session_mut().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!(
                    "INVALID_RUNTIME_MODE: gameplay session is unavailable while runtime is {}",
                    mode.as_str()
                ),
            )
        })
    }

    pub(super) fn reset_panel_transparency_to_level_default(&mut self) {
        self.runtime.reset_panel_transparency_to_level_default();
    }

    pub(super) fn step_with_preferences(
        &mut self,
        guard: SessionGuard,
        command: sim_session::GameCommand,
    ) -> AbiResult<()> {
        self.ensure_open()?;
        self.runtime
            .advance_campaign_player(guard, command)
            .map_err(|error| match error {
                sim_core::game_runtime::preferences::PreferenceStepError::Unavailable => {
                    AbiError::new(
                        MC_STATUS_INVALID_ARGUMENT,
                        "INVALID_RUNTIME_MODE: preferences step requires playing",
                    )
                }
                sim_core::game_runtime::preferences::PreferenceStepError::Session(error) => {
                    super::game_session_abi::map_campaign_session_error(error)
                }
            })?;
        // The retained presentation owns fade state, but its campaign is a
        // snapshot. Every committed step must refresh that snapshot before any
        // guarded music, world-map, or indexed-frame consumer reads it. Mark
        // it before audio synchronization, which can fail after the step commits.
        self.campaign_presentation_dirty = true;
        self.campaign_presentation_slot = 0;
        self.sync_audio_after_submission(false)
    }

    pub(super) fn step_batch_with_preferences(
        &mut self,
        guard: SessionGuard,
        batch: sim_session::TurnBatch<sim_session::GameCommand>,
    ) -> AbiResult<()> {
        self.ensure_open()?;
        self.runtime
            .step_campaign_turn_batch(guard, batch)
            .map_err(|error| match error {
                sim_core::game_runtime::preferences::PreferenceStepError::Unavailable => {
                    AbiError::new(
                        MC_STATUS_INVALID_ARGUMENT,
                        "INVALID_RUNTIME_MODE: co-op batch step requires playing",
                    )
                }
                sim_core::game_runtime::preferences::PreferenceStepError::Session(error) => {
                    super::game_session_abi::map_campaign_session_error(error)
                }
            })?;
        self.campaign_presentation_dirty = true;
        self.campaign_presentation_slot = 0;
        self.sync_audio_after_submission(false)
    }

    fn sync_audio_after_submission(&mut self, paused: bool) -> AbiResult<()> {
        self.sync_audio(paused).map_err(|error| AbiError::new(
            MC_STATUS_COMMITTED_AUDIO_ERROR, error.message,
        ))
    }

    fn reset_audio(&mut self) {
        self.campaign_presentation_dirty = true;
        self.audio = self.runtime.session().map_or_else(Default::default, |session| {
            let campaign = session.backend().campaign_presentation_source();
            let bank = self
                .installed_inputs
                .iter()
                .filter_map(|input| input.sound_bank.as_ref())
                .find(|bank| bank.selection() == campaign.definition().identity)
                .cloned();
            super::campaign_audio_state::CampaignRuntimeAudio::for_session(
                campaign,
                session.identity().generation,
                bank,
                session.definition().mc2_sample_bindings(),
            )
        });
    }

    fn sync_audio(&mut self, paused: bool) -> AbiResult<()> {
        let session = self.runtime.session().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "campaign audio needs an active session",
            )
        })?;
        let updates = self.audio.sync(
            session.backend().campaign_presentation_source(),
            session.identity().generation,
            paused,
            self.runtime.identity().player_preferences.preferences.sound_enabled,
        )?;
        if let Some(music) = self
            .campaign_presentation
            .as_mut()
            .and_then(|record| record.day_music.as_mut())
        {
            for (mode, multiplier) in updates {
                music.update(mode, multiplier);
            }
        }
        Ok(())
    }

    fn rebind_audio_generation(&mut self) {
        self.campaign_presentation_dirty = true;
        if let Some(session) = self.runtime.session() {
            let generation = session.identity().generation;
            self.audio.generation = generation;
            for command in self.audio.commands.values_mut() {
                command.generation = generation;
            }
            if let Some(record) = self.campaign_presentation.as_mut() {
                record.generation = generation;
                if let super::campaign_abi::CampaignSessionKind::Campaign {
                    day_frame_state, ..
                } = &mut record.kind
                {
                    *day_frame_state = DayIndexedFrameState::new(generation);
                }
            }
        }
    }

    fn bootstrap_package_set(
        &mut self,
        handle: u64,
        generation: u64,
        request_json: String,
        request_json_len: u32,
    ) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Title)?;
        if self.resolver.is_some() {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "PACKAGE_SET_ALREADY_INSTALLED: runtime package authority is immutable until destroy",
            ));
        }
        let mut inputs = installed_package_set_inputs(request_json, request_json_len)?;
        let deferred = inputs[0].defer_environment;
        let campaigns = inputs.iter().map(|input| input.campaign.clone());
        let mut resolver = if deferred {
            Mc2RuntimePackageResolver::load_for_menu(campaigns)
        } else {
            Mc2RuntimePackageResolver::load(campaigns)
        }
                .map_err(|error| {
                    AbiError::new(
                        MC_STATUS_VALIDATION_FAILED,
                        format!("cannot load installed game runtime package set: {error}"),
                    )
                })?;
        if !deferred {
            preflight_sound_banks(&mut inputs, &mut resolver)?;
        }
        resolver
            .new_game(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
            )
            .map_err(map_transition_error)?;
        self.resolver = Some(resolver);
        self.installed_inputs = inputs;
        Ok(())
    }

    fn open_level(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Loading)?;
        let guard = RuntimeGuard {
            runtime_id: handle,
            generation,
        };
        let mut resolver = self.resolver.clone().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "MISSING_RUNTIME_RESOLVER: loading runtime has no installed package set",
            )
        })?;
        let mut inputs = self.installed_inputs.clone();
        let frames = if inputs.first().is_some_and(|input| input.defer_environment) {
            // Resolve the exact pending level, including secret destinations.
            // Qualify its full environment before publishing a new session.
            let pending = resolver.loading_presentation(&self.runtime, guard)
                .map_err(map_transition_error)?;
            for input in &mut inputs {
                input.prepared = None;
            }
            let selected = resolver.installed_package_root(&pending.level_id)
                .and_then(|root| inputs.iter_mut().find(|input| input.campaign.package_root == root))
                .ok_or_else(|| AbiError::new(MC_STATUS_VALIDATION_FAILED, "missing pending environment"))?;
            selected.prepare_entry(&mut resolver)?;
            selected.prepared.as_ref().map(|entry| entry.frames.as_ref())
        } else {
            preflight_sound_banks(&mut inputs, &mut resolver)?;
            None
        };
        resolver
            .open_pending_with_environment(&mut self.runtime, guard, handle, frames)
            .map_err(map_open_level_error)?;
        self.resolver = Some(resolver);
        self.installed_inputs = inputs;
        self.reset_audio();
        Ok(())
    }

    fn loading_presentation(
        &self,
        handle: u64,
        generation: u64,
    ) -> AbiResult<sim_core::campaign::backend::Mc2LoadingPresentation> {
        self.validate_transition(handle, generation, RuntimeMode::Loading)?;
        self.resolver
            .as_ref()
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "MISSING_RUNTIME_RESOLVER: loading presentation requires installed packages",
                )
            })?
            .loading_presentation(
                &self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
            )
            .map_err(map_transition_error)
    }

    fn cancel_loading(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Loading)?;
        self.resolver
            .as_ref()
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "MISSING_RUNTIME_RESOLVER: cancel loading requires installed packages",
                )
            })?
            .cancel_loading(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
            )
            .map_err(map_transition_error)?;
        self.completion_transition_receipt = None;
        Ok(())
    }

    fn restart_new_game(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Title)?;
        self.resolver
            .as_ref()
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "MISSING_RUNTIME_RESOLVER: restart requires an installed package set",
                )
            })?
            .new_game(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
            )
            .map_err(map_transition_error)?;
        Ok(())
    }

    fn save_replay(
        &self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
    ) -> AbiResult<Vec<u8>> {
        self.save_campaign_file(handle, runtime_generation, session_generation, expected_tick, false)
    }

    fn save_campaign_file(
        &self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
        world: bool,
    ) -> AbiResult<Vec<u8>> {
        let mode = self.runtime.presentation_identity().2;
        if !matches!(
            mode,
            RuntimeMode::Playing | RuntimeMode::Paused | RuntimeMode::Campaign | RuntimeMode::Title
        ) {
            return Err(map_transition_error(RuntimeTransitionError::InvalidMode {
                expected: RuntimeMode::Playing,
                actual: mode,
            }));
        }
        self.validate_transition(handle, runtime_generation, mode)?;
        if matches!(mode, RuntimeMode::Campaign | RuntimeMode::Title) {
            if session_generation != 0 || expected_tick != 0 || self.runtime.session().is_some() {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "INVALID_CAMPAIGN_SAVE_GUARD: map save requires no session and zero session generation/tick",
                ));
            }
            return self
                .resolver
                .as_ref()
                .ok_or_else(|| {
                    AbiError::new(
                        MC_STATUS_INVALID_ARGUMENT,
                        "MISSING_RUNTIME_RESOLVER: map save requires installed packages",
                    )
                })?
                .save_campaign_map(&self.runtime)
                .map_err(map_replay_save_error);
        }
        let session = self.runtime.session().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "INVALID_RUNTIME_MODE: Playing runtime has no gameplay session",
            )
        })?;
        let identity = session.identity();
        if identity.generation != session_generation {
            return Err(AbiError::new(
                MC_STATUS_GENERATION_MISMATCH,
                format!(
                    "GENERATION_MISMATCH: expected session generation {}, got {session_generation}",
                    identity.generation
                ),
            ));
        }
        if identity.tick != expected_tick {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!(
                    "TICK_MISMATCH: expected session tick {}, got {expected_tick}",
                    identity.tick
                ),
            ));
        }
        let resolver = self.resolver
            .as_ref()
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "MISSING_RUNTIME_RESOLVER: Playing runtime has no installed package set",
                )
            })?;
        if world {
            resolver.save_game_state(&self.runtime).map_err(|message| AbiError::new(MC_STATUS_VALIDATION_FAILED, message))
        } else {
            resolver.save_replay(&self.runtime).map_err(map_replay_save_error)
        }
    }

    fn load_replay(
        &mut self,
        handle: u64,
        generation: u64,
        package_set_json: String,
        package_set_json_len: u32,
        save_json: &[u8],
    ) -> AbiResult<()> {
        self.load_campaign_file(
            handle,
            generation,
            package_set_json,
            package_set_json_len,
            save_json,
            None,
            false,
        )
    }

    fn load_campaign_file(
        &mut self,
        handle: u64,
        generation: u64,
        package_set_json: String,
        package_set_json_len: u32,
        save_json: &[u8],
        source_context: Option<sim_core::campaign::backend::SourceProcessContext>,
        world: bool,
    ) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Title)?;
        if self.resolver.is_some() {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "PACKAGE_SET_ALREADY_INSTALLED: replay load requires a fresh runtime",
            ));
        }
        let mut inputs = installed_package_set_inputs(package_set_json, package_set_json_len)?;
        let mut resolver =
            Mc2RuntimePackageResolver::load(inputs.iter().map(|input| input.campaign.clone()))
                .map_err(|error| {
                    AbiError::new(
                        MC_STATUS_VALIDATION_FAILED,
                        format!("cannot load replay package set: {error}"),
                    )
                })?;
        preflight_sound_banks(&mut inputs, &mut resolver)?;
        let guard = RuntimeGuard {
            runtime_id: handle,
            generation,
        };
        if world {
            resolver.load_game_state(&mut self.runtime, guard, handle, save_json, source_context)
        } else {
            match source_context {
                Some(context) => resolver.load_replay_with_source_context(
                    &mut self.runtime,
                    guard,
                    handle,
                    save_json,
                    context,
                ),
                None => resolver.load_replay(&mut self.runtime, guard, handle, save_json),
            }
        }
        .map_err(map_replay_save_error)?;
        self.resolver = Some(resolver);
        self.installed_inputs = inputs;
        self.reset_audio();
        Ok(())
    }

    /// Restore against the already-admitted package authority of a distinct
    /// runtime. Candidate publication still happens only after saved state
    /// verification; retained bindings are never modified on a rejected load.
    fn load_with_retained_packages(
        &mut self,
        handle: u64,
        generation: u64,
        mut resolver: Mc2RuntimePackageResolver,
        mut inputs: Vec<InstalledCampaignInput>,
        save_json: &[u8],
        world: bool,
        source_context: Option<sim_core::campaign::backend::SourceProcessContext>,
    ) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Title)?;
        if self.resolver.is_some() {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "PACKAGE_SET_ALREADY_INSTALLED: replay load requires a fresh runtime",
            ));
        }
        // The map has no live environment. A deferred flight restore can
        // require a different island, including a secret continuation.
        if inputs.first().is_some_and(|input| input.defer_environment) {
            if world {
                let level = Mc2RuntimePackageResolver::saved_world_level(save_json)
                    .map_err(|message| AbiError::new(MC_STATUS_VALIDATION_FAILED, message))?;
                for input in &mut inputs {
                    input.prepared = None;
                }
                let selected = resolver.installed_package_root(&level)
                    .and_then(|root| inputs.iter_mut().find(|input| input.campaign.package_root == root))
                    .ok_or_else(|| AbiError::new(MC_STATUS_VALIDATION_FAILED, "missing saved environment"))?;
                selected.prepare_entry(&mut resolver)?;
            } else {
                // Legacy flight replays can visit several environments.
                let header: serde_json::Value = serde_json::from_slice(save_json)
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
                if header["save_contract"] != sim_core::campaign::backend::MC2_CAMPAIGN_MAP_SAVE_CONTRACT {
                    preflight_sound_banks(&mut inputs, &mut resolver)?;
                }
            }
        }
        let guard = RuntimeGuard { runtime_id: handle, generation };
        if world {
            resolver.load_game_state(&mut self.runtime, guard, handle, save_json, source_context)
                .map_err(map_replay_save_error)?;
        } else {
            match source_context {
                Some(context) => resolver.load_replay_with_source_context(
                    &mut self.runtime, guard, handle, save_json, context,
                ),
                None => resolver.load_replay(&mut self.runtime, guard, handle, save_json),
            }.map_err(map_replay_save_error)?;
        }
        self.resolver = Some(resolver);
        self.installed_inputs = inputs;
        self.reset_audio();
        Ok(())
    }

    pub(super) fn take_campaign_presentation_record(
        &mut self,
    ) -> AbiResult<super::campaign_abi::CampaignSessionRecord> {
        let display = self.runtime.display_settings();
        let player_names_visible = self.runtime.source_player_names_visible();
        let player_label_locale = self.runtime.selected_locale_binding();
        let player_label_name = self.runtime.presentation_player_name();
        let render_options = sim_core::day_indexed_frame::WorldRenderOptions {
            reflections: display.reflections,
            sky: display.sky,
            shadows: display.shadows,
            flat_shading: display.flat_shading,
            viewport_size: display.viewport_size,
        };
        let generation = self.session()?.identity().generation;
        let target_slot = self.presentation_slot.unwrap_or(0);
        if !self.campaign_presentation_dirty
            && self
                .campaign_presentation
                .as_ref()
                .is_some_and(|record| record.generation == generation)
        {
            let mut record = self.campaign_presentation.take().unwrap();
            if let super::campaign_abi::CampaignSessionKind::Campaign {
                reset,
                day_frame_state,
                ..
            } = &mut record.kind
            {
                if target_slot != self.campaign_presentation_slot {
                    if let super::campaign_abi::CampaignAuthority::Descriptor(campaign) = reset {
                        if let Err(error) = campaign.simulation_mut().switch_presentation_human(target_slot) {
                            self.campaign_presentation = Some(record);
                            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, error));
                        }
                        self.campaign_presentation_slot = target_slot;
                    }
                }
                day_frame_state.set_render_options(render_options);
                if let Err(error) = day_frame_state.bind_player_names(
                    player_names_visible,
                    player_label_locale,
                    player_label_name,
                ) {
                    self.campaign_presentation = Some(record);
                    return Err(AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()));
                }
            }
            return Ok(record);
        }
        let (generation, mut campaign) = {
            let session = self.session()?;
            (
                session.identity().generation,
                session.backend().campaign_presentation_source().clone(),
            )
        };
        if target_slot != 0 {
            campaign
                .simulation_mut()
                .switch_presentation_human(target_slot)
                .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error))?;
        }
        self.campaign_presentation_slot = target_slot;
        let selection = campaign.definition().identity;
        let input = self
            .installed_inputs
            .iter()
            .find(|input| {
                sim_core::campaign::spec::CampaignDefinition::declared_selection(
                    &input.campaign.package_root,
                )
                .is_ok_and(|candidate| candidate == selection)
            })
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_VALIDATION_FAILED,
                    "active game-runtime campaign has no selection-bound installed resource",
                )
            })?;
        let inspection = campaign.inspection_arc();
        let retained = self.campaign_presentation.take().and_then(|record| {
            if record.generation != generation {
                return None;
            }
            let super::campaign_abi::CampaignSessionKind::Campaign {
                reset,
                day_frame_assets,
                day_frame_state,
                ..
            } = record.kind
            else {
                return None;
            };
            (reset.definition_identity() == selection).then_some((
                day_frame_assets,
                day_frame_state,
                record.day_music,
                record.effect_state_hashes,
            ))
        });
        let initializing = retained.is_none();
        let (assets, mut state, mut music, mut effect_state_hashes) = match (retained, &input.prepared) {
            (Some(retained), _) => retained,
            (None, Some(entry)) => (
                Some(Arc::clone(&entry.frames)),
                DayIndexedFrameState::new(generation),
                entry.music,
                BTreeMap::new(),
            ),
            (None, None) => (
                load_optional_day_frame_assets(
                    input.campaign.owner_cache.as_deref().and_then(Path::to_str),
                    inspection.as_ref(),
                    Some(&campaign.definition().package_sha256),
                )?
                .map(Arc::new),
                DayIndexedFrameState::new(generation),
                super::campaign_audio::load_campaign_music(
                    input
                        .presentation_cache
                        .as_deref()
                        .or(input.campaign.owner_cache.as_deref()),
                    selection,
                    inspection.package_sha256(),
                    &campaign.definition().package_sha256,
                )?,
                BTreeMap::new(),
            ),
        };
        let definition = self.session()?.definition();
        let goat_visual = definition.mc2_goat_visual()
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        let fireball_visual = definition.mc2_fireball_projectile_override()
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        let entity_visual_identity = definition.mc2_entity_sprite_identity();
        let spell_pickup_visual_identity = definition.mc2_spell_pickup_visual_identity();
        let terrain_material_identity = definition.mc2_hosted_terrain_material_identity();
        let mut assets = assets;
        if let Some(assets) = assets.as_mut() {
            let terrain_materials_changed = assets.hosted_terrain_material_identity() != terrain_material_identity;
            if terrain_materials_changed {
                Arc::make_mut(assets).bind_hosted_terrain_materials(definition)
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            }
            let entity_visual_changed = assets.entity_sprite_identity() != entity_visual_identity;
            if entity_visual_changed {
                Arc::make_mut(assets).bind_entity_sprites(definition, campaign.definition())
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            }
            let goat_changed = assets.goat_visual_content_address()
                != goat_visual.as_ref().map(|visual| visual.content_address.as_str());
            let fireball_changed = assets.fireball_visual_content_address()
                != fireball_visual.as_ref().map(|visual| visual.content_address.as_str());
            if goat_changed {
                Arc::make_mut(assets).bind_goat_visual(goat_visual.as_ref())
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            }
            if fireball_changed {
                Arc::make_mut(assets).bind_fireball_visual(fireball_visual.as_ref())
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            }
            let spell_pickup_visual_changed = assets.spell_pickup_visual_identity() != spell_pickup_visual_identity;
            if spell_pickup_visual_changed {
                Arc::make_mut(assets).bind_spell_pickup_visuals(definition)
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            }
            if goat_changed || fireball_changed || entity_visual_changed || terrain_materials_changed || spell_pickup_visual_changed {
                state.invalidate_primary_view(false);
                state.invalidate_primary_view(true);
            }
        } else if goat_visual.is_some() || fireball_visual.is_some() || entity_visual_identity.is_some()
            || terrain_material_identity.is_some()
            || spell_pickup_visual_identity.is_some()
        {
            return Err(AbiError::new(
                MC_STATUS_VALIDATION_FAILED,
                "published sprite visual requires a qualified environment cache",
            ));
        }
        state.set_render_options(render_options);
        state
            .bind_player_names(player_names_visible, player_label_locale, player_label_name)
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
        if initializing
            && (self.runtime.identity().mode == RuntimeMode::Paused
                || !self
                    .runtime
                    .identity()
                    .player_preferences
                    .preferences
                    .music_enabled)
        {
            if let Some(music) = music.as_mut() {
                music.stop();
            }
        }
        self.audio.sync_effect_hashes(&mut effect_state_hashes);
        self.campaign_presentation_dirty = false;
        Ok(super::campaign_abi::CampaignSessionRecord {
            kind: super::campaign_abi::CampaignSessionKind::Campaign {
                inspection,
                reset: super::campaign_abi::CampaignAuthority::Descriptor(campaign),
                day_frame_assets: assets,
                day_frame_state: state,
            },
            generation,
            day_music: music,
            effect_state_hashes,
        })
    }

    pub(super) fn retain_campaign_presentation_record(
        &mut self,
        record: super::campaign_abi::CampaignSessionRecord,
    ) {
        self.campaign_presentation = Some(record);
    }

    pub(super) fn uses_high_primary_frame(&self) -> bool {
        self.runtime.display_settings().resolution_mode == 2
    }

    pub(super) fn commit_primary_sprite_visibility(
        &mut self,
        record: &super::campaign_abi::CampaignSessionRecord,
        high: bool,
    ) -> AbiResult<()> {
        let super::campaign_abi::CampaignSessionKind::Campaign { day_frame_state, .. } = &record.kind else {
            return Ok(());
        };
        let Some(frame) = (if high { day_frame_state.current_high_frame() } else { day_frame_state.current_frame() }) else { return Ok(()); };
        // A non-rendering presentation call may retain an older cached frame.
        // It provides no new current input and must not replay that receipt.
        if frame.tick != self.session()?.identity().tick { return Ok(()); }
        if frame.generation != self.session()?.identity().generation {
            return Err(AbiError::new(MC_STATUS_GENERATION_MISMATCH, "primary frame generation differs from live authority"));
        }
        self.runtime.acknowledge_primary_sprite_frame(frame)
            .map_err(|message| AbiError::new(MC_STATUS_GENERATION_MISMATCH, message))
    }

    fn pause(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Playing)?;
        self.runtime
            .pause(RuntimeGuard {
                runtime_id: handle,
                generation,
            })
            .map_err(map_transition_error)?;
        // PauseUnpauseGame_18BB0 ends samples and stops music. CD speech
        // has separate ownership and continues across this edge.
        self.reset_audio();
        if let Some(music) = self
            .campaign_presentation
            .as_mut()
            .and_then(|r| r.day_music.as_mut())
        {
            music.stop();
        }
        self.rebind_audio_generation();
        Ok(())
    }

    fn paused_frame(
        &mut self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
    ) -> AbiResult<()> {
        self.paused_frame_timed(
            handle,
            runtime_generation,
            session_generation,
            expected_tick,
            0,
            false,
        )
    }

    fn paused_frame_timed(
        &mut self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
        elapsed_centiseconds: u32,
        show_objective: bool,
    ) -> AbiResult<()> {
        self.validate_transition(handle, runtime_generation, RuntimeMode::Paused)?;
        self.campaign_presentation_dirty = true;
        let guard = SessionGuard {
            session_id: handle,
            generation: session_generation,
            expected_tick,
        };
        self.runtime
            .paused_campaign_frame_timed(
                RuntimeGuard {
                    runtime_id: handle,
                    generation: runtime_generation,
                },
                guard,
                elapsed_centiseconds,
                show_objective,
            )
            .map_err(map_paused_frame_error)?;
        self.sync_audio_after_submission(true)
    }

    fn presentation_frame(
        &mut self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
        notifications_visible: bool,
    ) -> AbiResult<()> {
        self.runtime
            .presentation_frame(
                RuntimeGuard {
                    runtime_id: handle,
                    generation: runtime_generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick,
                },
                notifications_visible,
            )
            .map_err(map_transition_error)?;
        self.campaign_presentation_dirty = true;
        Ok(())
    }

    fn resume(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Paused)?;
        self.runtime
            .resume(RuntimeGuard {
                runtime_id: handle,
                generation,
            })
            .map_err(map_transition_error)?;
        if self
            .runtime
            .identity()
            .player_preferences
            .preferences
            .music_enabled
        {
            if let Some(music) = self
                .campaign_presentation
                .as_mut()
                .and_then(|r| r.day_music.as_mut())
            {
                music.restart();
            }
        }
        self.rebind_audio_generation();
        Ok(())
    }

    fn accept_transition(
        &mut self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
    ) -> AbiResult<()> {
        self.ensure_open()?;
        let resolver = self.resolver.as_ref().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "MISSING_RUNTIME_RESOLVER: completion transition requires an installed package set",
            )
        })?;
        let receipt = resolver
            .accept_transition(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation: runtime_generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick,
                },
            )
            .map_err(map_transition_error)?;
        self.completion_transition_receipt = Some(BoundaryTransitionReceipt::OrdinaryCompletion {
            ordinary_completion: receipt,
        });
        self.campaign_presentation = None;
        self.reset_audio();
        Ok(())
    }

    fn completion_transition_receipt(&self) -> AbiResult<&CompletionTransitionReceipt> {
        self.ensure_open()?;
        self.completion_transition_receipt
            .as_ref()
            .and_then(BoundaryTransitionReceipt::ordinary_completion)
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "NO_COMPLETION_TRANSITION_RECEIPT: no completion transition has been accepted",
                )
            })
    }

    fn campaign_menu_command(
        &mut self,
        handle: u64,
        generation: u64,
        request: &str,
    ) -> AbiResult<()> {
        self.validate_transition(handle, generation, RuntimeMode::Campaign)?;
        let command = serde_json::from_str::<sim_core::game_runtime::CampaignMenuCommand>(request)
            .map_err(|error| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    format!("INVALID_CAMPAIGN_ACTION: {error}"),
                )
            })?;
        let resolver = self.resolver.as_ref().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "MISSING_RUNTIME_RESOLVER: campaign requires installed packages",
            )
        })?;
        resolver
            .campaign_menu_command(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
                command,
            )
            .map_err(map_transition_error)?;
        self.completion_transition_receipt = None;
        Ok(())
    }

    fn finish_mission_if_ready(
        &mut self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
    ) -> AbiResult<()> {
        self.validate_transition(handle, runtime_generation, RuntimeMode::Playing)?;
        if self.session()?.backend().mission_retry_requested() {
            self.runtime.retry_mission_if_ready(
                RuntimeGuard { runtime_id: handle, generation: runtime_generation },
                SessionGuard { session_id: handle, generation: session_generation, expected_tick },
            ).map_err(map_transition_error)?;
            self.completion_transition_receipt = Some(BoundaryTransitionReceipt::MissionRetry);
            self.campaign_presentation = None;
            self.reset_audio();
            return Ok(());
        }
        let resolver = self.resolver.as_ref().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "MISSING_RUNTIME_RESOLVER: mission boundary requires installed packages",
            )
        })?;
        let exit = self
            .session()?
            .backend()
            .campaign_presentation_source()
            .simulation()
            .level_exit_sequence();
        let refreshed = if exit.complete
            && exit.result_code == 0x1a
            && exit.ordinary_exit_route != OrdinaryExitRoute::SecretReturnFromParentContinuation
        {
            let mut candidate = resolver.clone();
            let mut inputs = self.installed_inputs.clone();
            preflight_sound_banks(&mut inputs, &mut candidate)?;
            Some((candidate, inputs))
        } else {
            None
        };
        let candidate = refreshed.as_ref().map_or(resolver, |(candidate, _)| candidate);
        if let Some(receipt) = candidate
            .advance_secret_if_ready(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation: runtime_generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick,
                },
            )
            .map_err(map_transition_error)?
        {
            if let Some((resolver, inputs)) = refreshed {
                self.resolver = Some(resolver);
                self.installed_inputs = inputs;
            }
            self.completion_transition_receipt =
                Some(BoundaryTransitionReceipt::SecretTransition {
                    secret_transition: receipt,
                });
            self.campaign_presentation = None;
            self.reset_audio();
            return Ok(());
        }
        let completion = self
            .session()?
            .completion_status(SessionGuard {
                session_id: handle,
                generation: session_generation,
                expected_tick,
            })
            .map_err(|error| {
                map_transition_error(RuntimeTransitionError::SessionGuard(Box::new(error)))
            })?
            .value;
        match completion {
            sim_session::GameCompletionStatus::InProgress => Ok(()),
            sim_session::GameCompletionStatus::Completed { .. } => self.accept_transition(
                handle,
                runtime_generation,
                session_generation,
                expected_tick,
            ),
            sim_session::GameCompletionStatus::Unsupported => Err(map_transition_error(
                RuntimeTransitionError::InvalidCompletion {
                    message: "gameplay backend does not expose semantic completion".to_owned(),
                },
            )),
            sim_session::GameCompletionStatus::Invalid { message } => Err(map_transition_error(
                RuntimeTransitionError::InvalidCompletion { message },
            )),
        }
    }

    fn close(
        &mut self,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
    ) -> AbiResult<()> {
        self.ensure_open()?;
        let resolver = self.resolver.as_ref().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "campaign return needs its installed package resolver",
            )
        })?;
        if let Some(receipt) = resolver
            .abandon_secret_if_active(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation: runtime_generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick,
                },
            )
            .map_err(map_transition_error)?
        {
            self.completion_transition_receipt =
                Some(BoundaryTransitionReceipt::SecretTransition {
                    secret_transition: receipt,
                });
            self.campaign_presentation = None;
            self.reset_audio();
            return Ok(());
        }
        self.resolver
            .as_ref()
            .ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "campaign return needs its installed package resolver",
                )
            })?
            .close_to_title(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation: runtime_generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick,
                },
            )
            .map_err(map_transition_error)?;
        self.completion_transition_receipt = None;
        self.campaign_presentation = None;
        self.reset_audio();
        Ok(())
    }

    fn validate_transition(
        &self,
        handle: u64,
        generation: u64,
        expected_mode: RuntimeMode,
    ) -> AbiResult<()> {
        self.ensure_open()?;
        let (runtime_id, expected_generation, mode) = self.runtime.presentation_identity();
        let actual = RuntimeGuard {
            runtime_id: handle,
            generation,
        };
        let guard_code = if handle != runtime_id {
            Some(RuntimeGuardErrorCode::RuntimeMismatch)
        } else if generation != expected_generation {
            Some(RuntimeGuardErrorCode::GenerationMismatch)
        } else {
            None
        };
        if let Some(code) = guard_code {
            return Err(map_transition_error(RuntimeTransitionError::Guard(
                Box::new(RuntimeGuardError {
                    code,
                    expected: self.runtime.identity(),
                    actual,
                }),
            )));
        }
        if mode != expected_mode {
            return Err(map_transition_error(RuntimeTransitionError::InvalidMode {
                expected: expected_mode,
                actual: mode,
            }));
        }
        Ok(())
    }
}

fn runtime_arc(handle: u64) -> AbiResult<Arc<Mutex<super::game_session_abi::NeutralSession>>> {
    if handle == 0 {
        return Err(AbiError::new(
            MC_STATUS_UNKNOWN_HANDLE,
            "game runtime handle zero is invalid",
        ));
    }
    with_registry(|registry| match registry.sessions.get(&handle) {
        Some(super::campaign_abi::RegistryEntry::Neutral(runtime)) => Ok(Arc::clone(runtime)),
        _ => Err(AbiError::new(
            MC_STATUS_UNKNOWN_HANDLE,
            format!("unknown game runtime handle {handle}"),
        )),
    })
}

#[derive(Clone, Copy)]
enum AnyRuntime<'a> {
    Mc2(&'a RuntimeRecord),
    Authored(&'a authored_runtime_abi::AuthoredRuntimeRecord),
}
enum AnyRuntimeMut<'a> {
    Mc2(&'a mut RuntimeRecord),
    Authored(&'a mut authored_runtime_abi::AuthoredRuntimeRecord),
}
fn with_any_runtime<T>(handle: u64, operation: impl FnOnce(AnyRuntime<'_>) -> AbiResult<T>) -> AbiResult<T> {
    let entry = runtime_arc(handle)?;
    let slot = entry.lock().map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
    match &*slot {
        super::game_session_abi::NeutralSession::Runtime(record) if !record.closed => operation(AnyRuntime::Mc2(record)),
        super::game_session_abi::NeutralSession::AuthoredRuntime(record) if !record.closed => operation(AnyRuntime::Authored(record)),
        _ => Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not an open game runtime")),
    }
}
fn with_authored_runtime<T>(handle: u64, operation: impl FnOnce(&authored_runtime_abi::AuthoredRuntimeRecord) -> AbiResult<T>) -> AbiResult<T> {
    with_any_runtime(handle, |runtime| match runtime {
        AnyRuntime::Authored(record) => operation(record),
        AnyRuntime::Mc2(_) => Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "authored presentation is unavailable for MC2 packages")),
    })
}
fn with_any_runtime_mut<T>(handle: u64, operation: impl FnOnce(AnyRuntimeMut<'_>) -> AbiResult<T>) -> AbiResult<T> {
    let entry = runtime_arc(handle)?;
    let mut slot = entry.lock().map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
    match &mut *slot {
        super::game_session_abi::NeutralSession::Runtime(record) if !record.closed => {
            record.campaign_presentation_dirty = true;
            operation(AnyRuntimeMut::Mc2(record))
        }
        super::game_session_abi::NeutralSession::AuthoredRuntime(record) if !record.closed => operation(AnyRuntimeMut::Authored(record)),
        _ => Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not an open game runtime")),
    }
}

fn with_runtime<T>(
    handle: u64,
    operation: impl FnOnce(&RuntimeRecord) -> AbiResult<T>,
) -> AbiResult<T> {
    let entry = runtime_arc(handle)?;
    let guard = entry
        .lock()
        .map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
    match &*guard {
        super::game_session_abi::NeutralSession::Runtime(runtime) => {
            runtime.ensure_open()?;
            operation(runtime)
        }
        _ => Err(AbiError::new(
            MC_STATUS_UNKNOWN_HANDLE,
            format!("handle {handle} is not a game runtime"),
        )),
    }
}

/// Read the authoritative feedback of the primary rendered frame for a local play report.
pub fn report_primary_visibility(handle: u64) -> Result<Option<sim_core::campaign::backend::Mc2PrimaryVisibilityChange>, String> {
    with_runtime(handle, |r| Ok(r.session()?.backend().pending_primary_visibility().cloned())).map_err(|error| error.message)
}

/// The effective objective-language binding after local configuration is resolved.
pub fn report_foreign_objective_text(handle: u64) -> Result<bool, String> {
    with_runtime(handle, |record| Ok(record.runtime.show_foreign_objective_text()))
        .map_err(|error| error.message)
}

fn with_runtime_mut<T>(
    handle: u64,
    operation: impl FnOnce(&mut RuntimeRecord) -> AbiResult<T>,
) -> AbiResult<T> {
    let entry = runtime_arc(handle)?;
    let mut guard = entry
        .lock()
        .map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
    match &mut *guard {
        super::game_session_abi::NeutralSession::Runtime(runtime) => {
            runtime.ensure_open()?;
            runtime.campaign_presentation_dirty = true;
            operation(runtime)
        }
        _ => Err(AbiError::new(
            MC_STATUS_UNKNOWN_HANDLE,
            format!("handle {handle} is not a game runtime"),
        )),
    }
}

fn map_transition_error(error: RuntimeTransitionError) -> AbiError {
    if let RuntimeTransitionError::SessionGuard(error) = error {
        return super::game_session_abi::map_guard_error(*error);
    }
    let status = match &error {
        RuntimeTransitionError::Guard(error)
            if matches!(error.code, RuntimeGuardErrorCode::GenerationMismatch) =>
        {
            MC_STATUS_GENERATION_MISMATCH
        }
        RuntimeTransitionError::InvalidRuntimeId | RuntimeTransitionError::Guard(_) => {
            MC_STATUS_UNKNOWN_HANDLE
        }
        RuntimeTransitionError::SessionGuard(_) => {
            unreachable!("session guard errors return before status matching")
        }
        RuntimeTransitionError::InvalidMode { .. } => MC_STATUS_INVALID_ARGUMENT,
        RuntimeTransitionError::InvalidRuntimeFlow { .. }
        | RuntimeTransitionError::InvalidNextDefinition { .. }
        | RuntimeTransitionError::InvalidReplay { .. }
        | RuntimeTransitionError::InvalidCompletion { .. } => MC_STATUS_VALIDATION_FAILED,
        RuntimeTransitionError::CompletionNotReady => MC_STATUS_INVALID_ARGUMENT,
        RuntimeTransitionError::GenerationExhausted => MC_STATUS_GENERATION_MISMATCH,
    };
    AbiError::new(status, error.to_string())
}

fn map_replay_save_error(error: Mc2CampaignReplaySaveError) -> AbiError {
    match error {
        Mc2CampaignReplaySaveError::InvalidMode => AbiError::new(
            MC_STATUS_INVALID_ARGUMENT,
            "replay save requires Playing mode",
        ),
        Mc2CampaignReplaySaveError::InvalidSave { message } => AbiError::new(
            MC_STATUS_VALIDATION_FAILED,
            format!("INVALID_REPLAY_SAVE: {message}"),
        ),
        Mc2CampaignReplaySaveError::Definition(error) => AbiError::new(
            MC_STATUS_VALIDATION_FAILED,
            format!("INVALID_REPLAY_DEFINITION: {error}"),
        ),
        Mc2CampaignReplaySaveError::Runtime(error) => map_transition_error(error),
        Mc2CampaignReplaySaveError::Restore(
            sim_core::game_runtime::RestorePlayingError::Transition(error),
        ) => map_transition_error(error),
        Mc2CampaignReplaySaveError::Restore(
            sim_core::game_runtime::RestorePlayingError::Session(
                OpenSessionError::InvalidSessionId,
            ),
        ) => AbiError::new(
            MC_STATUS_INVALID_ARGUMENT,
            "INVALID_SESSION_ID: replay target session ID is zero",
        ),
        Mc2CampaignReplaySaveError::Restore(
            sim_core::game_runtime::RestorePlayingError::Session(OpenSessionError::Adapter(error)),
        ) => super::game_session_abi::map_campaign_error(error),
        Mc2CampaignReplaySaveError::Restore(
            sim_core::game_runtime::RestorePlayingError::ReplayStep {
                command_index,
                error,
            },
        ) => AbiError::new(
            MC_STATUS_VALIDATION_FAILED,
            format!("REPLAY_STEP_REJECTED at command {command_index}: {error}"),
        ),
        Mc2CampaignReplaySaveError::Restore(
            sim_core::game_runtime::RestorePlayingError::ReplayPausedFrame {
                operation_index,
                error,
            },
        ) => AbiError::new(
            MC_STATUS_VALIDATION_FAILED,
            format!("REPLAY_PAUSED_FRAME_REJECTED at operation {operation_index}: {error}"),
        ),
    }
}

fn map_paused_frame_error(
    error: PausedFrameError<sim_core::campaign::backend::CampaignBackendError>,
) -> AbiError {
    match error {
        PausedFrameError::Transition(error) => map_transition_error(error),
        PausedFrameError::Session(sim_session::GameSessionError::Guard(error)) => {
            super::game_session_abi::map_guard_error(error)
        }
        PausedFrameError::Session(sim_session::GameSessionError::Backend(error)) => {
            super::game_session_abi::map_campaign_error(error)
        }
    }
}

fn map_open_level_error(
    error: OpenLevelError<sim_core::campaign::backend::CampaignBackendError>,
) -> AbiError {
    match error {
        OpenLevelError::Transition(error) => map_transition_error(error),
        OpenLevelError::Session(OpenSessionError::InvalidSessionId) => AbiError::new(
            MC_STATUS_INVALID_ARGUMENT,
            "INVALID_SESSION_ID: nested runtime session ID is zero",
        ),
        OpenLevelError::Session(OpenSessionError::Adapter(error)) => {
            super::game_session_abi::map_campaign_error(error)
        }
    }
}

fn campaign_inputs(package: String, owner_cache: String) -> AbiResult<Mc2CampaignInputs> {
    if package.is_empty() {
        return Err(AbiError::new(
            MC_STATUS_INVALID_ARGUMENT,
            "package_dir must be non-empty",
        ));
    }
    Ok(if owner_cache.is_empty() {
        Mc2CampaignInputs::new(package)
    } else {
        Mc2CampaignInputs::with_owner_cache(package, owner_cache)
    })
}

fn installed_package_set_inputs(
    request_json: String,
    request_json_len: u32,
) -> AbiResult<Vec<InstalledCampaignInput>> {
    if request_json_len > MAX_INSTALLED_PACKAGE_SET_JSON_BYTES {
        return Err(AbiError::new(
            MC_STATUS_BOUNDS,
            format!(
                "installed package-set JSON is {request_json_len} bytes, maximum is {MAX_INSTALLED_PACKAGE_SET_JSON_BYTES}"
            ),
        ));
    }
    let request: InstalledPackageSetRequest =
        serde_json::from_str(&request_json).map_err(|error| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!("invalid installed package-set JSON: {error}"),
            )
        })?;
    if request.request_contract != INSTALLED_PACKAGE_SET_CONTRACT {
        return Err(AbiError::new(
            MC_STATUS_UNSUPPORTED_VERSION,
            format!(
                "unsupported installed package-set contract {}",
                request.request_contract
            ),
        ));
    }
    if request.authored_game_workspace_path.is_some() {
        return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "authored game workspace requires authored packages"));
    }
    if request.packages.is_empty() {
        return Err(AbiError::new(
            MC_STATUS_INVALID_ARGUMENT,
            "installed package set must contain at least one resource location",
        ));
    }
    if request.packages.len() > MAX_INSTALLED_PACKAGE_COUNT {
        return Err(AbiError::new(
            MC_STATUS_BOUNDS,
            format!(
                "installed package set must contain 1..={MAX_INSTALLED_PACKAGE_COUNT} resource locations"
            ),
        ));
    }
    request
        .packages
        .into_iter()
        .map(|location| {
            if request.defer_environment
                && (location.owner_cache_path.as_deref().is_none_or(str::is_empty)
                    || location.presentation_cache_path != location.owner_cache_path
                    || location.authored_workspace_path.is_some())
            {
                return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT,
                    "deferred loading requires a single installed environment per mission"));
            }
            if location.package_dir.trim().is_empty()
                || location
                    .owner_cache_path
                    .as_deref()
                    .is_some_and(|path| !path.is_empty() && path.trim().is_empty())
                || location
                    .presentation_cache_path
                    .as_deref()
                    .is_some_and(|path| !path.is_empty() && path.trim().is_empty())
                || location
                    .authored_workspace_path
                    .as_deref()
                    .is_some_and(|path| path.trim().is_empty())
                || location
                    .gameplay_cache_path
                    .as_deref()
                    .is_some_and(|path| !path.is_empty() && path.trim().is_empty())
            {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "installed package resource paths must be nonblank",
                ));
            }
            let mut campaign = campaign_inputs(
                location.package_dir,
                location.owner_cache_path.unwrap_or_default(),
            )?;
            if let Some(workspace) = location.authored_workspace_path {
                campaign = campaign.with_authored_workspace(workspace);
            }
            if let Some(path) = location.gameplay_cache_path.filter(|path| !path.is_empty()) {
                campaign = campaign.with_castle_gameplay_cache(path);
            }
            Ok(InstalledCampaignInput {
                campaign,
                defer_environment: request.defer_environment,
                sound_bank: None,
                music_available: Cell::new(None),
                prepared: None,
                presentation_cache: location
                    .presentation_cache_path
                    .filter(|path| !path.is_empty())
                    .map(std::path::PathBuf::from),
            })
        })
        .collect()
}

fn write_save_bytes(
    bytes: &[u8],
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> AbiResult<()> {
    require_output(out_length, "save out_length")?;
    let length = u32::try_from(bytes.len())
        .map_err(|_| AbiError::new(MC_STATUS_BOUNDS, "save exceeds u32"))?;
    write_output(out_length, length);
    if capacity < length {
        return Err(AbiError::new(
            MC_STATUS_BOUNDS,
            format!("save requires {length} bytes, capacity is {capacity}"),
        ));
    }
    if length > 0 && buffer.is_null() {
        return Err(AbiError::new(
            MC_STATUS_NULL_POINTER,
            "save output buffer is null",
        ));
    }
    // SAFETY: the caller supplied a writable byte buffer with at least
    // `length` bytes, validated above.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len()) };
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_contract_json_v1(
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        let contract = serde_json::json!({
            "runtime_contract": sim_core::game_runtime::GAME_RUNTIME_CONTRACT,
            "transport_contract": GAME_RUNTIME_TRANSPORT_CONTRACT,
            "transport_version": 12,
            "definition_contract": sim_core::game_definition::GAME_DEFINITION_SCHEMA,
            "semantic_contract_version": sim_core::game_definition::SEMANTIC_CONTRACT_VERSION,
            "encoding": "utf-8-json",
            "u64_counter_encoding": "decimal-string",
            "modes": ["title", "campaign", "loading", "playing", "paused"],
            "transitions": ["bootstrap_package_set", "restart_new_game", "show_new_game_map", "open_level", "cancel_loading", "load_replay_save", "pause", "paused_frame", "resume", "accept_completion_transition", "finish_mission_if_ready", "campaign_menu_command", "close"],
            "playing_session_transport": "mc_game_session_*_v1 on the same handle",
            "package_profile": "mc2-campaign",
            "installed_package_set": {
                "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
                "transport": "mc_game_runtime_bootstrap_package_set_json_v1",
                "selection_authority": "rust_owned_semantic_flow",
                "input_order": "unordered_resource_locations",
                "lifetime": "immutable_until_destroy"
            },
            "world_save": {
                "save_contract": sim_core::campaign::backend::MC2_WORLD_SAVE_CONTRACT,
                "save_transport": "mc_game_runtime_save_world_json_v1",
                "load_transport": "mc_game_runtime_load_world_with_retained_packages_json_v1",
                "cold_load_transport": "mc_game_runtime_load_world_json_v1",
                "client_semantics": "opaque_utf8_json"
            },
            "replay_save": {
                "save_contract": MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT,
                "save_transport": "mc_game_runtime_save_replay_json_v1",
                "load_transport": "mc_game_runtime_load_replay_json_v1",
                "warm_load_transport": "mc_game_runtime_load_replay_from_runtime_json_v1",
                "load_package_authority": "complete_unordered_resource_set",
                "client_semantics": "opaque_utf8_json"
            },
            "paused_frame": {
                "transport": "mc_game_runtime_paused_frame_v1",
                "gameplay_tick": "frozen",
                "session_identity": "unchanged",
                "deterministic_work": "package_declared_pre_gate",
                "replay": "ordered_operation"
            },
            "presentation_frame": {
                "transport": "mc_game_runtime_presentation_frame_v1",
                "observation_transport": "mc_game_runtime_participant_notifications_json_v1",
                "gameplay_tick": "frozen",
                "session_identity": "unchanged",
                "deterministic_work": "package_presentation_only",
                "replay": "ordered_operation"
            },
            "frontend_media": {
                "contract": sim_core::game_runtime::media::MEDIA_CONTRACT,
                "command_transport": "mc_game_runtime_media_command_json_v1",
                "observation": "identity.frontend_media",
                "maximum_command_json_bytes": 256 * 1024,
                "guards": ["runtime_generation", "title_or_pending_campaign_return_mode"],
                "campaign_return_observation": "identity.frontend_media.campaign_return"
            },
            "player_preferences": {
                "command_transport": "mc_game_runtime_preferences_command_json_v1",
                "observation": "identity.player_preferences",
                "maximum_command_json_bytes": 64 * 1024,
                "guards": ["runtime_generation", "frontend_or_opening_install"]
            },
            "runtime_flow": {
                "title": "absent",
                "loading": "pending_definition.runtime_flow",
                "playing_and_paused": "active_runtime_flow",
                "presentation_cue": "identity.presentation"
            },
            "loading_presentation": {
                "schema": "mc2-loading-presentation/v1",
                "transport": "mc_game_runtime_loading_presentation_json_v1",
                "cancel_transport": "mc_game_runtime_cancel_loading_v1",
                "destination_authority": "exact_installed_pending_definition",
                "guards": ["runtime_generation", "loading_mode"]
            },
            "completion_transition": {
                "receipt_contract": COMPLETION_TRANSITION_RECEIPT,
                "accept_transport": "mc_game_runtime_accept_transition_v1",
                "receipt_transport": "mc_game_runtime_completion_transition_receipt_json_v1",
                "destination_authority": "rust_owned_semantic_flow",
                "package_authority": "installed_package_resolver",
                "presentation_sequence": "ordered_rust_owned_semantic_cues",
                "guards": ["runtime_generation", "session_generation", "expected_tick"]
            },
            "limits": {
                "maximum_output_json_bytes": super::game_session_abi::MAX_OUTPUT_JSON_BYTES,
                "maximum_installed_package_set_json_bytes": MAX_INSTALLED_PACKAGE_SET_JSON_BYTES,
                "maximum_installed_package_count": MAX_INSTALLED_PACKAGE_COUNT,
                "maximum_replay_save_json_bytes": MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES,
                "json_length_type": "u32"
            }
        });
        super::game_session_abi::write_json(&contract, buffer, capacity, out_length)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_create_v1(out_handle: *mut u64) -> i32 {
    boundary_value(out_handle, struct_size::<u64>(), || {
        let handle = with_registry_mut(Registry::reserve_handle)?;
        let runtime = RuntimeRecord::title(handle)?;
        with_registry_mut(|registry| {
            registry.insert_neutral(
                handle,
                super::game_session_abi::NeutralSession::Runtime(runtime),
            )
        })?;
        Ok(handle)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_identity_json_v1(
    handle: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_any_runtime(handle, |runtime| {
            if let AnyRuntime::Authored(authored) = runtime {
                let mut identity = serde_json::to_value(authored.identity())
                    .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
                identity["package_kind"] = serde_json::json!("authored");
                return super::game_session_abi::write_json(&identity, buffer, capacity, out_length);
            }
            let AnyRuntime::Mc2(runtime) = runtime else { unreachable!() };
            let identity = runtime.public_identity()?;
            super::game_session_abi::write_json(&identity, buffer, capacity, out_length)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_audio_command_for_event_v1(
    handle: u64,
    generation: u64,
    event_sequence: u64,
    out_command: *mut McAudioCommandV2,
    out_command_size: u32,
) -> i32 {
    boundary_value(out_command, out_command_size, || {
        with_runtime(handle, |record| {
            record.audio.validate_generation(generation)?;
            record
                .audio
                .commands
                .get(&event_sequence)
                .copied()
                .ok_or_else(|| {
                    AbiError::new(
                        MC_STATUS_BOUNDS,
                        format!("campaign event {event_sequence} has no retained audio command"),
                    )
                })
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_audio_sample_copy_v1(
    handle: u64,
    generation: u64,
    asset_ref_index: u32,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        require_output(out_length, "sample length")?;
        with_runtime(handle, |record| {
            record.audio.validate_generation(generation)?;
            let session = record.session()?;
            let role = super::campaign_audio_state::sample_role(asset_ref_index)
                .ok_or_else(|| AbiError::new(MC_STATUS_BOUNDS, "unknown retained campaign audio asset"))?;
            let bytes = session.definition()
                .mc2_sample_bytes(role)
                .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?
                .ok_or_else(|| AbiError::new(MC_STATUS_BOUNDS, "campaign audio asset is not bound"))?;
            let length = u32::try_from(bytes.len())
                .map_err(|_| AbiError::new(MC_STATUS_BOUNDS, "audio sample exceeds u32"))?;
            write_output(out_length, length);
            if capacity < length {
                return Err(AbiError::new(MC_STATUS_BOUNDS, "audio sample buffer is too small"));
            }
            require_output(buffer, "audio sample buffer")?;
            // SAFETY: the caller supplies a writable buffer of at least length bytes.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len()) };
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_audio_voice_complete_v1(
    handle: u64,
    generation: u64,
    voice_index: u16,
    event_sequence: u64,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            record.audio.validate_generation(generation)?;
            super::audio_voice_pool::complete_audio_voice(
                &mut record.audio.voices,
                voice_index,
                event_sequence,
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_audio_command_release_v1(
    handle: u64,
    generation: u64,
    event_sequence: u64,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            record.audio.validate_generation(generation)?;
            let command =
                record.audio.commands.get(&event_sequence).ok_or_else(|| {
                    AbiError::new(MC_STATUS_BOUNDS, "campaign audio event is absent")
                })?;
            if command.action == 0 {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "campaign audio event is still pending",
                ));
            }
            record.audio.commands.remove(&event_sequence);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_audio_command_discard_v1(
    handle: u64,
    generation: u64,
    event_sequence: u64,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            record.audio.validate_generation(generation)?;
            let command = record
                .audio
                .commands
                .get(&event_sequence)
                .copied()
                .ok_or_else(|| AbiError::new(MC_STATUS_BOUNDS, "campaign audio event is absent"))?;
            if command.action == 0 {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "campaign audio event is still pending",
                ));
            }
            if let Some(voice) = record
                .audio
                .voices
                .get_mut(usize::from(command.voice_index))
            {
                if voice.is_some_and(|voice| voice.event_sequence == event_sequence) {
                    *voice = None;
                }
            }
            record.audio.commands.remove(&event_sequence);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_bootstrap_package_set_json_v1(
    handle: u64,
    generation: u64,
    request_json: *const u8,
    request_json_len: u32,
) -> i32 {
    boundary(|| {
        if request_json.is_null() && request_json_len != 0 {
            return Err(AbiError::new(
                MC_STATUS_NULL_POINTER,
                "installed package-set JSON pointer is null",
            ));
        }
        if request_json_len > MAX_INSTALLED_PACKAGE_SET_JSON_BYTES {
            return Err(AbiError::new(
                MC_STATUS_BOUNDS,
                format!(
                    "installed package-set JSON is {request_json_len} bytes, maximum is {MAX_INSTALLED_PACKAGE_SET_JSON_BYTES}"
                ),
            ));
        }
        let request_json =
            utf8_input(request_json, request_json_len, "installed package-set JSON")?;
        let entry = runtime_arc(handle)?;
        let mut slot = entry.lock().map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
        let super::game_session_abi::NeutralSession::Runtime(record) = &mut *slot else {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "package authority is already installed"));
        };
        record.validate_transition(handle, generation, RuntimeMode::Title)?;
        if record.resolver.is_some() {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "PACKAGE_SET_ALREADY_INSTALLED"));
        }
        let request: InstalledPackageSetRequest = serde_json::from_str(&request_json)
            .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, format!("invalid installed package-set JSON: {error}")))?;
        if request.request_contract != INSTALLED_PACKAGE_SET_CONTRACT {
            return Err(AbiError::new(MC_STATUS_UNSUPPORTED_VERSION, "unsupported installed package-set contract"));
        }
        let roots = request.packages.iter().map(|location| std::path::PathBuf::from(&location.package_dir)).collect::<Vec<_>>();
        match game_packages::package_set_kind(&roots).map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error))? {
            game_packages::PackageSetKind::Mc2 => record.bootstrap_package_set(handle, generation, request_json, request_json_len),
            game_packages::PackageSetKind::Authored => {
                if request.authored_game_workspace_path.as_deref().is_some_and(|p| p.trim().is_empty())
                    || request.packages.iter().any(|location| location.package_dir.trim().is_empty()
                    || location.owner_cache_path.as_deref().is_some_and(|p| !p.is_empty())
                    || location.presentation_cache_path.as_deref().is_some_and(|p| !p.is_empty())
                    || location.gameplay_cache_path.as_deref().is_some_and(|p| !p.is_empty())
                    || location.authored_workspace_path.as_deref().is_some_and(|p| p.trim().is_empty())) {
                    return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "authored sets require package directories only"));
                }
                let candidate = authored_runtime_abi::AuthoredRuntimeRecord::bootstrap(&record.runtime, handle, generation,
                    request.packages.iter().map(|item| (std::path::PathBuf::from(&item.package_dir), item.authored_workspace_path.as_ref().map(std::path::PathBuf::from))).collect(),
                    request.authored_game_workspace_path.map(std::path::PathBuf::from))?;
                *slot = super::game_session_abi::NeutralSession::AuthoredRuntime(candidate);
                Ok(())
            }
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_save_world_json_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| with_any_runtime(handle, |runtime| {
        let bytes = match runtime {
            AnyRuntime::Mc2(record) => record.save_campaign_file(handle, runtime_generation, session_generation, expected_tick, true)?,
            AnyRuntime::Authored(record) => record.save_world(handle, runtime_generation, session_generation, expected_tick)?,
        };
        write_save_bytes(&bytes, buffer, capacity, out_length)
    }))
}

/// Load a world, campaign map, or older replay into a fresh title runtime.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_load_world_json_v1(
    handle: u64,
    generation: u64,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
) -> i32 {
    boundary(|| load_runtime_replay_input(handle, generation, package_set_json,
        package_set_json_len, save_json, save_json_len, None, true))
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_save_replay_json_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_any_runtime(handle, |runtime| {
            let bytes = match runtime {
                AnyRuntime::Mc2(record) => record.save_replay(handle, runtime_generation, session_generation, expected_tick)?,
                AnyRuntime::Authored(record) => record.save(handle, runtime_generation, session_generation, expected_tick)?,
            };
            write_save_bytes(&bytes, buffer, capacity, out_length)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_load_replay_json_v1(
    handle: u64,
    generation: u64,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
) -> i32 {
    boundary(|| {
        load_runtime_replay_input(
            handle,
            generation,
            package_set_json,
            package_set_json_len,
            save_json,
            save_json_len,
            None,
            false,
        )
    })
}

/// The source's nonserialized process globals survive a menu Load. Capture
/// them from the guarded old owner without destroying it before verification.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_load_replay_from_runtime_json_v1(
    handle: u64,
    generation: u64,
    source_handle: u64,
    source_generation: u64,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
) -> i32 {
    boundary(|| {
        load_runtime_replay_input(
            handle,
            generation,
            package_set_json,
            package_set_json_len,
            save_json,
            save_json_len,
            Some((source_handle, source_generation)),
            false,
        )
    })
}

/// Reuse a distinct runtime's validated MC2 package authority while choosing
/// independently whether its nonserialized source globals are inherited.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_load_replay_with_retained_packages_json_v1(
    handle: u64,
    generation: u64,
    source_handle: u64,
    source_generation: u64,
    inherit_source_context: u8,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
) -> i32 {
    load_retained_campaign_file(handle, generation, source_handle, source_generation, inherit_source_context,
        package_set_json, package_set_json_len, save_json, save_json_len, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_load_world_with_retained_packages_json_v1(
    handle: u64,
    generation: u64,
    source_handle: u64,
    source_generation: u64,
    inherit_source_context: u8,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
) -> i32 {
    load_retained_campaign_file(handle, generation, source_handle, source_generation, inherit_source_context,
        package_set_json, package_set_json_len, save_json, save_json_len, true)
}

fn load_retained_campaign_file(
    handle: u64,
    generation: u64,
    source_handle: u64,
    source_generation: u64,
    inherit_source_context: u8,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
    world: bool,
) -> i32 {
    boundary(|| {
        if source_handle == handle {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "save load requires a distinct source runtime"));
        }
        if inherit_source_context > 1 {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "inherit_source_context must be 0 or 1"));
        }
        if package_set_json.is_null() && package_set_json_len != 0 || save_json.is_null() && save_json_len != 0 {
            return Err(AbiError::new(MC_STATUS_NULL_POINTER, "replay input pointer is null"));
        }
        let limit = if world { sim_core::campaign::backend::MAX_MC2_WORLD_SAVE_BYTES } else { MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES };
        if package_set_json_len > MAX_INSTALLED_PACKAGE_SET_JSON_BYTES
            || usize::try_from(save_json_len).unwrap_or(usize::MAX) > limit {
            return Err(AbiError::new(MC_STATUS_BOUNDS, "replay input exceeds the negotiated bound"));
        }
        let request = utf8_input(package_set_json, package_set_json_len, "replay package-set JSON")?;
        let requested = installed_package_set_inputs(request, package_set_json_len)?;
        let save = utf8_input(save_json, save_json_len, "replay save JSON")?;
        let (resolver, inputs, source_context) = with_runtime(source_handle, |record| {
            record.validate_transition(source_handle, source_generation, record.runtime.identity().mode)?;
            let resolver = record.resolver.as_ref().ok_or_else(|| AbiError::new(
                MC_STATUS_INVALID_ARGUMENT, "save source has no installed MC2 resolver",
            ))?;
            let same_location = |left: &InstalledCampaignInput, right: &InstalledCampaignInput| {
                left.campaign == right.campaign && left.presentation_cache == right.presentation_cache
            };
            if requested.len() != record.installed_inputs.len()
                || requested.iter().enumerate().any(|(index, input)| {
                    requested[..index].iter().any(|prior| same_location(prior, input))
                        || !record.installed_inputs.iter().any(|installed| same_location(input, installed))
                })
            {
                return Err(AbiError::new(MC_STATUS_VALIDATION_FAILED,
                    "save package set differs from the admitted source authority"));
            }
            let context = if inherit_source_context == 1 {
                Some(resolver.source_process_context(&record.runtime).map_err(map_transition_error)?)
            } else {
                None
            };
            Ok((resolver.clone(), record.installed_inputs.clone(), context))
        })?;
        with_runtime_mut(handle, |target| target.load_with_retained_packages(
            handle, generation, resolver, inputs, save.as_bytes(), world, source_context,
        ))
    })
}

fn load_runtime_replay_input(
    handle: u64,
    generation: u64,
    package_set_json: *const u8,
    package_set_json_len: u32,
    save_json: *const u8,
    save_json_len: u32,
    source_runtime: Option<(u64, u64)>,
    world: bool,
) -> AbiResult<()> {
    if package_set_json.is_null() && package_set_json_len != 0 {
        return Err(AbiError::new(
            MC_STATUS_NULL_POINTER,
            "replay package-set JSON pointer is null",
        ));
    }
    if save_json.is_null() && save_json_len != 0 {
        return Err(AbiError::new(
            MC_STATUS_NULL_POINTER,
            "replay save JSON pointer is null",
        ));
    }
    if package_set_json_len > MAX_INSTALLED_PACKAGE_SET_JSON_BYTES {
        return Err(AbiError::new(
            MC_STATUS_BOUNDS,
            "replay package-set JSON exceeds the negotiated bound",
        ));
    }
    let limit = if world {
        sim_core::authored_world::MAX_AUTHORED_WORLD_SAVE_BYTES.max(sim_core::campaign::backend::MAX_MC2_WORLD_SAVE_BYTES)
    } else {
        MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES
    };
    if usize::try_from(save_json_len).unwrap_or(usize::MAX) > limit {
        return Err(AbiError::new(
            MC_STATUS_BOUNDS,
            "replay save JSON exceeds the negotiated bound",
        ));
    }
    let package_set_json = utf8_input(
        package_set_json,
        package_set_json_len,
        "replay package-set JSON",
    )?;
    let save_json = utf8_input(save_json, save_json_len, "replay save JSON")?;
    let package_request: InstalledPackageSetRequest = serde_json::from_str(&package_set_json)
        .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, format!("invalid installed package-set JSON: {error}")))?;
    let roots = package_request.packages.iter().map(|item| std::path::PathBuf::from(&item.package_dir)).collect::<Vec<_>>();
    if package_request.request_contract == INSTALLED_PACKAGE_SET_CONTRACT
        && game_packages::package_set_kind(&roots).map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error))? == game_packages::PackageSetKind::Authored {
        if package_request.authored_game_workspace_path.as_deref().is_some_and(|p| p.trim().is_empty())
            || package_request.packages.iter().any(|item| item.package_dir.trim().is_empty()
            || item.owner_cache_path.as_deref().is_some_and(|p| !p.is_empty())
            || item.presentation_cache_path.as_deref().is_some_and(|p| !p.is_empty())
            || item.gameplay_cache_path.as_deref().is_some_and(|p| !p.is_empty())
            || item.authored_workspace_path.as_deref().is_some_and(|p| p.trim().is_empty())) {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "authored sets require package directories only"));
        }
        if let Some((source_handle, source_generation)) = source_runtime {
            if source_handle == handle { return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "warm replay load requires a distinct source runtime")); }
            with_any_runtime(source_handle, |source| match source {
                AnyRuntime::Authored(record) => record.validate(source_handle, source_generation, record.identity().mode),
                AnyRuntime::Mc2(_) => Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "warm authored load requires an authored source runtime")),
            })?;
        }
        let entry = runtime_arc(handle)?;
        let mut slot = entry.lock().map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
        let super::game_session_abi::NeutralSession::Runtime(record) = &mut *slot else {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "authored replay load requires a fresh runtime"));
        };
        record.validate_transition(handle, generation, RuntimeMode::Title)?;
        if record.resolver.is_some() { return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "PACKAGE_SET_ALREADY_INSTALLED")); }
        let candidate = authored_runtime_abi::AuthoredRuntimeRecord::cold_load(&record.runtime, handle, generation,
            package_request.packages.iter().map(|item| (std::path::PathBuf::from(&item.package_dir), item.authored_workspace_path.as_ref().map(std::path::PathBuf::from))).collect(),
            package_request.authored_game_workspace_path.map(std::path::PathBuf::from), save_json.as_bytes(), world)?;
        *slot = super::game_session_abi::NeutralSession::AuthoredRuntime(candidate);
        return Ok(());
    }
    let source_context = source_runtime
        .map(|(source_handle, source_generation)| {
            if source_handle == handle {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "warm replay load requires a distinct source runtime",
                ));
            }
            with_runtime(source_handle, |record| {
                record.validate_transition(
                    source_handle,
                    source_generation,
                    record.runtime.identity().mode,
                )?;
                record
                    .resolver
                    .as_ref()
                    .ok_or_else(|| {
                        AbiError::new(
                            MC_STATUS_INVALID_ARGUMENT,
                            "warm replay source has no installed MC2 resolver",
                        )
                    })?
                    .source_process_context(&record.runtime)
                    .map_err(map_transition_error)
            })
        })
        .transpose()?;
    with_runtime_mut(handle, |runtime| {
        runtime.load_campaign_file(
            handle,
            generation,
            package_set_json,
            package_set_json_len,
            save_json.as_bytes(),
            source_context,
            world,
        )
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_open_level_v1(handle: u64, generation: u64) -> i32 {
    boundary(|| with_any_runtime_mut(handle, |runtime| match runtime {
        AnyRuntimeMut::Mc2(record) => record.open_level(handle, generation),
        AnyRuntimeMut::Authored(record) => record.open_level(handle, generation),
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_show_new_game_map_v1(handle: u64, generation: u64) -> i32 {
    boundary(|| {
        with_any_runtime_mut(handle, |runtime| {
            let record = match runtime {
                AnyRuntimeMut::Authored(record) => return record.show_map(handle, generation),
                AnyRuntimeMut::Mc2(record) => record,
            };
            record
                .resolver
                .as_ref()
                .ok_or_else(|| {
                    AbiError::new(
                        MC_STATUS_INVALID_ARGUMENT,
                        "campaign map needs its installed package resolver",
                    )
                })?
                .show_new_game_map(
                    &mut record.runtime,
                    RuntimeGuard {
                        runtime_id: handle,
                        generation,
                    },
                )
                .map(|_| ())
                .map_err(map_transition_error)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_loading_presentation_json_v1(
    handle: u64,
    generation: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_runtime(handle, |record| {
            let value = record.loading_presentation(handle, generation)?;
            let observation = serde_json::json!({
                "identity": record.runtime.identity(),
                "value": value,
            });
            super::game_session_abi::write_json(&observation, buffer, capacity, out_length)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_active_entry_presentation_json_v1(
    handle: u64,
    generation: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_runtime(handle, |record| {
            let mode = record.runtime.identity().mode;
            record.validate_transition(handle, generation, if mode == RuntimeMode::Paused {
                RuntimeMode::Paused
            } else {
                RuntimeMode::Playing
            })?;
            let resolver = record.resolver.as_ref().ok_or_else(|| {
                AbiError::new(MC_STATUS_INVALID_ARGUMENT,
                    "MISSING_RUNTIME_RESOLVER: active entry presentation requires installed packages")
            })?;
            let value = resolver
                .active_entry_presentation(
                    &record.runtime,
                    RuntimeGuard {
                        runtime_id: handle,
                        generation,
                    },
                )
                .map_err(map_transition_error)?;
            // Qualify resources before sizing the envelope. The subsequent copy
            // then sees the same public identity as the caller's size query.
            let (sound_available, music_available) = record.source_audio_capabilities()?;
            let identity = record.public_identity()?;
            let observation = serde_json::json!({
                "identity": identity, "value": value,
                "source_audio_capabilities": {
                    "sound_available": sound_available, "music_available": music_available,
                },
            });
            super::game_session_abi::write_json(&observation, buffer, capacity, out_length)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_cancel_loading_v1(handle: u64, generation: u64) -> i32 {
    boundary(|| with_any_runtime_mut(handle, |runtime| match runtime {
        AnyRuntimeMut::Mc2(record) => record.cancel_loading(handle, generation),
        AnyRuntimeMut::Authored(record) => record.cancel_loading(handle, generation),
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_restart_new_game_v1(handle: u64, generation: u64) -> i32 {
    boundary(|| {
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.restart_new_game(handle, generation),
            AnyRuntimeMut::Authored(record) => record.restart(handle, generation),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_pause_v1(handle: u64, generation: u64) -> i32 {
    boundary(|| with_any_runtime_mut(handle, |runtime| match runtime {
        AnyRuntimeMut::Mc2(record) => record.pause(handle, generation),
        AnyRuntimeMut::Authored(record) => record.pause(handle, generation),
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_paused_frame_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.paused_frame(handle, runtime_generation, session_generation, expected_tick),
            AnyRuntimeMut::Authored(record) => record.paused_frame(handle, runtime_generation, session_generation, expected_tick, 0, false),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_resume_v1(handle: u64, generation: u64) -> i32 {
    boundary(|| with_any_runtime_mut(handle, |runtime| match runtime {
        AnyRuntimeMut::Mc2(record) => record.resume(handle, generation),
        AnyRuntimeMut::Authored(record) => record.resume(handle, generation),
    }))
}

fn validate_tmap_guard(record: &RuntimeRecord, runtime_generation: u64, session_generation: u64, tick: u64) -> AbiResult<()> {
    record.ensure_open()?;
    if record.runtime.identity().generation != runtime_generation {
        return Err(AbiError::new(MC_STATUS_GENERATION_MISMATCH, "stale TMAP runtime generation"));
    }
    let identity = record.session()?.identity();
    if identity.generation != session_generation {
        return Err(AbiError::new(MC_STATUS_GENERATION_MISMATCH, "stale TMAP session generation"));
    }
    if identity.tick != tick {
        return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "stale TMAP tick"));
    }
    Ok(())
}

/// Pure snapshot of the current source-owned selector images. The binary
/// format is u16 count followed by sorted (u16 selector, u32 length, bytes).
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_tmap_pixels_copy_v1(
    handle: u64, runtime_generation: u64, session_generation: u64, tick: u64,
    buffer: *mut u8, capacity: u32, out_length: *mut u32,
) -> i32 {
    boundary(|| {
        require_output(out_length, "TMAP pixel length")?;
        with_runtime(handle, |record| {
            validate_tmap_guard(record, runtime_generation, session_generation, tick)?;
            let images = record.session()?.backend().campaign_presentation_source().simulation().source_tmap_images();
            let count = u16::try_from(images.len()).map_err(|_| AbiError::new(MC_STATUS_BOUNDS, "too many TMAP images"))?;
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&count.to_le_bytes());
            for (selector, pixels) in images {
                let length = u32::try_from(pixels.len()).map_err(|_| AbiError::new(MC_STATUS_BOUNDS, "TMAP image too large"))?;
                bytes.extend_from_slice(&selector.to_le_bytes());
                bytes.extend_from_slice(&length.to_le_bytes());
                bytes.extend_from_slice(&pixels);
            }
            let length = u32::try_from(bytes.len()).map_err(|_| AbiError::new(MC_STATUS_BOUNDS, "TMAP snapshot too large"))?;
            write_output(out_length, length);
            if capacity < length { return Err(AbiError::new(MC_STATUS_BOUNDS, "TMAP pixel buffer too small")); }
            if buffer.is_null() { return Err(AbiError::new(MC_STATUS_NULL_POINTER, "TMAP pixel buffer is null")); }
            // SAFETY: the caller provided a non-null buffer of the validated capacity.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len()) };
            Ok(())
        })
    })
}

/// Acknowledge only geometry-submitted source selectors at their exact turn.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_tmap_draw_v1(
    handle: u64, runtime_generation: u64, session_generation: u64, tick: u64, yaw: i16,
    selectors: *const u16, count: u32,
) -> i32 {
    boundary(|| {
        if count > 504 { return Err(AbiError::new(MC_STATUS_BOUNDS, "too many TMAP selectors")); }
        if count > 0 && selectors.is_null() { return Err(AbiError::new(MC_STATUS_NULL_POINTER, "TMAP selectors are null")); }
        if count > 0 && !selectors.is_aligned() { return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "TMAP selectors are unaligned")); }
        let selectors = if count == 0 { &[][..] } else {
            // SAFETY: non-null selector array with caller-declared bounded extent.
            unsafe { std::slice::from_raw_parts(selectors, count as usize) }
        };
        with_runtime_mut(handle, |record| {
            validate_tmap_guard(record, runtime_generation, session_generation, tick)?;
            record.runtime.acknowledge_tmap_draw(session_generation, tick, yaw, selectors)
                .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error))?;
            record.campaign_presentation_dirty = true;
            Ok(())
        })
    })
}

/// Advance one visible/hidden presentation frame without a gameplay callback.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_presentation_frame_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    notifications_visible: u8,
) -> i32 {
    boundary(|| {
        if notifications_visible > 1 {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "notifications_visible must be zero or one",
            ));
        }
        with_runtime_mut(handle, |runtime| {
            runtime.presentation_frame(
                handle,
                runtime_generation,
                session_generation,
                expected_tick,
                notifications_visible != 0,
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_toggle_icons_map_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            record.runtime.toggle_icons_and_map(
                RuntimeGuard { runtime_id: handle, generation: runtime_generation },
                sim_session::SessionGuard {
                    session_id: handle, generation: session_generation, expected_tick,
                },
            ).map_err(map_transition_error)?;
            record.campaign_presentation_dirty = true;
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_toggle_panel_transparency_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            record.runtime.toggle_panel_transparency(
                RuntimeGuard { runtime_id: handle, generation: runtime_generation },
                sim_session::SessionGuard {
                    session_id: handle, generation: session_generation, expected_tick,
                },
            ).map_err(map_transition_error)?;
            record.campaign_presentation_dirty = true;
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_toggle_flat_shading_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            record.runtime.toggle_flat_shading(
                RuntimeGuard { runtime_id: handle, generation: runtime_generation },
                sim_session::SessionGuard {
                    session_id: handle, generation: session_generation, expected_tick,
                },
            ).map_err(map_transition_error)?;
            record.campaign_presentation_dirty = true;
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_source_resolution_toggle_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        let entry = runtime_arc(handle)?;
        let mut guard = entry.lock().map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
        let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
            return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not an MC2 game runtime"));
        };
        record.ensure_open()?;
        record.runtime.source_resolution_toggle(
            RuntimeGuard { runtime_id: handle, generation: runtime_generation },
            SessionGuard { session_id: handle, generation: session_generation, expected_tick },
        ).map_err(map_transition_error)?;
        let high = record.uses_high_primary_frame();
        if let Some(super::campaign_abi::CampaignSessionRecord {
            kind: super::campaign_abi::CampaignSessionKind::Campaign { day_frame_state, .. }, ..
        }) = record.campaign_presentation.as_mut() {
            day_frame_state.invalidate_primary_view(high);
        }
        if record.runtime.identity().player_preferences.preferences.music_enabled {
            if let Some(music) = record.campaign_presentation.as_mut().and_then(|r| r.day_music.as_mut()) {
                music.restart();
            }
        }
        record.rebind_audio_generation();
        record.campaign_presentation_dirty = true;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_source_speed_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    secondary: u8,
) -> i32 {
    boundary(|| {
        if secondary > 1 {
            return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "source speed secondary must be 0 or 1"));
        }
        // A refused source action must not invalidate the retained view.
        let entry = runtime_arc(handle)?;
        let mut guard = entry.lock().map_err(|_| {
            AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned")
        })?;
        let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
            return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
        };
        record.ensure_open()?;
        let admitted = record.runtime.source_speed(
            RuntimeGuard { runtime_id: handle, generation: runtime_generation },
            SessionGuard { session_id: handle, generation: session_generation, expected_tick },
            secondary != 0,
        ).map_err(map_transition_error)?;
        if !admitted {
            return Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED, "source speed is blocked by game state"));
        }
        record.campaign_presentation_dirty = true;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_source_viewport_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    action: u8,
) -> i32 {
    boundary(|| {
        use sim_core::game_runtime::SourceViewportAction;
        let action = match action {
            0 => SourceViewportAction::MenuDecrease,
            1 => SourceViewportAction::MenuIncrease,
            2 => SourceViewportAction::KeyboardEnlarge,
            3 => SourceViewportAction::KeyboardShrink,
            _ => return Err(AbiError::new(MC_STATUS_INVALID_ARGUMENT, "source viewport action must be 0..3")),
        };
        let entry = runtime_arc(handle)?;
        let mut guard = entry.lock().map_err(|_| {
            AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned")
        })?;
        let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
            return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
        };
        record.ensure_open()?;
        let before = record.runtime.identity().display_settings.viewport_size;
        let admitted = record.runtime.source_viewport(
            RuntimeGuard { runtime_id: handle, generation: runtime_generation },
            SessionGuard { session_id: handle, generation: session_generation, expected_tick },
            action,
        ).map_err(map_transition_error)?;
        if !admitted {
            return Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED, "source viewport is blocked by game state"));
        }
        record.campaign_presentation_dirty |= before != record.runtime.identity().display_settings.viewport_size;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_toggle_player_names_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        let entry = runtime_arc(handle)?;
        let mut guard = entry.lock().map_err(|_| {
            AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned")
        })?;
        let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
            return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
        };
        record.ensure_open()?;
        let admitted = record.runtime.toggle_player_names(
            RuntimeGuard { runtime_id: handle, generation: runtime_generation },
            SessionGuard { session_id: handle, generation: session_generation, expected_tick },
        ).map_err(map_transition_error)?;
        if !admitted {
            return Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED, "source player names are blocked by game state"));
        }
        record.campaign_presentation_dirty = true;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_paused_frame_timed_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    elapsed_centiseconds: u32,
    show_objective: u8,
) -> i32 {
    boundary(|| {
        if show_objective > 1 {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "show_objective must be zero or one",
            ));
        }
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.paused_frame_timed(handle, runtime_generation, session_generation, expected_tick, elapsed_centiseconds, show_objective != 0),
            AnyRuntimeMut::Authored(record) => record.paused_frame(handle, runtime_generation, session_generation, expected_tick, elapsed_centiseconds, show_objective != 0),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_accept_transition_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.accept_transition(handle, runtime_generation, session_generation, expected_tick),
            AnyRuntimeMut::Authored(record) => record.accept_transition(handle, runtime_generation, session_generation, expected_tick),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_finish_mission_if_ready_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.finish_mission_if_ready(handle, runtime_generation, session_generation, expected_tick),
            AnyRuntimeMut::Authored(record) => record.finish_if_ready(handle, runtime_generation, session_generation, expected_tick).map(|_| ()),
        })
    })
}

/// Status plus a transition flag, so a no-op boundary needs no identity JSON.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_finish_mission_if_ready_result_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    out_changed: *mut u8,
) -> i32 {
    boundary(|| {
        require_output(out_changed, "mission boundary transition flag")?;
        write_output(out_changed, 0);
        with_any_runtime_mut(handle, |runtime| {
            let changed = match runtime {
                AnyRuntimeMut::Mc2(record) => {
                    record.finish_mission_if_ready(handle, runtime_generation, session_generation, expected_tick)?;
                    record.runtime.presentation_identity().1 != runtime_generation
                }
                AnyRuntimeMut::Authored(record) => record.finish_if_ready(handle, runtime_generation, session_generation, expected_tick)?,
            };
            write_output(out_changed, u8::from(changed));
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_preferences_command_json_v1(
    handle: u64,
    generation: u64,
    request: *const u8,
    request_len: u32,
) -> i32 {
    boundary(|| {
        if request_len > 64 * 1024 {
            return Err(AbiError::new(
                MC_STATUS_BOUNDS,
                "preferences JSON exceeds 64KiB",
            ));
        }
        let json = utf8_input(request, request_len, "preferences command")?;
        let command: sim_core::game_runtime::preferences::PreferencesCommand = serde_json::from_str(&json).map_err(|error| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!("invalid preferences command: {error}"),
            )
        })?;
        let command = match command {
            sim_core::game_runtime::preferences::PreferencesCommand::SourceGraphics {session_guard,action}=>{
                let entry=runtime_arc(handle)?;
                let mut guard=entry.lock().map_err(|_|AbiError::new(MC_STATUS_LOCK_FAILED,"game runtime lock is poisoned"))?;
                let super::game_session_abi::NeutralSession::Runtime(record)=&mut *guard else {
                    return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE,"handle is not a game runtime"));
                };
                record.ensure_open()?;
                if record.runtime.source_graphics(RuntimeGuard {runtime_id:handle,generation},session_guard,action).map_err(map_transition_error)? {
                    record.campaign_presentation_dirty=true;return Ok(());
                }
                return Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED,"source graphics action is unavailable"));
            }
            sim_core::game_runtime::preferences::PreferencesCommand::SourceHelpMode { session_guard } => {
                let entry = runtime_arc(handle)?;
                let mut guard = entry.lock().map_err(|_| AbiError::new(
                    MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
                let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
                    return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
                };
                record.ensure_open()?;
                let result = record.runtime.source_help_mode_preferences(
                    RuntimeGuard { runtime_id: handle, generation }, session_guard,
                ).map_err(map_transition_error)?;
                return match result.source_help_mode_admitted {
                    Some(true) => { record.campaign_presentation_dirty = true; Ok(()) }
                    Some(false) => Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED,
                        "source help mode is blocked by the current settings dialog")),
                    None => Err(AbiError::new(MC_STATUS_VALIDATION_FAILED,
                        "source help mode returned no admission result")),
                };
            }
            sim_core::game_runtime::preferences::PreferencesCommand::SourceFlightAssistance { session_guard } => {
                let entry = runtime_arc(handle)?;
                let mut guard = entry.lock().map_err(|_| AbiError::new(
                    MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
                let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
                    return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
                };
                record.ensure_open()?;
                let result = record.runtime.source_flight_assistance_preferences(
                    RuntimeGuard { runtime_id: handle, generation }, session_guard,
                ).map_err(map_transition_error)?;
                return match result.source_flight_assistance_admitted {
                    Some(true) => { record.campaign_presentation_dirty = true; Ok(()) }
                    Some(false) => Err(AbiError::new(MC_STATUS_SOURCE_ACTION_BLOCKED,
                        "source flight assistance is blocked by the current settings dialog")),
                    None => Err(AbiError::new(MC_STATUS_VALIDATION_FAILED,
                        "source flight assistance returned no admission result")),
                };
            }
            sim_core::game_runtime::preferences::PreferencesCommand::SourceAudio {
                session_guard, action, speech_available,
            } => {
                let entry = runtime_arc(handle)?;
                let mut guard = entry.lock().map_err(|_| AbiError::new(
                    MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
                let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
                    return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
                };
                return record.source_audio_command(handle, generation, session_guard, action, speech_available);
            }
            sim_core::game_runtime::preferences::PreferencesCommand::SourceBrightness {
                session_guard, action,
            } => {
                // Unlike the general mutating helper, a blocked source action
                // must leave the retained presentation cache untouched.
                let entry = runtime_arc(handle)?;
                let mut guard = entry.lock().map_err(|_| {
                    AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned")
                })?;
                let super::game_session_abi::NeutralSession::Runtime(record) = &mut *guard else {
                    return Err(AbiError::new(MC_STATUS_UNKNOWN_HANDLE, "handle is not a game runtime"));
                };
                record.ensure_open()?;
                let result = record.runtime.source_brightness_preferences(
                    RuntimeGuard { runtime_id: handle, generation },
                    session_guard,
                    action,
                ).map_err(map_transition_error)?;
                return match result.source_brightness_admitted {
                    Some(true) => {
                        record.campaign_presentation_dirty = true;
                        Ok(())
                    }
                    Some(false) => Err(AbiError::new(
                        MC_STATUS_SOURCE_ACTION_BLOCKED, "source brightness is blocked by palette state",
                    )),
                    None => Err(AbiError::new(
                        MC_STATUS_VALIDATION_FAILED, "source brightness returned no admission result",
                    )),
                };
            }
            command => command,
        };
        let initial_profile = matches!(&command, sim_core::game_runtime::preferences::PreferencesCommand::Install { .. });
        with_runtime_mut(handle, |record| {
            let before = record.runtime.identity().player_preferences.preferences;
            record
                .runtime
                .preferences_command(
                    RuntimeGuard {
                        runtime_id: handle,
                        generation,
                    },
                    command,
                )
                .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error))?;
            let after = record.runtime.identity().player_preferences.preferences;
            if initial_profile && record.runtime.identity().mode == RuntimeMode::Playing {
                record.session_mut()?.backend_mut().hydrate_fresh_help_preference(after.show_help);
            }
            if before.sound_enabled != after.sound_enabled {
                record.reset_audio();
            }
            if before.music_enabled != after.music_enabled {
                if let Some(music) = record
                    .campaign_presentation
                    .as_mut()
                    .and_then(|r| r.day_music.as_mut())
                {
                    if after.music_enabled {
                        music.restart();
                    } else {
                        music.stop();
                    }
                }
            }
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_media_command_json_v1(
    handle: u64,
    generation: u64,
    request: *const u8,
    request_len: u32,
) -> i32 {
    boundary(|| {
        if request_len > 256 * 1024 {
            return Err(AbiError::new(
                MC_STATUS_BOUNDS,
                "frontend media JSON exceeds 256KiB",
            ));
        }
        let json = utf8_input(request, request_len, "frontend media command")?;
        let command = serde_json::from_str(&json).map_err(|error| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!("invalid frontend media command: {error}"),
            )
        })?;
        with_runtime_mut(handle, |record| {
            record
                .runtime
                .frontend_media_command(
                    RuntimeGuard {
                        runtime_id: handle,
                        generation,
                    },
                    command,
                )
                .map_err(map_transition_error)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_campaign_menu_command_json_v1(
    handle: u64,
    generation: u64,
    request: *const u8,
    request_len: u32,
) -> i32 {
    boundary(|| {
        if request_len > MAX_INSTALLED_PACKAGE_SET_JSON_BYTES {
            return Err(AbiError::new(
                MC_STATUS_BOUNDS,
                "campaign action JSON exceeds the negotiated bound",
            ));
        }
        let request = utf8_input(request, request_len, "campaign action JSON")?;
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.campaign_menu_command(handle, generation, &request),
            AnyRuntimeMut::Authored(record) => record.menu_command(handle, generation, &request),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_player_menu_state_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    out_menu_state: *mut u8,
) -> i32 {
    boundary(|| {
        require_output(out_menu_state, "current source player menu state")?;
        with_runtime(handle, |record| {
            let mode = record.runtime.identity().mode;
            record.validate_transition(handle, runtime_generation, mode)?;
            if !matches!(mode, RuntimeMode::Playing | RuntimeMode::Paused) {
                return Err(map_transition_error(RuntimeTransitionError::InvalidMode {
                    expected: RuntimeMode::Playing, actual: mode,
                }));
            }
            let session = record.session()?;
            session.completion_status(SessionGuard {
                session_id: handle,
                generation: session_generation,
                expected_tick,
            }).map_err(|error| {
                map_transition_error(RuntimeTransitionError::SessionGuard(Box::new(error)))
            })?;
            let view_slot = record.presentation_slot.unwrap_or(0);
            let menu_state = session.backend().campaign_presentation_source()
                .simulation().participant_menu_state(view_slot);
            write_output(out_menu_state, menu_state);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_configure_coop_v1(
    handle: u64,
    runtime_generation: u64,
    player_count: u8,
    friendly_fire_mode: u8,
    out_slots: *mut u8,
    out_slots_capacity: u32,
    out_slot_count: *mut u32,
) -> i32 {
    boundary(|| {
        if out_slots.is_null() || out_slot_count.is_null() {
            return Err(AbiError::new(
                MC_STATUS_NULL_POINTER,
                "out_slots and out_slot_count must not be null",
            ));
        }
        if friendly_fire_mode > 3 {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!(
                    "invalid multiplayer rules {friendly_fire_mode}; use 0..=2 for co-op or 3 for free-for-all"
                ),
            ));
        }
        if u32::from(player_count) > out_slots_capacity {
            return Err(AbiError::new(
                MC_STATUS_BOUNDS,
                "roster output buffer is too small",
            ));
        }
        with_runtime_mut(handle, |record| {
            let mode = record.runtime.identity().mode;
            record.validate_transition(handle, runtime_generation, mode)?;
            if !matches!(mode, RuntimeMode::Playing | RuntimeMode::Paused) {
                return Err(map_transition_error(RuntimeTransitionError::InvalidMode {
                    expected: RuntimeMode::Playing,
                    actual: mode,
                }));
            }
            let slots = record
                .runtime
                .session_mut()
                .ok_or_else(|| {
                    AbiError::new(MC_STATUS_INVALID_ARGUMENT, "active gameplay session required")
                })?
                .backend_mut()
                .configure_coop_roster(player_count, friendly_fire_mode)
                .map_err(|error| {
                    AbiError::new(MC_STATUS_INVALID_ARGUMENT, error.to_string())
                })?;
            record.presentation_slot = None;
            record.campaign_presentation_slot = 0;
            record.campaign_presentation_dirty = true;
            // SAFETY: caller supplied a non-null writable buffer with at least slots.len() bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(slots.as_ptr(), out_slots, slots.len());
            }
            write_output(out_slot_count, slots.len() as u32);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_set_presentation_slot_v1(
    handle: u64,
    runtime_generation: u64,
    sim_slot: u8,
) -> i32 {
    boundary(|| {
        with_runtime_mut(handle, |record| {
            let mode = record.runtime.presentation_identity().2;
            record.validate_transition(handle, runtime_generation, mode)?;
            if !matches!(mode, RuntimeMode::Playing | RuntimeMode::Paused) {
                return Err(map_transition_error(RuntimeTransitionError::InvalidMode {
                    expected: RuntimeMode::Playing,
                    actual: mode,
                }));
            }
            let slot = usize::from(sim_slot);
            record
                .runtime
                .session_mut()
                .ok_or_else(|| {
                    AbiError::new(MC_STATUS_INVALID_ARGUMENT, "active gameplay session required")
                })?
                .backend_mut()
                .set_viewer_slot(Some(slot))
                .map_err(|error| {
                    AbiError::new(MC_STATUS_INVALID_ARGUMENT, error.to_string())
                })?;
            record.presentation_slot = Some(slot);
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_participant_notifications_json_v1(
    handle: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_runtime(handle, |runtime| {
            super::game_session_abi::write_json(
                &runtime.participant_notifications()?, buffer, capacity, out_length,
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_completion_transition_receipt_json_v1(
    handle: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_any_runtime(handle, |runtime| {
            let receipt = match runtime {
                AnyRuntime::Mc2(record) => record.completion_transition_receipt()?,
                AnyRuntime::Authored(record) => record.completion_transition_receipt.as_ref()
                    .and_then(BoundaryTransitionReceipt::ordinary_completion)
                    .ok_or_else(|| AbiError::new(MC_STATUS_INVALID_ARGUMENT,
                        "NO_COMPLETION_TRANSITION_RECEIPT: no completion transition has been accepted"))?,
            };
            super::game_session_abi::write_json(
                receipt,
                buffer,
                capacity,
                out_length,
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_boundary_transition_receipt_json_v1(
    handle: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_any_runtime(handle, |runtime| {
            let receipt = match runtime {
                AnyRuntime::Mc2(record) => &record.completion_transition_receipt,
                AnyRuntime::Authored(record) => &record.completion_transition_receipt,
            };
            receipt
                .as_ref()
                .ok_or_else(|| {
                    AbiError::new(
                        MC_STATUS_INVALID_ARGUMENT,
                        "NO_BOUNDARY_TRANSITION_RECEIPT: no runtime boundary has been accepted",
                    )
                })?
                .write_json(buffer, capacity, out_length)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_close_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
) -> i32 {
    boundary(|| {
        with_any_runtime_mut(handle, |runtime| match runtime {
            AnyRuntimeMut::Mc2(record) => record.close(handle, runtime_generation, session_generation, expected_tick),
            AnyRuntimeMut::Authored(record) => record.close(handle, runtime_generation, session_generation, expected_tick),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_destroy_v1(handle: u64) -> i32 {
    boundary(|| {
        let entry = runtime_arc(handle)?;
        let mut guard = entry
            .lock()
            .map_err(|_| AbiError::new(MC_STATUS_LOCK_FAILED, "game runtime lock is poisoned"))?;
        match &mut *guard {
            super::game_session_abi::NeutralSession::Runtime(runtime) if !runtime.closed => {
                runtime.closed = true;
                runtime.resolver = None;
            }
            super::game_session_abi::NeutralSession::AuthoredRuntime(runtime) if !runtime.closed => {
                runtime.closed = true;
            }
            _ => {
                return Err(AbiError::new(
                    MC_STATUS_UNKNOWN_HANDLE,
                    format!("unknown game runtime handle {handle}"),
                ));
            }
        }
        with_registry_mut(|registry| registry.remove_neutral(handle))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::building_observation::{mc_game_runtime_buildings_copy_v1, McRuntimeBuildingV1};
    use super::render_observation::mc_game_runtime_render_observation_json_v1;
    use crate::native_v2::game_session_abi::{
        mc_game_session_destroy_v1, mc_game_session_reset_v1, mc_game_session_snapshot_json_v1,
        mc_game_session_step_json_v1,
    };
    use serde_json::Value;
    use std::path::PathBuf;

    #[test]
    fn runtime_selected_bank_preflight_preserves_old_binding_on_wrong_destination() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let request = serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [
                {"package_dir": generated.join("mc-bhq8-level1-collision-v5-night"), "owner_cache_path": generated.join("mc-oi68-level1-fullbank-v2-20261029")},
                {"package_dir": generated.join("mc-level2-vault-successor-closure-20261025"), "owner_cache_path": generated.join("mc-oi68-level2-fullbank-v2-20261029")},
                {"package_dir": generated.join("level3-day-block32-campaign-recipe-v2"), "owner_cache_path": generated.join("mc-oi68-level3-fullbank-v2-20261029")}
            ]
        }).to_string();
        let mut record = RuntimeRecord::title(9921).unwrap();
        record
            .bootstrap_package_set(9921, 1, request.clone(), request.len() as u32)
            .unwrap();
        let loading = record.runtime.identity();
        record.open_level(9921, loading.generation).unwrap();
        let playing = record.runtime.identity();
        let before = record.session().unwrap().snapshot();
        let banks = record
            .installed_inputs
            .iter()
            .map(|input| input.sound_bank.clone())
            .collect::<Vec<_>>();
        assert!(banks.iter().all(Option::is_some));
        assert_eq!(
            banks[0].as_ref().unwrap().selection(),
            CampaignSelection::LEVEL1
        );
        assert_eq!(
            banks[1].as_ref().unwrap().selection(),
            CampaignSelection::LEVEL2
        );
        let original_cache = record.installed_inputs[0].campaign.owner_cache.clone();
        record.installed_inputs[0].campaign.owner_cache =
            record.installed_inputs[1].campaign.owner_cache.clone();
        assert!(
            preflight_sound_banks(
                &mut record.installed_inputs,
                record.resolver.as_mut().unwrap(),
            )
            .is_err()
        );
        assert_eq!(record.runtime.identity(), playing);
        assert_eq!(record.session().unwrap().snapshot(), before);
        assert_eq!(
            record
                .installed_inputs
                .iter()
                .map(|input| input.sound_bank.clone())
                .collect::<Vec<_>>(),
            banks
        );
        record.installed_inputs[0].campaign.owner_cache = original_cache;
        record.pause(9921, playing.generation).unwrap();
        assert!(record.audio.voices.iter().all(Option::is_none));
        assert!(record.audio.commands.is_empty());
        assert_eq!(record.installed_inputs[0].sound_bank, banks[0]);
    }

    #[test]
    fn installed_day_environment_and_audio_companion_keep_exact_package_bindings() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let request = serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [{
                "package_dir": generated.join("mc-level2-vault-successor-closure-20261025"),
                "owner_cache_path": generated.join("mc-level2-vault-successor-environment-20261025"),
                "presentation_cache_path": generated.join("level2-vault-successor-owner-cache-20261025/components/material")
            }]
        }).to_string();
        let inputs = installed_package_set_inputs(request.clone(), request.len() as u32).unwrap();
        let input = &inputs[0];
        let selection = CampaignSelection::LEVEL2;
        let campaign = sim_core::campaign::CampaignSession::open_with_owner_cache(
            &input.campaign.package_root,
            input.campaign.owner_cache.as_ref().unwrap(),
            selection,
        )
        .unwrap();
        let assets = load_optional_day_frame_assets(
            input.campaign.owner_cache.as_deref().and_then(Path::to_str),
            campaign.inspection(),
            Some(&campaign.definition().package_sha256),
        )
        .unwrap()
        .unwrap();
        assert!(assets.environment_resources().day_exit_tables().is_some());
        let music = super::super::campaign_audio::load_campaign_music(
            input.presentation_cache.as_deref(),
            selection,
            campaign.inspection().package_sha256(),
            &campaign.definition().package_sha256,
        )
        .unwrap()
        .unwrap();
        assert_eq!(music.track, 2);
        assert!(music.loaded && music.playing);
        assert!(
            super::super::campaign_audio::load_campaign_music(
                input.presentation_cache.as_deref(),
                selection,
                campaign.inspection().package_sha256(),
                "wrong-package",
            )
            .is_err()
        );
    }

    fn level_one_package() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq8-level1-collision-v5-night")
            },
            PathBuf::from,
        )
    }

    fn level_two_package() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2")
            },
            PathBuf::from,
        )
    }

    fn level_three_package() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_PACKAGE_LEVEL3_V1").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf14-campaign-package-v1-a/qualified-level3")
            },
            PathBuf::from,
        )
    }

    fn installed_package_set_json(packages: &[PathBuf]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": packages
                .iter()
                .map(|package| serde_json::json!({
                    "package_dir": package,
                    "owner_cache_path": null
                }))
                .collect::<Vec<_>>()
        }))
        .unwrap()
    }

    fn bootstrap_package_set(handle: u64, generation: u64, packages: &[PathBuf]) -> i32 {
        let request = installed_package_set_json(packages);
        mc_game_runtime_bootstrap_package_set_json_v1(
            handle,
            generation,
            request.as_ptr(),
            request.len() as u32,
        )
    }

    fn copy_package_for_runtime_failure(source: &Path) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let destination = std::env::temp_dir().join(format!(
            "carpet-flight-runtime-open-failure-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&destination).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            assert!(entry.file_type().unwrap().is_file());
            fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
        }
        destination
    }

    fn read_json(read: impl Fn(*mut u8, u32, *mut u32) -> i32) -> Value {
        let mut length = 0_u32;
        assert_eq!(
            read(std::ptr::null_mut(), 0, &raw mut length),
            MC_STATUS_BOUNDS
        );
        let mut bytes = vec![0_u8; usize::try_from(length).unwrap()];
        assert_eq!(
            read(bytes.as_mut_ptr(), length, &raw mut length),
            MC_STATUS_OK
        );
        serde_json::from_slice(&bytes).unwrap()
    }

    fn read_bytes(read: impl Fn(*mut u8, u32, *mut u32) -> i32) -> Vec<u8> {
        let mut length = 0_u32;
        assert_eq!(
            read(std::ptr::null_mut(), 0, &raw mut length),
            MC_STATUS_BOUNDS
        );
        let mut bytes = vec![0_u8; usize::try_from(length).unwrap()];
        assert_eq!(
            read(bytes.as_mut_ptr(), length, &raw mut length),
            MC_STATUS_OK
        );
        bytes
    }

    fn identity(handle: u64) -> Value {
        read_json(|buffer, capacity, length| {
            mc_game_runtime_identity_json_v1(handle, buffer, capacity, length)
        })
    }

    #[test]
    fn live_buildings_bind_level1_descriptor_and_guard_reads() {
        assert_eq!(std::mem::size_of::<McRuntimeBuildingV1>(), 48);
        assert_eq!(std::mem::offset_of!(McRuntimeBuildingV1, generation), 8);
        assert_eq!(
            std::mem::offset_of!(McRuntimeBuildingV1, slot_generation),
            24
        );
        assert_eq!(std::mem::offset_of!(McRuntimeBuildingV1, source_slot), 28);
        assert_eq!(
            std::mem::offset_of!(McRuntimeBuildingV1, building_index),
            32
        );
        assert_eq!(std::mem::offset_of!(McRuntimeBuildingV1, x), 36);
        assert_eq!(std::mem::offset_of!(McRuntimeBuildingV1, reserved), 42);
        let path = std::env::var_os("MC_MODERN_BUILDING_LAYOUT")
            .expect("set MC_MODERN_BUILDING_LAYOUT to the building layout fixture");
        let descriptor: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(descriptor["schema"], "mc-modern-building-layout/v2");
        assert_eq!(descriptor["profiles"].as_array().unwrap().len(), 4);
        let buildings = descriptor["buildings"].as_array().unwrap();
        assert_eq!(buildings.len(), 32);
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_three_package(),
                    level_one_package(),
                    level_two_package()
                ]
            ),
            MC_STATUS_OK
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let snapshot = || {
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            })
        };
        let before = snapshot();
        with_runtime(handle, |record| {
            let session = record.session()?;
            let terrain = session
                .backend()
                .campaign_presentation_source()
                .simulation()
                .canonical_terrain();
            let heights = terrain.ground_heights();
            let mut checked = 0;
            for entry in buildings {
                for cell in entry["cells"].as_array().unwrap() {
                    let index = cell["index"].as_u64().unwrap() as usize;
                    assert_eq!(
                        u64::from(heights[index]),
                        cell["expected"].as_u64().unwrap(),
                        "source stamp cell {index}"
                    );
                    checked += 1;
                }
            }
            assert_eq!(checked, 1220);
            Ok(())
        })
        .unwrap();
        let mut count = 0;
        let size = struct_size::<McRuntimeBuildingV1>();
        assert_eq!(
            mc_game_runtime_buildings_copy_v1(
                handle,
                1,
                0,
                std::ptr::null_mut(),
                0,
                size,
                &raw mut count
            ),
            MC_STATUS_BOUNDS
        );
        assert!(count >= 32);
        let mut rows = vec![McRuntimeBuildingV1::default(); count as usize];
        assert_eq!(
            mc_game_runtime_buildings_copy_v1(
                handle,
                2,
                0,
                rows.as_mut_ptr(),
                count,
                size,
                &raw mut count
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(
            mc_game_runtime_buildings_copy_v1(
                handle,
                1,
                1,
                rows.as_mut_ptr(),
                rows.len() as u32,
                size,
                &raw mut count
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(
            mc_game_runtime_buildings_copy_v1(
                handle,
                1,
                0,
                rows.as_mut_ptr(),
                rows.len() as u32,
                size,
                &raw mut count
            ),
            MC_STATUS_OK
        );
        assert_eq!(rows.len(), count as usize);
        for entry in buildings {
            let slot = entry["source_slot"].as_u64().unwrap() as u16;
            let matching: Vec<_> = rows.iter().filter(|row| row.source_slot == slot).collect();
            assert_eq!(matching.len(), 1, "descriptor slot {slot}");
            let row = matching[0];
            assert_eq!(
                (
                    row.generation,
                    row.tick,
                    row.slot_generation,
                    row.action,
                    row.active,
                    row.drawing
                ),
                (1, 0, 0, 52, 1, 1)
            );
            assert_eq!(
                u64::from(row.building_index),
                entry["build_index"].as_u64().unwrap()
            );
            assert_eq!(
                u64::from(row.x),
                entry["source_entity_position"]["x"].as_u64().unwrap()
            );
            assert_eq!(
                u64::from(row.y),
                entry["source_entity_position"]["y"].as_u64().unwrap()
            );
            assert_eq!(row.reserved, [0; 3]);
        }
        assert_eq!(
            snapshot(),
            before,
            "building read mutated authoritative state"
        );
        let command = br#"{}"#;
        assert_eq!(
            mc_game_session_step_json_v1(handle, 1, 0, command.as_ptr(), command.len() as u32),
            MC_STATUS_OK
        );
        assert_eq!(
            mc_game_runtime_buildings_copy_v1(
                handle,
                1,
                0,
                rows.as_mut_ptr(),
                rows.len() as u32,
                size,
                &raw mut count
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn render_observation_matches_full_snapshot_at_each_live_boundary() {
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let mut length = 0;
        assert_eq!(
            mc_game_runtime_render_observation_json_v1(
                handle,
                std::ptr::null_mut(),
                0,
                &raw mut length
            ),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            mc_game_runtime_render_observation_json_v1(0, std::ptr::null_mut(), 0, &raw mut length),
            MC_STATUS_UNKNOWN_HANDLE
        );
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_three_package(),
                    level_one_package(),
                    level_two_package()
                ]
            ),
            MC_STATUS_OK
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);

        let full = || {
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            })
        };
        let render = || {
            read_json(|buffer, capacity, length| {
                mc_game_runtime_render_observation_json_v1(handle, buffer, capacity, length)
            })
        };
        let check = || {
            let before = full();
            let compact = render();
            let after = full();
            assert_eq!(before, after, "observation changed authoritative state");
            assert_eq!(
                compact["contract"],
                "carpet-flight-campaign-render-observation/v1"
            );
            assert_eq!(compact["identity"], before["identity"]);
            let expected_sequence = with_runtime(handle, |record| {
                Ok(record
                    .session()?
                    .backend()
                    .campaign_presentation_source()
                    .simulation()
                    .canonical_terrain()
                    .mutation_sequence()
                    .to_string())
            })
            .unwrap();
            assert_eq!(compact["terrain_mutation_sequence"], expected_sequence);
            let mut expected = before["value"].clone();
            let object = expected.as_object_mut().unwrap();
            for key in ["state_hash", "terrain_hash", "effect_journal_sha256"] {
                assert!(object.remove(key).is_some());
            }
            assert_eq!(compact["value"], expected);
            compact
        };
        let initial = check();
        let command = br#"{"longitudinal":"accelerate","look_yaw":64}"#;
        assert_eq!(
            mc_game_session_step_json_v1(handle, 1, 0, command.as_ptr(), command.len() as u32),
            MC_STATUS_OK
        );
        let stepped = check();
        assert_eq!(stepped["identity"]["tick"], "1");
        assert_ne!(
            stepped["value"]["player_pose"],
            initial["value"]["player_pose"]
        );
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        let paused_before = full();
        assert_eq!(
            mc_game_runtime_paused_frame_v1(handle, 4, 2, 1),
            MC_STATUS_OK
        );
        let paused_after = full();
        assert_eq!(paused_before["identity"], paused_after["identity"]);
        assert_ne!(
            paused_before["value"]["state_hash"],
            paused_after["value"]["state_hash"]
        );
        check();
        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        assert_eq!(mc_game_session_reset_v1(handle, 3, 1), MC_STATUS_OK);
        let reset = check();
        assert_eq!(reset["identity"]["tick"], "0");
        assert_ne!(
            reset["identity"]["generation"],
            initial["identity"]["generation"]
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        assert_eq!(
            mc_game_runtime_render_observation_json_v1(
                handle,
                std::ptr::null_mut(),
                0,
                &raw mut length
            ),
            MC_STATUS_UNKNOWN_HANDLE
        );
    }

    #[test]
    fn runtime_resolver_owned_package_set_bootstraps_real_entry_on_same_handle() {
        // The optional authored content location must survive the public JSON
        // boundary unchanged; resolver admission still validates its contents.
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../private/generated/secret-entry-20261110-integration/retained-source4-workspace",
        );
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5",
        );
        let request = serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [{
                "package_dir": package,
                "authored_workspace_path": workspace,
                "gameplay_cache_path": "/explicit/gameplay-cache"
            }]
        });
        let encoded = request.to_string();
        let parsed = installed_package_set_inputs(encoded.clone(), encoded.len() as u32).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].campaign.package_root, package);
        assert_eq!(
            parsed[0].campaign.authored_workspace.as_ref(),
            Some(&workspace)
        );
        assert_eq!(parsed[0].campaign.castle_gameplay_cache.as_deref(), Some(std::path::Path::new("/explicit/gameplay-cache")));
        let mut invalid = request.clone();
        invalid["packages"][0]["gameplay_cache_path"] = serde_json::json!(" \t");
        let encoded = invalid.to_string();
        assert!(installed_package_set_inputs(encoded.clone(), encoded.len() as u32).is_err());
        for blank in ["", " \t"] {
            let mut invalid = request.clone();
            invalid["packages"][0]["authored_workspace_path"] = serde_json::json!(blank);
            let encoded = invalid.to_string();
            assert!(installed_package_set_inputs(encoded.clone(), encoded.len() as u32).is_err());
        }
        let contract = read_json(|buffer, capacity, length| {
            mc_game_runtime_contract_json_v1(buffer, capacity, length)
        });
        assert_eq!(
            contract["runtime_contract"],
            "carpet-flight-game-runtime/v12"
        );
        assert_eq!(
            contract["transport_contract"],
            "carpet-flight-native-game-runtime-json/v12"
        );
        assert_eq!(contract["transport_version"], 12);
        assert_eq!(
            contract["definition_contract"],
            "carpet-flight-game-definition/v11"
        );
        assert_eq!(contract["semantic_contract_version"], "36.0");
        assert_eq!(
            contract["modes"],
            serde_json::json!(["title", "campaign", "loading", "playing", "paused"])
        );
        assert_eq!(
            contract["transitions"],
            serde_json::json!([
                "bootstrap_package_set",
                "restart_new_game",
                "show_new_game_map",
                "open_level",
                "cancel_loading",
                "load_replay_save",
                "pause",
                "paused_frame",
                "resume",
                "accept_completion_transition",
                "finish_mission_if_ready",
                "campaign_menu_command",
                "close"
            ])
        );
        assert_eq!(
            contract["playing_session_transport"],
            "mc_game_session_*_v1 on the same handle"
        );
        assert_eq!(
            contract["installed_package_set"],
            serde_json::json!({
                "request_contract": "carpet-flight-installed-package-set-bootstrap/v1",
                "transport": "mc_game_runtime_bootstrap_package_set_json_v1",
                "selection_authority": "rust_owned_semantic_flow",
                "input_order": "unordered_resource_locations",
                "lifetime": "immutable_until_destroy"
            })
        );
        assert_eq!(
            contract["limits"]["maximum_installed_package_set_json_bytes"],
            64 * 1024
        );
        assert_eq!(contract["limits"]["maximum_installed_package_count"], 30);
        assert_eq!(
            contract["limits"]["maximum_replay_save_json_bytes"],
            16 * 1024 * 1024
        );
        assert_eq!(
            contract["replay_save"],
            serde_json::json!({
                "save_contract": "carpet-flight-mc2-campaign-replay-save/v9",
                "save_transport": "mc_game_runtime_save_replay_json_v1",
                "load_transport": "mc_game_runtime_load_replay_json_v1",
                "warm_load_transport": "mc_game_runtime_load_replay_from_runtime_json_v1",
                "load_package_authority": "complete_unordered_resource_set",
                "client_semantics": "opaque_utf8_json"
            })
        );
        assert_eq!(
            contract["frontend_media"],
            serde_json::json!({
                "contract": "mc2-frontend-media/v1",
                "command_transport": "mc_game_runtime_media_command_json_v1",
                "observation": "identity.frontend_media",
                "maximum_command_json_bytes": 256 * 1024,
                "guards": ["runtime_generation", "title_or_pending_campaign_return_mode"],
                "campaign_return_observation": "identity.frontend_media.campaign_return"
            })
        );
        assert_eq!(
            contract["completion_transition"],
            serde_json::json!({
                "receipt_contract": "carpet-flight-completion-transition-receipt/v3",
                "accept_transport": "mc_game_runtime_accept_transition_v1",
                "receipt_transport": "mc_game_runtime_completion_transition_receipt_json_v1",
                "destination_authority": "rust_owned_semantic_flow",
                "package_authority": "installed_package_resolver",
                "presentation_sequence": "ordered_rust_owned_semantic_cues",
                "guards": ["runtime_generation", "session_generation", "expected_tick"]
            })
        );
        assert_eq!(
            contract["paused_frame"],
            serde_json::json!({
                "transport": "mc_game_runtime_paused_frame_v1",
                "gameplay_tick": "frozen",
                "session_identity": "unchanged",
                "deterministic_work": "package_declared_pre_gate",
                "replay": "ordered_operation"
            })
        );
        assert_eq!(
            contract["runtime_flow"],
            serde_json::json!({
                "title": "absent",
                "loading": "pending_definition.runtime_flow",
                "playing_and_paused": "active_runtime_flow",
                "presentation_cue": "identity.presentation"
            })
        );

        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_ne!(handle, 0);
        let title = identity(handle);
        assert_eq!(title["mode"], "title");
        assert_eq!(title["generation"], "1");
        assert_eq!(
            title["presentation"],
            serde_json::json!({
                "cue_id": "presentation.campaign.title",
                "phase": "title"
            })
        );
        assert!(title.get("active_runtime_flow").is_none());

        let forbidden_next = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [{
                "package_dir": level_one_package(),
                "owner_cache_path": null,
                "next_package_dir": level_two_package()
            }]
        }))
        .unwrap();
        assert_eq!(
            mc_game_runtime_bootstrap_package_set_json_v1(
                handle,
                1,
                forbidden_next.as_ptr(),
                forbidden_next.len() as u32,
            ),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle), title);

        let incomplete = installed_package_set_json(&[level_two_package(), level_one_package()]);
        assert_eq!(
            mc_game_runtime_bootstrap_package_set_json_v1(
                handle,
                1,
                incomplete.as_ptr(),
                incomplete.len() as u32,
            ),
            MC_STATUS_VALIDATION_FAILED
        );
        assert_eq!(identity(handle), title);

        // Install in shuffled order so the package flow selects its own entry.
        // Each material cache is qualified against its corresponding package.
        let installed = installed_mc2_manifest();
        let packages = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [&installed.packages[2], &installed.packages[0], &installed.packages[1]]
        })).unwrap();
        assert_eq!(
            mc_game_runtime_bootstrap_package_set_json_v1(
                handle,
                1,
                packages.as_ptr(),
                packages.len() as u32,
            ),
            MC_STATUS_OK
        );
        drop(packages);
        let installed_resolver = with_runtime(handle, |runtime| {
            runtime.resolver.clone().ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INTERNAL_PANIC,
                    "successful bootstrap did not retain its resolver",
                )
            })
        })
        .unwrap();
        let loading = identity(handle);
        assert_eq!(loading["mode"], "loading");
        assert_eq!(loading["generation"], "2");
        assert_eq!(
            loading["presentation"],
            serde_json::json!({
                "cue_id": "presentation.magic_carpet_2.night_spire.loading",
                "phase": "loading",
                "level_id": "level.magic_carpet_2.night_spire"
            })
        );
        assert_eq!(
            loading["pending_definition"]["runtime_flow"]["game_id"],
            "game.magic_carpet_2"
        );
        assert_eq!(
            loading["pending_definition"]["runtime_flow"]["bound_level_id"],
            "level.magic_carpet_2.night_spire"
        );
        assert!(loading.get("active_runtime_flow").is_none());
        assert_eq!(
            mc_game_runtime_open_level_v1(handle, 2),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        let playing = identity(handle);
        assert_eq!(playing["mode"], "playing");
        assert_eq!(playing["generation"], "3");
        assert_eq!(playing["session"]["session_id"], handle.to_string());
        assert_eq!(playing["session"]["generation"], "1");
        assert_eq!(playing["session"]["tick"], "0");
        assert_eq!(
            playing["presentation"],
            serde_json::json!({
                "cue_id": "presentation.magic_carpet_2.night_spire.entry",
                "phase": "level_entry",
                "level_id": "level.magic_carpet_2.night_spire"
            })
        );
        assert_eq!(
            playing["active_runtime_flow"],
            loading["pending_definition"]["runtime_flow"]
        );
        assert_eq!(
            loading["pending_definition"]["package_graph_hash"],
            playing["session"]["package_graph_hash"]
        );
        assert_eq!(
            loading["pending_definition"]["definition_hash"],
            playing["session"]["definition_hash"]
        );
        assert_eq!(
            loading["pending_definition"]["definition_revision"],
            playing["session"]["definition_revision"]
        );

        let snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(snapshot["identity"], playing["session"]);
        let mut world = McCampaignWorldInfoV2::default();
        assert_eq!(
            mc_native_campaign_world_info(
                handle,
                &raw mut world,
                struct_size::<McCampaignWorldInfoV2>(),
            ),
            MC_STATUS_OK
        );
        assert_eq!((world.external_level, world.internal_level), (1, 0));
        let mut entity_count = 0_u32;
        assert_eq!(
            mc_native_campaign_entity_count(handle, &raw mut entity_count),
            MC_STATUS_OK
        );
        assert_eq!(entity_count, world.entity_count);
        assert!(entity_count > 0);
        let check_shared_inspection = || {
            with_runtime_mut(handle, |record| {
                let before = record.campaign_snapshot()?;
                let authoritative = record
                    .session()?
                    .backend()
                    .campaign_presentation_source()
                    .inspection_arc();
                // The first read refreshes the dirty adapter; the second
                // reuses it. Both must retain the authoritative allocation.
                for _ in 0..2 {
                    let presentation = record.take_campaign_presentation_record()?;
                    let super::super::campaign_abi::CampaignSessionKind::Campaign {
                        inspection, ..
                    } = &presentation.kind
                    else {
                        panic!("runtime presentation retains its campaign variant");
                    };
                    assert!(Arc::ptr_eq(inspection, &authoritative));
                    record.retain_campaign_presentation_record(presentation);
                }
                assert_eq!(record.campaign_snapshot()?, before);
                Ok(())
            })
            .unwrap();
        };
        check_shared_inspection();
        let command = br#"{"longitudinal":"accelerate"}"#;
        assert_eq!(
            mc_game_session_step_json_v1(handle, 1, 0, command.as_ptr(), command.len() as u32,),
            MC_STATUS_OK
        );
        let stepped = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(stepped["identity"]["tick"], "1");
        check_shared_inspection();

        assert_eq!(
            mc_game_session_destroy_v1(handle),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle)["mode"], "playing");
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        let mut length = 0_u32;
        assert_eq!(
            mc_game_session_snapshot_json_v1(handle, std::ptr::null_mut(), 0, &raw mut length,),
            MC_STATUS_UNKNOWN_HANDLE
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_UNKNOWN_HANDLE);

        let mut returned_title = RuntimeRecord {
            runtime: GameRuntime::title(991).unwrap(),
            resolver: Some(installed_resolver),
            installed_inputs: Vec::new(),
            campaign_presentation: None,
            campaign_presentation_dirty: true,
            presentation_slot: None,
            campaign_presentation_slot: 0,
            audio: super::super::campaign_audio_state::CampaignRuntimeAudio::default(),
            completion_transition_receipt: None,
            closed: false,
        };
        let returned_title_before = returned_title.runtime.identity();
        let replacement = returned_title
            .bootstrap_package_set(991, 1, "not-json".to_owned(), 8)
            .unwrap_err();
        assert_eq!(replacement.status, MC_STATUS_INVALID_ARGUMENT);
        assert!(
            replacement
                .message
                .contains("PACKAGE_SET_ALREADY_INSTALLED")
        );
        assert_eq!(returned_title.runtime.identity(), returned_title_before);
        assert!(returned_title.resolver.is_some());

        // No-Claim: this proves only complete-set admission and resolver-derived
        // entry opening. It does not expose completion acceptance, prove later
        // L2/L3 materialization, discover/install packages, migrate production
        // presentation, or implement paused frames, save/load, replay, or UI.
    }

    #[test]
    fn help_preference_rejected_step_rolls_back_before_real_runtime_replay() {
        let packages = [level_one_package(), level_two_package(), level_three_package()];
        let package_set = installed_package_set_json(&packages);
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(bootstrap_package_set(handle, 1, &packages), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let before = with_runtime(handle, |record| record.save_replay(handle, 3, 1, 0)).unwrap();
        let invalid = br#"{"select_spell":"spell.volcano"}"#;
        assert_ne!(mc_game_session_step_json_v1(handle, 1, 0, invalid.as_ptr(), invalid.len() as u32), MC_STATUS_OK);
        with_runtime(handle, |record| {
            let backend = record.session()?.backend();
            assert!(backend.help_enabled());
            assert_eq!(backend.help_preference_change_count(), 1);
            assert_eq!(record.save_replay(handle, 3, 1, 0)?, before);
            Ok(())
        }).unwrap();
        // A rejected step must not consume the fresh owner's one late
        // initial profile installation. Use a real saved false profile.
        let profile = std::env::temp_dir().join(format!("mc-help-profile-{}-{}", std::process::id(), handle));
        fs::create_dir_all(&profile).unwrap();
        let mut preferences = sim_core::game_runtime::preferences::PlayerPreferences::default();
        preferences.show_help = false;
        fs::write(profile.join("player-preferences.json"), serde_json::to_vec(&preferences).unwrap()).unwrap();
        let install = serde_json::to_vec(&serde_json::json!({"operation":"install", "profile_dir":profile})).unwrap();
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle, 3, install.as_ptr(), install.len() as u32), MC_STATUS_OK);
        with_runtime(handle, |record| {
            assert!(!record.session()?.backend().help_enabled());
            assert_eq!(record.session()?.backend().help_preference_change_count(), 2);
            Ok(())
        }).unwrap();
        let zero_save = with_runtime(handle, |record| record.save_replay(handle, 3, 1, 0)).unwrap();
        let zero_packet: Value = serde_json::from_slice(&zero_save).unwrap();
        assert_eq!(zero_packet["help_preference_changes"], serde_json::json!([
            {"before_operation":0,"enabled":true}, {"before_operation":0,"enabled":false}]));
        let mut zero_cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut zero_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(zero_cold, 1, package_set.as_ptr(), package_set.len() as u32,
            zero_save.as_ptr(), zero_save.len() as u32), MC_STATUS_OK);
        with_runtime_mut(zero_cold, |record| {
            record.session_mut()?.backend_mut().hydrate_fresh_help_preference(true);
            assert!(!record.session()?.backend().help_enabled(), "cold v8 never regains fresh marker");
            assert_eq!(record.save_replay(zero_cold, 2, 1, 0)?, zero_save);
            Ok(())
        }).unwrap();
        assert_eq!(mc_game_runtime_destroy_v1(zero_cold), MC_STATUS_OK);
        let step = br#"{}"#;
        assert_eq!(mc_game_session_step_json_v1(handle, 1, 0, step.as_ptr(), step.len() as u32), MC_STATUS_OK);
        with_runtime_mut(handle, |record| {
            record.session_mut()?.backend_mut().hydrate_fresh_help_preference(true);
            assert!(!record.session()?.backend().help_enabled(), "accepted step consumed fresh marker");
            Ok(())
        }).unwrap();
        let after = with_runtime(handle, |record| {
            assert!(!record.session()?.backend().help_enabled());
            assert_eq!(record.session()?.backend().help_preference_change_count(), 2);
            record.save_replay(handle, 3, 1, 1)
        }).unwrap();
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold, 1, package_set.as_ptr(), package_set.len() as u32,
            after.as_ptr(), after.len() as u32), MC_STATUS_OK);
        with_runtime(cold, |record| {
            assert!(!record.session()?.backend().help_enabled());
            assert_eq!(record.save_replay(cold, 2, 1, 1)?, after);
            Ok(())
        }).unwrap();
        fs::remove_file(profile.join("player-preferences.json")).unwrap();
        fs::remove_dir(profile).unwrap();
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);

    }

    #[test]
    fn loading_presentation_and_cancel_use_the_exact_guarded_destination() {
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let mut untouched_length = 123;
        assert_eq!(mc_game_runtime_active_entry_presentation_json_v1(
            handle, 1, std::ptr::null_mut(), 0, &raw mut untouched_length), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(untouched_length, 123);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_three_package(),
                    level_one_package(),
                    level_two_package()
                ]
            ),
            MC_STATUS_OK
        );
        let loading = identity(handle);
        assert_eq!(mc_game_runtime_active_entry_presentation_json_v1(
            handle, 2, std::ptr::null_mut(), 0, &raw mut untouched_length), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(untouched_length, 123);
        let first = read_json(|buffer, capacity, length| {
            mc_game_runtime_loading_presentation_json_v1(handle, 2, buffer, capacity, length)
        });
        assert_eq!(first["identity"], loading);
        assert_eq!(first["value"]["schema"], "mc2-loading-presentation/v1");
        assert_eq!(
            first["value"]["level_id"],
            loading["presentation"]["level_id"]
        );
        assert_eq!(first["value"]["cue_id"], loading["presentation"]["cue_id"]);
        for field in [
            "package_graph_hash",
            "definition_hash",
            "definition_revision",
        ] {
            assert_eq!(first["value"][field], loading["pending_definition"][field]);
        }
        assert!(first["value"]["definition_revision"].is_string());
        assert_eq!(first["value"]["environment"], "night");
        assert_eq!(first["value"]["artwork_profile"], "ordinary");
        let manifest: Value =
            serde_json::from_slice(&fs::read(level_one_package().join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(
            first["value"]["source_package_sha256"],
            manifest["package_sha256"]
        );
        assert_eq!(
            first["value"]["runtime_capture_sha256"],
            manifest["files"]["runtime.bin"]["sha256"]
        );
        assert_eq!(
            first["value"]["owner_export_package_sha256"],
            manifest["owner_export_package_sha256"]
        );
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_runtime_loading_presentation_json_v1(handle, 2, buffer, capacity, length)
            }),
            first
        );
        assert_eq!(identity(handle), loading);
        assert!(loading.get("session").is_none());

        let mut length = 123;
        assert_eq!(
            mc_game_runtime_loading_presentation_json_v1(
                handle,
                1,
                std::ptr::null_mut(),
                0,
                &raw mut length
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(length, 123);
        assert_eq!(
            mc_game_runtime_cancel_loading_v1(handle, 1),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), loading);
        assert_eq!(mc_game_runtime_cancel_loading_v1(handle, 2), MC_STATUS_OK);
        let title = identity(handle);
        assert_eq!(title["mode"], "title");
        assert_eq!(title["generation"], "3");
        assert!(title.get("session").is_none());
        assert_eq!(
            mc_game_runtime_cancel_loading_v1(handle, 2),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(
            mc_game_runtime_cancel_loading_v1(handle, 3),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle), title);

        assert_eq!(mc_game_runtime_restart_new_game_v1(handle, 3), MC_STATUS_OK);
        let retry = read_json(|buffer, capacity, length| {
            mc_game_runtime_loading_presentation_json_v1(handle, 4, buffer, capacity, length)
        });
        assert_eq!(retry["value"], first["value"]);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 4), MC_STATUS_OK);
        let playing = identity(handle);
        assert_eq!(playing["mode"], "playing");
        let active = read_json(|buffer, capacity, length| {
            mc_game_runtime_active_entry_presentation_json_v1(handle, 5, buffer, capacity, length)
        });
        let mut qualified_playing = playing.clone();
        qualified_playing["source_audio_capabilities"] = active["source_audio_capabilities"].clone();
        assert_eq!(active["identity"], qualified_playing);
        assert_eq!(identity(handle), qualified_playing);
        assert_eq!(active["value"]["definition_hash"], playing["session"]["definition_hash"]);
        assert_eq!(mc_game_runtime_pause_v1(handle, 5), MC_STATUS_OK);
        let paused = identity(handle);
        assert_eq!(paused["mode"], "paused");
        let session_generation = paused["session"]["generation"].as_str().unwrap().parse().unwrap();
        let session_tick = paused["session"]["tick"].as_str().unwrap().parse().unwrap();
        let before = with_runtime(handle, |record| record.save_replay(handle, 6, session_generation, session_tick)).unwrap();
        let paused_binding = read_json(|buffer, capacity, length| {
            mc_game_runtime_active_entry_presentation_json_v1(handle, 6, buffer, capacity, length)
        });
        assert_eq!(paused_binding["identity"], paused);
        assert_eq!(paused_binding["value"], active["value"]);
        assert_eq!(mc_game_runtime_active_entry_presentation_json_v1(
            handle, 5, std::ptr::null_mut(), 0, &raw mut untouched_length), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(untouched_length, 123);
        assert_eq!(identity(handle), paused);
        assert_eq!(with_runtime(handle, |record| record.save_replay(handle, 6, session_generation, session_tick)).unwrap(), before);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn normal_new_game_map_exposes_source_briefing_without_earned_completion() {
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_one_package(),
                    level_two_package(),
                    level_three_package()
                ]
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            mc_game_runtime_show_new_game_map_v1(handle, 2),
            MC_STATUS_OK
        );
        let map = identity(handle);
        assert_eq!(map["mode"], "campaign");
        assert_eq!(map["campaign_menu"]["phase"], "mission_select");
        assert!(map["campaign_menu"].get("completed_level_id").is_none());
        assert_eq!(
            map["campaign_menu"]["completed_levels"],
            serde_json::json!([])
        );
        assert_eq!(map["campaign_menu"]["briefing_speech"]["track"], 1);
        assert_eq!(map["campaign_menu"]["briefing_speech"]["segment"], 0);
        let mut untouched_length = 123;
        assert_eq!(mc_game_runtime_active_entry_presentation_json_v1(
            handle, 3, std::ptr::null_mut(), 0, &raw mut untouched_length), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(untouched_length, 123);
        let saved = with_runtime(handle, |record| record.save_replay(handle, 3, 0, 0)).unwrap();
        assert!(with_runtime(handle, |record| record.save_replay(handle, 3, 1, 0)).is_err());
        assert!(with_runtime(handle, |record| record.save_replay(handle, 3, 0, 1)).is_err());
        assert!(with_runtime(handle, |record| record.save_replay(handle, 2, 0, 0)).is_err());
        assert_eq!(
            identity(handle),
            map,
            "map save and rejected guards are observational"
        );
        let mut restored = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut restored), MC_STATUS_OK);
        let packages = installed_package_set_json(&[
            level_one_package(),
            level_two_package(),
            level_three_package(),
        ]);
        let mut warm = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut warm), MC_STATUS_OK);
        let warm_title = identity(warm);
        assert_eq!(
            mc_game_runtime_load_replay_from_runtime_json_v1(
                warm,
                1,
                handle,
                2,
                packages.as_ptr(),
                packages.len() as u32,
                saved.as_ptr(),
                saved.len() as u32,
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(warm), warm_title);
        assert_eq!(
            identity(handle),
            map,
            "rejected warm load cannot mutate its source owner"
        );
        assert_eq!(
            mc_game_runtime_load_replay_from_runtime_json_v1(
                warm,
                1,
                handle,
                3,
                packages.as_ptr(),
                packages.len() as u32,
                saved.as_ptr(),
                saved.len() as u32,
            ),
            MC_STATUS_OK
        );
        assert_eq!(identity(warm)["campaign_menu"], map["campaign_menu"]);
        assert_eq!(
            identity(handle),
            map,
            "successful replacement leaves old owner alive until host attachment"
        );
        assert_eq!(mc_game_runtime_destroy_v1(warm), MC_STATUS_OK);
        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                restored,
                1,
                packages.as_ptr(),
                packages.len() as u32,
                saved.as_ptr(),
                saved.len() as u32,
            ),
            MC_STATUS_OK
        );
        assert_eq!(identity(restored)["mode"], "campaign");
        assert_eq!(identity(restored)["campaign_menu"], map["campaign_menu"]);
        assert_eq!(mc_game_runtime_destroy_v1(restored), MC_STATUS_OK);
        assert_eq!(
            mc_game_runtime_open_level_v1(handle, 3),
            MC_STATUS_INVALID_ARGUMENT
        );
        let command = br#"{"action":"start_mission"}"#;
        assert_eq!(
            mc_game_runtime_campaign_menu_command_json_v1(
                handle,
                3,
                command.as_ptr(),
                command.len() as u32
            ),
            MC_STATUS_OK
        );
        assert_eq!(identity(handle)["mode"], "loading");
        assert_eq!(mc_game_runtime_open_level_v1(handle, 4), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn speech_preference_is_guarded_and_strictly_replayed_before_paused_phase() {
        let packages = [
            level_one_package(),
            level_two_package(),
            level_three_package(),
        ];
        let package_set = installed_package_set_json(&packages);
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(bootstrap_package_set(handle, 1, &packages), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let opened_save =
            with_runtime(handle, |record| record.save_replay(handle, 3, 1, 0)).unwrap();
        let opened_history: Value = serde_json::from_slice(&opened_save).unwrap();
        assert_eq!(opened_history["operations"], serde_json::json!([]));
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        let paused_save =
            with_runtime(handle, |record| record.save_replay(handle, 4, 2, 0)).unwrap();
        let paused_history: Value = serde_json::from_slice(&paused_save).unwrap();
        assert_eq!(
            paused_history["operations"],
            serde_json::json!([{"operation": "pause"}])
        );
        // Pause is already recorded. Preview and rejection must preserve the
        // entire replay, before one speech command and two paused phases append.
        let initial_replay_operations = with_runtime(handle, |record| {
            Ok(record.session()?.backend().replay_operation_count())
        })
        .unwrap();
        assert_eq!(
            initial_replay_operations,
            paused_history["operations"].as_array().unwrap().len()
        );
        let preview = br#"{"operation":"preview_audio","sound_enabled":true,"music_enabled":true,"speech_enabled":false,"sound_volume":127,"music_volume":127}"#;
        assert_eq!(
            mc_game_runtime_preferences_command_json_v1(
                handle,
                4,
                preview.as_ptr(),
                preview.len() as u32
            ),
            MC_STATUS_OK
        );
        let preview_save =
            with_runtime(handle, |record| record.save_replay(handle, 4, 2, 0)).unwrap();
        assert_eq!(preview_save, paused_save);
        assert_ne!(
            mc_game_runtime_paused_frame_v1(handle, 4, 2, 1),
            MC_STATUS_OK
        );
        let rejected_save = with_runtime(handle, |record| {
            assert!(record.session()?.backend().speech_enabled());
            assert_eq!(
                record.session()?.backend().replay_operation_count(),
                initial_replay_operations
            );
            record.save_replay(handle, 4, 2, 0)
        })
        .unwrap();
        assert_eq!(rejected_save, paused_save);
        // PaletteChanges advances the startup palette 0 → 1 → 2 → 3.
        // PresentObjective can show muted speech as text on that third frame.
        for frame in 1..=3 {
            assert_eq!(
                mc_game_runtime_paused_frame_v1(handle, 4, 2, 0),
                MC_STATUS_OK
            );
            if frame < 3 {
                with_runtime(handle, |record| {
                    let campaign = record.session()?.backend().campaign_presentation_source();
                    assert_eq!(campaign.simulation().runtime().objective_presentation_phase, 1);
                    Ok(())
                }).unwrap();
            }
        }
        let save = with_runtime(handle, |record| {
            let state = record
                .session()?
                .backend()
                .campaign_presentation_source()
                .simulation()
                .runtime();
            assert_eq!(state.objective_presentation_phase, 0);
            assert_eq!(state.objective_textbox_ticks, 200);
            record.save_replay(handle, 4, 2, 0)
        })
        .unwrap();
        let accepted_history: Value = serde_json::from_slice(&save).unwrap();
        assert_eq!(
            accepted_history["operations"],
            serde_json::json!([
                {"operation": "pause"},
                {"operation": "speech_preference", "enabled": false},
                {"operation": "paused_frame"},
                {"operation": "paused_frame"},
                {"operation": "paused_frame"}
            ])
        );
        let mut restored = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut restored), MC_STATUS_OK);
        with_runtime_mut(restored, |record| {
            record.load_replay(
                restored,
                1,
                String::from_utf8(package_set.clone()).unwrap(),
                package_set.len() as u32,
                &save,
            )
        })
        .unwrap();
        let restored_save = with_runtime(restored, |record| {
            assert!(!record.session()?.backend().speech_enabled());
            assert_eq!(
                record.session()?.backend().replay_operation_count(),
                initial_replay_operations + 4
            );
            record.save_replay(restored, 2, 1, 0)
        })
        .unwrap();
        assert_eq!(restored_save, save);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(restored), MC_STATUS_OK);
    }

    #[test]
    fn runtime_pause_ends_source_audio_pool_and_resume_restarts_loaded_music() {
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_one_package(),
                    level_two_package(),
                    level_three_package()
                ]
            ),
            MC_STATUS_OK
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        for tick in 0..10 {
            assert_eq!(
                mc_game_session_step_json_v1(handle, 1, tick, b"{}".as_ptr(), 2),
                MC_STATUS_OK
            );
        }
        // The desktop only consumes effect details, not the diagnostic world
        // hash. Its narrow reader must page exactly the same real journal.
        for capacity in [1_u32, 3, 16] {
            let mut cursor = 0;
            loop {
                let query = McEventQueryV2 {
                    abi_version: MC_NATIVE_ABI_VERSION,
                    struct_size: struct_size::<McEventQueryV2>(),
                    generation: 1,
                    cursor,
                    reserved: [0; 4],
                };
                let mut original = vec![McEventV2::default(); capacity as usize];
                let mut presentation = original.clone();
                let mut old_batch = McEventBatchV2::default();
                let mut new_batch = McEventBatchV2::default();
                let old_status = super::super::campaign_abi::mc_native_campaign_events_copy_since(
                    handle, &raw const query, original.as_mut_ptr(), capacity,
                    struct_size::<McEventV2>(), &raw mut old_batch, struct_size::<McEventBatchV2>());
                let new_status = super::super::campaign_abi::mc_native_campaign_presentation_events_copy_since_v1(
                    handle, &raw const query, presentation.as_mut_ptr(), capacity,
                    struct_size::<McEventV2>(), &raw mut new_batch, struct_size::<McEventBatchV2>());
                assert_eq!(old_status, MC_STATUS_OK);
                assert_eq!(new_status, old_status);
                assert_eq!(new_batch, old_batch);
                for (old, new) in original.iter_mut().zip(&presentation).take(old_batch.written as usize) {
                    old.state_hash = 0;
                    assert_eq!(old, new);
                }
                if old_batch.has_more == 0 { break; }
                assert!(old_batch.next_cursor > cursor);
                cursor = old_batch.next_cursor;
            }
        }
        let command = with_runtime(handle, |record| {
            Ok(*record
                .audio
                .commands
                .values()
                .find(|command| command.sound_id == 41)
                .expect("real phase7 sound request"))
        })
        .unwrap();
        assert_eq!(command.volume_q15, 0x7fff);
        assert_eq!(command.pan_q16, 0x7fff);
        assert_eq!(command.play_type, 1);
        assert_eq!(command.action, MC_AUDIO_ACTION_START);
        assert_ne!(command.voice_index, MC_AUDIO_VOICE_NONE);
        let check_effect_page = |generation| {
            let query = McEventQueryV2 {
                abi_version: MC_NATIVE_ABI_VERSION,
                struct_size: struct_size::<McEventQueryV2>(),
                generation,
                cursor: command.event_sequence - 1,
                reserved: [0; 4],
            };
            let mut rows = [McEventV2::default(); 1];
            let mut batch = McEventBatchV2::default();
            let status = super::super::campaign_abi::mc_native_campaign_events_copy_since(
                handle,
                &raw const query,
                rows.as_mut_ptr(),
                1,
                struct_size::<McEventV2>(),
                &raw mut batch,
                struct_size::<McEventBatchV2>(),
            );
            if status == MC_STATUS_OK {
                assert_eq!(batch.generation, generation);
                assert_eq!(batch.written, 1);
                assert_eq!(rows[0].generation, generation);
                assert_eq!(rows[0].sequence, command.event_sequence);
                assert_eq!(rows[0].state_hash, command.state_hash);
            }
            status
        };
        assert_eq!(check_effect_page(1), MC_STATUS_OK);
        with_runtime_mut(handle, |record| {
            // Use the actual loaded map's lifecycle, independent of a sound card.
            let presentation = record.take_campaign_presentation_record()?;
            record.retain_campaign_presentation_record(presentation);
            Ok(())
        })
        .unwrap();
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        assert_eq!(check_effect_page(1), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(check_effect_page(2), MC_STATUS_OK);
        let mut paused = McAudioCommandV2::default();
        assert_eq!(
            mc_game_runtime_audio_command_for_event_v1(
                handle,
                2,
                command.event_sequence,
                &raw mut paused,
                struct_size::<McAudioCommandV2>()
            ),
            MC_STATUS_BOUNDS
        );
        with_runtime(handle, |record| {
            assert!(record.audio.voices.iter().all(Option::is_none));
            assert!(record.audio.commands.is_empty());
            if let Some(music) = record
                .campaign_presentation
                .as_ref()
                .and_then(|r| r.day_music)
            {
                assert!(!music.playing);
                assert!(!music.envelope.timer_active);
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(
            mc_game_runtime_audio_voice_complete_v1(
                handle,
                2,
                command.voice_index,
                command.event_sequence + 1
            ),
            MC_STATUS_BOUNDS
        );
        assert_eq!(
            mc_game_runtime_audio_voice_complete_v1(
                handle,
                2,
                command.voice_index,
                command.event_sequence
            ),
            MC_STATUS_BOUNDS
        );
        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        with_runtime(handle, |record| {
            assert!(record.audio.voices.iter().all(Option::is_none));
            if let Some(music) = record
                .campaign_presentation
                .as_ref()
                .and_then(|r| r.day_music)
            {
                assert!(music.playing);
                assert_eq!(music.start_count, 2);
                assert_eq!(music.volume, 127);
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn source_audio_controls_use_real_capabilities_notices_and_same_generation_pool() {
        let generated = std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"), PathBuf::from).join("generated");
        let packages = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [
                {"package_dir":generated.join("mc-bhq8-level1-collision-v5-night"),
                 "owner_cache_path":generated.join("mc-oi68-level1-fullbank-v2-20261029")},
                {"package_dir":level_two_package(),"owner_cache_path":null},
                {"package_dir":level_three_package(),"owner_cache_path":null}
            ]
        })).unwrap();
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let profile = std::env::temp_dir().join(format!("mc-source-audio-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install = serde_json::to_vec(&serde_json::json!({"operation":"install","profile_dir":profile})).unwrap();
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle, 1, install.as_ptr(), install.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle, 1, packages.as_ptr(), packages.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let send = |owner, outer, id: &Value, action: &str, capability: Option<bool>| {
            let mut request = serde_json::json!({"operation":"source_audio","action":action,
                "session_guard":{"session_id":id["session"]["session_id"],
                    "generation":id["session"]["generation"],"expected_tick":id["session"]["tick"]}});
            if let Some(value) = capability { request["speech_available"] = value.into(); }
            let bytes = serde_json::to_vec(&request).unwrap();
            mc_game_runtime_preferences_command_json_v1(owner, outer, bytes.as_ptr(), bytes.len() as u32)
        };
        let read_save = |owner, outer, nested, tick| read_bytes(|buffer, capacity, length|
            mc_game_runtime_save_replay_json_v1(owner, outer, nested, tick, buffer, capacity, length));
        let notice = |owner| read_json(|buffer, capacity, length|
            mc_game_runtime_participant_notifications_json_v1(owner, buffer, capacity, length));
        let unobserved = with_runtime(handle, |record| {
            assert!(record.installed_inputs.iter().all(|input| input.music_available.get().is_none()),
                "bootstrap/open do not load all installed music banks");
            Ok(serde_json::to_value(record.runtime.identity()).unwrap())
        }).unwrap();
        let initial_save = read_save(handle, 3, 1, 0);
        assert_eq!(send(handle, 2, &unobserved, "music", None), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(send(handle, 3, &unobserved, "speech", None), MC_STATUS_SOURCE_ACTION_BLOCKED);
        assert_eq!(read_save(handle, 3, 1, 0), initial_save);
        for _ in 0..2 {
            assert_eq!(send(handle, 3, &unobserved, "sound", None), MC_STATUS_OK);
            with_runtime(handle, |record| {
                assert!(record.installed_inputs.iter().all(|input| input.music_available.get().is_none()),
                    "Sound and blocked/stale actions do not require unrelated music");
                Ok(())
            }).unwrap();
        }
        assert!(identity(handle).get("source_audio_capabilities").is_none(), "guard metadata never qualifies pending resources");
        let entry = read_json(|buffer, capacity, length|
            mc_game_runtime_active_entry_presentation_json_v1(handle, 3, buffer, capacity, length));
        assert_eq!(entry["source_audio_capabilities"], serde_json::json!({"sound_available":true,"music_available":true}));
        let opened = identity(handle);
        assert_eq!(opened["source_audio_capabilities"], serde_json::json!({"sound_available":true,"music_available":true}));
        with_runtime(handle, |record| {
            assert_eq!(record.source_audio_input().unwrap().music_available.get(), Some(true));
            assert_eq!(record.installed_inputs.iter().filter(|input| input.music_available.get().is_some()).count(), 1,
                "only the actual active binding is validated by a full capability observation");
            let dirty = record.campaign_presentation_dirty;
            assert_eq!(record.source_audio_capabilities()?, (true, true));
            assert_eq!(record.campaign_presentation_dirty, dirty, "resource reads never invalidate world frames");
            Ok(())
        }).unwrap();
        for tick in 0..10 {
            assert_eq!(mc_game_session_step_json_v1(handle, 1, tick, b"{}".as_ptr(), 2), MC_STATUS_OK);
        }
        with_runtime(handle, |record| {
            assert!(record.audio.commands.values().any(|command|
                command.sound_id == 41 && command.action == MC_AUDIO_ACTION_START), "real phase7 current source sound");
            assert!(record.audio.voices.iter().any(Option::is_some));
            Ok(())
        }).unwrap();
        let before = identity(handle);
        let before_save = read_save(handle, 3, 1, 10);
        for (outer, nested, tick, expected) in [
            (2, "1", "10", MC_STATUS_GENERATION_MISMATCH),
            (3, "2", "10", MC_STATUS_GENERATION_MISMATCH),
            (3, "1", "11", MC_STATUS_INVALID_ARGUMENT),
        ] {
            let mut stale = before.clone();
            stale["session"]["generation"] = nested.into(); stale["session"]["tick"] = tick.into();
            assert_eq!(send(handle, outer, &stale, "sound", None), expected);
            assert_eq!(identity(handle), before);
            assert_eq!(read_save(handle, 3, 1, 10), before_save);
        }
        for capability in [None, Some(false)] {
            assert_eq!(send(handle, 3, &before, "speech", capability), MC_STATUS_SOURCE_ACTION_BLOCKED);
            assert_eq!(identity(handle), before);
            assert_eq!(read_save(handle, 3, 1, 10), before_save);
        }
        // The true value is the explicitly declared host CD capability here;
        // the actual validated27-track host is exercised by the managed test.
        assert_eq!(send(handle, 3, &before, "speech", Some(true)), MC_STATUS_OK);
        assert_eq!(identity(handle)["player_preferences"]["preferences"]["speech_enabled"], false);
        assert_eq!(notice(handle)["value"][0]["kind"], "participant.speech_off");
        assert_eq!(notice(handle)["value"][0]["remaining_frames"], 50);
        with_runtime(handle, |record| {
            assert!(!record.session()?.backend().speech_enabled());
            assert!(record.audio.voices.iter().any(Option::is_some), "Speech does not EndSample");
            Ok(())
        }).unwrap();
        let immediate = read_save(handle, 3, 1, 10);
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_preferences_command_json_v1(cold, 1, install.as_ptr(), install.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold, 1, packages.as_ptr(), packages.len() as u32,
            immediate.as_ptr(), immediate.len() as u32), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        let cold_id = identity(cold);
        let outer = cold_id["generation"].as_str().unwrap().parse().unwrap();
        let nested = cold_id["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(read_save(cold, outer, nested, 10), immediate, "immediate action history cold-replays exactly");
        assert_eq!(notice(cold)["value"], notice(handle)["value"]);
        assert_eq!(identity(cold)["player_preferences"]["preferences"]["speech_enabled"], false, "cold CONFIG owner retains accepted audio flag");
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
        assert_eq!(send(handle, 3, &identity(handle), "sound", None), MC_STATUS_OK);
        assert_eq!(identity(handle)["player_preferences"]["preferences"]["sound_enabled"], false);
        assert_eq!(identity(handle)["session"], before["session"]);
        assert_eq!(notice(handle)["value"][0]["kind"], "participant.sound_off");
        with_runtime(handle, |record| {
            assert!(record.audio.voices.iter().all(Option::is_none));
            assert!(record.audio.commands.is_empty()); Ok(())
        }).unwrap();
        assert_eq!(send(handle, 3, &identity(handle), "music", None), MC_STATUS_OK);
        assert_eq!(notice(handle)["value"][0]["kind"], "participant.music_off");
        with_runtime(handle, |record| { assert!(!record.campaign_presentation.as_ref().unwrap().day_music.unwrap().playing); Ok(()) }).unwrap();
        assert_eq!(send(handle, 3, &identity(handle), "music", None), MC_STATUS_OK);
        assert_eq!(notice(handle)["value"][0]["kind"], "participant.music_on");
        with_runtime(handle, |record| { assert!(record.campaign_presentation.as_ref().unwrap().day_music.unwrap().playing); Ok(()) }).unwrap();
        let accelerate = br#"{"longitudinal":"accelerate"}"#;
        for tick in 10..18 {
            assert_eq!(mc_game_session_step_json_v1(handle, 1, tick, accelerate.as_ptr(), accelerate.len() as u32), MC_STATUS_OK);
            with_runtime(handle, |record| {
                assert!(record.audio.voices.iter().all(Option::is_none));
                assert!(record.audio.commands.is_empty());
                Ok(())
            }).unwrap();
        }
        assert_eq!(send(handle, 3, &identity(handle), "sound", None), MC_STATUS_OK);
        assert_eq!(notice(handle)["value"][0]["kind"], "participant.sound_on");
        with_runtime(handle, |record| { assert!(record.audio.commands.is_empty(), "no old disabled burst"); Ok(()) }).unwrap();
        for tick in 18..26 {
            assert_eq!(mc_game_session_step_json_v1(handle, 1, tick, accelerate.as_ptr(), accelerate.len() as u32), MC_STATUS_OK);
        }
        with_runtime(handle, |record| {
            assert!(record.audio.commands.values().any(|row| row.action == MC_AUDIO_ACTION_START), "real current flight starts audio after re-enable");
            Ok(())
        }).unwrap();
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        assert_eq!(send(handle, 4, &identity(handle), "speech", Some(true)), MC_STATUS_OK);
        assert_eq!(notice(handle)["value"][0]["kind"], "participant.speech_on");
        assert_eq!(identity(handle)["player_preferences"]["preferences"]["speech_enabled"], true);
        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        let resumed = identity(handle);
        let generation = resumed["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(mc_game_session_reset_v1(handle, generation, 26), MC_STATUS_OK);
        let reset = identity(handle);
        assert_eq!(reset["player_preferences"]["preferences"], resumed["player_preferences"]["preferences"]);
        assert_eq!(notice(handle)["value"], serde_json::json!([]), "LevelInit clears source notices, retaining CONFIG flags");
        let generation = reset["session"]["generation"].as_str().unwrap().parse().unwrap();
        for tick in 0..10 {
            assert_eq!(mc_game_session_step_json_v1(handle, generation, tick, b"{}".as_ptr(), 2), MC_STATUS_OK);
        }
        with_runtime(handle, |record| {
            let campaign = record.session()?.backend().campaign_presentation_source();
            let page = campaign.effects_after(sim_core::campaign::journal::EffectCursor {
                generation: campaign.generation(), next_sequence: 0,
            }, 16_384).unwrap();
            assert!(page.records.iter().any(|row| matches!(&row.effect,
                sim_core::campaign::journal::CampaignEffect::ObjectivePresentation(actions)
                    if actions.speech.is_some())), "next real ordinary objective uses re-enabled speech");
            Ok(())
        }).unwrap();
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        let absent_packages = installed_package_set_json(&[
            level_one_package(), level_two_package(), level_three_package(),
        ]);
        let mut absent = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut absent), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(absent, 1,
            absent_packages.as_ptr(), absent_packages.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(absent, 2), MC_STATUS_OK);
        assert!(identity(absent).get("source_audio_capabilities").is_none());
        let absent_entry = read_json(|buffer, capacity, length|
            mc_game_runtime_active_entry_presentation_json_v1(absent, 3, buffer, capacity, length));
        assert_eq!(absent_entry["source_audio_capabilities"], serde_json::json!({"sound_available":false,"music_available":false}));
        let id = identity(absent);
        assert_eq!(id["source_audio_capabilities"], serde_json::json!({"sound_available":false,"music_available":false}));
        let absent_save = read_save(absent, 3, 1, 0);
        for action in ["sound", "music", "speech"] {
            assert_eq!(send(absent, 3, &id, action, None), MC_STATUS_SOURCE_ACTION_BLOCKED);
            assert_eq!(read_save(absent, 3, 1, 0), absent_save);
        }
        with_runtime(absent, |record| {
            assert_eq!(record.source_audio_input().unwrap().music_available.get(), Some(false));
            Ok(())
        }).unwrap();
        assert_eq!(mc_game_runtime_destroy_v1(absent), MC_STATUS_OK);
        let mut wrong_resources: Value = serde_json::from_slice(&packages).unwrap();
        wrong_resources["packages"][0]["presentation_cache_path"] = serde_json::to_value(
            generated.join("level3-day-spell-owner-cache-audio-v4")).unwrap();
        let wrong_resources = serde_json::to_vec(&wrong_resources).unwrap();
        let mut invalid = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut invalid), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(invalid, 1,
            wrong_resources.as_ptr(), wrong_resources.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(invalid, 2), MC_STATUS_OK);
        let invalid_before = identity(invalid);
        assert!(invalid_before.get("source_audio_capabilities").is_none());
        let invalid_save = read_save(invalid, 3, 1, 0);
        for _ in 0..2 {
            let mut length = 0;
            assert_eq!(identity(invalid), invalid_before, "resource failure cannot hide current guard metadata");
            assert_eq!(mc_game_runtime_active_entry_presentation_json_v1(invalid, 3, std::ptr::null_mut(), 0, &raw mut length),
                MC_STATUS_IO_ERROR, "the Day cache lacks the required Night descriptor");
            assert!(LAST_ERROR.with(|value| value.borrow().contains("audio/music-channel-0-f.json")));
            assert_eq!(send(invalid, 3, &invalid_before, "music", None), MC_STATUS_IO_ERROR);
            with_runtime(invalid, |record| {
                assert_eq!(record.source_audio_input().unwrap().music_available.get(), None,
                    "failed validation is not cached as false");
                assert_eq!(serde_json::to_value(record.runtime.identity()).unwrap(), invalid_before);
                Ok(())
            }).unwrap();
            assert_eq!(read_save(invalid, 3, 1, 0), invalid_save);
        }
        assert_eq!(mc_game_runtime_close_v1(invalid, 3, 1, 0), MC_STATUS_OK,
            "the failed active-resource binding can return through normal guarded recovery");
        assert_eq!(identity(invalid)["mode"], "title");
        assert_eq!(mc_game_runtime_destroy_v1(invalid), MC_STATUS_OK);
    }

    #[test]
    fn current_source_menu_read_is_guarded_pure_and_restores_real_menu_state() {
        let packages = installed_package_set_json(&[level_one_package(), level_two_package(), level_three_package()]);
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let mut output = 0xa5;
        assert_eq!(mc_game_runtime_player_menu_state_v1(handle, 1, 0, 0, &raw mut output), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(output, 0xa5);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle, 1, packages.as_ptr(), packages.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let banishment_state = |owner| with_runtime(owner, |record| {
            let simulation = record.session()?.backend().campaign_presentation_source().simulation();
            Ok(simulation.players()[usize::from(simulation.runtime().local_player_slot)].banishment_state_0x006)
        }).unwrap();
        assert_eq!(banishment_state(handle), None,
            "the real Level1 compact record's omitted initial value stays unknown");
        let counters = |owner| {
            let value = identity(owner);
            (value["generation"].as_str().unwrap().parse::<u64>().unwrap(),
             value["session"]["generation"].as_str().unwrap().parse::<u64>().unwrap(),
             value["session"]["tick"].as_str().unwrap().parse::<u64>().unwrap())
        };
        let read = |owner, expected| {
            let (outer, nested, tick) = counters(owner);
            let before = identity(owner);
            let saved = read_bytes(|buffer, capacity, length|
                mc_game_runtime_save_replay_json_v1(owner, outer, nested, tick, buffer, capacity, length));
            for _ in 0..3 {
                let mut value = 0xa5;
                assert_eq!(mc_game_runtime_player_menu_state_v1(owner, outer, nested, tick, &raw mut value), MC_STATUS_OK);
                assert_eq!(value, expected);
            }
            for (outer, nested, tick, status) in [
                (outer + 1, nested, tick, MC_STATUS_GENERATION_MISMATCH),
                (outer, nested + 1, tick, MC_STATUS_GENERATION_MISMATCH),
                (outer, nested, tick + 1, MC_STATUS_INVALID_ARGUMENT),
            ] {
                let mut value = 0xa5;
                assert_eq!(mc_game_runtime_player_menu_state_v1(owner, outer, nested, tick, &raw mut value), status);
                assert_eq!(value, 0xa5, "refused reads never write the output byte");
            }
            assert_eq!(mc_game_runtime_player_menu_state_v1(owner, outer, nested, tick, std::ptr::null_mut()), MC_STATUS_NULL_POINTER);
            assert_eq!(identity(owner), before);
            assert_eq!(read_bytes(|buffer, capacity, length|
                mc_game_runtime_save_replay_json_v1(owner, outer, nested, tick, buffer, capacity, length)), saved);
            saved
        };
        read(handle, 0);
        let (_, nested, tick) = counters(handle);
        let open = br#"{"abandon_action":"open_abandon_confirmation"}"#;
        assert_eq!(mc_game_session_step_json_v1(handle, nested, tick, open.as_ptr(), open.len() as u32), MC_STATUS_OK);
        read(handle, 13);
        let (_, nested, tick) = counters(handle);
        assert_eq!(mc_game_session_step_json_v1(handle, nested, tick, b"{}".as_ptr(), 2), MC_STATUS_OK);
        assert!(with_runtime(handle, |record| Ok(record.session()?.snapshot().value.source_menu_admission.is_none())).unwrap(),
            "ordinary current state is independent of the optional command receipt");
        read(handle, 13);
        let (outer, _, _) = counters(handle);
        assert_eq!(mc_game_runtime_pause_v1(handle, outer), MC_STATUS_OK);
        let saved = read(handle, 13);
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold, 1, packages.as_ptr(), packages.len() as u32,
            saved.as_ptr(), saved.len() as u32), MC_STATUS_OK);
        read(cold, 13);
        let (outer, _, _) = counters(cold);
        assert_eq!(mc_game_runtime_resume_v1(cold, outer), MC_STATUS_OK);
        let (_, nested, tick) = counters(cold);
        let cancel = br#"{"abandon_action":"cancel_abandon_confirmation"}"#;
        assert_eq!(mc_game_session_step_json_v1(cold, nested, tick, cancel.as_ptr(), cancel.len() as u32), MC_STATUS_OK);
        read(cold, 0);
        for action in ["toggle_gameplay_map", "open_abandon_confirmation"] {
            let (_, nested, tick) = counters(cold);
            let command = serde_json::to_vec(&serde_json::json!({"abandon_action": action})).unwrap();
            assert_eq!(mc_game_session_step_json_v1(cold, nested, tick, command.as_ptr(), command.len() as u32), MC_STATUS_OK);
        }
        for (owner, menu) in [(handle, 13), (cold, 14)] {
            if identity(owner)["mode"] == "paused" {
                let (outer, _, _) = counters(owner);
                assert_eq!(mc_game_runtime_resume_v1(owner, outer), MC_STATUS_OK);
            }
            read(owner, menu);
            let (_, nested, tick) = counters(owner);
            let confirm = br#"{"abandon_action":"confirm_abandon"}"#;
            assert_eq!(mc_game_session_step_json_v1(owner, nested, tick, confirm.as_ptr(), confirm.len() as u32), MC_STATUS_OK,
                "{}", LAST_ERROR.with(|value| value.borrow().clone()));
            assert_eq!(banishment_state(owner), Some(0), "actual action29 establishes the source-written value");
            assert!(with_runtime(owner, |record| Ok(record.session()?.snapshot().value.return_to_title_requested)).unwrap());
            // Action29 changes the result word, not MenuState_0x3DF. Its
            // confirmation state remains readable until the outer return.
            let saved = read(owner, menu);
            let mut replayed = 0;
            assert_eq!(mc_game_runtime_create_v1(&raw mut replayed), MC_STATUS_OK);
            assert_eq!(mc_game_runtime_load_replay_json_v1(replayed, 1, packages.as_ptr(), packages.len() as u32,
                saved.as_ptr(), saved.len() as u32), MC_STATUS_OK,
                "{}", LAST_ERROR.with(|value| value.borrow().clone()));
            assert_eq!(banishment_state(replayed), Some(0));
            assert!(with_runtime(replayed, |record| Ok(record.session()?.snapshot().value.return_to_title_requested)).unwrap());
            read(replayed, menu);
            for returning in [owner, replayed] {
                let (outer, nested, tick) = counters(returning);
                assert_eq!(mc_game_runtime_close_v1(returning, outer, nested, tick), MC_STATUS_OK);
                assert_eq!(identity(returning)["mode"], "title");
                let mut value = 0xa5;
                assert_eq!(mc_game_runtime_player_menu_state_v1(returning, outer + 1, nested + 1, tick, &raw mut value), MC_STATUS_INVALID_ARGUMENT);
                assert_eq!(value, 0xa5);
            }
            assert_eq!(mc_game_runtime_destroy_v1(replayed), MC_STATUS_OK);
        }
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn source_help_mode_controls_policy_notices_and_cold_replay() {
        let packages=installed_package_set_json(&[level_one_package(),level_two_package(),level_three_package()]);
        let profile=std::env::temp_dir().join(format!("mc-help-mode-abi-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install=serde_json::to_vec(&serde_json::json!({"operation":"install","profile_dir":profile})).unwrap();
        let mut handle=0; assert_eq!(mc_game_runtime_create_v1(&raw mut handle),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle,1,install.as_ptr(),install.len() as u32),MC_STATUS_OK);
        let send=|owner:u64,outer:u64,nested:u64,tick:u64| {
            let request=serde_json::to_vec(&serde_json::json!({"operation":"source_help_mode","session_guard":
                {"session_id":owner.to_string(),"generation":nested.to_string(),"expected_tick":tick.to_string()}})).unwrap();
            mc_game_runtime_preferences_command_json_v1(owner,outer,request.as_ptr(),request.len() as u32)
        };
        let title=identity(handle); assert_eq!(send(handle,1,1,0),MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(identity(handle),title);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle,1,packages.as_ptr(),packages.len() as u32),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle,2),MC_STATUS_OK);
        let save=|owner,outer,nested|read_bytes(|buffer,capacity,length|
            mc_game_runtime_save_replay_json_v1(owner,outer,nested,0,buffer,capacity,length));
        let notices=|owner|read_json(|buffer,capacity,length|
            mc_game_runtime_participant_notifications_json_v1(owner,buffer,capacity,length));
        let before=identity(handle); let original=save(handle,3,1);
        for (outer,nested,tick,status) in [(2,1,0,MC_STATUS_GENERATION_MISMATCH),
            (3,2,0,MC_STATUS_GENERATION_MISMATCH),(3,1,1,MC_STATUS_INVALID_ARGUMENT)] {
            assert_eq!(send(handle,outer,nested,tick),status); assert_eq!(identity(handle),before);
            assert_eq!(save(handle,3,1),original);
        }
        assert_eq!(send(handle,3,1,0),MC_STATUS_OK);
        let disabled=identity(handle);
        assert_eq!(disabled["session"],before["session"]); assert_eq!(disabled["generation"],before["generation"]);
        assert_eq!(disabled["display_settings"],before["display_settings"]);
        assert_eq!(disabled["player_preferences"]["preferences"]["show_help"],false);
        with_runtime(handle,|record|{assert!(!record.session()?.backend().help_enabled());Ok(())}).unwrap();
        assert_eq!(notices(handle)["value"][0]["kind"],"participant.help_mode_off");
        assert_eq!(notices(handle)["value"][0]["remaining_frames"],50);
        let saved=save(handle,3,1); let mut cold=0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_preferences_command_json_v1(cold,1,install.as_ptr(),install.len() as u32),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold,1,packages.as_ptr(),packages.len() as u32,
            saved.as_ptr(),saved.len() as u32),MC_STATUS_OK,"{}",LAST_ERROR.with(|value|value.borrow().clone()));
        assert_eq!(identity(cold)["player_preferences"]["preferences"]["show_help"],false);
        assert_eq!(notices(cold)["value"],notices(handle)["value"]);
        with_runtime(cold,|record|{assert!(!record.session()?.backend().help_enabled());Ok(())}).unwrap();
        let id=identity(cold); let outer=id["generation"].as_str().unwrap().parse().unwrap();
        let nested=id["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(save(cold,outer,nested),saved);
        assert_eq!(mc_game_runtime_pause_v1(handle,3),MC_STATUS_OK);
        let preview=br#"{"operation":"preview_audio","sound_enabled":false,"music_enabled":false,"speech_enabled":false,"sound_volume":0,"music_volume":0}"#;
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle,4,preview.as_ptr(),preview.len() as u32),MC_STATUS_OK);
        let before=identity(handle); let bytes=save(handle,4,2);
        assert_eq!(send(handle,4,2,0),MC_STATUS_SOURCE_ACTION_BLOCKED);
        assert_eq!(identity(handle),before); assert_eq!(save(handle,4,2),bytes);
        let cancel=br#"{"operation":"cancel"}"#;
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle,4,cancel.as_ptr(),cancel.len() as u32),MC_STATUS_OK);
        assert_eq!(send(handle,4,2,0),MC_STATUS_OK);
        assert_eq!(identity(handle)["player_preferences"]["preferences"]["show_help"],true);
        assert_eq!(notices(handle)["value"][0]["kind"],"participant.help_mode_on");
        assert_eq!(notices(handle)["value"][0]["remaining_frames"],50);
        with_runtime(handle,|record|{assert!(record.session()?.backend().help_enabled());Ok(())}).unwrap();
        assert_eq!(mc_game_runtime_destroy_v1(cold),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle),MC_STATUS_OK); std::fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn source_flight_assistance_controls_recenter_and_cold_replay() {
        let packages = installed_package_set_json(&[
            level_one_package(), level_two_package(), level_three_package(),
        ]);
        let profile = std::env::temp_dir().join(format!("mc-flight-assist-abi-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install = serde_json::to_vec(&serde_json::json!({"operation":"install","profile_dir":profile})).unwrap();
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle,1,install.as_ptr(),install.len() as u32),MC_STATUS_OK);
        let send = |owner: u64, outer: u64, nested: u64, tick: u64| {
            let request = serde_json::to_vec(&serde_json::json!({"operation":"source_flight_assistance",
                "session_guard":{"session_id":owner.to_string(),"generation":nested.to_string(),"expected_tick":tick.to_string()}})).unwrap();
            mc_game_runtime_preferences_command_json_v1(owner,outer,request.as_ptr(),request.len() as u32)
        };
        assert_eq!(send(handle,1,1_u64,0_u64), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle,1,packages.as_ptr(),packages.len() as u32),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle,2),MC_STATUS_OK);
        let before = identity(handle);
        let save = |owner,outer,nested,tick| read_bytes(|buffer,capacity,length|
            mc_game_runtime_save_replay_json_v1(owner,outer,nested,tick,buffer,capacity,length));
        let original = save(handle,3,1,0);
        for (outer,nested,tick,expected) in [(2,1,0,MC_STATUS_GENERATION_MISMATCH),
            (3,2,0,MC_STATUS_GENERATION_MISMATCH),(3,1,1,MC_STATUS_INVALID_ARGUMENT)] {
            assert_eq!(send(handle,outer,nested,tick),expected);
            assert_eq!(identity(handle),before);
            assert_eq!(save(handle,3,1,0),original);
        }
        assert_eq!(send(handle,3,1,0),MC_STATUS_OK);
        let enabled = identity(handle);
        assert_eq!(enabled["player_preferences"]["preferences"]["flight_assistance"],true);
        assert_eq!(enabled["generation"],before["generation"]);
        assert_eq!(enabled["session"],before["session"]);
        assert_eq!(enabled["display_settings"],before["display_settings"]);
        let notices = |owner| read_json(|buffer,capacity,length|
            mc_game_runtime_participant_notifications_json_v1(owner,buffer,capacity,length));
        assert_eq!(notices(handle)["value"][0]["kind"],"participant.flight_assistance_on");
        assert_eq!(notices(handle)["value"][0]["remaining_frames"],50);
        let enabled_save = save(handle,3,1,0);
        for bits in [[f32::NAN.to_bits(),0],[f32::INFINITY.to_bits(),0],
            [(-128.00002_f32).to_bits(),0],[0,127.00001_f32.to_bits()]] {
            let bad = serde_json::to_vec(&serde_json::json!({"steering_observation":bits})).unwrap();
            assert_eq!(mc_game_session_step_json_v1(handle,1,0,bad.as_ptr(),bad.len() as u32),MC_STATUS_INVALID_ARGUMENT);
            assert_eq!(identity(handle),enabled);
            assert_eq!(save(handle,3,1,0),enabled_save);
        }
        let precise = serde_json::to_vec(&serde_json::json!({"steering_observation":[0.45_f32.to_bits(),0]})).unwrap();
        assert_eq!(mc_game_session_step_json_v1(handle,2,0,precise.as_ptr(),precise.len() as u32),MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(identity(handle),enabled);
        assert_eq!(save(handle,3,1,0),enabled_save);
        for tick in 0..49 {
            assert_eq!(mc_game_session_step_json_v1(handle,1,tick,b"{}".as_ptr(),2),MC_STATUS_OK);
            let id = identity(handle);
            assert_eq!(id["player_preferences"]["assistance_sequence"],if tick==48 {1} else {0},
                "the real producer emits only on its49th admitted unchanged observation");
        }
        for index in 0..100 {
            let bits = if index % 2 == 0 { [0,0] } else { [0.45_f32.to_bits(),0] };
            let input = serde_json::to_vec(&serde_json::json!({"steering_observation":bits})).unwrap();
            assert_eq!(mc_game_session_step_json_v1(handle,1,49+index,input.as_ptr(),input.len() as u32),MC_STATUS_OK);
            assert_eq!(identity(handle)["player_preferences"]["assistance_sequence"],1,
                "exact activity below rounded-axis resolution never produces false recenter");
        }
        for index in 0..49 {
            assert_eq!(mc_game_session_step_json_v1(handle,1,149+index,precise.as_ptr(),precise.len() as u32),MC_STATUS_OK);
            assert_eq!(identity(handle)["player_preferences"]["assistance_sequence"],if index==48 {2} else {1});
        }
        assert_eq!(mc_game_runtime_pause_v1(handle,3),MC_STATUS_OK);
        assert_eq!(send(handle,4,2,198),MC_STATUS_OK);
        assert_eq!(notices(handle)["value"][0]["kind"],"participant.flight_assistance_off");
        assert_eq!(send(handle,4,2,198),MC_STATUS_OK);
        let saved_notice = notices(handle);
        let saved = save(handle,4,2,198);
        let packet: Value = serde_json::from_slice(&saved).unwrap();
        assert!(!String::from_utf8(saved.clone()).unwrap().contains("steering_observation"),
            "operational samples are consumed before recording the derived gameplay command");
        assert_eq!(packet["operations"].as_array().unwrap().iter().filter(|operation|
            operation["command"]["recenter"]==true).count(),2);
        let profile_bytes = std::fs::read(profile.join("player-preferences.json")).unwrap();
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_preferences_command_json_v1(cold,1,install.as_ptr(),install.len() as u32),MC_STATUS_OK);
        assert!(identity(cold)["player_preferences"]["preferences"]["flight_assistance"].as_bool().unwrap());
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold,1,packages.as_ptr(),packages.len() as u32,
            saved.as_ptr(),saved.len() as u32),MC_STATUS_OK,"{}",LAST_ERROR.with(|value|value.borrow().clone()));
        let cold_id = identity(cold);
        assert_eq!(cold_id["mode"],"paused");
        assert_eq!(cold_id["player_preferences"]["preferences"]["flight_assistance"],true);
        assert_eq!(cold_id["player_preferences"]["assistance_sequence"],0,"cold restores no unrecorded input timer");
        assert_eq!(notices(cold)["value"],saved_notice["value"]);
        let outer = cold_id["generation"].as_str().unwrap().parse().unwrap();
        let nested = cold_id["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(save(cold,outer,nested,198),saved);
        assert_eq!(std::fs::read(profile.join("player-preferences.json")).unwrap(),profile_bytes);
        assert_eq!(mc_game_runtime_destroy_v1(cold),MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle),MC_STATUS_OK);
        std::fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn runtime_player_names_toggle_guards_and_cold_replays_notice_only() {
        let packages = installed_package_set_json(&[
            level_three_package(), level_one_package(), level_two_package(),
        ]);
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let title = identity(handle);
        assert_eq!(title["source_player_names_visible"], true);
        assert_eq!(mc_game_runtime_toggle_player_names_v1(handle, 1, 1, 0), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(identity(handle), title);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(
            handle, 1, packages.as_ptr(), packages.len() as u32,
        ), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let before = identity(handle);
        assert_eq!(before["source_player_names_visible"], true);
        let notices = |owner| read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(owner, buffer, capacity, length)
        });
        assert_eq!(mc_game_runtime_toggle_player_names_v1(handle, 3, 1, 0), MC_STATUS_OK);
        let hidden = identity(handle);
        assert_eq!(hidden["source_player_names_visible"], false);
        assert_eq!(hidden["session"], before["session"]);
        assert_eq!(hidden["generation"], before["generation"]);
        assert_eq!(hidden["display_settings"], before["display_settings"]);
        assert_eq!(hidden["player_preferences"], before["player_preferences"]);
        let hidden_notice = notices(handle);
        assert_eq!(hidden_notice["value"].as_array().unwrap().len(), 1);
        assert_eq!(hidden_notice["value"][0]["kind"], "participant.player_names_off");
        assert_eq!(hidden_notice["value"][0]["is_local"], true);
        assert_eq!(hidden_notice["value"][0]["remaining_frames"], 50);
        let hidden_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        let hidden_save = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 3, 1, 0, buffer, capacity, length)
        });
        for (outer, nested, tick, expected) in [
            (2, 1, 0, MC_STATUS_GENERATION_MISMATCH),
            (3, 2, 0, MC_STATUS_GENERATION_MISMATCH),
            (3, 1, 1, MC_STATUS_INVALID_ARGUMENT),
        ] {
            assert_eq!(mc_game_runtime_toggle_player_names_v1(handle, outer, nested, tick), expected);
            assert_eq!(identity(handle), hidden);
            assert_eq!(notices(handle), hidden_notice);
            assert_eq!(read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            }), hidden_snapshot);
            assert_eq!(read_bytes(|buffer, capacity, length| {
                mc_game_runtime_save_replay_json_v1(handle, 3, 1, 0, buffer, capacity, length)
            }), hidden_save);
        }
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_toggle_player_names_v1(handle, 4, 2, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["source_player_names_visible"], true);
        let visible_notice = notices(handle);
        assert_eq!(visible_notice["value"].as_array().unwrap().len(), 1);
        assert_eq!(visible_notice["value"][0]["kind"], "participant.player_names_on");
        assert_eq!(visible_notice["value"][0]["is_local"], true);
        assert_eq!(visible_notice["value"][0]["remaining_frames"], 50);
        assert_eq!(mc_game_runtime_toggle_player_names_v1(handle, 4, 2, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["source_player_names_visible"], false);
        let saved_notice = notices(handle);
        assert_eq!(saved_notice["value"][0]["kind"], "participant.player_names_off");
        let saved_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        let saved = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        });
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(
            cold, 1, packages.as_ptr(), packages.len() as u32, saved.as_ptr(), saved.len() as u32,
        ), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        let cold_identity = identity(cold);
        assert_eq!(cold_identity["mode"], "paused");
        assert_eq!(cold_identity["source_player_names_visible"], true,
            "cold restores the real notice history but byte207 defaults visible");
        assert_eq!(notices(cold)["value"], saved_notice["value"]);
        assert_eq!(read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(cold, buffer, capacity, length)
        })["value"], saved_snapshot["value"]);
        let outer = cold_identity["generation"].as_str().unwrap().parse().unwrap();
        let nested = cold_identity["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(cold, outer, nested, 0, buffer, capacity, length)
        }), saved, "the auxiliary cold default changes no stored receipt or notice bytes");
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn runtime_display_toggle_guards_both_owners_and_cold_restores_type_three_notice() {
        let packages = installed_package_set_json(&[
            level_three_package(), level_one_package(), level_two_package(),
        ]);
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let title = identity(handle);
        assert_eq!(title["display_settings"]["minimap"], true);
        assert_eq!(title["display_settings"]["top_bar"], true);
        assert_eq!(title["display_settings"]["panels_opaque"], false);
        assert_eq!(title["display_settings"]["flat_shading"], false);
        assert_eq!(title["source_speed_index"], 0);
        assert_eq!(title["display_settings"]["viewport_size"], 40);
        assert_eq!(mc_game_runtime_toggle_icons_map_v1(handle, 1, 1, 0), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(mc_game_runtime_toggle_panel_transparency_v1(handle, 1, 1, 0), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(mc_game_runtime_toggle_flat_shading_v1(handle, 1, 1, 0), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(mc_game_runtime_source_speed_v1(handle, 1, 1, 0, 0), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 1, 1, 0, 0), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(identity(handle), title);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(
            handle, 1, packages.as_ptr(), packages.len() as u32,
        ), MC_STATUS_OK);
        let loading = identity(handle);
        assert_ne!(mc_game_runtime_toggle_icons_map_v1(handle, 2, 1, 0), MC_STATUS_OK);
        assert_eq!(identity(handle), loading);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let before = identity(handle);
        assert_eq!(before["display_settings"]["panels_opaque"], false, "Night default");
        assert_eq!(before["source_speed_index"], 0);
        let before_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        let before_save = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 3, 1, 0, buffer, capacity, length)
        });
        for (outer, nested, tick, expected) in [
            (2, 1, 0, MC_STATUS_GENERATION_MISMATCH),
            (3, 2, 0, MC_STATUS_GENERATION_MISMATCH),
            (3, 1, 1, MC_STATUS_INVALID_ARGUMENT),
        ] {
            assert_eq!(mc_game_runtime_toggle_icons_map_v1(handle, outer, nested, tick), expected);
            assert_eq!(mc_game_runtime_toggle_panel_transparency_v1(handle, outer, nested, tick), expected);
            assert_eq!(mc_game_runtime_toggle_flat_shading_v1(handle, outer, nested, tick), expected);
            assert_eq!(mc_game_runtime_source_speed_v1(handle, outer, nested, tick, 0), expected);
            assert_eq!(mc_game_runtime_source_viewport_v1(handle, outer, nested, tick, 0), expected);
            assert_eq!(identity(handle), before);
            assert_eq!(read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            }), before_snapshot);
            assert_eq!(read_bytes(|buffer, capacity, length| {
                mc_game_runtime_save_replay_json_v1(handle, 3, 1, 0, buffer, capacity, length)
            }), before_save);
        }
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 4), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(identity(handle), before);
        let viewport_notices = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["display_settings"]["viewport_size"], 39);
        assert_eq!(identity(handle)["session"], before["session"]);
        assert_eq!(identity(handle)["player_preferences"], before["player_preferences"]);
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 2), MC_STATUS_OK);
        assert_eq!(identity(handle), before);
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 2), MC_STATUS_OK);
        assert_eq!(read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 3, 1, 0, buffer, capacity, length)
        }), before_save, "a full-size endpoint changes no save/receipt bytes");
        for _ in 0..25 { assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 0), MC_STATUS_OK); }
        assert_eq!(identity(handle)["display_settings"]["viewport_size"], 16);
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 3), MC_STATUS_OK);
        assert_eq!(identity(handle)["display_settings"]["viewport_size"], 16);
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 1), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 3), MC_STATUS_OK);
        assert_eq!(identity(handle)["display_settings"]["viewport_size"], 17, "source ']' stops at17");
        for _ in 0..23 { assert_eq!(mc_game_runtime_source_viewport_v1(handle, 3, 1, 0, 1), MC_STATUS_OK); }
        assert_eq!(identity(handle), before);
        assert_eq!(read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        }), viewport_notices, "case8 emits no source notice");
        assert_eq!(mc_game_runtime_source_speed_v1(handle, 3, 1, 0, 2), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(identity(handle), before);
        assert_eq!(mc_game_runtime_source_speed_v1(handle, 3, 1, 0, 0), MC_STATUS_OK);
        let fast = identity(handle);
        assert_eq!(fast["source_speed_index"], 1);
        assert_eq!(fast["session"], before["session"]);
        assert_eq!(fast["display_settings"], before["display_settings"]);
        assert_eq!(fast["player_preferences"], before["player_preferences"]);
        let speed_notice = || read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        });
        let notice = speed_notice();
        assert_eq!(notice["value"].as_array().unwrap().len(), 1);
        assert_eq!(notice["value"][0]["kind"], "participant.game_speed_fast");
        assert_eq!(notice["value"][0]["is_local"], true);
        assert_eq!(notice["value"][0]["remaining_frames"], 50);
        assert_eq!(mc_game_runtime_source_speed_v1(handle, 3, 1, 0, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["source_speed_index"], 0);
        assert_eq!(speed_notice()["value"][0]["kind"], "participant.game_speed_normal");
        assert_eq!(mc_game_runtime_source_speed_v1(handle, 3, 1, 0, 1), MC_STATUS_OK);
        assert_eq!(identity(handle)["source_speed_index"], 2);
        assert_eq!(speed_notice()["value"][0]["kind"], "participant.game_speed_super_fast");
        assert_eq!(mc_game_runtime_source_speed_v1(handle, 3, 1, 0, 1), MC_STATUS_OK);
        assert_eq!(identity(handle)["source_speed_index"], 0);
        assert_eq!(mc_game_runtime_toggle_icons_map_v1(handle, 3, 1, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["session"], before["session"]);
        assert_eq!(identity(handle)["display_settings"]["minimap"], false);
        assert_eq!(identity(handle)["display_settings"]["top_bar"], false);
        assert_eq!(identity(handle)["display_settings"]["panels_opaque"], false);
        let notices = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(notices["value"].as_array().unwrap().len(), 1);
        assert_eq!(notices["value"][0]["kind"], "participant.icons_map_hidden");
        assert_eq!(notices["value"][0]["remaining_frames"], 50);
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_toggle_icons_map_v1(handle, 4, 2, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["display_settings"]["minimap"], true);
        assert_eq!(identity(handle)["display_settings"]["top_bar"], true);
        let icons_notices = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(icons_notices["value"][0]["kind"], "participant.icons_map_visible");
        assert_eq!(icons_notices["value"][0]["remaining_frames"], 50);
        let icons_saved = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        });
        let mut icons_cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut icons_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(
            icons_cold, 1, packages.as_ptr(), packages.len() as u32,
            icons_saved.as_ptr(), icons_saved.len() as u32,
        ), MC_STATUS_OK);
        let cold_icons_notices = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(icons_cold, buffer, capacity, length)
        });
        assert_eq!(cold_icons_notices["value"][0]["kind"], "participant.icons_map_visible");
        assert_eq!(cold_icons_notices["value"][0]["remaining_frames"], 50);
        assert_eq!(mc_game_runtime_destroy_v1(icons_cold), MC_STATUS_OK);
        let before_flat = identity(handle);
        assert_eq!(mc_game_runtime_toggle_flat_shading_v1(handle, 4, 2, 0), MC_STATUS_OK);
        let flat = identity(handle);
        assert_eq!(flat["session"], before_flat["session"]);
        assert_eq!(flat["generation"], before_flat["generation"]);
        assert_eq!(flat["display_settings"]["flat_shading"], true);
        assert_eq!(flat["display_settings"]["minimap"], before_flat["display_settings"]["minimap"]);
        assert_eq!(flat["display_settings"]["top_bar"], before_flat["display_settings"]["top_bar"]);
        assert_eq!(flat["display_settings"]["panels_opaque"], before_flat["display_settings"]["panels_opaque"]);
        let flat_notice = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(flat_notice["value"].as_array().unwrap().len(), 1);
        assert_eq!(flat_notice["value"][0]["kind"], "participant.flat_shading_on");
        assert_eq!(flat_notice["value"][0]["is_local"], true);
        assert_eq!(flat_notice["value"][0]["remaining_frames"], 50);
        assert_eq!(mc_game_runtime_toggle_flat_shading_v1(handle, 4, 2, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["display_settings"]["flat_shading"], false);
        let smooth_notice = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(smooth_notice["value"].as_array().unwrap().len(), 1);
        assert_eq!(smooth_notice["value"][0]["kind"], "participant.flat_shading_off");
        assert_eq!(smooth_notice["value"][0]["is_local"], true);
        assert_eq!(smooth_notice["value"][0]["remaining_frames"], 50);
        assert_eq!(mc_game_runtime_toggle_flat_shading_v1(handle, 4, 2, 0), MC_STATUS_OK);
        assert_eq!(identity(handle)["display_settings"]["flat_shading"], true);
        let before_panel = identity(handle);
        assert_eq!(mc_game_runtime_toggle_panel_transparency_v1(handle, 4, 2, 0), MC_STATUS_OK);
        let after_panel = identity(handle);
        assert_eq!(after_panel["session"], before_panel["session"]);
        assert_eq!(after_panel["display_settings"]["minimap"], true);
        assert_eq!(after_panel["display_settings"]["top_bar"], true);
        assert_eq!(after_panel["display_settings"]["panels_opaque"], true);
        let full_panel = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        let render_panel = read_json(|buffer, capacity, length| {
            mc_game_runtime_render_observation_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(full_panel["value"]["spell_menu_panels_opaque"], true);
        assert_eq!(render_panel["value"]["spell_menu_panels_opaque"], true);
        let saved = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        });
        let snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(
            cold, 1, packages.as_ptr(), packages.len() as u32, saved.as_ptr(), saved.len() as u32,
        ), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        let cold_identity = identity(cold);
        assert_eq!(cold_identity["mode"], "paused");
        assert_eq!(cold_identity["display_settings"], identity(handle)["display_settings"]);
        let cold_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(cold, buffer, capacity, length)
        });
        assert_eq!(cold_snapshot["value"], snapshot["value"]);
        let cold_notices = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(cold, buffer, capacity, length)
        });
        assert_eq!(cold_notices["value"].as_array().unwrap().len(), 1);
        assert_eq!(cold_notices["value"][0]["kind"], "participant.panel_transparency_off");
        assert_eq!(cold_notices["value"][0]["remaining_frames"], 50);
        let outer = cold_identity["generation"].as_str().unwrap().parse().unwrap();
        let nested = cold_identity["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(cold, outer, nested, 0, buffer, capacity, length)
        }), saved);
        assert_eq!(mc_game_runtime_resume_v1(cold, outer), MC_STATUS_OK);
        let resumed = identity(cold);
        let resumed_nested = resumed["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(mc_game_session_reset_v1(cold, resumed_nested + 1, 0), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(identity(cold), resumed);
        assert_eq!(mc_game_session_reset_v1(cold, resumed_nested, 0), MC_STATUS_OK);
        assert_eq!(identity(cold)["display_settings"]["panels_opaque"], false, "Night retry default");
        assert_eq!(identity(cold)["display_settings"]["flat_shading"], true, "retry retains source flat setting");
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);

        // The existing JSON preference command carries both source guards.
        // A blocked palette must not publish a profile or replay mutation;
        // after real paused frames it accepts, and the ordinary Playing path
        // can use the same action after the requested fade clears.
        let profile = std::env::temp_dir().join(format!("mc-source-brightness-{}-{}",
            std::process::id(), std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install = serde_json::to_vec(&serde_json::json!({
            "operation": "install", "profile_dir": profile,
        })).unwrap();
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle, 4, install.as_ptr(), install.len() as u32), MC_STATUS_OK);
        let source_command = |id: &Value, action: &str| serde_json::to_vec(&serde_json::json!({
            "operation": "source_brightness",
            "session_guard": {
                "session_id": id["session"]["session_id"],
                "generation": id["session"]["generation"],
                "expected_tick": id["session"]["tick"],
            },
            "action": action,
        })).unwrap();
        let send = |outer, request: &[u8]| mc_game_runtime_preferences_command_json_v1(
            handle, outer, request.as_ptr(), request.len() as u32,
        );
        let initial = identity(handle);
        let command = source_command(&initial, "cycle");
        let mut stale = initial.clone();
        stale["session"]["generation"] = serde_json::json!("999");
        assert_eq!(send(3, &command), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(send(4, &source_command(&stale, "cycle")), MC_STATUS_GENERATION_MISMATCH);
        stale = initial.clone();
        stale["session"]["tick"] = serde_json::json!("1");
        assert_eq!(send(4, &source_command(&stale, "cycle")), MC_STATUS_INVALID_ARGUMENT);
        let initial_replay = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        });
        assert_eq!(send(4, &command), MC_STATUS_SOURCE_ACTION_BLOCKED);
        assert_eq!(identity(handle), initial);
        assert!(!profile.join("player-preferences.json").exists());
        assert_eq!(read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        }), initial_replay);
        let mut admitted_before = None;
        for _ in 0..64 {
            assert_eq!(mc_game_runtime_paused_frame_v1(handle, 4, 2, 0), MC_STATUS_OK);
            let before_action = identity(handle);
            let status = send(4, &source_command(&before_action, "cycle"));
            if status == MC_STATUS_OK {
                admitted_before = Some(before_action);
                break;
            }
            assert_eq!(status, MC_STATUS_SOURCE_ACTION_BLOCKED);
        }
        let before_action = admitted_before.expect("paused source fade must become ready");
        let accepted = identity(handle);
        let mut expected = before_action.clone();
        expected["player_preferences"]["preferences"]["brightness"][1] = serde_json::json!(1);
        expected["player_preferences"]["load_status"] = serde_json::json!("saved");
        assert_eq!(accepted, expected, "only the active Night preference changes");
        let profile_bytes = fs::read(profile.join("player-preferences.json")).unwrap();
        let accepted_replay = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        });
        assert_eq!(send(4, &source_command(&accepted, "cycle")), MC_STATUS_SOURCE_ACTION_BLOCKED);
        assert_eq!(identity(handle), accepted);
        assert_eq!(fs::read(profile.join("player-preferences.json")).unwrap(), profile_bytes);
        assert_eq!(read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(handle, 4, 2, 0, buffer, capacity, length)
        }), accepted_replay);
        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        let mut played = false;
        for _ in 0..64 {
            let current = identity(handle);
            let nested = current["session"]["generation"].as_str().unwrap().parse().unwrap();
            let tick = current["session"]["tick"].as_str().unwrap().parse().unwrap();
            assert_eq!(mc_game_session_step_json_v1(handle, nested, tick, b"{}".as_ptr(), 2), MC_STATUS_OK);
            let current = identity(handle);
            let status = send(5, &source_command(&current, "cycle"));
            if status == MC_STATUS_OK {
                played = true;
                break;
            }
            assert_eq!(status, MC_STATUS_SOURCE_ACTION_BLOCKED);
        }
        assert!(played, "Playing F7 must become palette-admitted");
        assert_eq!(identity(handle)["player_preferences"]["preferences"]["brightness"], serde_json::json!([0, 2, 0]));
        let mut preference_cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut preference_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_preferences_command_json_v1(preference_cold, 1, install.as_ptr(), install.len() as u32), MC_STATUS_OK);
        assert_eq!(identity(preference_cold)["player_preferences"]["preferences"]["brightness"], serde_json::json!([0, 2, 0]));
        assert_eq!(mc_game_runtime_destroy_v1(preference_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);

        // A real transferred Pav save predates this optional GAME setting.
        // Load it unchanged through its installed resolver to test Cave's
        // fallback and retry default as well as a newly saved explicit value.
        let generated = std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"),
            PathBuf::from,
        ).join("generated");
        let cave_package_rows: Vec<Value> = if std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT").is_some() {
            let resources: Value = serde_json::from_slice(&fs::read(
                generated.join("campaign-original-environments/installed-campaign-resources.json")
            ).unwrap()).unwrap();
            resources.as_array().unwrap().iter().map(|item| serde_json::json!({
                "package_dir": item["package"], "owner_cache_path": item["owner"]
            })).collect()
        } else {
            sim_core::game_definition::game_manifest::GameManifest::read(
                &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/mc2/game-manifest.json"),
            ).unwrap().packages.iter().map(|item| serde_json::json!({
                "package_dir": item.package_dir, "owner_cache_path": item.owner_cache_path
            })).collect()
        };
        let cave_packages = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": cave_package_rows,
        })).unwrap();
        let cave_save = fs::read(generated.join("secret-announcement-20261115/fresh-pav-3.mcs")).unwrap();
        let mut cave = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cave), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(
            cave, 1, cave_packages.as_ptr(), cave_packages.len() as u32,
            cave_save.as_ptr(), cave_save.len() as u32,
        ), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        let cave_before = identity(cave);
        assert_eq!(cave_before["display_settings"]["panels_opaque"], true, "Cave legacy-save default");
        let cave_outer = cave_before["generation"].as_str().unwrap().parse().unwrap();
        let cave_nested = cave_before["session"]["generation"].as_str().unwrap().parse().unwrap();
        let cave_tick = cave_before["session"]["tick"].as_str().unwrap().parse().unwrap();
        let mut coverage = vec![0xa5; 64 * 64];
        let mut coverage_len = 77;
        assert_eq!(super::super::campaign_abi::mc_native_campaign_minimap_terrain_coverage_copy(
            cave, cave_nested + 1, cave_tick, coverage.as_mut_ptr(), coverage.len() as u32, &raw mut coverage_len,
        ), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(coverage_len, 77);
        assert!(coverage.iter().all(|value| *value == 0xa5));
        assert_eq!(super::super::campaign_abi::mc_native_campaign_minimap_terrain_coverage_copy(
            cave, cave_nested, cave_tick + 1, coverage.as_mut_ptr(), coverage.len() as u32, &raw mut coverage_len,
        ), MC_STATUS_GENERATION_MISMATCH);
        assert_eq!(coverage_len, 77);
        assert_eq!(super::super::campaign_abi::mc_native_campaign_minimap_terrain_coverage_copy(
            cave, cave_nested, cave_tick, coverage.as_mut_ptr(), coverage.len() as u32 - 1, &raw mut coverage_len,
        ), MC_STATUS_BUFFER_TOO_SMALL);
        assert_eq!(coverage_len, 4096);
        assert!(coverage.iter().all(|value| *value == 0xa5));
        assert_eq!(super::super::campaign_abi::mc_native_campaign_minimap_terrain_coverage_copy(
            cave, cave_nested, cave_tick, std::ptr::null_mut(), 4096, &raw mut coverage_len,
        ), MC_STATUS_NULL_POINTER);
        assert_eq!(super::super::campaign_abi::mc_native_campaign_minimap_terrain_coverage_copy(
            cave, cave_nested, cave_tick, coverage.as_mut_ptr(), coverage.len() as u32, &raw mut coverage_len,
        ), MC_STATUS_OK);
        assert_eq!(coverage_len, 4096);
        assert!(coverage.iter().all(|value| *value <= 1));
        assert!(coverage.contains(&1));
        let before_coverage = coverage.clone();
        assert_eq!(super::super::campaign_abi::mc_native_campaign_minimap_terrain_coverage_copy(
            cave, cave_nested, cave_tick, coverage.as_mut_ptr(), coverage.len() as u32, &raw mut coverage_len,
        ), MC_STATUS_OK);
        assert_eq!(coverage, before_coverage);

        assert_eq!(identity(cave), cave_before);
        assert_eq!(mc_game_runtime_toggle_panel_transparency_v1(cave, cave_outer, cave_nested, cave_tick), MC_STATUS_OK);
        assert_eq!(identity(cave)["display_settings"]["panels_opaque"], false);
        let cave_notice = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(cave, buffer, capacity, length)
        });
        assert_eq!(cave_notice["value"][0]["kind"], "participant.panel_transparency_on");
        assert_eq!(cave_notice["value"][0]["remaining_frames"], 50);
        let cave_saved = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(cave, cave_outer, cave_nested, cave_tick, buffer, capacity, length)
        });
        let mut cave_cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cave_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(
            cave_cold, 1, cave_packages.as_ptr(), cave_packages.len() as u32,
            cave_saved.as_ptr(), cave_saved.len() as u32,
        ), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        let cave_restored = identity(cave_cold);
        assert_eq!(cave_restored["display_settings"]["panels_opaque"], false);
        let cave_restored_nested = cave_restored["session"]["generation"].as_str().unwrap().parse().unwrap();
        let cave_restored_tick = cave_restored["session"]["tick"].as_str().unwrap().parse().unwrap();
        assert_eq!(mc_game_session_reset_v1(cave_cold, cave_restored_nested, cave_restored_tick), MC_STATUS_OK);
        assert_eq!(identity(cave_cold)["display_settings"]["panels_opaque"], true, "Cave retry default");
        assert_eq!(mc_game_runtime_destroy_v1(cave_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(cave), MC_STATUS_OK);
    }

    #[test]
    fn runtime_hand_selection_flash_warm_load_keeps_receiver_after_saved_receipts_verify() {
        fn flash(handle: u64) -> Value {
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            })["value"]["player_hand_selection_flash_ticks"].clone()
        }
        fn save(handle: u64) -> Vec<u8> {
            let id = identity(handle);
            let outer = id["generation"].as_str().unwrap().parse().unwrap();
            let nested = id["session"]["generation"].as_str().unwrap().parse().unwrap();
            let tick = id["session"]["tick"].as_str().unwrap().parse().unwrap();
            read_bytes(|buffer, capacity, length| {
                mc_game_runtime_save_replay_json_v1(handle, outer, nested, tick, buffer, capacity, length)
            })
        }
        fn assign(handle: u64, hand: &str) {
            let id = identity(handle);
            let nested = id["session"]["generation"].as_str().unwrap().parse().unwrap();
            let tick = id["session"]["tick"].as_str().unwrap().parse().unwrap();
            let command = serde_json::to_vec(&serde_json::json!({
                "assign_spell": { "spell_id": "spell.fireball", "tier": 0, "hand": hand }
            })).unwrap();
            assert_eq!(mc_game_session_step_json_v1(handle, nested, tick,
                command.as_ptr(), command.len() as u32), MC_STATUS_OK,
                "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        }
        let paths = [level_one_package(), level_two_package(), level_three_package()];
        let packages = installed_package_set_json(&paths);
        let mut source = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut source), MC_STATUS_OK);
        assert_eq!(bootstrap_package_set(source, 1, &paths), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(source, 2), MC_STATUS_OK);
        assign(source, "left");
        assert_eq!(flash(source), serde_json::json!([8, 0]));
        let saved = save(source);
        assign(source, "right");
        assert_eq!(flash(source), serde_json::json!([7, 8]));
        let source_before = save(source);
        let source_generation = identity(source)["generation"].as_str().unwrap().parse().unwrap();
        let mut retained_cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut retained_cold), MC_STATUS_OK);
        let retained_title = identity(retained_cold);
        let mismatch = installed_package_set_json(&[level_one_package(), level_two_package()]);
        assert_ne!(mc_game_runtime_load_replay_with_retained_packages_json_v1(
            retained_cold, 1, source, source_generation, 0,
            mismatch.as_ptr(), mismatch.len() as u32, saved.as_ptr(), saved.len() as u32), MC_STATUS_OK);
        assert_eq!(identity(retained_cold), retained_title, "a different package set cannot publish a candidate");
        assert_eq!(save(source), source_before, "a refused package set leaves the source unchanged");
        assert_eq!(mc_game_runtime_load_replay_with_retained_packages_json_v1(
            retained_cold, 1, source, source_generation, 0,
            packages.as_ptr(), packages.len() as u32, saved.as_ptr(), saved.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(flash(retained_cold), serde_json::json!([8, 0]),
            "retained packages do not import process globals when the flag is clear");
        let mut retained_warm = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut retained_warm), MC_STATUS_OK);
        let retained_warm_title = identity(retained_warm);
        let mut invalid: Value = serde_json::from_slice(&saved).unwrap();
        invalid["expected_state_hash"] = serde_json::json!("0000000000000000");
        let invalid = serde_json::to_vec(&invalid).unwrap();
        assert_ne!(mc_game_runtime_load_replay_with_retained_packages_json_v1(
            retained_warm, 1, source, source_generation, 1,
            packages.as_ptr(), packages.len() as u32, invalid.as_ptr(), invalid.len() as u32), MC_STATUS_OK);
        assert_eq!(identity(retained_warm), retained_warm_title, "an invalid receipt cannot publish a candidate");
        assert_eq!(save(source), source_before, "a rejected retained load leaves the source unchanged");
        assert_eq!(mc_game_runtime_load_replay_with_retained_packages_json_v1(
            retained_warm, 1, source, source_generation, 1,
            packages.as_ptr(), packages.len() as u32, saved.as_ptr(), saved.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(flash(retained_warm), serde_json::json!([7, 8]),
            "the flag explicitly imports current source process globals");
        assert_eq!(save(source), source_before);
        let retained_saved = save(retained_warm);
        let mut retained_reopen = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut retained_reopen), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_with_retained_packages_json_v1(
            retained_reopen, 1, source, source_generation, 0,
            packages.as_ptr(), packages.len() as u32, retained_saved.as_ptr(), retained_saved.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(flash(retained_reopen), serde_json::json!([7, 8]), "the retained warm boundary replays cold");
        for handle in [retained_reopen, retained_warm, retained_cold] {
            assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        }
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold, 1,
            packages.as_ptr(), packages.len() as u32, saved.as_ptr(), saved.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(flash(cold), serde_json::json!([8, 0]), "cold replay retains the saved source pair");
        let mut warm = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut warm), MC_STATUS_OK);
        let title = identity(warm);
        let mut invalid: Value = serde_json::from_slice(&saved).unwrap();
        invalid["expected_state_hash"] = serde_json::json!("0000000000000000");
        let invalid = serde_json::to_vec(&invalid).unwrap();
        assert_ne!(mc_game_runtime_load_replay_from_runtime_json_v1(warm, 1, source, source_generation,
            packages.as_ptr(), packages.len() as u32, invalid.as_ptr(), invalid.len() as u32), MC_STATUS_OK);
        assert_eq!(identity(warm), title, "invalid receipt cannot publish receiver state");
        assert_eq!(save(source), source_before, "invalid warm restore cannot mutate its source");
        assert_eq!(mc_game_runtime_load_replay_from_runtime_json_v1(warm, 1, source, source_generation,
            packages.as_ptr(), packages.len() as u32, saved.as_ptr(), saved.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(flash(warm), serde_json::json!([7, 8]), "warm restore keeps receiver globals after receipt verification");
        assert_eq!(save(source), source_before);
        let warm_saved = save(warm);
        let mut warm_cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut warm_cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(warm_cold, 1,
            packages.as_ptr(), packages.len() as u32, warm_saved.as_ptr(), warm_saved.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(flash(warm_cold), serde_json::json!([7, 8]), "the real warm-load boundary survives later cold replay");
        for handle in [warm_cold, warm, cold, source] {
            assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        }
    }

    #[test]
    fn runtime_paused_frames_round_trip_real_level_one_across_fresh_handle() {
        let package_paths = [
            level_three_package(),
            level_one_package(),
            level_two_package(),
        ];
        let package_set = installed_package_set_json(&package_paths);

        let mut source = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut source), MC_STATUS_OK);
        assert_eq!(
            mc_game_runtime_bootstrap_package_set_json_v1(
                source,
                1,
                package_set.as_ptr(),
                package_set.len() as u32,
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            mc_game_runtime_open_level_v1(source, 2),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        for (tick, command) in [
            br#"{}"#.as_slice(),
            br#"{"longitudinal":"accelerate","lateral":"positive","pitch_axis":3}"#.as_slice(),
            br#"{"look_yaw":64,"look_pitch":-32}"#.as_slice(),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                mc_game_session_step_json_v1(
                    source,
                    1,
                    tick as u64,
                    command.as_ptr(),
                    command.len() as u32,
                ),
                MC_STATUS_OK
            );
        }
        assert_eq!(mc_game_runtime_pause_v1(source, 3), MC_STATUS_OK);
        let source_identity = identity(source);
        let before_paused_frames = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(source, buffer, capacity, length)
        });
        assert_eq!(source_identity["mode"], "paused");
        assert_eq!(source_identity["session"]["tick"], "3");
        assert_eq!(
            mc_game_runtime_paused_frame_v1(source, 3, 2, 3),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(source), source_identity);
        assert_eq!(
            mc_game_runtime_paused_frame_v1(source, 4, 1, 3),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(source), source_identity);
        assert_eq!(
            mc_game_runtime_paused_frame_v1(source, 4, 2, 3),
            MC_STATUS_OK
        );
        assert_eq!(
            mc_game_runtime_paused_frame_v1(source, 4, 2, 3),
            MC_STATUS_OK
        );
        let source_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(source, buffer, capacity, length)
        });
        assert_eq!(
            source_snapshot["identity"],
            before_paused_frames["identity"]
        );
        assert_ne!(
            source_snapshot["value"]["state_hash"],
            before_paused_frames["value"]["state_hash"]
        );
        assert_eq!(
            source_snapshot["value"]["terrain_hash"],
            before_paused_frames["value"]["terrain_hash"]
        );
        // Participant presentation has a distinct clock. On this ordinary
        // package no notice is active: both admitted visibility values leave
        // every gameplay carrier/hash unchanged, unlike PausedFrame above.
        // Repeated JSON capacity probes are pure observations.
        let notices = read_json(|buffer, capacity, length| {
            mc_game_runtime_participant_notifications_json_v1(source, buffer, capacity, length)
        });
        assert_eq!(notices["value"], serde_json::json!([]));
        assert_eq!(notices["identity"], source_snapshot["identity"]);
        for (outer, nested, tick, visible, expected) in [
            (3, 2, 3, 1, MC_STATUS_GENERATION_MISMATCH),
            (4, 1, 3, 1, MC_STATUS_GENERATION_MISMATCH),
            (4, 2, 2, 1, MC_STATUS_INVALID_ARGUMENT),
            (4, 2, 3, 2, MC_STATUS_INVALID_ARGUMENT),
            (4, 2, 3, 0, MC_STATUS_OK),
            (4, 2, 3, 1, MC_STATUS_OK),
        ] {
            assert_eq!(mc_game_runtime_presentation_frame_v1(source, outer, nested, tick, visible), expected);
            assert_eq!(identity(source), source_identity);
            assert_eq!(read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(source, buffer, capacity, length)
            }), source_snapshot);
        }
        let save = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(source, 4, 2, 3, buffer, capacity, length)
        });
        assert_eq!(identity(source), source_identity);
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(source, buffer, capacity, length)
            }),
            source_snapshot
        );
        let save_json: Value = serde_json::from_slice(&save).unwrap();
        assert_eq!(
            save_json["save_contract"],
            "carpet-flight-mc2-campaign-replay-save/v9"
        );
        assert_eq!(save_json["completed_levels"], serde_json::json!([]));
        let operations = save_json["operations"].as_array().unwrap();
        assert_eq!(operations.len(), 8);
        assert_eq!(operations[3]["operation"], "pause");
        assert_eq!(operations[4]["operation"], "paused_frame");
        assert_eq!(operations[5]["operation"], "paused_frame");
        assert_eq!(operations[6], serde_json::json!({
            "operation": "presentation_frame", "notifications_visible": false
        }));
        assert_eq!(operations[7], serde_json::json!({
            "operation": "presentation_frame", "notifications_visible": true
        }));
        assert_eq!(save_json["paused"], true);

        let mut restored = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut restored), MC_STATUS_OK);
        let restored_title = identity(restored);
        // The native save receipt covers earned campaign progress. Neither
        // a fabricated unlock nor an omitted v6 frontier may publish a
        // candidate session, consume the resolver, or alter the title guard.
        let mut fabricated_progress = save_json.clone();
        fabricated_progress["completed_levels"] =
            serde_json::json!([source_identity["active_runtime_flow"]["bound_level_id"]]);
        let mut missing_progress = save_json.clone();
        missing_progress
            .as_object_mut()
            .unwrap()
            .remove("completed_levels");
        for invalid in [fabricated_progress, missing_progress] {
            let bytes = serde_json::to_vec(&invalid).unwrap();
            assert_eq!(
                mc_game_runtime_load_replay_json_v1(
                    restored,
                    1,
                    package_set.as_ptr(),
                    package_set.len() as u32,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                ),
                MC_STATUS_VALIDATION_FAILED
            );
            assert_eq!(identity(restored), restored_title);
        }
        let mut stale_save_json = save_json.clone();
        stale_save_json["save_contract"] =
            Value::String("carpet-flight-mc2-campaign-replay-save/v4".to_owned());
        let stale_save = serde_json::to_vec(&stale_save_json).unwrap();
        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                restored,
                1,
                package_set.as_ptr(),
                package_set.len() as u32,
                stale_save.as_ptr(),
                stale_save.len() as u32,
            ),
            MC_STATUS_VALIDATION_FAILED
        );
        assert_eq!(identity(restored), restored_title);
        let incomplete = installed_package_set_json(&[level_one_package(), level_two_package()]);
        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                restored,
                1,
                incomplete.as_ptr(),
                incomplete.len() as u32,
                save.as_ptr(),
                save.len() as u32,
            ),
            MC_STATUS_VALIDATION_FAILED
        );
        assert_eq!(identity(restored), restored_title);

        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                restored,
                1,
                package_set.as_ptr(),
                package_set.len() as u32,
                save.as_ptr(),
                save.len() as u32,
            ),
            MC_STATUS_OK
        );
        let restored_identity = identity(restored);
        assert_eq!(restored_identity["mode"], "paused");
        assert_eq!(restored_identity["generation"], "2");
        assert_eq!(
            restored_identity["session"]["session_id"],
            restored.to_string()
        );
        assert_eq!(restored_identity["session"]["generation"], "1");
        assert_eq!(restored_identity["session"]["tick"], "3");
        assert_eq!(
            restored_identity["active_runtime_flow"],
            source_identity["active_runtime_flow"]
        );
        let restored_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(restored, buffer, capacity, length)
        });
        assert_eq!(restored_snapshot["value"], source_snapshot["value"]);
        let restored_save = read_bytes(|buffer, capacity, length| {
            mc_game_runtime_save_replay_json_v1(restored, 2, 1, 3, buffer, capacity, length)
        });
        let restored_save_json: Value = serde_json::from_slice(&restored_save).unwrap();
        assert_eq!(
            restored_save_json["completed_levels"],
            save_json["completed_levels"]
        );
        let neutral = br#"{}"#;
        assert_eq!(
            mc_game_session_step_json_v1(restored, 1, 3, neutral.as_ptr(), neutral.len() as u32,),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(restored), restored_identity);
        assert_eq!(mc_game_runtime_resume_v1(restored, 2), MC_STATUS_OK);
        assert_eq!(identity(restored)["mode"], "playing");
        assert_eq!(identity(restored)["session"]["generation"], "2");
        assert_eq!(
            mc_game_session_step_json_v1(restored, 2, 3, neutral.as_ptr(), neutral.len() as u32,),
            MC_STATUS_OK
        );
        assert_eq!(identity(restored)["session"]["tick"], "4");

        assert_eq!(mc_game_runtime_destroy_v1(source), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(restored), MC_STATUS_OK);

        // This proves two ordered real-L1 paused-frame services cross the
        // native ABI, survive an opaque replay save on a fresh resolver-owned
        // handle, preserve the gameplay tick, and reproduce the authoritative
        // snapshot. It does not claim later-level pause policy or save UI.
    }

    #[test]
    fn runtime_pause_resume_freezes_same_handle_campaign_session() {
        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_three_package(),
                    level_one_package(),
                    level_two_package()
                ],
            ),
            MC_STATUS_OK
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let playing = identity(handle);
        let before = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });

        assert_eq!(
            mc_game_runtime_pause_v1(handle, 2),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), playing);
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            }),
            before
        );

        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        let paused = identity(handle);
        assert_eq!(paused["mode"], "paused");
        assert_eq!(paused["generation"], "4");
        assert_eq!(paused["session"]["session_id"], handle.to_string());
        assert_eq!(paused["session"]["generation"], "2");
        assert_eq!(paused["session"]["tick"], "0");
        assert_eq!(
            paused["active_runtime_flow"],
            playing["active_runtime_flow"]
        );
        assert_eq!(
            paused["session"]["definition_hash"],
            playing["session"]["definition_hash"]
        );
        let paused_snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(paused_snapshot["identity"], paused["session"]);
        assert_eq!(paused_snapshot["value"], before["value"]);

        let command = br#"{"longitudinal":"accelerate"}"#;
        assert_eq!(
            mc_game_session_step_json_v1(handle, 2, 0, command.as_ptr(), command.len() as u32,),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            mc_game_session_reset_v1(handle, 2, 0),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle), paused);
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            }),
            paused_snapshot
        );

        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        let resumed = identity(handle);
        assert_eq!(resumed["mode"], "playing");
        assert_eq!(resumed["generation"], "5");
        assert_eq!(resumed["session"]["generation"], "3");
        assert_eq!(resumed["session"]["tick"], "0");
        assert_eq!(
            resumed["active_runtime_flow"],
            playing["active_runtime_flow"]
        );
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            })["value"],
            before["value"]
        );

        assert_eq!(
            mc_game_session_step_json_v1(handle, 2, 0, command.as_ptr(), command.len() as u32,),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(
            mc_game_session_step_json_v1(handle, 3, 0, command.as_ptr(), command.len() as u32,),
            MC_STATUS_OK
        );
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            })["identity"]["tick"],
            "1"
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);

        // No-Claim: this transport exposes only a quiescent pause boundary.
        // It has no paused_frame export and therefore proves no MC2 pre-gate
        // RNG/objective/presentation/audio work, replay-visible paused time,
        // L2/L3 pause policy, or application pause UI.
    }

    #[test]
    fn runtime_close_returns_real_playing_session_to_title_on_the_same_handle() {
        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_three_package(),
                    level_one_package(),
                    level_two_package()
                ],
            ),
            MC_STATUS_OK
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let playing = identity(handle);
        let snapshot = read_json(|buffer, capacity, length| {
            mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
        });

        assert_eq!(
            mc_game_runtime_close_v1(handle, 3, 1, 1),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle), playing);
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_session_snapshot_json_v1(handle, buffer, capacity, length)
            }),
            snapshot
        );

        assert_eq!(mc_game_runtime_close_v1(handle, 3, 1, 0), MC_STATUS_OK);
        let title = identity(handle);
        assert_eq!(title["runtime_id"], handle.to_string());
        assert_eq!(title["generation"], "4");
        assert_eq!(title["mode"], "title");
        assert!(title.get("pending_definition").is_none());
        assert!(title.get("active_runtime_flow").is_none());
        assert!(title.get("session").is_none());
        let mut length = 0_u32;
        assert_eq!(
            mc_game_session_snapshot_json_v1(handle, std::ptr::null_mut(), 0, &raw mut length,),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            mc_game_runtime_close_v1(handle, 3, 1, 0),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), title);

        assert_eq!(mc_game_runtime_restart_new_game_v1(handle, 4), MC_STATUS_OK);
        let loading = identity(handle);
        assert_eq!(loading["runtime_id"], handle.to_string());
        assert_eq!(loading["generation"], "5");
        assert_eq!(loading["mode"], "loading");
        assert_eq!(
            loading["pending_definition"]["runtime_flow"]["bound_level_id"],
            "level.magic_carpet_2.night_spire"
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 5), MC_STATUS_OK);
        let restarted = identity(handle);
        assert_eq!(restarted["runtime_id"], handle.to_string());
        assert_eq!(restarted["generation"], "6");
        assert_eq!(restarted["mode"], "playing");
        assert_eq!(restarted["session"]["session_id"], handle.to_string());
        assert_eq!(restarted["session"]["generation"], "2");
        assert_eq!(restarted["session"]["tick"], "0");
        assert_eq!(
            mc_game_session_step_json_v1(handle, 1, 0, b"{}".as_ptr(), 2),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);

        // No-Claim: close/restart proves a guarded same-handle return to Rust
        // Title and resolver-derived reopening of its immutable entry. It does
        // not choose another package, accept completion, present a menu, or
        // persist the closed state.
    }

    #[test]
    fn runtime_completion_transition_guards_reject_atomically_before_completion() {
        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_three_package(),
                    level_one_package(),
                    level_two_package()
                ],
            ),
            MC_STATUS_OK
        );
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let before = identity(handle);
        let runtime_generation = before["generation"].as_str().unwrap().parse().unwrap();
        let session_generation = before["session"]["generation"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let tick = before["session"]["tick"].as_str().unwrap().parse().unwrap();

        assert_eq!(
            mc_game_runtime_finish_mission_if_ready_v1(
                handle,
                runtime_generation,
                session_generation,
                tick
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            identity(handle),
            before,
            "an unfinished boundary neither advances gameplay nor changes mode"
        );
        assert_ne!(
            mc_game_runtime_finish_mission_if_ready_v1(
                handle,
                runtime_generation,
                session_generation,
                tick + 1
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            identity(handle),
            before,
            "a stale finish boundary is atomic"
        );

        assert_eq!(
            mc_game_runtime_completion_transition_receipt_json_v1(
                handle,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            ),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            mc_game_runtime_accept_transition_v1(
                handle,
                runtime_generation,
                session_generation,
                tick,
            ),
            MC_STATUS_INVALID_ARGUMENT,
            "an in-progress authoritative session cannot be completed by the client"
        );
        assert_eq!(identity(handle), before);

        assert_eq!(
            mc_game_runtime_accept_transition_v1(
                handle,
                runtime_generation - 1,
                session_generation,
                tick,
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), before);
        assert_eq!(
            mc_game_runtime_accept_transition_v1(
                handle,
                runtime_generation,
                session_generation + 1,
                tick,
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), before);
        assert_eq!(
            mc_game_runtime_accept_transition_v1(
                handle,
                runtime_generation,
                session_generation,
                tick + 1,
            ),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle), before);
        assert_eq!(
            mc_game_runtime_completion_transition_receipt_json_v1(
                handle,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            ),
            MC_STATUS_INVALID_ARGUMENT,
            "rejected transitions must not manufacture a receipt"
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn runtime_completion_receipt_json_preserves_ordered_semantic_cues() {
        use sim_core::{
            game_definition::{
                RuntimeFlowDestination, RuntimeFlowNodeId, SemanticLevelId,
                SemanticPresentationCueId,
            },
            game_runtime::{RuntimePresentationCue, RuntimePresentationPhase},
        };

        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let title = with_runtime(handle, |runtime| Ok(runtime.runtime.identity())).unwrap();
        let completed_level = SemanticLevelId::parse("level.magic_carpet_2.revealed_way").unwrap();
        let destination = RuntimeFlowDestination::Title {
            node_id: RuntimeFlowNodeId::parse("flow.magic_carpet_2.return_to_title").unwrap(),
        };
        let completion_cue = RuntimePresentationCue {
            cue_id: SemanticPresentationCueId::parse(
                "presentation.magic_carpet_2.revealed_way.completion",
            )
            .unwrap(),
            phase: RuntimePresentationPhase::LevelCompletion,
            level_id: Some(completed_level.clone()),
            completion_destination: Some(destination.clone()),
        };
        let receipt = CompletionTransitionReceipt {
            receipt_contract: COMPLETION_TRANSITION_RECEIPT,
            before: title.clone(),
            after: title.clone(),
            source_session: sim_session::SessionIdentity {
                engine_contract: sim_session::GAME_SESSION_CONTRACT,
                package_graph_hash: "sha256:package".to_owned(),
                definition_hash: "sha256:definition".to_owned(),
                definition_revision: 1,
                session_id: handle,
                generation: 1,
                tick: 9,
            },
            completed_level_id: completed_level,
            completion_destination: destination,
            completion: sim_session::GameCompletion {
                state_hash: 0x1234,
                statistics: None,
            },
            disposition: sim_core::game_runtime::CompletionDisposition::Results,
            presentation_sequence: vec![completion_cue, title.presentation.clone()],
            receipt_sha256: "0".repeat(64),
        };
        with_runtime_mut(handle, |runtime| {
            runtime.completion_transition_receipt =
                Some(BoundaryTransitionReceipt::OrdinaryCompletion {
                    ordinary_completion: receipt,
                });
            Ok(())
        })
        .unwrap();

        let encoded = read_json(|buffer, capacity, length| {
            mc_game_runtime_completion_transition_receipt_json_v1(handle, buffer, capacity, length)
        });
        assert_eq!(
            encoded["receipt_contract"],
            "carpet-flight-completion-transition-receipt/v3"
        );
        assert_eq!(encoded["disposition"], "results");
        assert_eq!(
            encoded["presentation_sequence"],
            serde_json::json!([
                {
                    "cue_id": "presentation.magic_carpet_2.revealed_way.completion",
                    "phase": "level_completion",
                    "level_id": "level.magic_carpet_2.revealed_way",
                    "completion_destination": {
                        "kind": "title",
                        "node_id": "flow.magic_carpet_2.return_to_title"
                    }
                },
                {
                    "cue_id": "presentation.campaign.title",
                    "phase": "title"
                }
            ])
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn failed_runtime_transitions_preserve_identity_and_installed_resolver() {
        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        let title = identity(handle);
        assert_eq!(
            bootstrap_package_set(handle, 1, &[level_two_package(), level_one_package()],),
            MC_STATUS_VALIDATION_FAILED
        );
        assert_eq!(identity(handle), title);

        assert_eq!(
            mc_game_runtime_open_level_v1(handle, 2),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), title);

        let missing = level_one_package().join("missing-package-for-runtime-test");
        assert_eq!(
            bootstrap_package_set(handle, 2, &[missing]),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), title);

        assert_eq!(
            bootstrap_package_set(
                handle,
                1,
                &[
                    level_two_package(),
                    level_three_package(),
                    level_one_package()
                ],
            ),
            MC_STATUS_OK
        );
        let loading = identity(handle);

        assert_eq!(
            bootstrap_package_set(
                handle,
                2,
                &[
                    level_two_package(),
                    level_three_package(),
                    level_one_package()
                ],
            ),
            MC_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(identity(handle), loading);

        assert_eq!(
            mc_game_runtime_open_level_v1(handle, 1),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(handle), loading);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        assert_eq!(identity(handle)["mode"], "playing");
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);

        let mut failed_open_handle = 0_u64;
        assert_eq!(
            mc_game_runtime_create_v1(&raw mut failed_open_handle),
            MC_STATUS_OK
        );
        let failed_open_root = copy_package_for_runtime_failure(&level_one_package());
        assert_eq!(
            bootstrap_package_set(
                failed_open_handle,
                1,
                &[
                    level_two_package(),
                    level_three_package(),
                    failed_open_root.clone(),
                ],
            ),
            MC_STATUS_OK
        );
        let failed_open_loading = identity(failed_open_handle);
        assert_eq!(failed_open_loading["mode"], "loading");
        let binding = read_json(|buffer, capacity, length| {
            mc_game_runtime_loading_presentation_json_v1(
                failed_open_handle,
                2,
                buffer,
                capacity,
                length,
            )
        });
        fs::remove_file(failed_open_root.join("runtime.bin")).unwrap();
        assert_eq!(
            mc_game_runtime_open_level_v1(failed_open_handle, 2),
            MC_STATUS_VALIDATION_FAILED
        );
        assert_eq!(identity(failed_open_handle), failed_open_loading);
        assert_eq!(
            read_json(|buffer, capacity, length| {
                mc_game_runtime_loading_presentation_json_v1(
                    failed_open_handle,
                    2,
                    buffer,
                    capacity,
                    length,
                )
            }),
            binding,
            "failed open retains the exact installed loading metadata for retry"
        );
        assert_eq!(
            mc_game_runtime_open_level_v1(failed_open_handle, 1),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(failed_open_handle), failed_open_loading);
        assert_eq!(
            mc_game_runtime_open_level_v1(failed_open_handle, 2),
            MC_STATUS_VALIDATION_FAILED
        );
        assert_eq!(identity(failed_open_handle), failed_open_loading);
        assert_eq!(
            mc_game_runtime_cancel_loading_v1(failed_open_handle, 2),
            MC_STATUS_OK
        );
        assert_eq!(identity(failed_open_handle)["mode"], "title");
        assert_eq!(mc_game_runtime_destroy_v1(failed_open_handle), MC_STATUS_OK);
        fs::remove_dir_all(failed_open_root).unwrap();
    }

    fn installed_mc2_manifest() -> sim_core::game_definition::game_manifest::ResolvedManifest {
        sim_core::game_definition::game_manifest::GameManifest::read(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/mc2/game-manifest.json"),
        ).unwrap()
    }

    fn install_selected_world_font(handle: u64) {
        let language = installed_mc2_manifest().frontend.menu_cache_dir.unwrap().join("language");
        let request = serde_json::to_vec(&serde_json::json!({
            "operation": "install_languages", "cache_dir": language,
        })).unwrap();
        let generation = identity(handle)["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(mc_game_runtime_preferences_command_json_v1(
            handle, generation, request.as_ptr(), request.len() as u32,
        ), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
    }

    /// Enter Revealed Way through the installed map and take a current-format
    /// save. The reusable handle tests reopen these bytes in a fresh runtime.
    fn opened_level_three_replay() -> (Vec<u8>, Vec<u8>) {
        let manifest = installed_mc2_manifest();
        let package_set = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": &manifest.packages[..3],
        })).unwrap();
        let mut source = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut source), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(
            source, 1, package_set.as_ptr(), package_set.len() as u32,
        ), MC_STATUS_OK);
        let generation = || identity(source)["generation"].as_str().unwrap().parse::<u64>().unwrap();
        assert_eq!(mc_game_runtime_show_new_game_map_v1(source, generation()), MC_STATUS_OK);
        for command in [
            serde_json::json!({"action":"unlock_all_missions"}),
            serde_json::json!({"action":"select_mission","level_id":"level.magic_carpet_2.revealed_way"}),
            serde_json::json!({"action":"start_mission"}),
        ] {
            let bytes = serde_json::to_vec(&command).unwrap();
            assert_eq!(mc_game_runtime_campaign_menu_command_json_v1(source, generation(), bytes.as_ptr(), bytes.len() as u32), MC_STATUS_OK);
        }
        assert_eq!(mc_game_runtime_open_level_v1(source, generation()), MC_STATUS_OK);
        let playing = identity(source);
        assert_eq!(playing["active_runtime_flow"]["bound_level_id"], "level.magic_carpet_2.revealed_way");
        let nested = playing["session"]["generation"].as_str().unwrap().parse().unwrap();
        let replay = read_bytes(|buffer, capacity, length|
            mc_game_runtime_save_replay_json_v1(source, generation(), nested, 0, buffer, capacity, length));
        assert_eq!(mc_game_runtime_destroy_v1(source), MC_STATUS_OK);
        (package_set, replay)
    }

    #[test]
    fn opened_level_three_runtime_projects_persistent_day_frame_on_same_handle() {
        let (package_set, replay) = opened_level_three_replay();
        let mut handle = 0_u64;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        install_selected_world_font(handle);
        let retired = fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/opened-l3-runtime-replay-f1fd3b5-20261005.json")).unwrap();
        assert_eq!(mc_game_runtime_load_replay_json_v1(
            handle, 1, package_set.as_ptr(), package_set.len() as u32,
            retired.as_ptr(), retired.len() as u32,
        ), MC_STATUS_VALIDATION_FAILED);
        assert_eq!(identity(handle)["mode"], "title");
        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                handle,
                1,
                package_set.as_ptr(),
                package_set.len() as u32,
                replay.as_ptr(),
                replay.len() as u32,
            ),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        let opened = identity(handle);
        assert_eq!(opened["runtime_id"], handle.to_string());
        assert_eq!(opened["session"]["session_id"], handle.to_string());
        assert_eq!(
            opened["active_runtime_flow"]["bound_level_id"],
            "level.magic_carpet_2.revealed_way"
        );
        let generation = opened["session"]["generation"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let tick = opened["session"]["tick"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();

        let query = McPresentationFrameQueryV2 {
            abi_version: MC_NATIVE_ABI_VERSION,
            struct_size: struct_size::<McPresentationFrameQueryV2>(),
            generation,
            tick,
            presentation_revision: tick,
            viewport_width: 320,
            viewport_height: 200,
            screen_stride: 320,
            vga_resolution: 1,
            ..McPresentationFrameQueryV2::default()
        };
        let mut generic_indices = vec![0_u8; LEVEL1_VIEW_PIXELS];
        let mut generic = McPresentationFrameInfoV2::default();
        assert_eq!(
            mc_native_campaign_presentation_frame_copy(
                handle,
                &raw const query,
                generic_indices.as_mut_ptr(),
                generic_indices.len() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut generic,
                struct_size::<McPresentationFrameInfoV2>(),
            ),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        assert_eq!((generic.generation, generic.tick), (generation, tick));

        let mut day = McCampaignDayIndexedFrameInfoV2::default();
        assert_eq!(
            mc_native_campaign_day_indexed_frame_render(
                handle,
                generation,
                tick,
                &raw mut day,
                struct_size::<McCampaignDayIndexedFrameInfoV2>(),
            ),
            MC_STATUS_OK
        );
        assert_eq!(day.index_hash, generic.index_hash);
        let mut day_indices = vec![0_u8; LEVEL1_VIEW_PIXELS];
        let mut palette = vec![0_u8; 256 * 3];
        let mut index_written = 0_u32;
        let mut palette_written = 0_u32;
        assert_eq!(
            mc_native_campaign_day_indexed_frame_copy(
                handle,
                generation,
                tick,
                day_indices.as_mut_ptr(),
                day_indices.len() as u32,
                palette.as_mut_ptr(),
                palette.len() as u32,
                &raw mut index_written,
                &raw mut palette_written,
            ),
            MC_STATUS_OK
        );
        assert_eq!(generic_indices, day_indices);
        assert_eq!((index_written, palette_written), (64_000, 768));
        // An unchanged source may be borrowed by all frame/HUD consumers.
        // A full refresh must yield precisely the same frame and palette.
        with_runtime_mut(handle, |_| Ok(())).unwrap();
        assert_eq!(
            mc_native_campaign_presentation_frame_copy(
                handle,
                &raw const query,
                day_indices.as_mut_ptr(),
                day_indices.len() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut generic,
                struct_size::<McPresentationFrameInfoV2>(),
            ),
            MC_STATUS_OK
        );
        assert_eq!(generic_indices, day_indices);
        assert_eq!(generic.index_hash, day.index_hash);
        assert_eq!(
            mc_native_campaign_day_indexed_frame_render(
                handle,
                generation.wrapping_add(1),
                tick,
                &raw mut day,
                struct_size::<McCampaignDayIndexedFrameInfoV2>(),
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn tmap_draw_receipt_advances_real_goat_pixels_and_survives_cold_replay() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let packages = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [
                {"package_dir": generated.join("mc-bhq8-level1-collision-v5-night"), "owner_cache_path": generated.join("mc-oi62-environment-level1-v2")},
                {"package_dir": generated.join("mc-level2-vault-successor-closure-20261025"), "owner_cache_path": generated.join("mc-oi68-level2-fullbank-v2-20261029")},
                {"package_dir": generated.join("level3-day-block32-campaign-recipe-v2"), "owner_cache_path": generated.join("mc-oi68-level3-fullbank-v2-20261029")}
            ]
        })).unwrap();
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle, 1, packages.as_ptr(), packages.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);
        let goats = with_runtime(handle, |record| {
            let rows = record.session()?.backend().campaign_presentation_source().simulation()
                .campaign_entity_presentations(0).unwrap();
            Ok(rows.iter().filter(|row| row.selected_tmap == 152 && row.draw_order != u32::MAX).count())
        }).unwrap();
        assert!(goats >= 2, "the real NightSpire package presents two shared-selector actors");
        let pixels = |owner, runtime, session, tick| {
            read_bytes(|buffer, capacity, length| mc_game_runtime_tmap_pixels_copy_v1(
                owner, runtime, session, tick, buffer, capacity, length))
        };
        let image = |bytes: &[u8], wanted: u16| {
            let count = u16::from_le_bytes(bytes[0..2].try_into().unwrap());
            let mut offset = 2;
            for _ in 0..count {
                let selector = u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap());
                let length = u32::from_le_bytes(bytes[offset + 2..offset + 6].try_into().unwrap()) as usize;
                offset += 6;
                if selector == wanted { return Some(bytes[offset..offset + length].to_vec()); }
                offset += length;
            }
            None
        };
        let selector = [152_u16];
        assert_eq!(mc_game_runtime_tmap_draw_v1(handle, 3, 1, 0, 0, selector.as_ptr(), 1), MC_STATUS_OK);
        let initial = image(&pixels(handle, 3, 1, 0), 152).unwrap();
        assert_eq!(mc_game_runtime_tmap_draw_v1(handle, 3, 1, 0, 0, selector.as_ptr(), 1), MC_STATUS_OK);
        assert_eq!(image(&pixels(handle, 3, 1, 0), 152).unwrap(), initial, "repeated same-turn receipt does not advance");
        assert_eq!(mc_game_session_step_json_v1(handle, 1, 0, b"{}".as_ptr(), 2), MC_STATUS_OK);
        let advanced = image(&pixels(handle, 3, 1, 1), 152).unwrap();
        assert_ne!(advanced, initial, "a demanded source image advances on the next turn");
        assert_eq!(mc_game_runtime_tmap_draw_v1(handle, 3, 1, 0, 0, selector.as_ptr(), 1), MC_STATUS_INVALID_ARGUMENT);
        assert_eq!(mc_game_session_step_json_v1(handle, 1, 1, b"{}".as_ptr(), 2), MC_STATUS_OK);
        assert_eq!(image(&pixels(handle, 3, 1, 2), 152).unwrap(), advanced, "no draw means no clock advance");
        let save = with_runtime(handle, |record| record.save_replay(handle, 3, 1, 2)).unwrap();
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_load_replay_json_v1(cold, 1, packages.as_ptr(), packages.len() as u32, save.as_ptr(), save.len() as u32), MC_STATUS_OK,
            "{}", LAST_ERROR.with(|value| value.borrow().clone()));
        assert_eq!(image(&pixels(cold, 2, 1, 2), 152).unwrap(), advanced, "cold replay reconstructs source pixels");
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        let paused = identity(handle);
        let generation = paused["session"]["generation"].as_str().unwrap().parse().unwrap();
        let frozen = pixels(handle, 4, generation, 2);
        assert_eq!(mc_game_runtime_tmap_draw_v1(handle, 4, generation, 2, 0, selector.as_ptr(), 1), MC_STATUS_OK);
        assert_eq!(pixels(handle, 4, generation, 2), frozen, "paused reads do not advance");
        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        let resumed = identity(handle);
        let session_generation = resumed["session"]["generation"].as_str().unwrap().parse().unwrap();
        assert_eq!(mc_game_session_step_json_v1(handle, session_generation, 2, b"{}".as_ptr(), 2), MC_STATUS_OK);
        assert_ne!(image(&pixels(handle, 5, session_generation, 3), 152).unwrap(), advanced,
            "a paused draw advances only after resume and a gameplay turn");
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn paused_runtime_presentation_reads_and_fresh_frame_preserve_visibility_history() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let packages = serde_json::to_vec(&serde_json::json!({
            "request_contract": INSTALLED_PACKAGE_SET_CONTRACT,
            "packages": [
                {"package_dir": generated.join("mc-bhq8-level1-collision-v5-night"), "owner_cache_path": generated.join("mc-oi68-level1-fullbank-v2-20261029")},
                {"package_dir": generated.join("mc-level2-vault-successor-closure-20261025"), "owner_cache_path": generated.join("mc-oi68-level2-fullbank-v2-20261029")},
                {"package_dir": generated.join("level3-day-block32-campaign-recipe-v2"), "owner_cache_path": generated.join("mc-oi68-level3-fullbank-v2-20261029")}
            ]
        })).unwrap();
        let mut handle = 0;
        assert_eq!(mc_game_runtime_create_v1(&raw mut handle), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle, 1, packages.as_ptr(), packages.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(handle, 2), MC_STATUS_OK);

        // This raw cache owner intentionally excludes locale/glyph setup.
        // Use the actual Names action before composing its first world frame;
        // ordinary clients bind selected FONT1 before composing visible names.
        let opened = identity(handle);
        assert_eq!(mc_game_runtime_toggle_player_names_v1(handle, 3,
            opened["session"]["generation"].as_str().unwrap().parse().unwrap(),
            opened["session"]["tick"].as_str().unwrap().parse().unwrap()), MC_STATUS_OK);
        let make_query = || {
            let state = identity(handle);
            let generation = state["session"]["generation"].as_str().unwrap().parse().unwrap();
            let tick = state["session"]["tick"].as_str().unwrap().parse().unwrap();
            McPresentationFrameQueryV2 {
                abi_version: MC_NATIVE_ABI_VERSION,
                struct_size: struct_size::<McPresentationFrameQueryV2>(),
                generation, tick, presentation_revision: tick,
                viewport_width: 320, viewport_height: 200, screen_stride: 320, vga_resolution: 1,
                ..McPresentationFrameQueryV2::default()
            }
        };
        let history = || {
            let save = with_runtime(handle, |record| {
                let runtime = record.runtime.identity();
                let session = record.session()?.identity();
                record.save_replay(handle, runtime.generation, session.generation, session.tick)
            }).unwrap();
            let save: Value = serde_json::from_slice(&save).unwrap();
            save.get("primary_visibility_changes").cloned().unwrap_or_else(|| serde_json::json!([]))
        };
        let render = |query: &McPresentationFrameQueryV2| {
            let mut pixels = vec![0_u8; LEVEL1_VIEW_PIXELS];
            let mut info = McPresentationFrameInfoV2::default();
            assert_eq!(mc_native_campaign_presentation_frame_copy(
                handle, query, pixels.as_mut_ptr(), pixels.len() as u32,
                std::ptr::null_mut(), 0, &raw mut info, struct_size::<McPresentationFrameInfoV2>(),
            ), MC_STATUS_OK, "{}", LAST_ERROR.with(|value| value.borrow().clone()));
            info
        };
        render(&make_query());
        assert_eq!(mc_game_runtime_pause_v1(handle, 3), MC_STATUS_OK);
        let paused = identity(handle);
        assert_eq!(paused["mode"], "paused");
        let query = make_query();
        render(&query); // New generation: a real paused frame, not a copied old frame.
        let before_reads = history();
        render(&query);
        let mut world = McCampaignWorldInfoV2::default();
        assert_eq!(mc_native_campaign_world_info(handle, &raw mut world, struct_size::<McCampaignWorldInfoV2>()), MC_STATUS_OK);
        let mut music = McCampaignDayMusicSnapshotV2::default();
        assert_eq!(mc_native_campaign_day_music_state(handle, query.generation, query.tick,
            &raw mut music, struct_size::<McCampaignDayMusicSnapshotV2>()), MC_STATUS_OK);
        assert_eq!((music.loaded, music.playing), (1, 0));
        assert_eq!(history(), before_reads, "cached frame and music/world reads add no visibility receipt");

        // A real graphics preference change invalidates the cached view while paused.
        let profile = std::env::temp_dir().join(format!("mc-paused-frame-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install = serde_json::to_vec(&serde_json::json!({"operation": "install", "profile_dir": profile})).unwrap();
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle, 4, install.as_ptr(), install.len() as u32), MC_STATUS_OK);
        let apply = serde_json::to_vec(&serde_json::json!({"operation":"source_graphics","action":"reflections",
            "session_guard":{"session_id":handle.to_string(),"generation":query.generation.to_string(),"expected_tick":query.tick.to_string()}})).unwrap();
        assert_eq!(mc_game_runtime_preferences_command_json_v1(handle, 4, apply.as_ptr(), apply.len() as u32), MC_STATUS_OK);
        let previous_revision = with_runtime(handle, |record| {
            let super::super::campaign_abi::CampaignSessionKind::Campaign { day_frame_state, .. } = &record.campaign_presentation.as_ref().unwrap().kind else { unreachable!() };
            Ok(day_frame_state.current_frame().unwrap().scene_revision)
        }).unwrap();
        render(&query);
        let new_revision = with_runtime(handle, |record| {
            let super::super::campaign_abi::CampaignSessionKind::Campaign { day_frame_state, .. } = &record.campaign_presentation.as_ref().unwrap().kind else { unreachable!() };
            Ok(day_frame_state.current_frame().unwrap().scene_revision)
        }).unwrap();
        assert!(new_revision > previous_revision, "the changed view really rendered while paused");
        let after_fresh = history();
        render(&query);
        assert_eq!(history(), after_fresh, "copying the fresh paused frame adds no visibility receipt");
        assert_eq!(mc_game_runtime_resume_v1(handle, 4), MC_STATUS_OK);
        assert_eq!(identity(handle)["mode"], "playing");
        assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
    }

    #[test]
    fn retained_campaign_and_game_runtime_handles_are_disjoint_and_dispatch_to_their_owners() {
        // Open the shared runtime first and the retained campaign second. Before
        // typed allocation, both independent registries issued handle 1 here,
        // and campaign presentation lookup silently preferred the retained
        // Level 2 authority over this Level 3 runtime.
        let (package_set, replay) = opened_level_three_replay();
        let mut runtime_handle = 0_u64;
        assert_eq!(
            mc_game_runtime_create_v1(&raw mut runtime_handle),
            MC_STATUS_OK
        );
        install_selected_world_font(runtime_handle);
        assert_eq!(runtime_handle & 1, 1);
        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                runtime_handle,
                1,
                package_set.as_ptr(),
                package_set.len() as u32,
                replay.as_ptr(),
                replay.len() as u32,
            ),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        let opened_runtime = identity(runtime_handle);
        assert_eq!(opened_runtime["mode"], "playing");
        assert_eq!(
            opened_runtime["active_runtime_flow"]["bound_level_id"],
            "level.magic_carpet_2.revealed_way"
        );

        // The retained ABI opens the Day gameplay component for the installed
        // vault package. Its package digest is independent of the Level 3 save.
        let installed = installed_mc2_manifest();
        let package = &installed.packages[1].package_dir;
        let cache = installed.packages[1].owner_cache_path.as_ref().unwrap();
        let selection = McCampaignSelectionV2 {
            abi_version: MC_NATIVE_ABI_VERSION,
            struct_size: struct_size::<McCampaignSelectionV2>(),
            external_level: 2,
            internal_level: 1,
            map_type: 0,
            ..McCampaignSelectionV2::default()
        };
        let mut campaign_handle = 0_u64;
        assert_eq!(
            mc_native_campaign_session_open_with_asset_cache(
                package.as_ptr(),
                package.len() as u32,
                std::ptr::null(),
                0,
                cache.as_ptr(),
                cache.len() as u32,
                &raw const selection,
                &raw mut campaign_handle,
            ),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        assert_eq!(campaign_handle & 1, 0);
        assert_ne!(campaign_handle, runtime_handle);

        let mut campaign_world = McCampaignWorldInfoV2::default();
        assert_eq!(
            mc_native_campaign_world_info(
                campaign_handle,
                &raw mut campaign_world,
                struct_size::<McCampaignWorldInfoV2>(),
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            (
                campaign_world.external_level,
                campaign_world.internal_level,
                campaign_world.map_type,
            ),
            (2, 1, 0)
        );

        // The generic campaign read endpoint must fall through to the runtime
        // adapter, not resolve the simultaneous retained campaign.
        let mut runtime_world = McCampaignWorldInfoV2::default();
        assert_eq!(
            mc_native_campaign_world_info(
                runtime_handle,
                &raw mut runtime_world,
                struct_size::<McCampaignWorldInfoV2>(),
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            (
                runtime_world.external_level,
                runtime_world.internal_level,
                runtime_world.map_type,
            ),
            (3, 2, 0)
        );

        let session_generation = opened_runtime["session"]["generation"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let session_tick = opened_runtime["session"]["tick"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let runtime_query = McPresentationFrameQueryV2 {
            abi_version: MC_NATIVE_ABI_VERSION,
            struct_size: struct_size::<McPresentationFrameQueryV2>(),
            generation: session_generation,
            tick: session_tick,
            presentation_revision: session_tick,
            viewport_width: 320,
            viewport_height: 200,
            screen_stride: 320,
            vga_resolution: 1,
            ..McPresentationFrameQueryV2::default()
        };
        let mut runtime_indices = vec![0_u8; LEVEL1_VIEW_PIXELS];
        let mut runtime_frame = McPresentationFrameInfoV2::default();
        assert_eq!(
            mc_native_campaign_presentation_frame_copy(
                runtime_handle,
                &raw const runtime_query,
                runtime_indices.as_mut_ptr(),
                runtime_indices.len() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut runtime_frame,
                struct_size::<McPresentationFrameInfoV2>(),
            ),
            MC_STATUS_OK,
            "{}",
            LAST_ERROR.with(|value| value.borrow().clone())
        );
        assert_eq!(
            (runtime_frame.generation, runtime_frame.tick),
            (session_generation, session_tick)
        );

        let campaign_query = McPresentationFrameQueryV2 {
            generation: 0,
            tick: 0,
            presentation_revision: 0,
            ..runtime_query
        };
        let mut campaign_indices = vec![0_u8; LEVEL1_VIEW_PIXELS];
        let mut campaign_frame = McPresentationFrameInfoV2::default();
        assert_eq!(
            mc_native_campaign_presentation_frame_copy(
                campaign_handle,
                &raw const campaign_query,
                campaign_indices.as_mut_ptr(),
                campaign_indices.len() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut campaign_frame,
                struct_size::<McPresentationFrameInfoV2>(),
            ),
            MC_STATUS_OK
        );
        assert_ne!(runtime_frame.index_hash, campaign_frame.index_hash);

        // Independent write endpoints retain their typed owners.
        let runtime_generation = opened_runtime["generation"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        assert_eq!(
            mc_game_runtime_pause_v1(runtime_handle, runtime_generation),
            MC_STATUS_OK
        );
        assert_eq!(identity(runtime_handle)["mode"], "paused");
        assert_eq!(
            mc_native_campaign_session_reset(campaign_handle),
            MC_STATUS_OK
        );
        assert_eq!(
            mc_native_campaign_presentation_frame_copy(
                campaign_handle,
                &raw const campaign_query,
                campaign_indices.as_mut_ptr(),
                campaign_indices.len() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut campaign_frame,
                struct_size::<McPresentationFrameInfoV2>(),
            ),
            MC_STATUS_GENERATION_MISMATCH
        );
        assert_eq!(identity(runtime_handle)["mode"], "paused");

        assert_eq!(
            mc_native_campaign_session_destroy(campaign_handle),
            MC_STATUS_OK
        );
        assert_eq!(
            mc_native_campaign_world_info(
                campaign_handle,
                &raw mut campaign_world,
                struct_size::<McCampaignWorldInfoV2>(),
            ),
            MC_STATUS_UNKNOWN_HANDLE
        );
        assert_eq!(identity(runtime_handle)["mode"], "paused");

        assert_eq!(mc_game_runtime_destroy_v1(runtime_handle), MC_STATUS_OK);
        let mut length = 0_u32;
        assert_eq!(
            mc_game_runtime_identity_json_v1(
                runtime_handle,
                std::ptr::null_mut(),
                0,
                &raw mut length,
            ),
            MC_STATUS_UNKNOWN_HANDLE
        );
        assert_eq!(
            mc_native_campaign_presentation_frame_copy(
                runtime_handle,
                &raw const runtime_query,
                runtime_indices.as_mut_ptr(),
                runtime_indices.len() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut runtime_frame,
                struct_size::<McPresentationFrameInfoV2>(),
            ),
            MC_STATUS_UNKNOWN_HANDLE
        );
    }
}
