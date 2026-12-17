//! Descriptor-backed campaign session facade.
//!
//! Campaign sessions validate a complete
//! [`spec::CampaignDefinition`] before any mutable inspection/session state is
//! constructed, then delegate the package-present behavior to the shared Rust
//! authority.

use std::{collections::BTreeMap, fmt, path::Path, sync::Arc};

use crate::{
    PlayerCommand, Position, StepEvidence,
    level_definition::{LevelDefinition, LevelEntityPositionAccess},
    native_world::{Mc2DispatchEvent, NativeWorld, NativeWorldError, NativeWorldInspection},
    spells::castle::source::CastleBuildFootprint,
};

pub(crate) mod authored_spawn;
pub mod backend;
pub(crate) mod completion_statistics;
pub(crate) mod creature_placements;
mod debug;
mod hosted_terrain;
pub use hosted_terrain::hosted_terrain_context;
pub use creature_placements::hosted_placement_limits;
pub mod dispatch;
pub mod journal;
pub(crate) mod mc2_level_definition;
pub(crate) mod mc2_secret_flow;
pub(crate) mod mc2_spell_catalog;
mod spell_placements;
pub(crate) mod world_placements;
pub(crate) mod mission_catalog;
#[cfg(test)]
mod mission_catalog_tests;
pub mod objective_speech;
pub mod objectives;
pub mod rewards;
pub mod schedule;
#[path = "simulation/audio/publication.rs"]
pub(crate) mod economy_publication;
#[doc(hidden)]
pub mod source_arena;
pub mod source_facts;
pub(crate) mod source_menus;
pub(crate) mod source_player_result;
pub(crate) mod source_setting;
pub mod spec;
pub(crate) mod sprite_render;
pub mod state;
mod state_save;
pub(crate) use state_save::StoredCampaign;
#[cfg(test)]
pub(crate) mod test_fixtures;

pub use crate::native_world::Mc2Simulation;

use dispatch::CAMPAIGN_BEHAVIOR_REGISTRY;
use journal::{EffectCursor, EffectPage, EffectPageError};
use spec::{CampaignDefinition, CampaignPackageError, CampaignSelection};

/// Failure to validate or materialize a campaign session. A validation error
/// is always returned before an inspection, reset state, or live session has
/// been constructed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CampaignOpenError {
    Preflight(CampaignPackageError),
    Materialization(NativeWorldError),
}

impl fmt::Display for CampaignOpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preflight(error) => write!(formatter, "{error}"),
            Self::Materialization(error) => write!(formatter, "campaign materialization: {error}"),
        }
    }
}

impl std::error::Error for CampaignOpenError {}

/// An unpublished campaign can be discarded by its owner after a rejected turn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnRollback {
    RestoreInPlace,
    DiscardCampaign,
}

/// A validated mission definition and its one live MC2 simulation.
#[derive(Clone, Debug)]
pub struct CampaignSession {
    definition: Arc<CampaignDefinition>,
    inspection: Arc<NativeWorldInspection>,
    castle_layout_bank: Option<Arc<BTreeMap<u8, CastleBuildFootprint>>>,
    published_terrain: Option<Arc<hosted_terrain::HostedTerrain>>,
    simulation: Mc2Simulation,
    speech_enabled: bool,
    show_foreign_objective_text: bool,
}

impl CampaignSession {
    /// Validate and open a campaign package. Contract v1 admits the
    /// census-profiled selections (qualified Levels 1, 2, and 3); unsupported
    /// identities fail during descriptor preflight rather than selecting a
    /// fallback implementation. Behavior closure validates every live selector
    /// against the shared compiled registry before this materializer runs, so
    /// the folded authority below stays the one live engine and no per-level
    /// route exists.
    pub fn open(
        package_root: impl AsRef<Path>,
        selection: CampaignSelection,
    ) -> Result<Self, CampaignOpenError> {
        Self::open_with_dynamic_lighting(package_root, selection, true)
    }

    /// Bind the source option before startup constructors admit any light.
    pub fn open_with_dynamic_lighting(
        package_root: impl AsRef<Path>,
        selection: CampaignSelection,
        enabled: bool,
    ) -> Result<Self, CampaignOpenError> {
        Self::open_with_materializer(package_root.as_ref(), selection, |definition| {
            let inspection = NativeWorld::inspect_campaign_definition_with_dynamic_lighting(
                definition, None, enabled,
            )?;
            let simulation = inspection.campaign_reset_session_from_definition(definition)?;
            Ok((inspection, simulation))
        })
    }

    /// Open with an explicit private gameplay or environment material component while
    /// keeping owner bytes outside the package and distributable client tree.
    pub fn open_with_owner_cache(
        package_root: impl AsRef<Path>,
        owner_cache: impl AsRef<Path>,
        selection: CampaignSelection,
    ) -> Result<Self, CampaignOpenError> {
        Self::open_with_owner_cache_and_dynamic_lighting(
            package_root, owner_cache, selection, true,
        )
    }

    /// Open with the actual source option and the existing private asset cache.
    pub fn open_with_owner_cache_and_dynamic_lighting(
        package_root: impl AsRef<Path>,
        owner_cache: impl AsRef<Path>,
        selection: CampaignSelection,
        enabled: bool,
    ) -> Result<Self, CampaignOpenError> {
        Self::open_with_environment(
            package_root.as_ref(), owner_cache.as_ref(), selection, enabled, None,
        )
    }

    fn open_with_environment(
        package_root: &Path,
        owner_cache: &Path,
        selection: CampaignSelection,
        enabled: bool,
        prepared: Option<&crate::day_indexed_frame::DayIndexedFrameAssets>,
    ) -> Result<Self, CampaignOpenError> {
        Self::open_with_materializer(package_root.as_ref(), selection, |definition| {
            let mut animation_bank = None;
            let inspection = if prepared.is_some()
                || selection == CampaignSelection::LEVEL1
                || owner_cache.join("materials/descriptor.json").is_file()
            {
                // Material components supply presentation, not legacy BUILD
                // footprints. Validate their package binding without feeding
                // them to the gameplay-component decoder or changing reset state.
                let loaded;
                let assets = if let Some(assets) = prepared {
                    assets
                } else {
                    loaded = if selection == CampaignSelection::LEVEL1 {
                        crate::day_indexed_frame::DayIndexedFrameAssets::load_night(owner_cache)
                    } else {
                        crate::day_indexed_frame::DayIndexedFrameAssets::load(owner_cache)
                    }
                    .map_err(|error| NativeWorldError::new(error.to_string()))?;
                    &loaded
                };
                let profile = assets.profile();
                // Only sealed Night textures predate campaign binding and
                // deliberately reuse the older export's presentation bytes.
                let legacy_night = prepared.is_none()
                    && selection == CampaignSelection::LEVEL1
                    && assets.campaign_package_sha256().is_none();
                if !legacy_night
                    && (profile.external_level != selection.external_level
                        || profile.internal_level != selection.internal_level
                        || profile.map_type_id != selection.map_type_id
                        || assets.package_sha256()
                            != definition
                                .owner_export_package_sha256()
                                .map_err(|error| NativeWorldError::new(error.to_string()))?
                        || (prepared.is_some() && assets.campaign_package_sha256().is_none())
                        || assets
                            .campaign_package_sha256()
                            .is_some_and(|hash| hash != definition.package_sha256))
                {
                    return Err(NativeWorldError::new(
                        "material cache does not match the opened campaign package",
                    ));
                }
                animation_bank = assets.source_animation_bank()
                    .map(|(catalog, payloads)| (catalog, payloads, Arc::<str>::from(assets.cache_content_sha256())));
                NativeWorld::inspect_campaign_definition_with_dynamic_lighting(
                    definition, None, enabled,
                )?
            } else {
                if requires_source_animation_assets(definition) {
                    return Err(missing_source_animation_assets());
                }
                NativeWorld::inspect_campaign_definition_with_dynamic_lighting(
                    definition, Some(owner_cache), enabled,
                )?
            };
            let mut simulation = inspection.campaign_reset_session_from_definition(definition)?;
            if let Some((catalog, payloads, owner)) = animation_bank {
                simulation.bind_source_animation_catalog(catalog, payloads, owner)?;
            }
            Ok((inspection, simulation))
        })
    }

    fn open_with_materializer(
        package_root: &Path,
        selection: CampaignSelection,
        materialize: impl FnOnce(
            &CampaignDefinition,
        )
            -> Result<(NativeWorldInspection, Mc2Simulation), NativeWorldError>,
    ) -> Result<Self, CampaignOpenError> {
        let definition =
            CampaignDefinition::preflight(package_root, selection, &CAMPAIGN_BEHAVIOR_REGISTRY)
                .map_err(CampaignOpenError::Preflight)?;
        let (inspection, simulation) =
            materialize(&definition).map_err(CampaignOpenError::Materialization)?;
        if requires_source_animation_assets(&definition) && !simulation.source_animations.is_bound() {
            return Err(CampaignOpenError::Materialization(missing_source_animation_assets()));
        }
        Ok(Self {
            definition: Arc::new(definition),
            inspection: Arc::new(inspection),
            castle_layout_bank: None,
            published_terrain: None,
            simulation,
            speech_enabled: true,
            show_foreign_objective_text: false,
        })
    }

    #[must_use]
    pub fn definition(&self) -> &CampaignDefinition {
        &self.definition
    }

    /// Supply globally qualified owner BUILD records without replacing any
    /// layout already carried by this campaign package.
    pub(crate) fn bind_castle_gameplay_cache(&mut self, root: &Path) -> Result<(), NativeWorldError> {
        let layouts = crate::native_world::load_qualified_castle_stage_footprints(root)?;
        if self.castle_layout_bank.is_none() {
            self.castle_layout_bank = Some(Arc::new(layouts));
            self.bind_entry_castle_layouts();
        }
        Ok(())
    }

    fn bind_entry_castle_layouts(&mut self) {
        if let Some(bank) = &self.castle_layout_bank {
            let supplemental = bank
                .iter()
                .filter(|(stage, _)| !self.simulation.world_objects().has_castle_stage_footprint(**stage))
                .map(|(&stage, footprint)| (stage, footprint.clone()))
                .collect();
            self.simulation.bind_supplemental_castle_layouts(supplemental);
        }
    }

    /// Adopt one explicitly authored portal pair before exposing a fresh
    /// session. The validated owner members and their provenance stay intact.
    pub(crate) fn apply_authored_portal_variant(
        &mut self,
        level: &crate::level_definition::LevelDefinition,
    ) -> Result<(), NativeWorldError> {
        let (descriptor, edits) = self
            .definition
            .with_authored_portal_variant(level.clone())
            .map_err(NativeWorldError::new)?;
        let mut features = self
            .simulation
            .session
            .state
            .live
            .mission
            .authored_features()
            .to_vec();
        for (record, group) in edits {
            let row = features
                .get_mut(usize::from(record))
                .ok_or_else(|| NativeWorldError::new("authored portal record is unavailable"))?;
            row.activation_group = group;
        }
        let mut simulation_definition = (*self.simulation.session.definition).clone();
        simulation_definition.adopt_authored_portal_level(level.clone());
        self.definition = Arc::new(descriptor);
        self.simulation.session.definition = Arc::new(simulation_definition);
        self.simulation
            .session
            .state
            .live
            .mission
            .authored_features_mut()
            .copy_from_slice(&features);
        self.simulation.session.rebase();
        Ok(())
    }

    /// Declare a bounded source-language fixture before the first public turn.
    /// Shipped records and production reset admission remain unchanged.
    #[cfg(test)]
    pub(crate) fn configure_source_variant_for_test(
        &mut self,
        features: &[crate::mission_content::authored_feature::AuthoredFeature],
        bindings: &state::SemanticLevelBindings,
    ) -> Result<(), NativeWorldError> {
        let original = self
            .simulation
            .session
            .state
            .live
            .mission
            .authored_features();
        if features.len() != original.len() {
            return Err(NativeWorldError::new(
                "configured item must preserve the authored extent",
            ));
        }
        let changed = original
            .iter()
            .zip(features)
            .filter(|(before, after)| before != after)
            .collect::<Vec<_>>();
        if changed.len() == 2 {
            let portal = changed
                .iter()
                .find(|(before, _)| (before.kind, before.subtype) == (14, 4));
            let trigger = changed
                .iter()
                .find(|(before, _)| (before.kind, before.subtype) == (11, 31));
            let (Some((old_portal, portal)), Some((old_trigger, trigger))) = (portal, trigger)
            else {
                return Err(NativeWorldError::new(
                    "configured pair requires the original secret portal and controller",
                ));
            };
            let group = portal.activation_group;
            for (before, after) in &changed {
                let mut unchanged = **after;
                unchanged.activation_group = before.activation_group;
                if unchanged != **before {
                    return Err(NativeWorldError::new(
                        "configured portal pair may change only its activation group",
                    ));
                }
            }
            if old_portal.activation_group <= 0
                || old_portal.activation_group != old_trigger.activation_group
                || group <= 0
                || group != trigger.activation_group
                || group == old_portal.activation_group
            {
                return Err(NativeWorldError::new(
                    "configured portal pair must share a new existing dormant group",
                ));
            }
            let portal_id = bindings
                .authored_scenery_entities
                .get(&portal.index)
                .ok_or_else(|| {
                    NativeWorldError::new("configured secret portal lacks its typed identity")
                })?;
            let trigger_id = bindings
                .authored_switch_entities
                .get(&trigger.index)
                .ok_or_else(|| {
                    NativeWorldError::new("configured secret controller lacks its typed identity")
                })?;
            let mut descriptor = (*self.definition).clone();
            descriptor
                .configure_portal_source(
                    portal_id,
                    trigger_id,
                    group as u16,
                    bindings.level.clone(),
                )
                .map_err(NativeWorldError::new)?;
            let mut simulation_definition = (*self.simulation.session.definition).clone();
            simulation_definition
                .configure_portal_source_for_test(bindings.clone())
                .map_err(NativeWorldError::new)?;
            self.definition = Arc::new(descriptor);
            self.simulation.session.definition = Arc::new(simulation_definition);
            self.simulation
                .session
                .state
                .live
                .mission
                .authored_features_mut()
                .copy_from_slice(features);
            self.simulation.session.rebase();
            return Ok(());
        }
        let [(before, after)] = changed.as_slice() else {
            return Err(NativeWorldError::new(
                "configured item must add exactly one dormant authored row",
            ));
        };
        let item_kind = match (u8::try_from(after.kind), u8::try_from(after.subtype)) {
            (Ok(class), Ok(model)) => match mc2_level_definition::Mc2LevelDefinition::authored_kind(class, model) {
                Some(crate::level_definition::LevelEntityKind::Item(
                    kind @ (crate::level_definition::ItemKind::PassiveItem | crate::level_definition::ItemKind::RewardJar),
                )) => Some(kind),
                _ => None,
            },
            _ => None,
        }
        .ok_or_else(|| NativeWorldError::new(
            "configured item requires an enabled passive-item or reward-jar constructor",
        ))?;
        if before.kind != 0
            || before.index != after.index
            || after.index == 0
            || after.activation_group <= 0
        {
            return Err(NativeWorldError::new(
                "configured item must use one unused dormant authored row",
            ));
        }
        let id = bindings
            .authored_item_entities
            .get(&after.index)
            .ok_or_else(|| {
                NativeWorldError::new("configured item has no semantic authored identity")
            })?;
        let entity = bindings
            .level
            .entity(id)
            .ok_or_else(|| NativeWorldError::new("configured item identity has no typed entity"))?;
        if bindings.authored_items.get(&after.index) != Some(&item_kind)
            || entity.kind() != crate::level_definition::LevelEntityKind::Item(item_kind)
            || entity.position().x != after.tile_x
            || entity.position().y != after.tile_y
            || entity.activation_group()
                != Some(sim_definition::adapter::activation_group_id(
                    after.activation_group as u16,
                ))
        {
            return Err(NativeWorldError::new(
                "configured item semantic pose/group must match its source record",
            ));
        }
        let mut descriptor = (*self.definition).clone();
        descriptor
            .configure_item_source_for_test(
                after.index,
                id.clone(),
                item_kind,
                bindings.level.clone(),
            )
            .map_err(NativeWorldError::new)?;
        let mut simulation_definition = (*self.simulation.session.definition).clone();
        simulation_definition
            .configure_item_source_for_test(after.index, id.clone(), item_kind, bindings.clone())
            .map_err(NativeWorldError::new)?;
        self.definition = Arc::new(descriptor);
        self.simulation.session.definition = Arc::new(simulation_definition);
        self.simulation
            .session
            .state
            .live
            .mission
            .authored_features_mut()
            .copy_from_slice(features);
        self.simulation.session.rebase();
        Ok(())
    }

    #[must_use]
    pub fn inspection(&self) -> &NativeWorldInspection {
        &self.inspection
    }

    /// Share the immutable owner data with a retained presentation adapter.
    #[must_use]
    pub fn inspection_arc(&self) -> Arc<NativeWorldInspection> {
        Arc::clone(&self.inspection)
    }

    pub(crate) fn speech_enabled(&self) -> bool {
        self.speech_enabled
    }

    pub(crate) fn set_speech_enabled(&mut self, enabled: bool) {
        self.speech_enabled = enabled;
    }

    /// Source AddEvent2 gates new admissions only. Existing footprints and
    /// linked lights keep their ordinary subtraction/recompute lifecycle.
    pub fn set_dynamic_lighting_enabled(&mut self, enabled: bool) {
        self.simulation.campaign_state_mut().live.arena.dynamic_lighting_enabled = enabled;
    }

    pub(crate) fn show_foreign_objective_text(&self) -> bool {
        self.show_foreign_objective_text
    }

    pub(crate) fn set_show_foreign_objective_text(&mut self, enabled: bool) {
        self.show_foreign_objective_text = enabled;
    }

    /// Step the one authoritative Rust state through the source scheduler.
    pub fn step(&mut self, command: PlayerCommand, speed_index: u8) -> Vec<StepEvidence> {
        self.step_with_tuning(command, speed_index, crate::FlightTuning::CLASSIC)
    }

    pub(crate) fn step_with_tuning(
        &mut self,
        command: PlayerCommand,
        speed_index: u8,
        tuning: crate::FlightTuning,
    ) -> Vec<StepEvidence> {
        self.run_turn(command, speed_index, tuning, TurnRollback::RestoreInPlace)
    }

    fn run_turn(
        &mut self, command: PlayerCommand, speed_index: u8, tuning: crate::FlightTuning,
        rollback: TurnRollback,
    ) -> Vec<StepEvidence> {
        let evidence = self.simulation.step_outer_turn_with_tuning(command, speed_index, tuning, rollback);
        if !self
            .simulation
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
        {
            self.simulation.service_campaign_objective_presentation(
                self.definition.identity.internal_level,
                self.speech_enabled,
                self.show_foreign_objective_text,
            );
        }
        evidence
    }

    /// Service exactly one source-authorized paused frame without advancing
    /// the gameplay command path or tick.
    pub(crate) fn paused_frame(&mut self) {
        self.simulation.service_paused_outer_frame();
        self.simulation.service_campaign_objective_presentation(
            self.definition.identity.internal_level,
            self.speech_enabled,
            self.show_foreign_objective_text,
        );
    }

    pub fn reset(&mut self) {
        self.simulation.reset();
    }

    pub(crate) fn source_global_context(&self) -> crate::native_world::GlobalSpecialState {
        self.simulation.shared_spells().global_special_state()
    }

    pub(crate) fn install_initial_source_global_context(
        &mut self,
        context: crate::native_world::GlobalSpecialState,
    ) -> Result<(), NativeWorldError> {
        if self.tick() != 0 {
            return Err(NativeWorldError::new(
                "initial source context requires an unpublished mission",
            ));
        }
        self.simulation
            .session
            .state
            .live
            .shared_spells
            .apply_source_global_context(context);
        self.simulation.session.rebase();
        Ok(())
    }

    pub(crate) fn apply_warm_source_global_context(
        &mut self,
        context: crate::native_world::GlobalSpecialState,
    ) {
        self.simulation
            .session
            .state
            .live
            .shared_spells
            .apply_source_global_context(context);
    }

    #[cfg(test)]
    pub(crate) fn rebuild_for_spell_carry(
        &mut self,
        learned: &[u8],
        selected_family: Option<u8>,
    ) -> Result<Option<u8>, NativeWorldError> {
        self.rebuild_for_spell_carry_from(Arc::clone(&self.definition), learned, selected_family)
    }

    /// Reconstruct an unpublished continuation from the imported source
    /// arena, before destination direct-start spells consume slots or RNG.
    fn rebuild_for_spell_carry_from(
        &mut self,
        entry_definition: Arc<CampaignDefinition>,
        learned: &[u8],
        selected_family: Option<u8>,
    ) -> Result<Option<u8>, NativeWorldError> {
        if self.tick() != 0 {
            return Err(NativeWorldError::new(
                "spell entry can only replace an unpublished initial campaign",
            ));
        }
        if selected_family.is_some_and(|family| !learned.contains(&family)) {
            return Err(NativeWorldError::new(
                "carried selected spell is not learned",
            ));
        }
        let level = self.simulation.semantic_level_definition().cloned();
        let simulation = self
            .inspection
            .campaign_reset_session_with_spell_entry(&entry_definition, Some(learned))?;
        let mut candidate = self.clone();
        candidate.definition = entry_definition;
        candidate.simulation = simulation;
        if let (Some(catalog), Some(owner)) = (
            self.simulation.source_animations.catalog(),
            &self.simulation.source_animation_owner,
        ) {
            // Spell entry rematerializes the unpublished world; reinitialize
            // its validated source bank and preload against that new world.
            candidate.simulation.bind_source_animation_catalog(
                catalog.clone(),
                self.simulation.source_animation_payloads.clone(),
                owner.clone(),
            )?;
        }
        candidate.install_initial_source_global_context(self.source_global_context())?;
        for (player_index, objective) in self.simulation.runtime().objectives.iter().enumerate() {
            candidate
                .simulation
                .session
                .state
                .live
                .core
                .runtime
                .set_objective_text_selector_for(
                    player_index,
                    usize::from(objective.text_selector),
                );
        }
        if let Some(terrain) = self.published_terrain.clone() {
            terrain.install(&mut candidate)?;
            candidate.published_terrain = Some(terrain);
        }
        if let Some(level) = level {
            candidate.apply_semantic_level_variant(&level)?;
        }
        let player = candidate.simulation.shared_spells().local_player();
        let active = player
            .enabled_spell_holders
            .iter()
            .enumerate()
            .filter_map(|(family, holder)| (*holder != 0).then_some(family as u8))
            .collect::<Vec<_>>();
        let selected = selected_family
            .filter(|family| active.contains(family))
            .or_else(|| {
                crate::SOURCE_SPELL_INDEX_MAP
                    .get(usize::from(player.selected_spell_ui_index))
                    .copied()
                    .filter(|family| active.contains(family))
            });
        candidate
            .simulation
            .apply_carried_spell_families(&active, selected)?;
        // Carry changes which layouts the original entry initializes. Keep that
        // exact set for historical replay, then supply the rest from the bank.
        candidate.bind_entry_castle_layouts();
        *self = candidate;
        Ok(selected)
    }

    pub(crate) fn bind_hosted_world(
        &mut self,
        definition: &sim_definition::GameDefinition,
    ) -> Result<(), NativeWorldError> {
        if let Some(terrain) = hosted_terrain::HostedTerrain::prepare(self, definition)? {
            terrain.install(self)?;
            self.published_terrain = Some(Arc::new(terrain));
        }
        Ok(())
    }

    pub(crate) fn apply_semantic_level_variant(
        &mut self,
        level: &LevelDefinition,
    ) -> Result<(), NativeWorldError> {
        level
            .verify_session_reset_variant_of(self.definition.level_definition())
            .map_err(NativeWorldError::new)?;
        let package_level = self.definition.level_definition();
        for entity in level.entities().iter().filter(|row| !level.is_hosted_placement(row.id())) {
            let original = package_level
                .entity(entity.id())
                .expect("position variant preserves every package entity");
            let position_changed = entity.position() != original.position();
            let health_changed = entity.creature_health().map(|health| health.max_life())
                != original.creature_health().map(|health| health.max_life());
            let overlap_changed = entity
                .switch_overlap()
                .map(|overlap| overlap.overlap_extent_tiles())
                != original
                    .switch_overlap()
                    .map(|overlap| overlap.overlap_extent_tiles());
            if !position_changed
                && !health_changed
                && !overlap_changed
                && level.owner_goat_properties_for(entity) == package_level.owner_goat_properties_for(original)
                && level.owner_bee_policy(entity.id()) == package_level.owner_bee_policy(original.id())
            {
                continue;
            }
            if position_changed
                && entity.position_access() != LevelEntityPositionAccess::SessionReset
            {
                return Err(NativeWorldError::new(format!(
                    "semantic entity {} is not placement-writable",
                    entity.id().as_str()
                )));
            }
            let binding = self
                .definition
                .movable_entity_binding(entity.id())
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "semantic entity {} has no private MC2 runtime binding",
                        entity.id().as_str()
                    ))
                })?;
            match binding {
                spec::Mc2EntityRuntimeBinding::InitialSource {
                    initial_source_slot,
                    kind,
                    source_id,
                } => {
                    if *kind != entity.kind() {
                        return Err(NativeWorldError::new(format!(
                            "semantic entity {} private binding kind diverges",
                            entity.id().as_str()
                        )));
                    }
                    let source = self
                        .simulation
                        .entities()
                        .get(usize::from(*initial_source_slot))
                        .filter(|source| {
                            source.active
                                && source.index == *initial_source_slot
                                && source.source_id == *source_id
                        })
                        .cloned()
                        .ok_or_else(|| {
                            NativeWorldError::new(format!(
                                "semantic entity {} lost its frame-zero MC2 carrier",
                                entity.id().as_str()
                            ))
                        })?;
                    let original_tile = original.position();
                    if source.position.x >> 8 != original_tile.x
                        || source.position.y >> 8 != original_tile.y
                    {
                        return Err(NativeWorldError::new(format!(
                            "semantic entity {} private binding position diverges",
                            entity.id().as_str()
                        )));
                    }
                    if position_changed {
                        let position = entity.position();
                        self.simulation.set_entity_position(
                            *initial_source_slot,
                            Position {
                                x: position.x.wrapping_shl(8) | (source.position.x & 0xff),
                                y: position.y.wrapping_shl(8) | (source.position.y & 0xff),
                                z: source.position.z,
                            },
                        )?;
                    }
                    if health_changed {
                        let package_max_life = original
                            .creature_health()
                            .map(|health| health.max_life())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic entity {} package carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?
                            .cast_signed();
                        let authored_max_life = entity
                            .creature_health()
                            .map(|health| health.max_life())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic entity {} authored carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?
                            .cast_signed();
                        let separate_root_life = *kind == crate::level_definition::LevelEntityKind::Creature(
                            crate::level_definition::CreatureKind::Creature27,
                        );
                        if source.max_life != package_max_life
                            || (!separate_root_life && source.life != package_max_life)
                        {
                            return Err(NativeWorldError::new(format!(
                                "semantic entity {} frame-zero health diverges from its package definition",
                                entity.id().as_str()
                            )));
                        }
                        let source = &mut self.simulation.session.state.live.arena.entities
                            [usize::from(*initial_source_slot)];
                        if separate_root_life {
                            source.set_max_life(authored_max_life);
                        } else {
                            source.bind_frame_zero_max_life(authored_max_life);
                        }
                    }
                    if overlap_changed {
                        let package_extent = original
                            .switch_overlap()
                            .map(|overlap| overlap.overlap_extent_tiles())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic switch {} package carrier has no overlap binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        let authored_extent = entity
                            .switch_overlap()
                            .map(|overlap| overlap.overlap_extent_tiles())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic switch {} authored carrier has no overlap binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        self.simulation.bind_frame_zero_switch_overlap_variant(
                            *initial_source_slot,
                            package_extent,
                            authored_extent,
                        )?;
                    }
                    if *kind
                        == crate::level_definition::LevelEntityKind::Creature(
                            crate::level_definition::CreatureKind::Goat,
                        )
                    {
                        let package_max_life = original
                            .creature_health()
                            .map(|health| health.max_life().cast_signed())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic Goat {} package carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        let authored_max_life = entity
                            .creature_health()
                            .map(|health| health.max_life().cast_signed())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic Goat {} authored carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        let authored_position = self.simulation.session.state.live.arena.entities
                            [usize::from(*initial_source_slot)]
                        .position;
                        self.simulation
                            .session
                            .state
                            .live
                            .goats
                            .bind_frame_zero_semantic_variant(
                                *initial_source_slot,
                                source.position,
                                authored_position,
                                package_max_life,
                                authored_max_life,
                            )
                            .map_err(NativeWorldError::new)?;
                        if let Some(properties) = level.owner_goat_properties_for(entity) {
                            self.simulation.session.state.live.goats.bind_authored_movement(
                                *initial_source_slot, properties.speed, properties.perception_radius,
                                properties.decision_cadence,
                            ).map_err(NativeWorldError::new)?;
                            crate::native_world::creatures::goat::bind_captured_speed(
                                &mut self.simulation.session.state.live.arena.entities
                                    [usize::from(*initial_source_slot)],
                                properties.speed,
                            );
                        }
                    }
                    if *kind
                        == crate::level_definition::LevelEntityKind::Creature(
                            crate::level_definition::CreatureKind::Villager,
                        )
                    {
                        let authored_position = self.simulation.session.state.live.arena.entities
                            [usize::from(*initial_source_slot)]
                        .position;
                        let package_max_life = original
                            .creature_health()
                            .map(|health| health.max_life().cast_signed())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic Villager {} package carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        let authored_max_life = entity
                            .creature_health()
                            .map(|health| health.max_life().cast_signed())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic Villager {} authored carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        self.simulation
                            .session
                            .state
                            .live
                            .ordinary
                            .bind_frame_zero_villager_variant(
                                *initial_source_slot,
                                source.position,
                                authored_position,
                                package_max_life,
                                authored_max_life,
                            )?;
                    }
                    if matches!(
                        kind,
                        crate::level_definition::LevelEntityKind::Creature(
                            crate::level_definition::CreatureKind::Builder
                                | crate::level_definition::CreatureKind::Trader
                        )
                    ) {
                        self.simulation
                            .session
                            .state
                            .live
                            .arena
                            .bind_frame_zero_settlement_variant(*initial_source_slot)
                            .map_err(NativeWorldError::new)?;
                    }
                    if *kind
                        == crate::level_definition::LevelEntityKind::Building(
                            crate::level_definition::BuildingKind::House,
                        )
                    {
                        let authored_position = self.simulation.session.state.live.arena.entities
                            [usize::from(*initial_source_slot)]
                        .position;
                        self.simulation
                            .session
                            .state
                            .live
                            .ordinary
                            .bind_frame_zero_house_position(
                                *initial_source_slot,
                                source.position,
                                authored_position,
                            )?;
                    }
                }
                spec::Mc2EntityRuntimeBinding::InitialMultipartFamily {
                    root_source_slot,
                    body_source_slots,
                    kind,
                    source_id,
                } => {
                    if *kind != entity.kind() {
                        return Err(NativeWorldError::new(format!(
                            "semantic entity {} private multipart binding kind diverges",
                            entity.id().as_str()
                        )));
                    }
                    let source = self
                        .simulation
                        .entities()
                        .get(usize::from(*root_source_slot))
                        .filter(|source| {
                            source.active
                                && source.index == *root_source_slot
                                && source.source_id == *source_id
                        })
                        .ok_or_else(|| {
                            NativeWorldError::new(format!(
                                "semantic entity {} lost its frame-zero multipart root",
                                entity.id().as_str()
                            ))
                        })?;
                    let original_tile = original.position();
                    if source.position.x >> 8 != original_tile.x
                        || source.position.y >> 8 != original_tile.y
                    {
                        return Err(NativeWorldError::new(format!(
                            "semantic entity {} private multipart binding position diverges",
                            entity.id().as_str()
                        )));
                    }
                    if position_changed || health_changed {
                        let package_max_life = original
                            .creature_health()
                            .map(|health| health.max_life().cast_signed())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic multipart entity {} package carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        let authored_max_life = entity
                            .creature_health()
                            .map(|health| health.max_life().cast_signed())
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "semantic multipart entity {} authored carrier has no health binding",
                                    entity.id().as_str()
                                ))
                            })?;
                        self.simulation.bind_imported_multipart_variant(
                            *root_source_slot,
                            body_source_slots,
                            original_tile,
                            entity.position(),
                            package_max_life,
                            authored_max_life,
                        )?;
                    }
                }
                spec::Mc2EntityRuntimeBinding::AuthoredFeature {
                    authored_record,
                    kind,
                } => {
                    if *kind != entity.kind() {
                        return Err(NativeWorldError::new(format!(
                            "semantic entity {} private authored-feature kind diverges",
                            entity.id().as_str()
                        )));
                    }
                    if position_changed {
                        let position = entity.position();
                        self.simulation
                            .session
                            .state
                            .live
                            .mission
                            .set_authored_feature_tile(*authored_record, position.x, position.y)
                            .map_err(|error| NativeWorldError::new(error.to_string()))?;
                    }
                }
            }
        }
        creature_placements::materialize_hosted(
            &mut self.simulation.session.state.live,
            level,
            &self.simulation.session.definition.presentation,
            self.simulation.session.definition.source_terrain_graphics_flags() as u8,
        ).map_err(NativeWorldError::new)?;
        spell_placements::materialize_hosted(
            &mut self.simulation.session.state.live,
            level,
            &self.simulation.session.definition.presentation.particles,
        ).map_err(NativeWorldError::new)?;
        world_placements::materialize_hosted(
            &mut self.simulation.session.state.live,
            level,
            &self.definition,
            &self.simulation.session.definition.presentation,
        ).map_err(NativeWorldError::new)?;
        let active_definition = self
            .definition
            .with_level_definition_variant(level.clone())
            .map_err(NativeWorldError::new)?;
        self.simulation
            .replace_semantic_level_definition(level.clone())
            .map_err(NativeWorldError::new)?;
        let captured_classes = creature_placements::bind_captured_classes(
            &mut self.simulation.session.state.live.arena,
            level,
            &active_definition,
        )
        .map_err(NativeWorldError::new)?;
        let simulation_definition = Arc::make_mut(&mut self.simulation.session.definition);
        simulation_definition.initial_bee_policies = captured_classes.bees;
        simulation_definition.initial_ground_properties = captured_classes.ground;
        self.definition = Arc::new(active_definition);
        self.simulation.bind_captured_wizard_classes(level.wizard_classes());
        self.simulation.bind_published_spell_prices(level.spell_mana_costs())?;
        self.simulation.bind_published_spell_powers(level.spell_powers())?;
        self.simulation.session.rebase();
        Ok(())
    }

    pub(crate) fn apply_local_player_fireball_mana_cost(
        &mut self,
        mana_cost: i32,
    ) -> Result<(), NativeWorldError> {
        self.simulation
            .bind_local_player_fireball_mana_cost(mana_cost)
    }

    pub(crate) fn apply_speed_multipliers(&mut self, multipliers: [i32; 3]) {
        self.simulation.apply_speed_multipliers(multipliers);
    }

    pub(crate) fn apply_fireball_launch_sound(&mut self, source_sound_id: u16) {
        self.simulation.bind_fireball_launch_sound(source_sound_id);
    }

    pub(crate) fn apply_enemy_goat_policy(
        &mut self,
        binding: crate::game_definition::DefinitionGoatPolicyBinding,
    ) {
        self.simulation.bind_enemy_goat_policy(binding);
    }

    pub(crate) fn set_runtime_generation(&mut self, generation: u64) {
        self.simulation.session.generation = generation;
        self.simulation.session.state.scratch = self
            .simulation
            .session
            .state
            .live
            .reset_scratch(generation, false);
    }

    /// Current runtime generation of the one folded session authority.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.simulation.session.generation
    }

    /// Current source tick of the one folded session authority.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.simulation.state.tick
    }

    /// Cursor immediately after the last retained production effect.
    #[must_use]
    pub fn effect_cursor(&self) -> EffectCursor {
        self.simulation.effect_journal().cursor(self.generation())
    }

    /// Page the canonical ordered production journal without exposing a
    /// mutable journal or any Level-2-specific event sidecar.
    pub fn effects_after(
        &self,
        cursor: EffectCursor,
        capacity: usize,
    ) -> Result<EffectPage, EffectPageError> {
        self.simulation
            .effect_journal()
            .page(self.generation(), cursor, capacity)
    }

    /// Read the same validated page without cloning effects or their payloads.
    pub fn borrow_effects_after(
        &self,
        cursor: EffectCursor,
        capacity: usize,
    ) -> Result<journal::BorrowedEffectPage<'_>, EffectPageError> {
        self.simulation
            .effect_journal()
            .borrow_page(self.generation(), cursor, capacity)
    }

    #[must_use]
    pub fn state_hash(&self) -> u64 {
        self.simulation.campaign_state_hash()
    }

    #[must_use]
    pub fn terrain_hash(&self) -> u64 {
        self.simulation.terrain_hash()
    }

    pub(crate) fn state_and_terrain_hashes(&self) -> (u64, u64) {
        self.simulation.campaign_hashes()
    }

    #[must_use]
    pub fn events(&self) -> &[Mc2DispatchEvent] {
        self.simulation.dispatch_events()
    }

    /// Borrow the simulation shared by every campaign mission.
    #[doc(hidden)]
    #[must_use]
    pub fn simulation(&self) -> &Mc2Simulation {
        &self.simulation
    }

    /// Mutate this campaign session's sole simulation authority.
    #[doc(hidden)]
    pub fn simulation_mut(&mut self) -> &mut Mc2Simulation {
        &mut self.simulation
    }
}

fn requires_source_animation_assets(definition: &CampaignDefinition) -> bool {
    let enabled = definition.campaign_spec.presentation_recipe.terrain_graphics_flags
        & u32::from(crate::native_world::creatures::creature_10::SOURCE_FEATURE_MASK) != 0;
    enabled && definition.creature_bindings().values()
        .chain(definition.initial_creature_bindings().values())
        .any(|kind| *kind == crate::level_definition::CreatureKind::FinalBoss)
}

fn missing_source_animation_assets() -> NativeWorldError {
    NativeWorldError::new("missing gameplay animation assets: enabled final-boss producer requires the complete qualified TMAP catalog; open with its owner material cache")
}

#[cfg(test)]
mod tests;

pub mod source_record;

pub mod mc2_rules;
pub(crate) mod source_rng;
