//! Private MC2 campaign adapter behind the neutral game-session seam.
//!
//! This module makes descriptor-backed campaign execution a
//! [`GameSessionBackend`] so campaign play crosses the same neutral
//! [`crate::game_session::GameSession`] lifecycle as every other package. The
//! qualified [`CampaignSession`] remains the one live Rust authority; its
//! source-shaped carriers, slots, selectors, and schedule stay private to
//! this adapter. No public identifier names an external or internal level
//! number, and no source slot or class/model/action value crosses the
//! neutral contract.

#[cfg(test)]
#[path = "../global_context_tests.rs"]
mod global_context_tests;
mod map_save;
mod package_resolver;
mod replay;
mod replay_checkpoint;
mod world_save;
pub use world_save::{MC2_WORLD_SAVE_CONTRACT, MAX_MC2_WORLD_SAVE_BYTES};
mod projection;
mod replay_schema;
mod session;
mod spell_carry;
mod actor_pages;
mod economy_observation;
mod marked_spells;
mod player_notifications;
mod runtime_catalog;
pub(crate) mod source_scoreboard;
mod spells;
#[path = "../backend_voxels.rs"]
mod voxels;
use crate::native_world::GlobalSpecialState;
use spells::{mc2_spell_family, mc2_spell_kind_for_family, semantic_spell_kind};

use std::{
    collections::BTreeMap,
    error::Error,
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sim_definition::adapter::{
    artifact_node, definition_error, game_package_with_payloads, owner_provenance,
    with_level_and_runtime_flow,
};
use sim_definition::runtime_flow::{
    RuntimeFlowDefinition, RuntimeFlowDestination, SemanticLevelId, SemanticPresentationCueId,
};

use crate::{
    FlightEvent, PlayerCommand, SOURCE_SPELL_INDEX_MAP,
    campaign::{
        CampaignOpenError, CampaignSession,
        dispatch::CAMPAIGN_BEHAVIOR_REGISTRY,
        journal::{CampaignEffect, EconomyEffect, EffectCursor, EffectPageError, EffectRecord},
        spec::{CampaignDefinition as CampaignDescriptor, CampaignSelection},
    },
    game_definition::{
        AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID, AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID,
        ArtifactKind, DefinitionError, DefinitionErrorCode, DefinitionFireballBinding,
        DefinitionFlightBinding, DefinitionGoatPolicyBinding, DefinitionSpeedBinding,
        ENEMY_DEFAULT_POLICY_ID, EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID,
        EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID, FIREBALL_MANA_COST_CAPABILITY_ID,
        GameDefinition, HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID,
        HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID, RequiredCapability,
        SPEED_MULTIPLIERS_CAPABILITY_ID, SemanticCatalog, SemanticId,
        creature_max_life_capability_id, default_catalog, engine_capabilities,
    },
    game_session::{
        ActorObservation, CampaignSnapshot, EconomyEventPayload, EconomyObservation, EventPage,
        GameAdapter, GameAssetReference, GameAudioCommand, GameCommand, GameCompletion,
        GameCompletionStatus, GameEvent, GameSessionBackend, LateralControl,
        LongitudinalControl, ObjectiveObservation, ObjectiveProgress, PlayerMotion, PlayerPose,
        PlayerVitals, PresentationEntity, PresentationPose, RuntimeActorId,
        RuntimeParticipantId, SessionGuard, TerrainSample, TerrainWindowRequest,
    },
    level_definition::SpellKind,
    native_world::{SpellEvent, Mc2DispatchEvent},
    spells::fireball::FIREBALL_LOGICAL_HEIGHT,
};

/// Existing controlled source forecasts explicitly use the ordinary one-pass
/// schedule. Production takes the current accepted source speed from its owner.
#[cfg(test)]
const CAMPAIGN_SPEED_INDEX: u8 = 0;

/// Typed failure surface for the campaign adapter and backend.
#[derive(Debug)]
pub enum CampaignBackendError {
    /// Campaign package/descriptor preflight or materialization failed.
    Open(CampaignOpenError),
    /// Neutral definition validation failed.
    Definition(DefinitionError),
    /// The definition carries a semantic value with no campaign consumption
    /// binding; accepting it would claim an unimplemented mutation.
    UnappliedSemanticValue { id: SemanticId },
    /// Session reset cannot substitute a package or artifact graph.
    PackageSubstitution,
    /// The requested event cursor is beyond the current effect head.
    CursorBeyondHead { head: u64, requested: u64 },
    /// The requested event cursor predates the retained journal.
    CursorExpired {
        first_available: u64,
        requested: u64,
    },
    /// The campaign adapter retains no positional audio sidecar.
    NoAudioSidecar { event_sequence: u64 },
    /// The source schedule rejected the step; the session is unchanged.
    StepRejected { message: String },
    /// Internal journal/cursor invariant failure.
    JournalDesync,
}

impl fmt::Display for CampaignBackendError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(error) => write!(formatter, "campaign open failed: {error}"),
            Self::Definition(error) => error.fmt(formatter),
            Self::UnappliedSemanticValue { id } => write!(
                formatter,
                "UNAPPLIED_SEMANTIC_VALUE: {} has no campaign consumption binding; \
                 only catalog default values are accepted",
                id.as_str()
            ),
            Self::PackageSubstitution => formatter.write_str(
                "session reset cannot substitute a package or artifact graph; reopen resources first",
            ),
            Self::CursorBeyondHead { head, requested } => write!(
                formatter,
                "event cursor {requested} is beyond current event head {head}"
            ),
            Self::CursorExpired {
                first_available,
                requested,
            } => write!(
                formatter,
                "event cursor {requested} predates the retained journal; first available cursor is {first_available}"
            ),
            Self::NoAudioSidecar { event_sequence } => write!(
                formatter,
                "event sequence {event_sequence} has no positional audio sidecar on the campaign route"
            ),
            Self::StepRejected { message } => {
                write!(formatter, "campaign schedule rejected the step: {message}")
            }
            Self::JournalDesync => {
                formatter.write_str("campaign journal cursor invariant failure")
            }
        }
    }
}

impl Error for CampaignBackendError {}

pub use package_resolver::{load_mc2_campaign, load_mc2_campaign_with_owner_cache};
#[cfg(test)]
pub(super) use package_resolver::mc2_runtime_flow;

/// Adapter that opens the private MC2 campaign route behind the neutral
/// session contract.
pub struct Mc2CampaignAdapter;

/// Owner-local campaign package inputs. Owner bytes stay outside the neutral
/// definition and the distributable client tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mc2CampaignInputs {
    pub package_root: PathBuf,
    pub owner_cache: Option<PathBuf>,
    pub castle_gameplay_cache: Option<PathBuf>,
    pub dynamic_lighting_enabled: bool,
    pub authored_workspace: Option<PathBuf>,
    #[cfg(test)]
    configured_source: Option<ConfiguredSourceForTest>,
}

/// Declared source-language fixture, installed before the neutral session is
/// exposed. No runtime carrier, objective state or terrain is injected here.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
struct ConfiguredSourceForTest {
    features: Vec<crate::mission_content::authored_feature::AuthoredFeature>,
    bindings: super::state::SemanticLevelBindings,
}

impl Mc2CampaignInputs {
    #[must_use]
    pub fn new(package_root: impl Into<PathBuf>) -> Self {
        Self {
            package_root: package_root.into(),
            owner_cache: None,
            castle_gameplay_cache: None,
            dynamic_lighting_enabled: true,
            authored_workspace: None,
            #[cfg(test)]
            configured_source: None,
        }
    }

    #[must_use]
    pub fn with_owner_cache(
        package_root: impl Into<PathBuf>,
        owner_cache: impl Into<PathBuf>,
    ) -> Self {
        Self {
            package_root: package_root.into(),
            owner_cache: Some(owner_cache.into()),
            castle_gameplay_cache: None,
            dynamic_lighting_enabled: true,
            authored_workspace: None,
            #[cfg(test)]
            configured_source: None,
        }
    }

    /// Supply the shared retail BUILD records for mission packages with partial layouts.
    #[must_use]
    pub fn with_castle_gameplay_cache(mut self, path: impl Into<PathBuf>) -> Self {
        self.castle_gameplay_cache = Some(path.into());
        self
    }

    /// Bind the source-global option before constructors allocate light slots.
    #[must_use]
    pub fn with_dynamic_lighting(mut self, enabled: bool) -> Self {
        self.dynamic_lighting_enabled = enabled;
        self
    }

    /// Retain explicitly authored content separately from its unchanged owner
    /// package. Resolver construction validates the immutable workspace against
    /// that exact package before publishing an installed definition.
    #[must_use]
    pub fn with_authored_workspace(mut self, workspace: impl Into<PathBuf>) -> Self {
        self.authored_workspace = Some(workspace.into());
        self
    }

    #[cfg(test)]
    pub(crate) fn with_configured_source_for_test(
        mut self,
        features: Vec<crate::mission_content::authored_feature::AuthoredFeature>,
        bindings: super::state::SemanticLevelBindings,
    ) -> Result<Self, String> {
        if features.iter().enumerate().any(|(index, row)| usize::from(row.index) != index) {
            return Err("configured source records must preserve physical authored indices".into());
        }
        self.configured_source = Some(ConfiguredSourceForTest { features, bindings });
        Ok(self)
    }
}

fn load_mc2_campaign_inputs(
    input: &Mc2CampaignInputs,
    catalog: &SemanticCatalog,
) -> crate::game_definition::Result<GameDefinition> {
    let definition = match &input.owner_cache {
        Some(owner_cache) => {
            load_mc2_campaign_with_owner_cache(&input.package_root, owner_cache, catalog)
        }
        None => load_mc2_campaign(&input.package_root, catalog),
    }?;
    #[cfg(test)]
    if let Some(configured) = &input.configured_source {
        return Ok(sim_definition::adapter::with_level_definition(
            definition,
            configured.bindings.level.clone(),
        ));
    }
    Ok(definition)
}

/// Validate a newly authored portal content baseline. This does not relax the
/// writable-field/reset contract of any existing definition or session.
fn authored_portal_content_base(
    definition: &GameDefinition,
    base: &GameDefinition,
    input: &Mc2CampaignInputs,
    catalog: &SemanticCatalog,
) -> crate::game_definition::Result<GameDefinition> {
    definition.verify_identity()?;
    if definition.verify_semantic_variant_of(base, catalog).is_ok() {
        return Ok(base.clone());
    }
    // Preserve every package, artifact, provenance, flow and catalog root before
    // allowing the descriptor to validate the separate authored level content.
    sim_definition::adapter::with_level_definition(
        definition.clone(),
        base.level_definition()
            .expect("campaign has a level")
            .clone(),
    )
    .verify_semantic_variant_of(base, catalog)?;
    let level = definition.level_definition().ok_or_else(|| {
        definition_error(
            DefinitionErrorCode::InvalidSchema,
            "mc2_campaign.authored_portal_variant",
            "authored portal content must retain its semantic level",
        )
    })?;
    let selection =
        CampaignDescriptor::declared_selection(&input.package_root).map_err(|error| {
            definition_error(
                DefinitionErrorCode::InvalidSchema,
                "mc2_campaign.authored_portal_variant",
                error.to_string(),
            )
        })?;
    let descriptor =
        CampaignDescriptor::preflight(&input.package_root, selection, &CAMPAIGN_BEHAVIOR_REGISTRY)
            .map_err(|error| {
                definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "mc2_campaign.authored_portal_variant",
                    error.to_string(),
                )
            })?;
    descriptor
        .with_authored_portal_variant(level.clone())
        .map_err(|error| {
            definition_error(
                DefinitionErrorCode::InvalidSchema,
                "mc2_campaign.authored_portal_variant",
                error,
            )
        })?;
    let content_base = sim_definition::adapter::with_level_definition(base.clone(), level.clone());
    definition.verify_semantic_variant_of(&content_base, catalog)?;
    Ok(content_base)
}

#[cfg(test)]
pub(crate) fn load_configured_mc2_campaign_for_test(
    input: &Mc2CampaignInputs,
    catalog: &SemanticCatalog,
) -> crate::game_definition::Result<GameDefinition> {
    load_mc2_campaign_inputs(input, catalog)
}

pub use replay_schema::{Mc2PrimaryVisibilityChange, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES, MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS, Mc2CampaignReplaySaveError};
pub use map_save::MC2_CAMPAIGN_MAP_SAVE_CONTRACT;
#[cfg(test)]
use map_save::Mc2CampaignMapSave;
use replay_schema::{CastleEconomyHistory, LEGACY_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, Mc2DynamicLightingChange, Mc2HelpPreferenceChange, Mc2HudAdmissionChange, Mc2PaletteChange, StoredDisplaySettings, Mc2CampaignReplaySave};
#[cfg(test)]
use replay_schema::{PRE_HAND_FLASH_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, PRE_HELP_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, default_dynamic_lighting};

/// One definition-validated MC2 resource binding, keyed only by the semantic
/// level identity derived from its immutable definition. Owner-cache and
/// backend materialization validation remain retryable work at open time.
#[derive(Clone, Debug)]
struct ResolvedMc2RuntimePackage {
    definition: Arc<GameDefinition>,
    inputs: Mc2CampaignInputs,
    selection: CampaignSelection,
    source_package_sha256: String,
    runtime_capture_sha256: String,
    sound_bank_slots: Option<usize>,
}

/// Original campaign map content admitted by PresentLevelDescription_80C30.
pub struct Mc2MapBriefing<'a> {
    pub level_id: &'a SemanticLevelId,
    pub speech: Option<super::objective_speech::SpeechSegment>,
}

/// Presentation inputs retained from the exact validated installed destination.
/// Reading this value never opens a gameplay session or reselects a mission.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Mc2LoadingPresentation {
    pub schema: &'static str,
    pub level_id: SemanticLevelId,
    pub source_selection: CampaignSelection,
    pub cue_id: SemanticPresentationCueId,
    pub package_graph_hash: String,
    pub definition_hash: String,
    #[serde(serialize_with = "serialize_loading_revision")]
    pub definition_revision: u64,
    pub source_package_sha256: String,
    pub runtime_capture_sha256: String,
    pub owner_export_package_sha256: String,
    pub environment: &'static str,
    pub artwork_profile: &'static str,
}

fn serialize_loading_revision<S: serde::Serializer>(
    value: &u64,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.to_string())
}

fn loading_artwork_profile(selection: CampaignSelection) -> &'static str {
    // sub_46830_main_loop passes the zero-based levelnumber_43w predicate
    // to sub_47FC0_load_screen; ordinary source24 is NOT secret artwork.
    if selection.internal_level > 24 && selection.internal_level < 50 {
        "secret"
    } else {
        "ordinary"
    }
}

/// Immutable installed-package resolver for one closed semantic MC2 flow.
///
/// Callers supply only unordered resource locations. The resolver loads and
/// verifies every definition, derives each key from `bound_level_id`, and
/// rejects mixed, duplicate, or incomplete package sets before a runtime can
/// enter Loading. It never accepts a caller-provided next-level identity.
#[derive(Clone, Debug)]
pub struct Mc2RuntimePackageResolver {
    flow: RuntimeFlowDefinition,
    by_level: BTreeMap<SemanticLevelId, ResolvedMc2RuntimePackage>,
    pending_spell_carries: Arc<Mutex<BTreeMap<u64, Mc2PendingSpellCarry>>>,
    /// Occupied only while this runtime has no attached gameplay authority.
    detached_source_contexts: Arc<Mutex<BTreeMap<u64, SourceProcessContext>>>,
    replay_checkpoints: Arc<Mutex<Vec<Arc<replay_checkpoint::ReplayCheckpoint>>>>,
}

fn hand_flash_is_zero(value: &[u8; 2]) -> bool { *value == [0; 2] }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceProcessContext {
    pub shared: GlobalSpecialState,
    pub hand_selection_flash_ticks: [u8; 2],
    pub source_speed_index: u8,
    /// Nonserialized receiving-process byte207, never part of GAME receipts.
    pub source_player_names_visible: bool,
}

impl Default for SourceProcessContext {
    fn default() -> Self {
        Self { shared: GlobalSpecialState::default(), hand_selection_flash_ticks: [0; 2],
            source_speed_index: 0, source_player_names_visible: true }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Mc2GlobalContextChange {
    before_operation: usize,
    context: GlobalSpecialState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hand_selection_flash_ticks: Option<[u8; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_speed_index: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speed_action: Option<bool>,
}

/// The five source arrays copied by sub_549A0 before InitialiseSpells.
/// That initializer clears selected tiers and mission-only experience.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct RetrySpellBook {
    known: [u8; 26],
    hand_marks: [u8; 26],
    persistent_experience: [i32; 26],
    unlocked_levels: [i8; 26],
}

impl RetrySpellBook {
    fn from_campaign(campaign: &CampaignSession) -> Self {
        let player = campaign.simulation().shared_spells().local_player();
        Self {
            known: player.spell_enabled_flags,
            hand_marks: player.spell_hand_eligibility,
            persistent_experience: player.persistent_spell_experience,
            unlocked_levels: player.spell_unlocked_levels,
        }
    }

    fn install(&self, campaign: &mut CampaignSession) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        let entry_definition = Arc::clone(&campaign.definition);
        self.install_from(campaign, entry_definition)
    }

    fn install_from(
        &self,
        campaign: &mut CampaignSession,
        entry_definition: Arc<super::CampaignDefinition>,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        use crate::game_runtime::RuntimeTransitionError;
        let invalid = |message: String| RuntimeTransitionError::InvalidRuntimeFlow { message };
        if self.known.iter().any(|value| *value > 1)
            || self.hand_marks.iter().any(|value| *value > 2)
            || self.unlocked_levels.iter().any(|value| !(0..=2).contains(value))
        {
            return Err(invalid("invalid retry spell book".into()));
        }
        let learned = self.known.iter().enumerate()
            .filter_map(|(family, known)| (*known != 0).then_some(family as u8))
            .collect::<Vec<_>>();
        // InitialiseSpells chooses new hands even when known families are
        // unchanged; cloning the old entry would retain its prior choices.
        campaign.rebuild_for_spell_carry_from(entry_definition, &learned, None)
            .map_err(|error| invalid(error.to_string()))?;
        let player = campaign.simulation().shared_spells().local_player();
        let progression = (0..26).filter_map(|family| {
            (player.persistent_spell_experience[family] != self.persistent_experience[family]
                || player.runtime_spell_experience[family] != 0
                || player.spell_unlocked_levels[family] != self.unlocked_levels[family]
                || player.family_selected_tiers[family] != 0)
                .then_some(crate::native_world::CarriedSpellProgress {
                    family: family as u8, persistent_experience: self.persistent_experience[family],
                    runtime_experience: 0, unlocked_tier: self.unlocked_levels[family], selected_tier: 0,
                })
        }).collect::<Vec<_>>();
        campaign.simulation_mut().apply_carried_spell_progression(&progression)
            .map_err(|error| invalid(error.to_string()))?;
        campaign.simulation_mut().install_retry_hand_marks(self.hand_marks)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Mc2SemanticSpellCarry {
    acquired: Vec<SpellKind>,
    selected: Option<SpellKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    progression: Vec<Mc2SemanticSpellProgress>,
    // Old replay receipts omit zero marks and keep their original digest.
    #[serde(default, skip_serializing_if = "spell_marks_are_zero")]
    hand_marks: [u8; 26],
}

fn spell_marks_are_zero(marks: &[u8; 26]) -> bool { *marks == [0; 26] }

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Mc2SemanticSpellProgress {
    spell: SpellKind,
    persistent_experience: i32,
    runtime_experience: i32,
    unlocked_tier: i8,
    selected_tier: i8,
}

impl Mc2SemanticSpellCarry {
    /// Validate the source-independent carry packet before publishing it as
    /// retained campaign state. Destination allocation remains an entry-time
    /// check; these invariants are required for every destination.
    fn validate(&self) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        use crate::game_runtime::RuntimeTransitionError;

        let invalid = |message: &str| RuntimeTransitionError::InvalidRuntimeFlow {
            message: message.to_owned(),
        };
        if self.hand_marks.iter().any(|mark| *mark > 2) {
            return Err(invalid("invalid carried spell hand marks"));
        }
        let mut families = std::collections::BTreeSet::new();
        for kind in &self.acquired {
            let family = mc2_spell_family(*kind)
                .ok_or_else(|| invalid("carried spell has no closed MC2 family"))?;
            if !families.insert(family) {
                return Err(invalid("carried spell families are duplicated"));
            }
        }
        if let Some(kind) = self.selected {
            let family = mc2_spell_family(kind)
                .ok_or_else(|| invalid("carried selected spell has no closed MC2 family"))?;
            if !families.contains(&family) {
                return Err(invalid("carried selected spell is not learned"));
            }
        }
        let mut progress_families = std::collections::BTreeSet::new();
        for entry in &self.progression {
            let family = mc2_spell_family(entry.spell)
                .ok_or_else(|| invalid("carried progression has no MC2 spell family"))?;
            if !progress_families.insert(family)
                || !(0..=2).contains(&entry.unlocked_tier)
                || !(0..=entry.unlocked_tier).contains(&entry.selected_tier)
            {
                return Err(invalid("invalid carried spell progression"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Mc2PendingSpellCarry {
    session_generation: u64,
    destination_level: SemanticLevelId,
    carry: Mc2SemanticSpellCarry,
    source_secret_announcement_count: u8,
}

#[derive(Clone, Debug)]
enum FireballProjectileVisual {
    Legacy(GameAssetReference),
    Published(GameAssetReference),
}

/// Definition-bound campaign backend. The wrapped [`CampaignSession`] owns
/// live gameplay state, ordering, RNG, journals, reset, and replay.
#[derive(Clone, Debug)]
pub struct Mc2CampaignBackend {
    campaign: CampaignSession,
    package_campaign: CampaignSession,
    flight_binding: DefinitionFlightBinding,
    fireball_binding: Option<DefinitionFireballBinding>,
    speed_binding: Option<DefinitionSpeedBinding>,
    fireball_projectile_asset: Option<FireballProjectileVisual>,
    fireball_launch_sound_choices: BTreeMap<String, u16>,
    goat_policy_binding: Option<DefinitionGoatPolicyBinding>,
    package_base: GameDefinition,
    package_graph_hash: String,
    artifact_graph_hash: String,
    restored_world_origin: bool,
    replay_operations: Vec<crate::game_runtime::ReplayOperation<GameCommand>>,
    global_context_changes: Vec<Mc2GlobalContextChange>,
    dynamic_lighting_changes: Vec<Mc2DynamicLightingChange>,
    help_preference_changes: Vec<Mc2HelpPreferenceChange>,
    // Fresh direct entry may install its profile after opening tick0. Replay
    // candidates never set this process-local marker.
    fresh_help_profile_pending: bool,
    hand_selection_flash_start_operation: Option<usize>,
    goat_audio_start_operation: usize,
    wind_audio_start_operation: usize,
    building_audio_start_operation: usize,
    switch_occupancy_start_operation: Option<usize>,
    worm_body_health_start_operation: Option<usize>,
    economy_audio_start_operation: usize,
    possession_audio_start_operation: usize,
    source_results_start_operation: usize,
    spell_pickup_source_start_operation: usize,
    objective_result_start_operation: usize,
    authored_effect_tiers_start_operation: usize,
    recovery_admission_start_operation: usize,
    replay_legacy_recovery_admission: bool,
    castle_revival_music_start_operation: usize,
    cave_physics_start_operation: usize,
    cave_flight_clearance_start_operation: usize,
    actor_collision_height_start_operation: usize,
    house_demolition_source_order_start_operation: usize,
    castle_economy_history: CastleEconomyHistory,
    hud_admission_changes: Vec<Mc2HudAdmissionChange>,
    palette_changes: Vec<Mc2PaletteChange>,
    pending_palette_brightness: Option<[u8; 3]>,
    // Replay-selected frame policy and one pending guarded frame argument;
    // neither is another authoritative copy of the runtime's display setting.
    hud_admission: Option<bool>,
    pending_hud_top_bar: Option<bool>,
    viewer_slot: Option<usize>,
    primary_visibility_changes: Vec<Mc2PrimaryVisibilityChange>,
    voxel_mode_changes: Vec<voxels::VoxelModeChange>,
    initial_final_reward: bool,
    rebind_carried_placements: bool,
}

impl crate::game_runtime::GameRuntime<Mc2CampaignBackend> {
    /// A geometry presentation reports only selectors it actually submitted.
    /// Do not accept actor visibility flags from that approximate renderer.
    /// Acknowledgements enter the same guarded, replay-recorded source demand
    /// carrier used by the indexed primary frame.
    pub fn acknowledge_tmap_draw(
        &mut self, generation: u64, tick: u64, yaw: i16, selectors: &[u16],
    ) -> std::result::Result<(), String> {
        let session = self.presentation_session_mut()
            .ok_or_else(|| "TMAP draw requires a playing or paused authority".to_owned())?;
        let identity = session.identity();
        if identity.generation != generation || identity.tick != tick {
            return Err("TMAP draw generation or tick is stale".to_owned());
        }
        if selectors.len() > crate::source_animation::SOURCE_TMAP_COUNT
            || selectors.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("TMAP draw selectors must be sorted and unique".to_owned());
        }
        let available = session.backend().campaign.simulation()
            .campaign_entity_presentations(yaw).map_err(|error| error.to_string())?;
        if selectors.iter().any(|selector| !session.backend().campaign.simulation().source_tmap_is_animated(*selector)
            || !available.iter().any(|row| row.selected_tmap == *selector && row.draw_order != u32::MAX))
        {
            return Err("TMAP draw selector is absent from current presentation".to_owned());
        }
        session.backend_mut().apply_primary_visibility_change(tick, &[], selectors)
    }

    /// Accept only the real native frame carrier; client code cannot submit
    /// arbitrary actor IDs or set gameplay visibility flags through this API.
    pub fn acknowledge_primary_sprite_frame(
        &mut self,
        frame: &crate::day_indexed_frame::DayIndexedFrame,
    ) -> std::result::Result<(), String> {
        let session = self.presentation_session_mut()
            .ok_or_else(|| "primary sprite feedback requires a playing or paused authority".to_owned())?;
        let generation = session.identity().generation;
        session.backend_mut().acknowledge_primary_sprite_frame(frame, generation)
    }
}

/// Admit only semantic deviations with a package-present runtime consumer.
/// Every other catalog value must remain at its package default so this route
/// cannot silently bind a definition whose authored value gameplay ignores.
fn require_catalog_defaults(
    definition: &GameDefinition,
    catalog: &SemanticCatalog,
    consumes_fireball_cost: bool,
    consumes_speed: bool,
    consumes_goat_policy: bool,
    consumes_fireball_projectile_asset: bool,
    consumes_fireball_launch_sound: bool,
) -> Result<(), CampaignBackendError> {
    for descriptor in catalog.descriptors() {
        if DefinitionFlightBinding::consumes(&descriptor.id)
            || (consumes_fireball_cost && DefinitionFireballBinding::consumes(&descriptor.id))
            || (consumes_speed && DefinitionSpeedBinding::consumes(&descriptor.id))
            || (consumes_goat_policy && DefinitionGoatPolicyBinding::consumes(&descriptor.id))
            || (consumes_fireball_projectile_asset
                && descriptor.id.as_str() == "presentation.spell.fireball.projectile_asset")
            || (consumes_fireball_launch_sound
                && descriptor.id.as_str() == sim_definition::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID)
        {
            continue;
        }
        if definition.value(&descriptor.id) != Some(&descriptor.default_value) {
            return Err(CampaignBackendError::UnappliedSemanticValue {
                id: descriptor.id.clone(),
            });
        }
    }
    Ok(())
}

fn fireball_projectile_asset_reference(
    definition: &GameDefinition,
) -> Result<Option<FireballProjectileVisual>, CampaignBackendError> {
    if let Some(asset) = definition
        .mc2_fireball_projectile_override()
        .map_err(CampaignBackendError::Definition)?
    {
        return Ok(Some(FireballProjectileVisual::Published(GameAssetReference {
            id: asset.slot_id,
            content_address: asset.content_address,
        })));
    }
    if !definition.required_capabilities().iter().any(|requirement| {
        requirement.id.as_str() == "engine.presentation.indexed_asset"
            && requirement.exact_version == 1
    }) {
        return Ok(None);
    }
    let id = sim_definition::PresentationAssetSlot::FireballProjectile.into();
    let Ok(asset) = definition.presentation_asset(&id) else {
        return Ok(None);
    };
    Ok(Some(FireballProjectileVisual::Legacy(GameAssetReference {
        id: asset.slot_id,
        content_address: asset.content_address,
    })))
}

fn fireball_launch_sound_choices(
    package_base: &GameDefinition,
    input: &Mc2CampaignInputs,
) -> Result<BTreeMap<String, u16>, CampaignBackendError> {
    let Some(owner_cache) = &input.owner_cache else {
        return Ok(BTreeMap::new());
    };
    if !package_base
        .required_capabilities()
        .iter()
        .any(|requirement| {
            requirement.id.as_str() == "engine.audio.semantic_asset"
                && requirement.exact_version == 1
        })
    {
        return Ok(BTreeMap::new());
    }
    let artifacts = crate::native_world::qualified_fireball_sound_artifacts(owner_cache)
        .map_err(|error| CampaignBackendError::Open(CampaignOpenError::Materialization(error)))?;
    Ok(artifacts
        .into_iter()
        .map(|artifact| {
            (
                format!("sha256:{}", artifact.content_hash),
                artifact.source_sound_id,
            )
        })
        .collect())
}

fn selected_fireball_launch_sound(
    definition: &GameDefinition,
    choices: &BTreeMap<String, u16>,
) -> Result<Option<u16>, CampaignBackendError> {
    if choices.is_empty() {
        return Ok(None);
    }
    let id = SemanticId::parse(sim_definition::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID)
        .map_err(CampaignBackendError::Definition)?;
    let asset = definition
        .audio_asset(&id)
        .map_err(CampaignBackendError::Definition)?;
    choices
        .get(&asset.content_address)
        .copied()
        .map(Some)
        .ok_or_else(|| {
            CampaignBackendError::Definition(definition_error(
                DefinitionErrorCode::TypeMismatch,
                id.as_str(),
                "Fireball launch sound is not one of the qualified owner-cache choices",
            ))
        })
}

fn source_objective_input_admitted(
    simulation: &crate::native_world::Mc2Simulation,
    held: bool,
) -> bool {
    let runtime = simulation.runtime();
    let slot = usize::from(runtime.local_player_slot);
    let action = (slot < usize::from(runtime.player_count))
        .then(|| runtime.player_inputs.get(slot).map(|input| input.opcode))
        .flatten();
    held && super::source_menus::admits_keyboard_input(
        simulation.player_menu_state(),
        action,
    )
}

pub use sim_session::GameRenderObservation as CampaignRenderObservation;

/// Source-owned identity and current selector of a live BUILD house.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveBuildingObservation {
    pub source_slot: u16,
    pub source_id: u16,
    pub slot_generation: u32,
    pub building_index: u8,
    pub action: u8,
    pub active: bool,
    pub drawing: bool,
    pub x: u16,
    pub y: u16,
    pub z: i16,
}

impl Mc2CampaignBackend {
    /// Read-only view for retained presentation projections. The separate
    /// typed primary-frame acknowledgement returns source render feedback to
    /// this authority; no general mutable compatibility view exists.
    #[doc(hidden)]
    #[must_use]
    pub fn compatibility_campaign(&self) -> &CampaignSession {
        &self.campaign
    }

    #[cfg(test)]
    pub(crate) fn compatibility_campaign_mut_for_test(&mut self) -> &mut CampaignSession {
        &mut self.campaign
    }

}

impl Mc2CampaignBackend {
    fn campaign_player_command(
        &self,
        command: &GameCommand,
    ) -> Result<PlayerCommand, CampaignBackendError> {
        self.campaign_player_command_for(command, self.campaign.simulation().shared_spells())
    }

    fn campaign_player_command_for(
        &self,
        command: &GameCommand,
        shared: &crate::native_world::CampaignSpellState,
    ) -> Result<PlayerCommand, CampaignBackendError> {
        if let Some(assignment) = &command.assign_spell {
            self.validate_spell_holder_actor_for(shared, &assignment.spell_id, assignment.holder_actor)?;
        }
        if let Some(mark) = &command.mark_spell {
            self.validate_spell_holder_actor_for(shared, &mark.spell_id, mark.holder_actor)?;
        }
        let mut player_command = campaign_player_command(command);
        // HandleMouseButtons_18F80 consumes a press once. Held input only
        // continues spells whose current physical holder has byte_0x3b != 1
        // and a positive active timer. Resolve the live holder, not a family
        // default: imported records and queued SetSpell changes can differ.
        let player = shared.local_player();
        for (held, raw_family, flag) in [
            (command.cast_left_held, player.left_spell_slot_raw, 0x10_u8),
            (command.cast_right_held, player.right_spell_slot_raw, 0x20_u8),
        ] {
            if !held {
                continue;
            }
            let Ok(family) = u8::try_from(raw_family) else {
                continue;
            };
            let Some((holder, _)) =
                spells::current_holder(shared, family, |holder| self.spell_holder_actor(holder))
            else {
                continue;
            };
            let current = crate::native_world::source_target::status_parent(
                self.campaign.simulation().source_arena(),
                crate::native_world::source_target::Context { spells: Some(shared), ..Default::default() },
                holder.index,
            ).map_err(|message| CampaignBackendError::StepRejected { message })?;
            if current.as_ref().is_some_and(spells::held_input_continues) {
                player_command.flags = (player_command.flags as u8 | flag) as i8;
            }
        }
        if command.recover_player && !self.replay_legacy_recovery_admission {
            let simulation = self.campaign.simulation();
            let player = simulation.entities().get(usize::from(shared.player_entity().index));
            if !player.is_some_and(|row| row.active && row.life < 0 && row.action == 3) {
                player_command.opcode = 0;
            }
        }
        if command.recover_player
            || command.remove_castle_stage
            || command.recenter
            || command.full_stop
        {
            return Ok(player_command);
        }
        if command.mark_spell.is_some() || command.cycle_marked_spell.is_some() {
            return marked_spells::player_command(
                shared,
                command,
                player_command,
                |family| {
                    spells::current_holder(shared, family,
                        |holder| self.spell_holder_actor(holder)).is_some()
                },
            )
            .map_err(|message| CampaignBackendError::StepRejected { message });
        }
        if let Some(assignment) = &command.assign_spell {
            if command.select_spell.is_some() {
                return Err(CampaignBackendError::StepRejected {
                    message: "spell assignment and selection require separate commands".to_owned(),
                });
            }
            return spells::assigned_player_command(
                shared,
                assignment,
                player_command,
            )
            .map_err(|message| CampaignBackendError::StepRejected { message });
        }
        let Some(selection) = command.select_spell.as_ref() else {
            return Ok(player_command);
        };
        let Some(kind) = semantic_spell_kind(selection) else {
            return Err(CampaignBackendError::StepRejected {
                message: format!(
                    "spell selection {} is not a closed semantic spell ID",
                    selection.as_str()
                ),
            });
        };
        let family = mc2_spell_family(kind).ok_or_else(|| CampaignBackendError::StepRejected {
            message: format!(
                "spell selection {} has no bound private spell family",
                selection.as_str()
            ),
        })?;
        if spells::acquired_holder(shared, family).is_none() {
            return Err(CampaignBackendError::StepRejected {
                message: format!(
                    "spell selection {} is not acquired by the local player",
                    selection.as_str()
                ),
            });
        }
        if spells::current_holder(shared, family, |holder| self.spell_holder_actor(holder)).is_none() {
            return Err(CampaignBackendError::StepRejected {
                message: format!(
                    "spell selection {} holder binding is stale or unavailable",
                    selection.as_str()
                ),
            });
        }
        let ui_index = SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|candidate| *candidate == family)
            .expect("bound private spell family retains a source UI index");
        player_command.opcode = 40;
        player_command.argument_1 =
            i8::try_from(ui_index).expect("source spell UI index fits the private input byte");
        Ok(player_command)
    }
}

fn campaign_player_command(command: &GameCommand) -> PlayerCommand {
    let mut flags = match command.longitudinal {
        LongitudinalControl::Coast => 0,
        LongitudinalControl::Accelerate => 0x01,
        LongitudinalControl::Decelerate => 0x02,
    };
    flags |= match command.lateral {
        LateralControl::Neutral => 0,
        LateralControl::Negative => 0x04,
        LateralControl::Positive => 0x08,
    };
    flags |= u8::from(command.cast_left) * 0x10;
    flags |= u8::from(command.cast_right) * 0x20;
    flags |= u8::from(command.cast_selected) * 0x40;
    PlayerCommand {
        opcode: if command.recover_player {
            0x0f
        } else if command.remove_castle_stage {
            42
        } else if command.recenter || command.full_stop {
            0x27
        } else {
            0
        },
        argument_1: i8::from(command.full_stop),
        roll: command.roll_axis,
        pitch: command.pitch_axis,
        flags: flags.cast_signed(),
        argument_6: command.look_yaw.cast_unsigned(),
        argument_8: command.look_pitch.cast_unsigned(),
        ..PlayerCommand::default()
    }
}

fn hex_digest(bytes: [u8; 32]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[path = "l3_public_combat.rs"]
pub(crate) mod l3_public_combat;

#[cfg(test)]
#[path = "../backend_tests/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
mod historical_switch_tests;
