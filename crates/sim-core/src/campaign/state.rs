//! Canonical simulation state, immutable mission bindings and reset baseline.

use std::{collections::BTreeMap, sync::Arc};

use sha2::{Digest as _, Sha256};

use super::{journal::EffectJournal, source_arena::{SourceArena, SourceEntityHandle}};

use crate::{
    FlightContext, FlightEvent, FlightProfile, FlightState, SpellFireContext, SpellFireSource,
    TetherTarget,
    collision_mask::CollisionMaskBank,
    level_definition::{
        BuildingKind, CreatureKind, ItemKind, LevelDefinition, LevelEntityId, LevelObjectiveId,
        MechanicKind, RivalWizardId, SceneryKind, SpellKind, SwitchKind,
    },
    native_world::{
        RivalWizardDispatchTrace, LevelExitSequence, Mc2DispatchEvent, Mc2LiveState,
        Mc2Simulation, PlayerSnapshot, PresentationSelectors, RuntimeSnapshot, SessionTerrain,
    },
    spell_activation::{SpellActivationHolder, SpellCasterState},
    state_hash,
};

const RESET_V1_MAGIC: [u8; 4] = *b"MCRS";
const RESET_V1_VERSION: u16 = 1;
const RESET_V1_COMPONENT_COUNT: u8 = 8;
const RESET_V1_ENCODED_LEN: usize = 4 + 2 + 1 + (RESET_V1_COMPONENT_COUNT as usize) * (1 + 32);

/// A fixed-size digest used by the carrier for source-observable domains.
///
/// The digest is a receipt, not a replacement authority.  The actual typed
/// projections remain in the carrier structs so the later cutover leaves can
/// replace one domain at a time without changing the receipt boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CanonicalDigest([u8; 32]);

impl CanonicalDigest {
    #[must_use]
    pub const fn zero() -> Self {
        Self([0; 32])
    }

    #[must_use]
    pub const fn as_bytes(self) -> [u8; 32] {
        self.0
    }

    #[must_use]
    pub(crate) const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl Default for CanonicalDigest {
    fn default() -> Self {
        Self::zero()
    }
}

/// Immutable package identity and semantic bindings for one mission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignDefinition {
    pub profile: FlightProfile,
    pub package_sha256: String,
    pub(crate) source_terrain_graphics_flags: u32,
    pub collision_masks_present: bool,
    pub identity_receipt: CanonicalDigest,
    pub(crate) speed_multipliers: [i32; 3],
    pub(crate) possession_properties: crate::level_definition::PossessionProperties,
    pub(crate) fireball_properties: crate::level_definition::FireballProperties,
    pub(crate) morph_properties: crate::level_definition::MorphProperties,
    semantic_level: Option<LevelDefinition>,
    authored_creature_kinds: BTreeMap<u16, CreatureKind>,
    authored_creature_entities: BTreeMap<u16, LevelEntityId>,
    initial_source_creatures: BTreeMap<u16, CreatureKind>,
    pub(crate) initial_bee_policies: BTreeMap<u16, (u32, crate::level_definition::BeeClassBinding)>,
    pub(crate) initial_ground_properties: BTreeMap<u16, (u32, sim_definition::authored_class::AuthoredGroundCreatureProperties)>,
    pub(crate) supplemental_castle_footprints: BTreeMap<u8, crate::spells::castle::source::CastleBuildFootprint>,
    creature_models: BTreeMap<CreatureKind, u8>,
    authored_spells: BTreeMap<u16, SpellKind>,
    spell_families: BTreeMap<SpellKind, u8>,
    authored_buildings: BTreeMap<u16, BuildingKind>,
    authored_building_entities: BTreeMap<u16, LevelEntityId>,
    initial_source_buildings: BTreeMap<u16, BuildingKind>,
    authored_scenery: BTreeMap<u16, SceneryKind>,
    authored_scenery_entities: BTreeMap<u16, LevelEntityId>,
    initial_source_scenery: BTreeMap<u16, SceneryKind>,
    authored_items: BTreeMap<u16, ItemKind>,
    authored_item_entities: BTreeMap<u16, LevelEntityId>,
    initial_scroll_entities: BTreeMap<u16, LevelEntityId>,
    authored_switches: BTreeMap<u16, SwitchKind>,
    authored_switch_entities: BTreeMap<u16, LevelEntityId>,
    initial_source_switches: BTreeMap<u16, SwitchKind>,
    initial_source_switch_entities: BTreeMap<u16, LevelEntityId>,
    authored_mechanics: BTreeMap<u16, MechanicKind>,
    initial_source_mechanics: BTreeMap<u16, MechanicKind>,
    authored_mechanic_entities: BTreeMap<u16, LevelEntityId>,
    initial_source_mechanic_entities: BTreeMap<u16, LevelEntityId>,
    standing_building_chains: BTreeMap<LevelObjectiveId, Box<[u8]>>,
    rival_wizard_by_id: BTreeMap<RivalWizardId, u16>,
    pub(crate) collision_masks: Option<CollisionMaskBank>,
    pub(crate) presentation: PresentationSelectors,
}

/// Immutable semantic identities derived from one validated owner package.
/// This is the shared binding boundary; raw MC2 selectors remain in the
/// package adapter and live mutable state remains in the existing arena.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SemanticLevelBindings {
    pub(crate) level: LevelDefinition,
    pub(crate) authored_creature_kinds: BTreeMap<u16, CreatureKind>,
    pub(crate) authored_creature_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) initial_source_creatures: BTreeMap<u16, CreatureKind>,
    pub(crate) creature_models: BTreeMap<CreatureKind, u8>,
    pub(crate) authored_spells: BTreeMap<u16, SpellKind>,
    pub(crate) spell_families: BTreeMap<SpellKind, u8>,
    pub(crate) authored_buildings: BTreeMap<u16, BuildingKind>,
    pub(crate) authored_building_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) initial_source_buildings: BTreeMap<u16, BuildingKind>,
    pub(crate) authored_scenery: BTreeMap<u16, SceneryKind>,
    pub(crate) authored_scenery_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) initial_source_scenery: BTreeMap<u16, SceneryKind>,
    pub(crate) authored_items: BTreeMap<u16, ItemKind>,
    pub(crate) authored_item_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) authored_switches: BTreeMap<u16, SwitchKind>,
    pub(crate) authored_switch_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) initial_source_switches: BTreeMap<u16, SwitchKind>,
    pub(crate) initial_source_switch_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) authored_mechanics: BTreeMap<u16, MechanicKind>,
    pub(crate) initial_source_mechanics: BTreeMap<u16, MechanicKind>,
    pub(crate) authored_mechanic_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) initial_source_mechanic_entities: BTreeMap<u16, LevelEntityId>,
    pub(crate) standing_building_chains: BTreeMap<LevelObjectiveId, Box<[u8]>>,
    pub(crate) rival_wizard_by_id: BTreeMap<RivalWizardId, u16>,
}

/// Source slot/map topology observed alongside the lossless entity records.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceTopology {
    pub links: Box<[SourceLink]>,
    pub receipt: CanonicalDigest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceLink {
    pub source_slot: u16,
    pub old_map_entity: u16,
    pub next_entity: u16,
    pub active: bool,
}

/// Flight authority for an additional human participant.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ParticipantFlight {
    pub(crate) state: FlightState,
    pub(crate) context: FlightContext,
}

pub(crate) fn no_extra_participants<T>(
    rows: &[Option<Box<T>>; sim_session::PARTICIPANT_SLOT_COUNT],
) -> bool {
    rows.iter().all(Option::is_none)
}

pub(crate) const DEFAULT_TEAM_IDS: [u8; sim_session::PARTICIPANT_SLOT_COUNT] =
    [0, 1, 2, 3, 4, 5, 6, 7];

fn default_team_ids() -> [u8; sim_session::PARTICIPANT_SLOT_COUNT] {
    DEFAULT_TEAM_IDS
}

fn teams_are_default(teams: &[u8; sim_session::PARTICIPANT_SLOT_COUNT]) -> bool {
    *teams == DEFAULT_TEAM_IDS
}

/// The authoritative flight, player, runtime and ordered-effect state.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CanonicalRuntimeState {
    pub state: FlightState,
    pub players: Box<[PlayerSnapshot]>,
    pub runtime: RuntimeSnapshot,
    pub context: FlightContext,
    pub effect_journal: EffectJournal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) coop: Option<sim_definition::CoopConfig>,
    #[serde(default = "default_team_ids", skip_serializing_if = "teams_are_default")]
    pub(crate) team_ids: [u8; sim_session::PARTICIPANT_SLOT_COUNT],
    // The legacy inline fields above are the primary participant's row.
    #[serde(default, skip_serializing_if = "no_extra_participants")]
    pub(crate) participant_flights: [Option<Box<ParticipantFlight>>; sim_session::PARTICIPANT_SLOT_COUNT],
}

/// A completed free-for-all. Simultaneous banishments leave no winner.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ArenaResult {
    pub winner_slot: Option<u8>,
}

impl CanonicalRuntimeState {
    pub(crate) fn free_for_all(&self) -> bool {
        self.coop.is_some_and(|config| config.enabled) && self.team_ids == DEFAULT_TEAM_IDS
    }

    pub(crate) fn active_coop(&self) -> Option<sim_definition::CoopConfig> {
        self.coop
            .filter(|config| config.enabled && self.team_ids != DEFAULT_TEAM_IDS)
    }

    pub(crate) fn coop_teams(&self) -> Option<crate::native_world::area_damage::CoopTeams> {
        let config = self.coop.filter(|config| config.enabled)?;
        Some(crate::native_world::area_damage::CoopTeams {
            friendly_fire: config.friendly_fire,
            wizards: std::array::from_fn(|slot| {
                self.players.get(slot).filter(|row| row.entity_index != 0)
                    .map(|row| (row.entity_index, self.team_ids[slot]))
            }),
        })
    }

    pub(crate) fn hash_coop(&self, hash: &mut Sha256) {
        if let Some(config) = self.coop {
            hash.update(b"campaign-coop-v1");
            hash.update(serde_json::to_vec(&(config, self.team_ids)).expect("co-op rules serialize"));
        }
    }

    /// Observe an admitted human's flight state and input context.
    pub fn participant_flight(&self, slot: usize) -> Option<(&FlightState, &FlightContext)> {
        if slot == usize::from(self.runtime.local_player_slot) {
            return Some((&self.state, &self.context));
        }
        let row = self.participant_flights.get(slot)?.as_deref()?;
        Some((&row.state, &row.context))
    }
}

/// Complete resettable live state of the shared MC2 simulation.
pub type ResetState = Mc2LiveState;

/// Mission reset currently preserves no mutable gameplay fields.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersistentState;

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AppliedBeeContact {
    pub(crate) bee: SourceEntityHandle,
    pub(crate) player: SourceEntityHandle,
    pub(crate) damage: i32,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScratchState {
    pub validity_epoch: u64,
    pub valid: bool,
    pub dispatch_receipt: CanonicalDigest,
    pub(crate) dispatch_events: Vec<Mc2DispatchEvent>,
    pub(crate) economy_publication: super::economy_publication::EconomyPublication,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) last_applied_bee_contact: Option<AppliedBeeContact>,
    pub(crate) nyphur_dispatch_traces: Vec<RivalWizardDispatchTrace>,
    pub(crate) day_hud_color_phase_1: u8,
    pub(crate) day_hud_color_phase_2: u8,
    pub(crate) day_hud_hit_frame_time_pre_draw: u8,
    pub(crate) day_hud_player_panel_selector: u16,
    pub(crate) source_castle_panel_selector: u16,
    pub(crate) source_balloon_panel_selector: u16,
    // Frame scheduling arguments, not saved settings or source clocks.
    pub(crate) source_hud_tail_deferred: bool,
    pub(crate) source_hud_tail_legacy: bool,
    pub(crate) source_camera_pose: Option<sim_session::CameraPose>,
    #[serde(skip)]
    pub(crate) participant_cameras: [Option<sim_session::CameraPose>; sim_session::PARTICIPANT_SLOT_COUNT],
}

impl ScratchState {
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            validity_epoch: 0,
            valid: false,
            dispatch_receipt: CanonicalDigest::zero(),
            dispatch_events: Vec::new(),
            economy_publication: super::economy_publication::EconomyPublication::starting_at(0),
            #[cfg(test)]
            last_applied_bee_contact: None,
            nyphur_dispatch_traces: Vec::new(),
            day_hud_color_phase_1: 0,
            day_hud_color_phase_2: 0,
            day_hud_hit_frame_time_pre_draw: 0,
            day_hud_player_panel_selector: 0,
            source_castle_panel_selector: 0,
            source_balloon_panel_selector: 0,
            source_hud_tail_deferred: false,
            source_hud_tail_legacy: false,
            source_camera_pose: None,
            participant_cameras: [None; sim_session::PARTICIPANT_SLOT_COUNT],
        }
    }

    pub fn invalidate(&mut self) {
        self.validity_epoch = self.validity_epoch.wrapping_add(1);
        self.valid = false;
        self.dispatch_receipt = CanonicalDigest::zero();
        self.dispatch_events.clear();
        self.economy_publication.reset(0);
        self.nyphur_dispatch_traces.clear();
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CampaignState {
    pub persistent: PersistentState,
    pub live: ResetState,
    pub scratch: ScratchState,
}

impl CampaignState {
    /// Construct the live carrier while the caller is still assembling the
    /// owning Level 2 session. The explicit terrain argument is intentional:
    /// it lets the caller install terrain exactly once without first creating
    /// a second session field that would need copy-back reconciliation.
    #[must_use]
    pub(crate) fn new(live: ResetState) -> Self {
        Self {
            persistent: PersistentState,
            live,
            scratch: ScratchState::empty(),
        }
    }

    #[must_use]
    pub(crate) fn core(&self) -> &CanonicalRuntimeState {
        &self.live.core
    }

    pub(crate) fn core_mut(&mut self) -> &mut CanonicalRuntimeState {
        &mut self.live.core
    }

    #[must_use]
    pub(crate) fn terrain(&self) -> &SessionTerrain {
        &self.live.terrain
    }

    pub(crate) fn terrain_mut(&mut self) -> &mut SessionTerrain {
        &mut self.live.terrain
    }
}

impl std::ops::Deref for CampaignState {
    type Target = ResetState;

    fn deref(&self) -> &Self::Target {
        &self.live
    }
}

impl std::ops::DerefMut for CampaignState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.live
    }
}

/// Versioned bytes and digest for a reset receipt.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ResetReceipt {
    bytes: Box<[u8]>,
    digest: CanonicalDigest,
}

impl ResetReceipt {
    #[must_use]
    pub fn from_state(state: &ResetState) -> Self {
        let bytes = encode_reset_v1(state);
        let digest = digest_bytes(&bytes);
        Self {
            bytes: bytes.into_boxed_slice(),
            digest,
        }
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub const fn digest(&self) -> CanonicalDigest {
        self.digest
    }
}

/// Replay-prefix compatibility only; live sessions use the default current policy.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ReplayPolicy {
    /// The restore candidate uses the historical audio policy only while
    /// replaying operations recorded before Goat sound preparation existed.
    pub(crate) legacy_goat_audio: bool,
    /// The restore candidate suppresses the Wind sound only during operations
    /// recorded before source-49 preparation and termination were joined.
    pub(crate) legacy_wind_audio: bool,
    /// Preserve the historical missing building-distance producer during replay.
    pub(crate) legacy_building_audio: bool,
    /// Retain the earlier raw-slot switch target policy only while replaying its recorded prefix.
    pub(crate) legacy_switch_occupancy: bool,
    /// Preserve old root-only Worm health binding during a recorded prefix.
    pub(crate) legacy_worm_body_health: bool,
    /// Reconstruct operations recorded with orientation-based launch/clearance.
    #[serde(default)]
    pub(crate) legacy_actor_collision_height: bool,
    /// Keep the former House demolition visit order inside recorded history.
    #[serde(default)]
    pub(crate) legacy_house_demolition_source_order: bool,
    /// Retain the pre-bridge sound journal while replaying older operations.
    pub(crate) legacy_economy_audio: bool,
    /// Retain the earlier Possession/claim sound policy during old replays.
    pub(crate) legacy_possession_audio: bool,
    /// Preserve historical Results writers only during the recorded prefix.
    pub(crate) legacy_source_results: bool,
    /// Recorded operations before source-ordered spell pickup dispatch.
    pub(crate) legacy_spell_pickup: bool,
    /// Historical Speed row awaiting one generation-checked arena publication.
    pub(crate) pending_spell_pickup_handoff: Option<crate::campaign::source_arena::SourceEntityHandle>,
    /// Recorded operations predating sub_57570 must retain their old hashes.
    pub(crate) legacy_objective_result: bool,
    pub(crate) legacy_authored_effect_tiers: bool,
    /// Historical operations retain the old Castle-revival music countdown.
    pub(crate) legacy_castle_revival_music: bool,
}

/// Mutable state and immutable reset baseline for one simulation generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignSession {
    pub definition: Arc<CampaignDefinition>,
    pub baseline: Arc<ResetState>,
    pub baseline_hash: ResetReceipt,
    pub state: CampaignState,
    pub generation: u64,
    pub(crate) replay_policy: ReplayPolicy,
}

impl CampaignSession {
    #[must_use]
    pub(crate) fn new(definition: CampaignDefinition, live: ResetState) -> Self {
        let definition = Arc::new(definition);
        let baseline = Arc::new(live.clone());
        let baseline_hash = ResetReceipt::from_state(&baseline);
        let scratch = live.reset_scratch(0, true);
        let mut state = CampaignState::new(live);
        state.scratch = scratch;
        Self {
            definition,
            baseline,
            baseline_hash,
            state,
            generation: 0,
            replay_policy: ReplayPolicy::default(),
        }
    }

    #[must_use]
    pub fn from_simulation(session: &Mc2Simulation) -> Self {
        session.session.clone()
    }

    /// Restore the mission baseline and invalidate derived presentation state.
    pub fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        let source_global = self.state.live.shared_spells.global_special_state();
        let hand_selection_flash_ticks = self.state.live.core.context.hand_selection_flash_ticks;
        let historical_hand_selection_flash = self.state.live.core.context.historical_hand_selection_flash;
        self.state.live.clone_from(&self.baseline);
        self.state.live.core.context.hand_selection_flash_ticks = hand_selection_flash_ticks;
        self.state.live.core.context.historical_hand_selection_flash = historical_hand_selection_flash;
        self.state.live.core.context.source_speed_index = 0; // ClearSettings_567C0, unlike carried A4/flash globals.
        self.state
            .live
            .shared_spells
            .apply_source_global_context(source_global);
        self.state.scratch = self.state.live.reset_scratch(self.generation, false);
    }

    /// Seal an intentional pre-generation configuration into the one shared
    /// reset baseline before the session is exposed to a client.
    pub(crate) fn rebase(&mut self) {
        self.baseline = Arc::new(self.state.live.clone());
        self.baseline_hash = ResetReceipt::from_state(&self.baseline);
    }
}

impl CampaignDefinition {
    pub(crate) fn collision_shapes(&self) -> crate::native_world::ParticleCollisionShapes<'_> {
        self.presentation.collision_shapes()
    }

    #[must_use]
    pub fn from_simulation(session: &Mc2Simulation) -> Self {
        (*session.session.definition).clone()
    }

    #[must_use]
    pub(crate) fn new(
        profile: FlightProfile,
        package_sha256: String,
        collision_masks: Option<CollisionMaskBank>,
        presentation: PresentationSelectors,
        source_terrain_graphics_flags: u32,
    ) -> Self {
        let collision_masks_present = collision_masks.is_some();
        let identity_receipt =
            Self::base_identity_receipt(profile, &package_sha256, collision_masks_present);
        Self {
            profile,
            package_sha256,
            source_terrain_graphics_flags,
            collision_masks_present,
            identity_receipt,
            speed_multipliers: crate::level_definition::SOURCE_SPEED_MULTIPLIERS,
            possession_properties: crate::level_definition::POSSESSION_PROPERTIES,
            fireball_properties: crate::level_definition::FIREBALL_PROPERTIES,
            morph_properties: crate::level_definition::MORPH_PROPERTIES,
            semantic_level: None,
            authored_creature_kinds: BTreeMap::new(),
            authored_creature_entities: BTreeMap::new(),
            initial_source_creatures: BTreeMap::new(),
            initial_bee_policies: BTreeMap::new(),
            initial_ground_properties: BTreeMap::new(),
            supplemental_castle_footprints: BTreeMap::new(),
            creature_models: BTreeMap::new(),
            authored_spells: BTreeMap::new(),
            spell_families: BTreeMap::new(),
            authored_buildings: BTreeMap::new(),
            authored_building_entities: BTreeMap::new(),
            initial_source_buildings: BTreeMap::new(),
            authored_scenery: BTreeMap::new(),
            authored_scenery_entities: BTreeMap::new(),
            initial_source_scenery: BTreeMap::new(),
            authored_items: BTreeMap::new(),
            authored_item_entities: BTreeMap::new(),
            initial_scroll_entities: BTreeMap::new(),
            authored_switches: BTreeMap::new(),
            authored_switch_entities: BTreeMap::new(),
            initial_source_switches: BTreeMap::new(),
            initial_source_switch_entities: BTreeMap::new(),
            authored_mechanics: BTreeMap::new(),
            initial_source_mechanics: BTreeMap::new(),
            authored_mechanic_entities: BTreeMap::new(),
            initial_source_mechanic_entities: BTreeMap::new(),
            standing_building_chains: BTreeMap::new(),
            rival_wizard_by_id: BTreeMap::new(),
            collision_masks,
            presentation,
        }
    }

    fn base_identity_receipt(
        profile: FlightProfile,
        package_sha256: &str,
        collision_masks_present: bool,
    ) -> CanonicalDigest {
        digest_with(|hasher| {
            hasher.update(package_sha256.as_bytes());
            hasher.update([0]);
            hasher.update([u8::from(collision_masks_present)]);
            hasher.update([u8::from(profile.cave_mode)]);
            hasher.update(profile.terrain_reference_height.to_le_bytes());
            hasher.update(profile.ground_clearance.to_le_bytes());
            hasher.update(profile.ceiling_clearance.to_le_bytes());
            hasher.update(profile.passive_vertical_step.to_le_bytes());
            hasher.update(profile.raw_word_0x10.to_le_bytes());
            hasher.update(profile.raw_word_0x12.to_le_bytes());
        })
    }

    pub(crate) fn bind_speed_multipliers(&mut self, multipliers: [i32; 3]) {
        self.speed_multipliers = multipliers;
        self.refresh_rule_identity();
    }

    /// Bind the family definition before resetting or replaying a session.
    pub(crate) fn bind_possession_properties(
        &mut self,
        properties: crate::level_definition::PossessionProperties,
    ) {
        self.possession_properties = properties;
        self.refresh_rule_identity();
    }

    pub(crate) fn bind_fireball_properties(
        &mut self,
        properties: crate::level_definition::FireballProperties,
    ) {
        self.fireball_properties = properties;
        self.refresh_rule_identity();
    }

    pub(crate) fn bind_morph_properties(
        &mut self,
        properties: crate::level_definition::MorphProperties,
    ) -> Result<(), &'static str> {
        properties.validate()?;
        self.morph_properties = properties;
        self.refresh_rule_identity();
        Ok(())
    }

    fn refresh_rule_identity(&mut self) {
        let base = Self::base_identity_receipt(
            self.profile,
            &self.package_sha256,
            self.collision_masks_present,
        );
        let speed_identity = if self.speed_multipliers == crate::level_definition::SOURCE_SPEED_MULTIPLIERS {
            base
        } else {
            digest_with(|hasher| {
                hasher.update(base.as_bytes());
                hasher.update(b"speed-multipliers-v1");
                for multiplier in self.speed_multipliers {
                    hasher.update(multiplier.to_le_bytes());
                }
            })
        };
        let possession_identity =
            if self.possession_properties == crate::level_definition::POSSESSION_PROPERTIES {
                speed_identity
            } else {
                digest_with(|hasher| {
                    hasher.update(speed_identity.as_bytes());
                    hasher.update(b"possession-properties-v1");
                    for tier in self.possession_properties.tiers {
                        hasher.update(tier.power.to_le_bytes());
                        hasher.update(tier.cooldown.to_le_bytes());
                        hasher.update(tier.castle_mana_required.to_le_bytes());
                        hasher.update(tier.mana_cost.to_le_bytes());
                        hasher.update([tier.source_life]);
                    }
                    for value in [
                        self.possession_properties.projectile_speed,
                        self.possession_properties.projectile_lifetime,
                        self.possession_properties.basic_aim_distance,
                        self.possession_properties.tiered_aim_distance,
                    ] {
                        hasher.update(value.to_le_bytes());
                    }
                })
            };
        let fireball_identity =
            if self.fireball_properties == crate::level_definition::FIREBALL_PROPERTIES {
                possession_identity
            } else {
                digest_with(|hasher| {
                    hasher.update(possession_identity.as_bytes());
                    hasher.update(b"fireball-properties-v1");
                    for tier in self.fireball_properties.tiers {
                        hasher.update(tier.power.to_le_bytes());
                        hasher.update(tier.cooldown.to_le_bytes());
                        hasher.update(tier.castle_mana_required.to_le_bytes());
                        hasher.update(tier.mana_cost.to_le_bytes());
                        hasher.update([tier.font_type, tier.source_life]);
                    }
                    for value in [
                        self.fireball_properties.projectile_speed,
                        self.fireball_properties.projectile_lifetime,
                        self.fireball_properties.aim_distance,
                    ] {
                        hasher.update(value.to_le_bytes());
                    }
                    hasher.update(self.fireball_properties.render_index.to_le_bytes());
                    hasher.update(self.fireball_properties.local_render_index.to_le_bytes());
                })
            };
        self.identity_receipt = if self.morph_properties == crate::level_definition::MORPH_PROPERTIES {
            fireball_identity
        } else {
            digest_with(|hasher| {
                hasher.update(fireball_identity.as_bytes());
                hasher.update(b"morph-properties-v1");
                for tier in self.morph_properties.tiers {
                    hasher.update(tier.day_product.as_str().as_bytes());
                    hasher.update([0]);
                    hasher.update(tier.night_cave_product.as_str().as_bytes());
                    hasher.update([0]);
                }
            })
        };
    }

    pub(crate) fn bind_semantic_level(&mut self, bindings: SemanticLevelBindings) {
        self.semantic_level = Some(bindings.level);
        self.authored_creature_kinds = bindings.authored_creature_kinds;
        self.authored_creature_entities = bindings.authored_creature_entities;
        self.initial_source_creatures = bindings.initial_source_creatures;
        self.creature_models = bindings.creature_models;
        self.authored_spells = bindings.authored_spells;
        self.spell_families = bindings.spell_families;
        self.authored_buildings = bindings.authored_buildings;
        self.authored_building_entities = bindings.authored_building_entities;
        self.initial_source_buildings = bindings.initial_source_buildings;
        self.authored_scenery = bindings.authored_scenery;
        self.authored_scenery_entities = bindings.authored_scenery_entities;
        self.initial_source_scenery = bindings.initial_source_scenery;
        self.authored_items = bindings.authored_items;
        self.authored_item_entities = bindings.authored_item_entities;
        self.authored_switches = bindings.authored_switches;
        self.authored_switch_entities = bindings.authored_switch_entities;
        self.initial_source_switches = bindings.initial_source_switches;
        self.initial_source_switch_entities = bindings.initial_source_switch_entities;
        self.authored_mechanics = bindings.authored_mechanics;
        self.initial_source_mechanics = bindings.initial_source_mechanics;
        self.authored_mechanic_entities = bindings.authored_mechanic_entities;
        self.initial_source_mechanic_entities = bindings.initial_source_mechanic_entities;
        self.standing_building_chains = bindings.standing_building_chains;
        self.rival_wizard_by_id = bindings.rival_wizard_by_id;
    }

    pub(crate) fn wizard_classes(&self) -> crate::level_definition::WizardClasses {
        self.semantic_level.as_ref().map_or_else(Default::default, LevelDefinition::wizard_classes)
    }

    #[cfg(test)]
    pub(crate) fn configured_source_bindings_for_test(
        &self,
        level: LevelDefinition,
    ) -> SemanticLevelBindings {
        SemanticLevelBindings {
            level,
            authored_creature_kinds: self.authored_creature_kinds.clone(),
            authored_creature_entities: self.authored_creature_entities.clone(),
            initial_source_creatures: self.initial_source_creatures.clone(),
            creature_models: self.creature_models.clone(),
            authored_spells: self.authored_spells.clone(),
            spell_families: self.spell_families.clone(),
            authored_buildings: self.authored_buildings.clone(),
            authored_building_entities: self.authored_building_entities.clone(),
            initial_source_buildings: self.initial_source_buildings.clone(),
            authored_scenery: self.authored_scenery.clone(),
            authored_scenery_entities: self.authored_scenery_entities.clone(),
            initial_source_scenery: self.initial_source_scenery.clone(),
            authored_items: self.authored_items.clone(),
            authored_item_entities: self.authored_item_entities.clone(),
            authored_switches: self.authored_switches.clone(),
            authored_switch_entities: self.authored_switch_entities.clone(),
            initial_source_switches: self.initial_source_switches.clone(),
            initial_source_switch_entities: self.initial_source_switch_entities.clone(),
            authored_mechanics: self.authored_mechanics.clone(),
            initial_source_mechanics: self.initial_source_mechanics.clone(),
            authored_mechanic_entities: self.authored_mechanic_entities.clone(),
            initial_source_mechanic_entities: self.initial_source_mechanic_entities.clone(),
            standing_building_chains: self.standing_building_chains.clone(),
            rival_wizard_by_id: self.rival_wizard_by_id.clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn configure_item_source_for_test(
        &mut self,
        record: u16,
        id: LevelEntityId,
        kind: ItemKind,
        bindings: SemanticLevelBindings,
    ) -> Result<(), String> {
        if !matches!(kind, ItemKind::PassiveItem | ItemKind::RewardJar) {
            return Err(
                "configured item requires an enabled passive-item or reward-jar kind".into(),
            );
        }
        let mut expected = self.clone();
        expected.semantic_level = Some(bindings.level.clone());
        expected.authored_items.insert(record, kind);
        expected.authored_item_entities.insert(record, id);
        let mut configured = self.clone();
        configured.bind_semantic_level(bindings);
        if configured != expected {
            return Err("configured item must preserve every original runtime binding".into());
        }
        *self = configured;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn configure_portal_source_for_test(
        &mut self,
        bindings: SemanticLevelBindings,
    ) -> Result<(), String> {
        let mut expected = self.clone();
        expected.semantic_level = Some(bindings.level.clone());
        let mut configured = self.clone();
        configured.bind_semantic_level(bindings);
        if configured != expected {
            return Err(
                "configured portal pair must preserve every original runtime binding".into(),
            );
        }
        *self = configured;
        Ok(())
    }

    /// The package descriptor has validated the retained authored pair; all
    /// source-to-semantic identity maps remain this definition's original maps.
    pub(crate) fn adopt_authored_portal_level(&mut self, level: LevelDefinition) {
        self.semantic_level = Some(level);
    }

    pub(crate) fn replace_semantic_level(
        &mut self,
        level: LevelDefinition,
    ) -> std::result::Result<(), String> {
        let current = self
            .semantic_level
            .as_ref()
            .ok_or_else(|| "runtime definition has no semantic level to replace".to_owned())?;
        level.verify_session_reset_variant_of(current)?;
        let mut authored_spells = self.authored_spells.clone();
        authored_spells.retain(|record, _| usize::from(*record)
            < crate::mission_content::authored_feature::AUTHORED_FEATURE_COUNT);
        let mut spell_families = self.spell_families.clone();
        for placement in super::spell_placements::hosted_records(&level) {
            let (record, _, kind) = placement?;
            let family = super::mc2_spell_catalog::mc2_spell_family(kind)
                .ok_or("hosted spell has no original class-15 family")?;
            authored_spells.insert(record, kind);
            spell_families.insert(kind, family);
        }
        self.authored_spells = authored_spells;
        self.spell_families = spell_families;
        self.semantic_level = Some(level);
        Ok(())
    }

    #[must_use]
    pub fn semantic_level(&self) -> Option<&LevelDefinition> {
        self.semantic_level.as_ref()
    }

    #[must_use]
    pub(crate) const fn source_terrain_graphics_flags(&self) -> u32 {
        self.source_terrain_graphics_flags
    }

    pub(crate) fn authored_goat_properties(&self, record: u16) -> Option<sim_definition::authored_world::AuthoredGoatProperties> {
        let id = self.authored_creature_entities.get(&record)?;
        self.semantic_level.as_ref()?.owner_goat_properties(id)
    }

    pub(crate) fn initial_bee_policy(
        &self,
        handle: SourceEntityHandle,
    ) -> Option<crate::level_definition::BeeClassBinding> {
        let &(generation, policy) = self.initial_bee_policies.get(&handle.source_slot)?;
        (generation == handle.generation).then_some(policy)
    }

    pub(crate) fn authored_bee_policy(
        &self,
        record: u16,
    ) -> Option<crate::level_definition::BeeClassBinding> {
        let id = self.authored_creature_entities.get(&record)?;
        self.semantic_level.as_ref()?.owner_bee_policy(id)
    }

    pub(crate) fn authored_creature_max_life(&self, authored_record: u16) -> Option<u32> {
        let entity_id = self.authored_creature_entities.get(&authored_record)?;
        self.semantic_level
            .as_ref()?
            .entity(entity_id)?
            .creature_health()
            .map(|health| health.max_life())
    }

    pub(crate) fn authored_creature_class(
        &self,
        authored_record: u16,
    ) -> Option<&sim_definition::authored_class::AuthoredCreatureClass> {
        let entity = self.authored_creature_entities.get(&authored_record)?;
        self.semantic_level.as_ref()?.owner_creature_classes()?.assigned(entity)
    }

    pub(crate) fn ground_properties_for_source(
        &self,
        arena: &super::source_arena::SourceArena,
        source_slot: u16,
    ) -> Option<sim_definition::authored_class::AuthoredGroundCreatureProperties> {
        use super::source_arena::CreatureRootOrigin;
        let level = self.semantic_level.as_ref()?;
        level.owner_creature_classes()?;
        let row = arena.entities.get(usize::from(source_slot))?;
        let identity = arena.raw_creature_identity(row, &self.initial_source_creatures)?;
        match identity.origin {
            CreatureRootOrigin::InitialPackage => {
                let (generation, properties) = *self.initial_ground_properties.get(&source_slot)?;
                (generation == identity.handle.generation).then_some(properties)
            }
            CreatureRootOrigin::AuthoredRecord { authored_record } => {
                self.authored_creature_class(authored_record)?.ground_properties()
            }
            CreatureRootOrigin::HostedPlacement { ordinal } => {
                let placement = level.hosted_placements().nth(usize::from(ordinal))?;
                level.owner_ground_properties(placement.id())
            }
            _ => None,
        }
    }

    pub(crate) fn authored_creature_target_stages(&self, authored_record: u16) -> Vec<(usize, i8)> {
        let Some(entity_id) = self.authored_creature_entities.get(&authored_record) else {
            return Vec::new();
        };
        self.semantic_level.as_ref().map_or_else(Vec::new, |level| {
            level
                .objectives()
                .iter()
                .enumerate()
                .filter_map(|(index, objective)| match objective.condition() {
                    crate::level_definition::ObjectiveCondition::TargetDeath(target)
                        if &target == entity_id =>
                    {
                        Some((index, 1))
                    }
                    crate::level_definition::ObjectiveCondition::TargetDeathWithoutFont(target)
                        if &target == entity_id =>
                    {
                        Some((index, 2))
                    }
                    crate::level_definition::ObjectiveCondition::OwnedTargetAtLocation {
                        target,
                        ..
                    } if &target == entity_id => Some((index, 4)),
                    crate::level_definition::ObjectiveCondition::CollectedTarget(target)
                        if &target == entity_id =>
                    {
                        Some((index, 6))
                    }
                    _ => None,
                })
                .collect()
        })
    }

    pub(crate) fn standing_building_chain(&self, objective_id: &LevelObjectiveId) -> Option<&[u8]> {
        self.standing_building_chains
            .get(objective_id)
            .map(AsRef::as_ref)
    }

    pub(crate) fn rival_wizard_entity(&self, id: &RivalWizardId) -> Option<u16> {
        self.rival_wizard_by_id.get(id).copied()
    }

    #[cfg(test)]
    pub(crate) fn replace_rival_wizard_binding_for_test(
        &mut self,
        id: RivalWizardId,
        entity_index: u16,
    ) {
        self.rival_wizard_by_id.insert(id, entity_index);
    }

    pub(crate) fn authored_creature_bindings(&self) -> &BTreeMap<u16, CreatureKind> {
        &self.authored_creature_kinds
    }

    pub(crate) fn initial_creature_bindings(&self) -> &BTreeMap<u16, CreatureKind> {
        &self.initial_source_creatures
    }

    pub(crate) fn creature_model(&self, kind: CreatureKind) -> Option<u8> {
        self.creature_models.get(&kind).copied().or_else(|| {
            let hosted = self.semantic_level.as_ref()?.hosted_placements().any(|row| {
                row.kind() == crate::level_definition::LevelEntityKind::Creature(kind)
            });
            if !hosted {
                return None;
            }
            (0..29).find(|model| {
                super::mc2_level_definition::Mc2LevelDefinition::creature_for_model(*model) == Some(kind)
            })
        })
    }

    pub(crate) fn spell_for_authored_record(&self, authored_record: u16) -> Option<SpellKind> {
        self.authored_spells.get(&authored_record).copied()
    }

    pub(crate) fn spell_family(&self, kind: SpellKind) -> Option<u8> {
        self.spell_families.get(&kind).copied()
    }

    pub(crate) fn building_for_authored_record(
        &self,
        authored_record: u16,
    ) -> Option<BuildingKind> {
        self.authored_buildings.get(&authored_record).copied()
    }

    pub(crate) fn authored_house_life_mana_scalar(&self, authored_record: u16) -> Option<u16> {
        let entity_id = self.authored_building_entities.get(&authored_record)?;
        self.semantic_level
            .as_ref()?
            .entity(entity_id)?
            .house_construction()
            .map(|config| config.life_mana_scalar())
    }

    pub(crate) fn authored_house_construction_visits(&self, authored_record: u16) -> Option<u16> {
        let entity_id = self.authored_building_entities.get(&authored_record)?;
        self.semantic_level
            .as_ref()?
            .entity(entity_id)?
            .house_construction()
            .map(|config| config.construction_visits())
    }

    pub(crate) fn building_for_initial_source_slot(
        &self,
        source_slot: u16,
    ) -> Option<BuildingKind> {
        self.initial_source_buildings.get(&source_slot).copied()
    }

    pub(crate) fn scenery_for_authored_record(&self, authored_record: u16) -> Option<SceneryKind> {
        self.authored_scenery.get(&authored_record).copied()
    }

    pub(crate) fn scenery_for_initial_source_slot(&self, source_slot: u16) -> Option<SceneryKind> {
        self.initial_source_scenery.get(&source_slot).copied()
    }

    pub(crate) fn item_for_authored_record(&self, authored_record: u16) -> Option<ItemKind> {
        self.authored_items.get(&authored_record).copied()
    }

    pub(crate) fn item_entity_for_authored_record(
        &self,
        authored_record: u16,
    ) -> Option<&LevelEntityId> {
        self.authored_item_entities.get(&authored_record)
    }

    pub(crate) fn authored_experience_scroll_award(&self, authored_record: u16) -> Option<u32> {
        let entity_id = self.authored_item_entities.get(&authored_record)?;
        self.experience_scroll_award(entity_id)
    }

    pub(crate) fn bind_initial_scroll_entities(&mut self, entities: BTreeMap<u16, LevelEntityId>) {
        self.initial_scroll_entities = entities;
    }

    pub(crate) fn initial_experience_scroll_award(&self, source_slot: u16) -> Option<i32> {
        let entity = self.initial_scroll_entities.get(&source_slot)?;
        i32::try_from(self.experience_scroll_award(entity)?).ok()
    }

    fn experience_scroll_award(&self, entity_id: &LevelEntityId) -> Option<u32> {
        self.semantic_level
            .as_ref()?
            .entity(entity_id)?
            .experience_scroll()
            .map(|config| config.experience_award())
    }

    pub(crate) fn switch_for_authored_record(&self, authored_record: u16) -> Option<SwitchKind> {
        self.authored_switches.get(&authored_record).copied()
    }

    pub(crate) fn authored_switch_overlap_extent(&self, authored_record: u16) -> Option<u16> {
        let entity_id = self.authored_switch_entities.get(&authored_record)?;
        self.semantic_level
            .as_ref()?
            .entity(entity_id)?
            .switch_overlap()
            .map(|config| config.overlap_extent_tiles())
    }

    pub(crate) fn switch_for_initial_source_slot(&self, source_slot: u16) -> Option<SwitchKind> {
        self.initial_source_switches.get(&source_slot).copied()
    }

    pub(crate) fn switch_countdown_arming_ticks(
        &self,
        authored_record: Option<u16>,
        source_slot: u16,
    ) -> Option<u32> {
        let entity_id = if let Some(record) = authored_record {
            self.authored_switch_entities.get(&record)?
        } else {
            self.initial_source_switch_entities.get(&source_slot)?
        };
        self.semantic_level
            .as_ref()?
            .entity(entity_id)?
            .absence_countdown()
            .map(|config| config.arming_ticks())
    }

    pub(crate) fn mechanic_for_authored_record(
        &self,
        authored_record: u16,
    ) -> Option<MechanicKind> {
        self.authored_mechanics.get(&authored_record).copied()
    }

    pub(crate) fn mechanic_for_initial_source_slot(
        &self,
        source_slot: u16,
    ) -> Option<MechanicKind> {
        self.initial_source_mechanics.get(&source_slot).copied()
    }

    pub(crate) fn scenery_entity_for_authored_record(
        &self,
        authored_record: u16,
    ) -> Option<&LevelEntityId> {
        self.authored_scenery_entities.get(&authored_record)
    }

    pub(crate) fn mechanic_entity_for_authored_record(
        &self,
        authored_record: u16,
    ) -> Option<&LevelEntityId> {
        self.authored_mechanic_entities.get(&authored_record)
    }

    pub(crate) fn mechanic_entity_for_initial_source_slot(
        &self,
        source_slot: u16,
    ) -> Option<&LevelEntityId> {
        self.initial_source_mechanic_entities.get(&source_slot)
    }
}

impl ResetState {
    #[must_use]
    pub fn from_simulation(session: &Mc2Simulation) -> Self {
        session.campaign_state().live.clone()
    }
}

/// Encode the reset carrier using fixed-width, versioned bytes.  Every field
/// is represented by one of the eight ordered domain receipts; no Rust layout
/// bytes, map iteration order, pointers, or scratch state enter the result.
#[must_use]
pub fn encode_reset_v1(state: &ResetState) -> Vec<u8> {
    let mut bytes = vec![0; RESET_V1_ENCODED_LEN];
    encode_reset_v1_into(state, &mut bytes).expect("fixed reset receipt buffer fits");
    bytes
}

/// Capacity-checked form used by the failure-atomicity gate.  It performs no
/// mutation before proving that the complete fixed-size receipt fits.
pub fn encode_reset_v1_into(
    state: &ResetState,
    output: &mut [u8],
) -> Result<usize, EncodeResetError> {
    if output.len() < RESET_V1_ENCODED_LEN {
        return Err(EncodeResetError::OutputTooSmall {
            required: RESET_V1_ENCODED_LEN,
            capacity: output.len(),
        });
    }
    let mut cursor = 0;
    output[cursor..cursor + RESET_V1_MAGIC.len()].copy_from_slice(&RESET_V1_MAGIC);
    cursor += RESET_V1_MAGIC.len();
    output[cursor..cursor + 2].copy_from_slice(&RESET_V1_VERSION.to_le_bytes());
    cursor += 2;
    output[cursor] = RESET_V1_COMPONENT_COUNT;
    cursor += 1;
    for (tag, digest) in reset_component_digests(state).into_iter().enumerate() {
        output[cursor] = u8::try_from(tag).expect("reset component tag fits u8");
        cursor += 1;
        output[cursor..cursor + 32].copy_from_slice(&digest.as_bytes());
        cursor += 32;
    }
    Ok(cursor)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncodeResetError {
    OutputTooSmall { required: usize, capacity: usize },
}

/// A rejected transactional outer turn. Every variant is detected before the
/// candidate replaces the live session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CampaignStepError {
    StaleGeneration {
        expected: u64,
        actual: u64,
    },
    InvalidLocalPlayerBinding {
        slot: u8,
        expected_entity: u16,
        actual_entity: Option<u16>,
    },
    Encode(EncodeResetError),
}

#[must_use]
fn reset_component_digests(
    state: &ResetState,
) -> [CanonicalDigest; RESET_V1_COMPONENT_COUNT as usize] {
    [
        digest_flight(&state.core.state),
        digest_live_source_arena(&state.arena),
        digest_terrain(&state.terrain),
        digest_players_and_runtime(&state.core),
        digest_source_sidecars(state),
        digest_source_rng_inputs(state.arena.global_rng, &state.terrain, &state.arena),
        digest_objectives(&state.core.runtime.objective_state),
        state.core.effect_journal.receipt(),
    ]
}

#[must_use]
fn digest_flight(flight: &FlightState) -> CanonicalDigest {
    digest_with(|hasher| hasher.update(state_hash(flight).to_le_bytes()))
}

#[must_use]
fn digest_live_source_arena(arena: &SourceArena) -> CanonicalDigest {
    digest_with(|hasher| {
        append_len(hasher, arena.entities().len());
        for entity in arena.entities() {
            append_len(hasher, entity.record_bytes().len());
            hasher.update(entity.record_bytes());
        }
        hasher.update(arena.topology().receipt.as_bytes());
        if !arena.effects.death_burst_origins().is_empty() {
            hasher.update(b"source-death-burst-provenance-v1");
            append_len(hasher, arena.effects.death_burst_origins().len());
            for (&slot, &(generation, parent)) in arena.effects.death_burst_origins() {
                hasher.update(slot.to_le_bytes());
                hasher.update(generation.to_le_bytes());
                hasher.update(parent.to_le_bytes());
            }
        }
        if !arena.dynamic_lighting_enabled
            || arena.dynamic_lighting != crate::dynamic_lighting::DynamicLightingState::reset()
        {
            hasher.update(b"source-dynamic-lighting-v1");
            hasher.update([u8::from(arena.dynamic_lighting_enabled)]);
            hasher.update(arena.dynamic_lighting.hash_v1().to_le_bytes());
        }
    })
}

#[must_use]
fn digest_terrain(terrain: &SessionTerrain) -> CanonicalDigest {
    digest_with(|hasher| {
        hasher.update(terrain.deterministic_hash().to_le_bytes());
        hasher.update(terrain.terrain_rng().to_le_bytes());
        hasher.update(terrain.mutation_sequence().to_le_bytes());
    })
}

#[must_use]
fn digest_players_and_runtime(state: &CanonicalRuntimeState) -> CanonicalDigest {
    digest_with(|hasher| {
        append_len(hasher, state.players.len());
        for player in &state.players {
            append_len(hasher, player.record_bytes().len());
            hasher.update(player.record_bytes());
            player.append_omitted_state_hash(hasher);
            if player.projectile_attempts != 0 || player.projectile_hits != 0 {
                hasher.update(b"source-projectile-accuracy-v1");
                hasher.update(player.projectile_attempts.to_le_bytes());
                hasher.update(player.projectile_hits.to_le_bytes());
            }
        }
        append_len(hasher, state.runtime.bytes().len());
        hasher.update(state.runtime.bytes());
        hasher.update(digest_flight_context(&state.context).as_bytes());
        state.hash_coop(hasher);
    })
}

#[must_use]
fn digest_flight_context(context: &FlightContext) -> CanonicalDigest {
    digest_with(|hasher| {
        append_option_spell_holder(hasher, context.tether.holder);
        append_option_tether_target(hasher, context.tether.target);
        append_option_spell_holder(hasher, context.speed_spell_holder);
        append_option_flight_effects(hasher, context.effects.as_ref());
        append_option_spell_fire(hasher, context.spell_fire.as_ref());
        append_len(hasher, context.events.len());
        for event in &context.events {
            append_flight_event(hasher, *event);
        }
        hasher.update([u8::from(context.chat_clear_requested)]);
        if context.hand_selection_flash_ticks != [0; 2] {
            hasher.update(b"source-hand-selection-flash-v1");
            hasher.update(context.hand_selection_flash_ticks);
        }
        if context.source_speed_index != 0 {
            hasher.update(b"source-game-speed-v1");
            hasher.update([context.source_speed_index]);
        }
    })
}

fn append_option_spell_holder(hasher: &mut Sha256, holder: Option<crate::SpellHolder>) {
    match holder {
        Some(holder) => {
            hasher.update([1]);
            append_spell_holder(hasher, holder);
        }
        None => hasher.update([0]),
    }
}

fn append_spell_holder(hasher: &mut Sha256, holder: crate::SpellHolder) {
    hasher.update(holder.entity_index.to_le_bytes());
    hasher.update(holder.active_value.to_le_bytes());
}

fn append_option_tether_target(hasher: &mut Sha256, target: Option<TetherTarget>) {
    match target {
        Some(target) => {
            hasher.update([1]);
            hasher.update(target.entity_index.to_le_bytes());
            append_position(hasher, target.position);
            hasher.update(target.life.to_le_bytes());
            hasher.update(target.mana.to_le_bytes());
            hasher.update(target.mana_regen.to_le_bytes());
            hasher.update(target.life_regen.to_le_bytes());
        }
        None => hasher.update([0]),
    }
}

fn append_option_flight_effects(
    hasher: &mut Sha256,
    effects: Option<&crate::FlightEffectsContext>,
) {
    match effects {
        Some(effects) => {
            hasher.update([1]);
            hasher.update(effects.global_rng.to_le_bytes());
            hasher.update([
                effects.timing_salt,
                effects.local_player_index,
                effects.palette_submode,
                effects.move_speed_flag,
            ]);
            match effects.periodic_spell_effect {
                Some(effect) => hasher.update([1, effect]),
                None => hasher.update([0]),
            }
        }
        None => hasher.update([0]),
    }
}

fn append_option_spell_fire(hasher: &mut Sha256, fire: Option<&SpellFireContext>) {
    match fire {
        Some(fire) => {
            hasher.update([1]);
            hasher.update(fire.left_holder_index.to_le_bytes());
            hasher.update(fire.right_holder_index.to_le_bytes());
            hasher.update(fire.selected_holder_index.to_le_bytes());
            hasher.update([
                fire.left_subspell_index.cast_unsigned(),
                fire.right_subspell_index.cast_unsigned(),
                fire.selected_spell_ui_index,
                fire.selected_subspell_index.cast_unsigned(),
                fire.spell_menu_stage,
            ]);
            for holder in fire.enabled_holder_indices {
                hasher.update(holder.to_le_bytes());
            }
            hasher.update(fire.spell_hand_eligibility);
            hasher.update(fire.spell_toolbar_slots);
            for tier in fire.family_selected_tiers {
                hasher.update([tier.cast_unsigned()]);
            }
            for experience in fire.spell_experience {
                hasher.update(experience.to_le_bytes());
            }
            for level in fire.spell_levels {
                hasher.update([level.cast_unsigned()]);
            }
            append_spell_caster(hasher, fire.caster);
            append_len(hasher, fire.holders.len());
            for holder in &fire.holders {
                append_activation_holder(hasher, *holder);
            }
            append_len(hasher, fire.accepted_models.len());
            hasher.update(&fire.accepted_models);
            hasher.update([u8::from(fire.help_enabled)]);
        }
        None => hasher.update([0]),
    }
}

fn append_spell_caster(hasher: &mut Sha256, caster: SpellCasterState) {
    hasher.update(caster.entity_index.to_le_bytes());
    hasher.update([caster.model]);
    hasher.update(caster.mana.to_le_bytes());
    hasher.update(caster.control_flags.to_le_bytes());
    hasher.update([caster.player_color_index, caster.control_mode]);
}

fn append_activation_holder(hasher: &mut Sha256, holder: SpellActivationHolder) {
    hasher.update(holder.entity_index.to_le_bytes());
    hasher.update([holder.model, holder.level_gate.cast_unsigned()]);
    hasher.update(holder.active_value.to_le_bytes());
    hasher.update(holder.activation_value.to_le_bytes());
    hasher.update(holder.mana_cost.to_le_bytes());
    hasher.update([holder.action_marker.cast_unsigned()]);
}

fn append_flight_event(hasher: &mut Sha256, event: FlightEvent) {
    match event {
        FlightEvent::PrepareSound {
            entity_index,
            player_index,
            sound_id,
            ..
        } => {
            hasher.update([0]);
            hasher.update(entity_index.to_le_bytes());
            hasher.update(player_index.to_le_bytes());
            hasher.update(sound_id.to_le_bytes());
        }
        FlightEvent::EndLoop {
            entity_index,
            player_index,
            sound_id,
            ..
        } => {
            hasher.update([1]);
            hasher.update(entity_index.to_le_bytes());
            hasher.update(player_index.to_le_bytes());
            hasher.update(sound_id.to_le_bytes());
        }
        FlightEvent::UpdateMusic {
            mode,
            timer_multiplier,
        } => hasher.update([2, mode, timer_multiplier]),
        FlightEvent::RequestSpellActivation {
            source,
            holder_entity_index,
            direction_mask,
        } => {
            hasher.update([3, spell_fire_source_tag(source)]);
            hasher.update(holder_entity_index.to_le_bytes());
            hasher.update(direction_mask.to_le_bytes());
        }
        FlightEvent::ShowHelpHint { hint_index, state } => {
            hasher.update([4]);
            hasher.update(hint_index.to_le_bytes());
            hasher.update([state]);
        }
        FlightEvent::CloseHelpPopup => hasher.update([5]),
    }
}

const fn spell_fire_source_tag(source: SpellFireSource) -> u8 {
    match source {
        SpellFireSource::Left => 0,
        SpellFireSource::Right => 1,
        SpellFireSource::Selected => 2,
    }
}

fn append_position(hasher: &mut Sha256, position: crate::Position) {
    hasher.update(position.x.to_le_bytes());
    hasher.update(position.y.to_le_bytes());
    hasher.update(position.z.to_le_bytes());
}

#[must_use]
fn digest_source_sidecars(state: &ResetState) -> CanonicalDigest {
    digest_with(|hasher| {
        append_string(
            hasher,
            &state.shared_spells.reset_hash_with_terrain(&state.terrain),
        );
        append_string(
            hasher,
            &state.arena.reset_hash_with_terrain(&state.terrain),
        );
        append_string(hasher, &state.ordinary.reset_hash());
        append_string(hasher, &state.mission.state_hash());
        state.source_animations.hash_into(hasher);
        hasher.update(b"source-motion-v1");
        append_position(
            hasher,
            crate::FlightWorld::source_predicted_position(&state.terrain),
        );
        append_len(hasher, state.goats.goats().len());
        append_len(hasher, state.bad_stones.len());
        state.rival_wizards.hash_into(hasher, &state.arena.entities);
        state.player_visibility.hash_into(
            hasher,
            &state.arena,
            &state.core.players[usize::from(state.core.runtime.local_player_slot)],
        );
        digest_outer_reset_state(hasher, state);
    })
}

fn digest_outer_reset_state(hasher: &mut Sha256, state: &ResetState) {
    state.debug_cheats.hash(hasher);
    if state.source_setting_30.value() != 0 {
        hasher.update(b"source-setting-30-v1");
        hasher.update([state.source_setting_30.value()]);
    }
    if state.source_frame_timing_index != 0 {
        hasher.update(b"level2-source-frame-timing-index-v1");
        hasher.update([state.source_frame_timing_index]);
    }
    let rebuilt_model45 = state.arena.rebuilt_model45_building_selectors();
    if state.source_model45_building_selectors != rebuilt_model45 {
        hasher.update(b"level2-source-model45-building-selectors-v1");
        append_len(hasher, state.source_model45_building_selectors.len());
        hasher.update(&state.source_model45_building_selectors);
    }
    hasher.update(state.player_pending_damage.to_le_bytes());
    hasher.update(state.player_protection_ticks.to_le_bytes());
    hasher.update(state.player_pending_attacker.to_le_bytes());
    hasher.update(state.player_life.to_le_bytes());
    hasher.update([state.player_menu_state]);
    digest_source_menu_state(hasher, state);
    hasher.update(b"level2-player-death-notification-v1");
    state.player_lifecycle_notifications.append_hash(hasher);
    state.player_spawn_positions.append_hash(hasher);
    digest_level_exit_sequence(hasher, state.level_exit);
    hasher.update([
        u8::from(state.activation.group8),
        state.selected_objective_stage_state,
        state.objective_pause,
        u8::from(state.objective_done),
    ]);
    for set in [
        &state.activation.mana_attraction,
        &state.activation.model13,
        &state.activation.bees,
        &state.activation.switch_producers,
        &state.activation.model32,
        &state.activation.model76,
        &state.activation.model22,
        &state.activation.model39,
        &state.activation.model6,
        &state.activation.model59,
        &state.activation.model53,
        &state.activation.model1,
        &state.activation.model17,
        &state.activation.class14,
        &state.activation.tree,
        &state.activation.class5,
        &state.activation.model45,
        &state.activation.consumed,
    ] {
        append_len(hasher, set.len());
        for value in set {
            hasher.update(value.to_le_bytes());
        }
    }
    append_len(hasher, state.imported_switch_roots.len());
    for root in &state.imported_switch_roots {
        hasher.update(root.source_slot.to_le_bytes());
        hasher.update(root.authored_index.to_le_bytes());
        hasher.update([root.model, root.phase, root.cooldown]);
        hasher.update(root.target_group.to_le_bytes());
        hasher.update(root.word_10.to_le_bytes());
        append_position(hasher, root.position);
        hasher.update([u8::from(root.drawing_enabled), u8::from(root.active)]);
    }
    match state.level2_group10_switch25 {
        Some(switch) => {
            hasher.update([1, switch.phase]);
            hasher.update(switch.source_slot.to_le_bytes());
            hasher.update(switch.authored_index.to_le_bytes());
            hasher.update(switch.target_group.to_le_bytes());
            append_position(hasher, switch.position);
        }
        None => hasher.update([0]),
    }
}

pub(crate) fn digest_source_menu_state(hasher: &mut Sha256, state: &ResetState) {
    let result = state.source_player_result;
    // Preserve the established local result hash while also observing literal
    // sub_28EC0 changes to the next player's complete header. Local word[1]
    // remains the same authoritative view consumed below.
    if result.raw_headers().iter().enumerate().any(|(slot, header)| {
        let omitted = if slot == usize::from(result.source_player_slot()) {
            *header & 0xffff
        } else {
            *header
        };
        omitted != 0
    }) {
        hasher.update(b"source-player-headers-v1");
        hasher.update(result.source_player_slot().to_le_bytes());
        for header in result.raw_headers() {
            hasher.update(header.to_le_bytes());
        }
    }
    if result.raw_word() != 0 || state.source_menu_admission.is_some() {
        hasher.update(b"source-menu-result-v1");
        hasher.update(result.source_player_slot().to_le_bytes());
        hasher.update(result.raw_word().to_le_bytes());
        if let Some(admission) = state.source_menu_admission {
            use sim_session::AbandonAction;
            let action = match admission.action {
                AbandonAction::ToggleGameplayMap => 0,
                AbandonAction::OpenAbandonConfirmation => 1,
                AbandonAction::ConfirmAbandon => 2,
                AbandonAction::CancelAbandonConfirmation => 3,
                AbandonAction::OpenSpellMenu => 4,
                AbandonAction::CloseSpellMenu => 5,
                AbandonAction::ShowPlayerInformation => 6,
                AbandonAction::HidePlayerInformation => 7,
                AbandonAction::CloseGameplayMenus => 8,
            };
            hasher.update([
                1,
                action,
                u8::from(admission.admitted),
                u8::from(admission.map_open),
            ]);
            hasher.update(admission.tick.to_le_bytes());
        } else {
            hasher.update([0]);
        }
    }
}

pub(crate) fn digest_level_exit_sequence(hasher: &mut Sha256, exit: LevelExitSequence) {
    // Preserve the established default/reset bytes for every package that
    // has not started an exit. The additive tail is present only once the
    // shared action-12 sequence owns non-legacy state.
    hasher.update(b"level-exit-sequence-v1");
    hasher.update([u8::from(exit.active), u8::from(exit.complete), exit.phase]);
    hasher.update(exit.timer.to_le_bytes());
    hasher.update(exit.trigger_entity_index.to_le_bytes());
    hasher.update(exit.portal_entity_index.to_le_bytes());
    let legacy_only = LevelExitSequence {
        active: exit.active,
        complete: exit.complete,
        phase: exit.phase,
        timer: exit.timer,
        trigger_entity_index: exit.trigger_entity_index,
        portal_entity_index: exit.portal_entity_index,
        ordinary_exit_route: exit.ordinary_exit_route,
        ..LevelExitSequence::default()
    };
    if exit != legacy_only {
        hasher.update(b"level-exit-sequence-extension-v1");
        hasher.update([
            u8::from(exit.portal_valid),
            u8::from(exit.end_sequence),
            exit.player_status_flags,
            exit.palette_submode,
            exit.last_movement as u8,
            u8::from(exit.display_blank),
            exit.blur_mode,
            exit.result_code,
        ]);
        hasher.update(exit.camera_fov.to_le_bytes());
    }
    use crate::world::portals::OrdinaryExitRoute;
    match exit.ordinary_exit_route {
        OrdinaryExitRoute::CampaignMap => {}
        OrdinaryExitRoute::UnfinishedSecretContinuation => {
            hasher.update(b"ordinary-exit-secret-continuation-v1");
        }
        OrdinaryExitRoute::SecretReturnFromParentContinuation => {
            hasher.update(b"secret-return-parent-continuation-v1");
        }
    }
}

#[must_use]
fn digest_source_rng_inputs(
    global_state: u32,
    terrain: &SessionTerrain,
    arena: &SourceArena,
) -> CanonicalDigest {
    digest_with(|hasher| {
        hasher.update(global_state.to_le_bytes());
        hasher.update(terrain.terrain_rng().to_le_bytes());
        append_len(hasher, arena.entities().len());
        for entity in arena.entities() {
            hasher.update(entity.entity_rng.to_le_bytes());
        }
    })
}

#[must_use]
fn digest_objectives(objectives: &super::objectives::ObjectiveState) -> CanonicalDigest {
    digest_with(|hasher| {
        hasher.update([
            objectives.stage_index,
            objectives.objective_presentation_phase,
            objectives.objective_presentation_palette_mod,
            objectives.objective_textbox_ticks,
        ]);
        append_len(hasher, objectives.objectives.len());
        for objective in &objectives.objectives {
            hasher.update([
                objective.is_level_end,
                objective.text_selector,
                objective.done,
            ]);
            hasher.update(objective.stage_selectors);
        }
        objectives.append_collected_entity_hash(hasher);
        objectives.secret_announcement.append_hash(hasher);
    })
}

#[must_use]
pub(crate) fn digest_topology(links: &[SourceLink]) -> CanonicalDigest {
    digest_with(|hasher| {
        append_len(hasher, links.len());
        for link in links {
            hasher.update(link.source_slot.to_le_bytes());
            hasher.update(link.old_map_entity.to_le_bytes());
            hasher.update(link.next_entity.to_le_bytes());
            hasher.update([u8::from(link.active)]);
        }
    })
}

fn append_len(hasher: &mut Sha256, length: usize) {
    hasher.update(
        u32::try_from(length)
            .expect("campaign reset carrier length fits u32")
            .to_le_bytes(),
    );
}

fn append_string(hasher: &mut Sha256, value: &str) {
    append_len(hasher, value.len());
    hasher.update(value.as_bytes());
}

#[must_use]
fn digest_with(update: impl FnOnce(&mut Sha256)) -> CanonicalDigest {
    let mut hasher = Sha256::new();
    update(&mut hasher);
    CanonicalDigest(hasher.finalize().into())
}

#[must_use]
fn digest_bytes(bytes: &[u8]) -> CanonicalDigest {
    digest_with(|hasher| hasher.update(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_motion_scratch_is_reset_carried_and_hashed_outside_geometry() {
        use crate::FlightWorld;

        let mut simulation = level_two_session();
        let public_hash = simulation.campaign_state_hash();
        let receipt = ResetReceipt::from_state(&simulation.session.state.live);
        let original = simulation.session.state.live.clone();
        let candidate = original.clone();
        let geometry = digest_terrain(&candidate.terrain);
        let before = digest_source_sidecars(&candidate);
        candidate.terrain.set_source_predicted_position(crate::Position {
            x: 1234,
            y: 5678,
            z: -90,
        });
        assert_ne!(digest_source_sidecars(&candidate), before);
        assert_eq!(digest_source_sidecars(&original), before);
        assert_eq!(digest_terrain(&candidate.terrain), geometry);
        assert_eq!(
            candidate.clone().terrain.source_predicted_position(),
            crate::Position {
                x: 1234,
                y: 5678,
                z: -90,
            },
        );
        simulation.canonical_terrain().set_source_predicted_position(
            candidate.terrain.source_predicted_position(),
        );
        assert_ne!(simulation.campaign_state_hash(), public_hash);
        assert_ne!(ResetReceipt::from_state(&simulation.session.state.live), receipt);
        simulation.reset();
        assert_eq!(simulation.campaign_state_hash(), public_hash);
        assert_eq!(ResetReceipt::from_state(&simulation.session.state.live), receipt);
    }
    use crate::{PlayerCommand, Position, spells::castle::source::CastleTerrainUpdate};
    use std::path::PathBuf;

    fn level_two_fixture_path() -> PathBuf {
        std::env::var_os("MC_LEVEL2_PACKAGE_V5").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/l2-debug3.fJ3PaM/level2")
            },
            PathBuf::from,
        )
    }

    fn level_two_session() -> Mc2Simulation {
        crate::native_world::NativeWorld::inspect_level2(level_two_fixture_path())
            .expect("qualified Level 2 package")
            .level2_reset_session()
            .expect("qualified Level 2 session")
    }

    fn assert_canonical_receipt_matches_live(session: &Mc2Simulation) {
        let public_hash = session.campaign_state_hash();
        let terrain_hash = session.terrain_hash();
        let receipt = ResetReceipt::from_state(&session.session.state.live);
        assert_eq!(
            receipt.bytes(),
            encode_reset_v1(&session.session.state.live)
        );
        assert_eq!(session.campaign_state_hash(), public_hash);
        assert_eq!(session.terrain_hash(), terrain_hash);
    }

    #[test]
    fn source_arena_digest_carries_light_pool_and_admission_setting() {
        let session = level_two_session();
        let mut arena = session.source_arena().clone();
        let baseline = digest_live_source_arena(&arena);
        arena.dynamic_lighting_enabled = false;
        assert_ne!(digest_live_source_arena(&arena), baseline);
        arena.dynamic_lighting_enabled = true;
        assert_eq!(digest_live_source_arena(&arena), baseline);
        let entity_bytes = arena.entities().to_vec();
        assert!(
            arena
                .dynamic_lighting
                .admit(
                    true,
                    true,
                    session.state.entity_index,
                    session.state.position,
                    128,
                    1,
                    false,
                )
                .is_some()
        );
        assert_eq!(arena.entities(), entity_bytes);
        assert_ne!(digest_live_source_arena(&arena), baseline);
    }

    #[test]
    fn objective_collection_lists_are_runtime_carried_hashed_and_reset() {
        let mut session = level_two_session();
        assert_eq!(session.runtime().player_count, 2);
        let baseline_hash = session.campaign_state_hash();

        for player_slot in 0..8 {
            assert_eq!(
                session
                    .runtime()
                    .collected_entity_indices_for_player(player_slot),
                Some(&[0_i16; 8]),
                "source player slot {player_slot} starts with eight signed zero words"
            );
        }
        assert_eq!(
            session.runtime().collected_entity_indices_for_player(8),
            None,
            "an absent source player row must not be replaced with a default list"
        );

        session
            .session
            .state
            .live
            .core
            .runtime
            .objective_state
            .collected_entity_indices[1][7] = 42;
        assert_eq!(
            session
                .runtime()
                .collected_entity_indices_for_player(1)
                .map(|indices| indices[7]),
            Some(42)
        );
        assert_eq!(
            session.runtime().collected_entity_indices_for_player(0),
            Some(&[0_i16; 8]),
            "the source collection list belongs to its player row"
        );
        assert_ne!(
            session.campaign_state_hash(),
            baseline_hash,
            "a changed nonzero source collection word must affect canonical state"
        );

        session.reset();
        assert_eq!(
            session.runtime().collected_entity_indices_for_player(1),
            Some(&[0_i16; 8])
        );
        assert_eq!(session.campaign_state_hash(), baseline_hash);
    }

    #[test]
    fn cf04_omitted_field_is_detected() {
        let session = level_two_session();
        let reset = ResetState::from_simulation(&session);
        let receipt = ResetReceipt::from_state(&reset);
        assert_ne!(reset.core.effect_journal.receipt(), CanonicalDigest::zero());

        let mut omitted = encode_reset_v1(&reset);
        let journal_component_offset = RESET_V1_ENCODED_LEN - 32;
        omitted[journal_component_offset..].fill(0);
        assert_ne!(
            receipt.bytes(),
            omitted,
            "omitting the effect-journal field must change the canonical receipt"
        );
    }

    #[test]
    fn cf04_failed_capacity_does_not_change_observer() {
        let session = level_two_session();
        let reset = ResetState::from_simulation(&session);
        let campaign_state_hash = session.campaign_state_hash();
        let terrain_hash = session.terrain_hash();
        let mut undersized = vec![0_u8; RESET_V1_ENCODED_LEN - 1];
        assert_eq!(
            encode_reset_v1_into(&reset, &mut undersized),
            Err(EncodeResetError::OutputTooSmall {
                required: RESET_V1_ENCODED_LEN,
                capacity: RESET_V1_ENCODED_LEN - 1,
            })
        );
        assert_eq!(session.campaign_state_hash(), campaign_state_hash);
        assert_eq!(session.terrain_hash(), terrain_hash);
        assert_canonical_receipt_matches_live(&session);
    }

    #[test]
    fn cf05_terrain_single_owner_preserves_source_order_and_omega() {
        let mut session = level_two_session();
        let mut replay = level_two_session();

        // Choose a real, unmarked source cell with headroom so the collision
        // write is observable. The following material write overlaps it and
        // therefore makes the two source orders distinguishable.
        let (x, y, in_type) = {
            let terrain = session.canonical_terrain();
            let mut candidate = None;
            for y in 0..=u8::MAX {
                for x in 0..=u8::MAX {
                    let index = usize::from(x) + usize::from(y) * 256;
                    if terrain.planes().angles[index] & 0x80 == 0
                        && terrain.planes().ground_heights[index] < 200
                    {
                        candidate = Some((x, y, terrain.planes().terrain_types[index]));
                        break;
                    }
                }
                if candidate.is_some() {
                    break;
                }
            }
            candidate.expect("qualified terrain contains an unmarked cell with headroom")
        };
        let position = Position {
            x: u16::from(x) << 8,
            y: u16::from(y) << 8,
            z: 0,
        };
        let collision = CastleTerrainUpdate::AmbientCollision {
            position,
            height_delta: 1,
        };
        let material = CastleTerrainUpdate::AmbientMaterial {
            position,
            in_type,
            target_type: 20,
        };
        let apply = |session: &mut Mc2Simulation, update: CastleTerrainUpdate| {
            session
                .canonical_terrain_mut()
                .apply_ambient_update(update)
                .expect("qualified ambient terrain update");
        };

        apply(&mut session, collision);
        apply(&mut session, material);
        apply(&mut replay, collision);
        apply(&mut replay, material);
        assert_eq!(session.canonical_terrain(), replay.canonical_terrain());
        assert_eq!(session.terrain_hash(), replay.terrain_hash());
        assert_eq!(session.campaign_state_hash(), replay.campaign_state_hash());
        assert_canonical_receipt_matches_live(&session);

        // Reversing overlapping writes is not an equivalent terrain fold:
        // material marks the cell immutable, so a later collision write is
        // rejected by the same source-order guard.
        let mut reordered = level_two_session();
        apply(&mut reordered, material);
        apply(&mut reordered, collision);
        assert_ne!(reordered.canonical_terrain(), session.canonical_terrain());
        assert_ne!(
            reordered.campaign_state_hash(),
            session.campaign_state_hash()
        );

        let frame_zero = level_two_session();
        let frame_zero_hash = frame_zero.campaign_state_hash();
        let frame_zero_terrain_hash = frame_zero.terrain_hash();
        session.step_outer_turn(PlayerCommand::default(), 0);
        replay.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session.campaign_state_hash(), replay.campaign_state_hash());
        assert_eq!(session.terrain_hash(), replay.terrain_hash());
        session.reset();
        assert_eq!(session.campaign_state_hash(), frame_zero_hash);
        assert_eq!(session.terrain_hash(), frame_zero_terrain_hash);
        assert_eq!(session.canonical_terrain(), frame_zero.canonical_terrain());
    }

    #[test]
    fn cf05_stale_terrain_projection_cannot_feed_simulation() {
        let mut session = level_two_session();
        let mut control = session.clone();
        let baseline_hash = session.campaign_state_hash();
        let baseline_terrain_hash = session.terrain_hash();
        let mut stale_projection = session.canonical_terrain().clone();

        stale_projection
            .apply_ambient_update(CastleTerrainUpdate::AmbientCollision {
                position: Position { x: 0, y: 0, z: 0 },
                height_delta: 127,
            })
            .expect("stale projection mutation is locally valid");
        assert_ne!(stale_projection.deterministic_hash(), baseline_terrain_hash);
        assert_eq!(session.terrain_hash(), baseline_terrain_hash);

        // The stale copy is deliberately mutated but never passed back. The
        // real outer-turn route must read the canonical CampaignState field,
        // so it remains identical to a session that never created the copy.
        let session_evidence = session.step_outer_turn(PlayerCommand::default(), 0);
        let control_evidence = control.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session_evidence, control_evidence);
        assert_eq!(session.campaign_state_hash(), control.campaign_state_hash());
        assert_eq!(session.terrain_hash(), control.terrain_hash());
        assert_ne!(session.campaign_state_hash(), baseline_hash);
        assert_canonical_receipt_matches_live(&session);

        session.reset();
        control.reset();
        assert_eq!(session.campaign_state_hash(), baseline_hash);
        assert_eq!(session.terrain_hash(), baseline_terrain_hash);
        assert_eq!(session.canonical_terrain(), control.canonical_terrain());
    }

    #[test]
    fn cf07_rng_flight_player_runtime_cutover_preserves_order() {
        let mut session = level_two_session();
        let mut control = session.clone();
        let before_rng = session.cf07_rng_observation();
        let generation = session.campaign_state().scratch.validity_epoch;
        let command = PlayerCommand {
            flags: 1,
            ..PlayerCommand::default()
        };
        let mut output = vec![0_u8; RESET_V1_ENCODED_LEN];

        let control_evidence = control.step_outer_turn(command, 1);
        let (evidence, written) = session
            .step_outer_turn_transactional(generation, command, 1, &mut output)
            .expect("bounded candidate commits");
        assert_eq!(written, RESET_V1_ENCODED_LEN);
        assert_eq!(evidence, control_evidence);
        assert_eq!(session.campaign_state_hash(), control.campaign_state_hash());
        assert_eq!(session.state, control.state);
        assert_eq!(session.players(), control.players());
        assert_eq!(session.runtime(), control.runtime());
        assert_eq!(session.context, control.context);
        assert_eq!(
            output,
            encode_reset_v1(&ResetState::from_simulation(&session))
        );

        let after_rng = session.cf07_rng_observation();
        let expected_source_rng = (0..crate::entity_passes_for_speed_index(1))
            .fold(before_rng.0, |rng, _| {
                rng.wrapping_mul(9_377).wrapping_add(9_439)
            });
        assert_eq!(after_rng.0, expected_source_rng);
        assert_eq!(
            after_rng.2, before_rng.2,
            "the player/effects stream advanced outside its source callback"
        );
        assert_eq!(
            after_rng.1, before_rng.1,
            "the imported global-runtime seed became a second live RNG writer"
        );

        // The source-schedule RNG and player/effects RNG sites occupy distinct
        // canonical receipt domains. Swapping, dropping, or duplicating an
        // observation cannot alias the accepted post-turn receipt.
        let accepted = ResetState::from_simulation(&session);
        let accepted_bytes = encode_reset_v1(&accepted);
        let mut swapped = accepted.clone();
        let effect_rng = swapped
            .core
            .context
            .effects
            .as_ref()
            .expect("qualified effects context")
            .global_rng;
        let source_rng = swapped.arena.global_rng;
        swapped.arena.global_rng = effect_rng;
        swapped
            .core
            .context
            .effects
            .as_mut()
            .expect("qualified effects context")
            .global_rng = source_rng;
        assert_ne!(encode_reset_v1(&swapped), accepted_bytes);
        let mut dropped = accepted.clone();
        dropped.arena.global_rng = 0;
        assert_ne!(encode_reset_v1(&dropped), accepted_bytes);
        let mut duplicated = accepted.clone();
        duplicated.arena.global_rng = duplicated.arena.global_rng.wrapping_mul(2);
        assert_ne!(encode_reset_v1(&duplicated), accepted_bytes);
        let mut wrong_player_site = accepted.clone();
        wrong_player_site
            .core
            .context
            .effects
            .as_mut()
            .expect("qualified effects context")
            .global_rng ^= 1;
        assert_ne!(encode_reset_v1(&wrong_player_site), accepted_bytes);
    }

    #[test]
    fn cf07_failed_step_is_atomic_for_rng_players_and_flight() {
        let mut session = level_two_session();
        let generation = session.campaign_state().scratch.validity_epoch;
        let before = session.clone();
        let mut undersized = vec![0xa5_u8; RESET_V1_ENCODED_LEN - 1];
        let undersized_before = undersized.clone();
        assert_eq!(
            session.step_outer_turn_transactional(
                generation,
                PlayerCommand::default(),
                0,
                &mut undersized,
            ),
            Err(CampaignStepError::Encode(
                EncodeResetError::OutputTooSmall {
                    required: RESET_V1_ENCODED_LEN,
                    capacity: RESET_V1_ENCODED_LEN - 1,
                }
            ))
        );
        assert_eq!(session, before);
        assert_eq!(undersized, undersized_before);

        let mut output = vec![0x5a_u8; RESET_V1_ENCODED_LEN];
        let output_before = output.clone();
        assert_eq!(
            session.step_outer_turn_transactional(
                generation.wrapping_add(1),
                PlayerCommand::default(),
                0,
                &mut output,
            ),
            Err(CampaignStepError::StaleGeneration {
                expected: generation.wrapping_add(1),
                actual: generation,
            })
        );
        assert_eq!(session, before);
        assert_eq!(output, output_before);

        session
            .campaign_state_mut()
            .core_mut()
            .runtime
            .local_player_slot = u8::MAX;
        let invalid_before = session.clone();
        let expected_entity = session.state.entity_index;
        assert_eq!(
            session.step_outer_turn_transactional(
                generation,
                PlayerCommand::default(),
                0,
                &mut output,
            ),
            Err(CampaignStepError::InvalidLocalPlayerBinding {
                slot: u8::MAX,
                expected_entity,
                actual_entity: None,
            })
        );
        assert_eq!(session, invalid_before);
        assert_eq!(output, output_before);
    }

    #[test]
    fn cf07_reset_replay_restores_rng_and_local_player_timing() {
        let mut session = level_two_session();
        let command = PlayerCommand {
            flags: 1,
            ..PlayerCommand::default()
        };
        let first_generation = session.campaign_state().scratch.validity_epoch;
        let mut first_output = vec![0_u8; RESET_V1_ENCODED_LEN];
        let (first_evidence, first_written) = session
            .step_outer_turn_transactional(first_generation, command, 0, &mut first_output)
            .expect("first generation commits");
        let first_hash = session.campaign_state_hash();
        let first_rng = session.cf07_rng_observation();
        assert_eq!(first_written, RESET_V1_ENCODED_LEN);

        session.reset();
        let second_generation = session.campaign_state().scratch.validity_epoch;
        assert_eq!(second_generation, first_generation.wrapping_add(1));
        let reset_before_stale = session.clone();
        let mut stale_output = vec![0x3c_u8; RESET_V1_ENCODED_LEN];
        let stale_output_before = stale_output.clone();
        assert_eq!(
            session.step_outer_turn_transactional(first_generation, command, 0, &mut stale_output,),
            Err(CampaignStepError::StaleGeneration {
                expected: first_generation,
                actual: second_generation,
            })
        );
        assert_eq!(session, reset_before_stale);
        assert_eq!(stale_output, stale_output_before);

        let mut replay_output = vec![0_u8; RESET_V1_ENCODED_LEN];
        let (replay_evidence, replay_written) = session
            .step_outer_turn_transactional(second_generation, command, 0, &mut replay_output)
            .expect("reset generation commits");
        assert_eq!(replay_written, RESET_V1_ENCODED_LEN);
        assert_eq!(replay_evidence, first_evidence);
        assert_eq!(session.campaign_state_hash(), first_hash);
        assert_eq!(session.cf07_rng_observation(), first_rng);
        assert_eq!(replay_output, first_output);
    }

    #[test]
    fn cf09_reset_hash_isomorphism_and_live_only_transaction_clone() {
        let mut session = level_two_session();
        let baseline = Arc::clone(&session.session.baseline);
        let definition = Arc::clone(&session.session.definition);
        let baseline_receipt = session.session.baseline_hash.clone();
        let baseline_public_hash = session.campaign_state_hash();

        let mut candidate = session.clone();
        assert!(Arc::ptr_eq(&candidate.session.baseline, &baseline));
        assert!(Arc::ptr_eq(&candidate.session.definition, &definition));
        assert_ne!(
            std::ptr::addr_of!(candidate.session.state.live),
            std::ptr::addr_of!(session.session.state.live),
            "transaction candidates must clone live state, not alias it"
        );

        candidate.session.state.live.core.state.position.x ^= 1;
        let candidate_reset_receipt = ResetReceipt::from_state(&candidate.session.state.live);
        candidate.session.state.scratch.dispatch_events.push(
            crate::native_world::Mc2DispatchEvent::Error {
                pass: 0,
                source_slot: 0,
                message: "planted scratch mutation".to_owned(),
            },
        );
        assert_eq!(
            ResetReceipt::from_state(&session.session.state.live),
            baseline_receipt
        );
        assert_eq!(session.session.state.live, *baseline);
        assert_ne!(candidate.session.state.live, *baseline);
        assert_eq!(
            ResetReceipt::from_state(&candidate.session.state.live),
            candidate_reset_receipt,
            "scratch is outside the canonical reset image"
        );

        session.session.state.live.core.state.position.x ^= 1;
        session.session.state.scratch.dispatch_events.push(
            crate::native_world::Mc2DispatchEvent::Error {
                pass: 0,
                source_slot: 0,
                message: "discarded on reset".to_owned(),
            },
        );
        session.reset();
        assert_eq!(session.session.state.live, *baseline);
        assert_eq!(session.session.baseline_hash, baseline_receipt);
        assert_eq!(session.campaign_state_hash(), baseline_public_hash);
        assert!(session.session.state.scratch.dispatch_events.is_empty());
        assert!(!session.session.state.scratch.valid);
    }

    #[test]
    fn cf09_repeated_reset_generation_and_replay_are_exact() {
        let mut session = level_two_session();
        let baseline_bytes = encode_reset_v1(&session.session.baseline);
        let command = PlayerCommand {
            flags: 1,
            ..PlayerCommand::default()
        };
        let old_cursor = session.effect_journal().cursor(session.session.generation);

        let first_evidence = session.step_outer_turn(command, 0);
        let first_hash = session.campaign_state_hash();
        let first_receipt = ResetReceipt::from_state(&session.session.state.live);
        let first_effects = session.effect_journal().clone();

        session.reset();
        assert_eq!(session.session.generation, 1);
        assert_eq!(encode_reset_v1(&session.session.state.live), baseline_bytes);
        assert!(matches!(
            session
                .effect_journal()
                .page(session.session.generation, old_cursor, 1),
            Err(super::super::journal::EffectPageError::StaleGeneration { .. })
        ));

        let replay_evidence = session.step_outer_turn(command, 0);
        assert_eq!(replay_evidence, first_evidence);
        assert_eq!(session.campaign_state_hash(), first_hash);
        assert_eq!(
            ResetReceipt::from_state(&session.session.state.live),
            first_receipt
        );
        assert_eq!(session.effect_journal(), &first_effects);

        session.reset();
        assert_eq!(session.session.generation, 2);
        assert_eq!(encode_reset_v1(&session.session.state.live), baseline_bytes);
        assert_eq!(
            ResetReceipt::from_state(&session.session.state.live),
            session.session.baseline_hash
        );
    }
}
