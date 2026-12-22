use super::{
    AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID,
    AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID,
    ArtifactKind,
    BTreeMap,
    CAMPAIGN_BEHAVIOR_REGISTRY,
    CampaignDescriptor,
    CampaignSelection,
    DefinitionErrorCode,
    ENEMY_DEFAULT_POLICY_ID,
    EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID,
    EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID,
    FIREBALL_MANA_COST_CAPABILITY_ID,
    GameDefinition,
    HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID,
    HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID,
    Path,
    RequiredCapability,
    RuntimeFlowDefinition,
    SPEED_MULTIPLIERS_CAPABILITY_ID,
    SemanticCatalog,
    SemanticId,
    artifact_node,
    creature_max_life_capability_id,
    definition_error,
    engine_capabilities,
    fs,
    game_package_with_payloads,
    owner_provenance,
    runtime_catalog,
    with_level_and_runtime_flow,
};
use crate::presentation::environment_materials::SharedBanks;

#[cfg(test)]
#[path = "publication_save_tests.rs"]
mod publication_save_tests;

/// Validate the campaign descriptor package and adapt it into one neutral
/// immutable definition. Descriptor selectors terminate here; the resulting
/// definition exposes only semantic IDs and content identities.
///
/// Admitted ordinary missions beyond the opening sequence can be opened as
/// direct `GameSession`s. Their definitions carry no campaign flow until that
/// flow is implemented; the outer campaign resolver still requires one.
///
/// # Errors
///
/// Returns a typed error if descriptor preflight, package enumeration,
/// capability resolution, or definition materialization fails. No definition
/// is created on error.
pub fn load_mc2_campaign(
    package_root: impl AsRef<Path>,
    catalog: &SemanticCatalog,
) -> crate::game_definition::Result<GameDefinition> {
    load_mc2_campaign_internal(package_root.as_ref(), None, catalog, None)
        .map(|(definition, ..)| definition)
}

/// Load a campaign definition with a package-bound material cache or exact
/// owner-cache audio artifacts. Only retained audio enables semantic authoring.
pub fn load_mc2_campaign_with_owner_cache(
    package_root: impl AsRef<Path>,
    owner_cache: impl AsRef<Path>,
    catalog: &SemanticCatalog,
) -> crate::game_definition::Result<GameDefinition> {
    load_mc2_campaign_internal(
        package_root.as_ref(),
        Some(owner_cache.as_ref()),
        catalog,
        None,
    )
    .map(|(definition, ..)| definition)
}

pub(super) fn load_mc2_campaign_internal(
    package_root: &Path,
    owner_cache: Option<&Path>,
    catalog: &SemanticCatalog,
    shared: Option<&SharedBanks>,
) -> crate::game_definition::Result<(GameDefinition, CampaignSelection, String, String)> {
    let selection = CampaignDescriptor::declared_selection(package_root).map_err(|error| {
        definition_error(
            DefinitionErrorCode::InvalidSchema,
            "mc2_campaign.package",
            format!("cannot read campaign selection: {error}"),
        )
    })?;
    let descriptor =
        CampaignDescriptor::preflight(package_root, selection, &CAMPAIGN_BEHAVIOR_REGISTRY)
            .map_err(|error| {
                definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "mc2_campaign.package",
                    format!("campaign descriptor preflight failed: {error}"),
                )
            })?;
    let export_sha256 = descriptor.owner_export_package_sha256().map_err(|error| {
        definition_error(
            DefinitionErrorCode::HashMismatch,
            "mc2_campaign.owner_export",
            format!("cannot reconstruct wrapped owner export identity: {error}"),
        )
    })?;
    let (package_bytes, envelope_bytes) = campaign_package_bytes(package_root)?;
    let mut artifacts = vec![artifact_node(
        "campaign.owner_export",
        ArtifactKind::World,
        "campaign/owner-export",
        &export_sha256,
        package_bytes - envelope_bytes,
        &[],
    )?];
    let mut artifact_payloads = BTreeMap::new();
    let mut package_dependencies = vec!["campaign.owner_export".to_owned()];
    let mut bindings = Vec::new();
    for asset in descriptor.presentation_assets() {
        let payload = descriptor
            .read_member(&asset.member.member)
            .map_err(|error| {
                definition_error(
                    DefinitionErrorCode::HashMismatch,
                    &asset.member.member,
                    format!("cannot retain validated presentation payload: {error}"),
                )
            })?;
        artifacts.push(artifact_node(
            &asset.artifact_id,
            ArtifactKind::Asset,
            &format!("campaign/presentation/{}", asset.member.member),
            &asset.member.sha256,
            payload.len() as u64,
            &[],
        )?);
        package_dependencies.push(asset.artifact_id.clone());
        artifact_payloads.insert(asset.artifact_id.clone(), payload);
    }
    let environment_cache = owner_cache
        .map(|root| validate_campaign_environment_cache(root, &descriptor, &export_sha256, shared))
        .transpose()?
        .unwrap_or(false);
    let mut has_owner_audio = false;
    if !environment_cache
        && selection == CampaignSelection::LEVEL1
        && let Some(owner_cache) = owner_cache
    {
        crate::native_world::qualified_campaign_owner_cache(
            owner_cache,
            &descriptor.package_sha256,
            &export_sha256,
            &descriptor.campaign_spec.reset_sources.runtime.sha256,
        )
        .map_err(|error| {
            definition_error(
                DefinitionErrorCode::HashMismatch,
                "mc2_campaign.owner_cache.bindings",
                error.to_string(),
            )
        })?;
        let audio_artifacts = crate::native_world::qualified_fireball_sound_artifacts(owner_cache)
            .map_err(|error| {
                definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "mc2_campaign.owner_cache.fireball_audio",
                    error.to_string(),
                )
            })?;
        for artifact in &audio_artifacts {
            artifacts.push(artifact_node(
                artifact.artifact_id,
                ArtifactKind::Asset,
                artifact.logical_path,
                &artifact.content_hash,
                artifact.payload.len() as u64,
                &[],
            )?);
            package_dependencies.push(artifact.artifact_id.to_owned());
            artifact_payloads.insert(artifact.artifact_id.to_owned(), artifact.payload.clone());
        }
        let base_audio = audio_artifacts
            .first()
            .expect("qualified Fireball audio set is non-empty");
        has_owner_audio = true;
        bindings.push((
            SemanticId::parse(sim_definition::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID)?,
            sim_definition::SemanticValue::Reference(format!("sha256:{}", base_audio.content_hash)),
        ));
    }
    let package_dependency_refs = package_dependencies
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    artifacts.push(artifact_node(
        "campaign.package",
        ArtifactKind::Definition,
        "campaign/package",
        &descriptor.package_sha256,
        package_bytes,
        &package_dependency_refs,
    )?);
    if let Some(base_asset) = descriptor.presentation_assets().first() {
        bindings.push((
            SemanticId::parse(&base_asset.slot_id)?,
            sim_definition::SemanticValue::Reference(format!(
                "sha256:{}",
                base_asset.member.sha256
            )),
        ));
    }
    bindings.push((
        SemanticId::parse(ENEMY_DEFAULT_POLICY_ID)?,
        sim_definition::SemanticValue::Enum("classic_goat_v1".to_owned()),
    ));
    let mut requirement_ids = vec![
        crate::game_definition::CREATURE_POLICY_CAPABILITY_ID,
        SPEED_MULTIPLIERS_CAPABILITY_ID,
        "engine.flight.fixed_point",
        "engine.spell.projectile",
    ];
    if descriptor
        .level_definition()
        .objectives()
        .iter()
        .any(|objective| {
            matches!(
                objective.condition(),
                sim_definition::level_definition::ObjectiveCondition::DefeatRivalWizard(_)
            )
        })
    {
        requirement_ids.push("engine.objective.defeat_rival_wizard");
    }
    if descriptor
        .level_definition()
        .objectives()
        .iter()
        .any(|objective| {
            matches!(
                objective.condition(),
                sim_definition::level_definition::ObjectiveCondition::CastleManaPercent(_)
            )
        })
    {
        requirement_ids.push("engine.objective.castle_mana_percent");
    }
    if descriptor
        .level_definition()
        .objectives()
        .iter()
        .any(|objective| {
            matches!(
                objective.condition(),
                sim_definition::level_definition::ObjectiveCondition::NoLivingCreatures(_)
            )
        })
    {
        requirement_ids.push("engine.objective.no_living_creatures");
    }
    if descriptor
        .level_definition()
        .objectives()
        .iter()
        .any(|objective| {
            matches!(
                objective.condition(),
                sim_definition::level_definition::ObjectiveCondition::NoStandingBuildings
            )
        })
    {
        requirement_ids.push("engine.objective.no_standing_buildings");
    }
    if descriptor.local_player_fireball_mana_cost().is_some() {
        requirement_ids.push(FIREBALL_MANA_COST_CAPABILITY_ID);
    }
    if descriptor
        .level_definition()
        .entities()
        .iter()
        .any(|entity| entity.experience_scroll().is_some())
    {
        requirement_ids.push(EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID);
    }
    if descriptor
        .level_definition()
        .entities()
        .iter()
        .any(|entity| entity.house_construction().is_some())
    {
        requirement_ids.push(HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID);
        requirement_ids.push(HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID);
    }
    if descriptor
        .level_definition()
        .entities()
        .iter()
        .any(|entity| {
            entity.switch_overlap().is_some()
                && entity.kind()
                    == sim_definition::level_definition::LevelEntityKind::Switch(
                        sim_definition::level_definition::SwitchKind::AreaEntryTrigger,
                    )
        })
    {
        requirement_ids.push(AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID);
    }
    if descriptor
        .level_definition()
        .entities()
        .iter()
        .any(|entity| {
            entity.switch_overlap().is_some()
                && entity.kind()
                    == sim_definition::level_definition::LevelEntityKind::Switch(
                        sim_definition::level_definition::SwitchKind::AreaExitTrigger,
                    )
        })
    {
        requirement_ids.push(AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID);
    }
    if descriptor
        .level_definition()
        .entities()
        .iter()
        .any(|entity| {
            entity.switch_overlap().is_some()
                && entity.kind()
                    == sim_definition::level_definition::LevelEntityKind::Switch(
                        sim_definition::level_definition::SwitchKind::ExitSequenceTrigger,
                    )
        })
    {
        requirement_ids.push(EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID);
    }
    for entity in descriptor
        .level_definition()
        .entities()
        .iter()
        .filter(|entity| entity.creature_health().is_some())
    {
        let sim_definition::level_definition::LevelEntityKind::Creature(kind) = entity.kind()
        else {
            continue;
        };
        if let Some(capability_id) = creature_max_life_capability_id(kind)
            && !requirement_ids.contains(&capability_id)
        {
            requirement_ids.push(capability_id);
        }
    }
    if !descriptor.presentation_assets().is_empty() {
        requirement_ids.push("engine.presentation.indexed_asset");
    }
    if has_owner_audio {
        requirement_ids.push("engine.audio.semantic_asset");
    }
    let requirements = requirement_ids
        .into_iter()
        .map(|id| {
            Ok(RequiredCapability {
                id: SemanticId::parse(id)?,
                exact_version: 1,
            })
        })
        .collect::<crate::game_definition::Result<Vec<_>>>()?;
    let package = game_package_with_payloads(
        "mc2.campaign",
        1,
        requirements,
        artifacts,
        bindings,
        owner_provenance(&descriptor.package_sha256)?,
        artifact_payloads,
    )?;
    let definition = GameDefinition::from_package(package, &engine_capabilities()?, catalog)?;
    let definition = match selection {
        CampaignSelection::LEVEL1 | CampaignSelection::LEVEL2 | CampaignSelection::LEVEL3 => {
            with_level_and_runtime_flow(
                definition,
                descriptor.level_definition().clone(),
                mc2_runtime_flow(selection, descriptor.level_definition(), false)?,
            )
        }
        _ if selection == CampaignSelection::ordinary(4).expect("ordinary Cave mission") => {
            with_level_and_runtime_flow(
                definition,
                descriptor.level_definition().clone(),
                mc2_runtime_flow(selection, descriptor.level_definition(), true)?,
            )
        }
        _ if CampaignSelection::ordinary(selection.external_level) == Some(selection)
            || CampaignSelection::secret_destination(selection.internal_level)
                == Some(selection)
            || CampaignSelection::multiplayer(selection.internal_level) == Some(selection) =>
        {
            with_level_and_runtime_flow(
                definition,
                descriptor.level_definition().clone(),
                mc2_runtime_flow(selection, descriptor.level_definition(), true)?,
            )
        }
        _ => {
            return Err(definition_error(
                DefinitionErrorCode::InvalidSchema,
                "mc2_campaign.runtime_flow",
                "campaign selection has no qualified direct-mission binding",
            ));
        }
    };
    Ok((
        definition,
        descriptor.identity,
        descriptor.package_sha256,
        descriptor.campaign_spec.reset_sources.runtime.sha256,
    ))
}

fn validate_campaign_environment_cache(
    root: &Path,
    descriptor: &CampaignDescriptor,
    export_sha256: &str,
    shared: Option<&SharedBanks>,
) -> crate::game_definition::Result<bool> {
    use crate::presentation::environment_materials::{CACHE_SCHEMA, EnvironmentResources};
    let invalid = |message: String| {
        definition_error(
            DefinitionErrorCode::HashMismatch,
            "mc2_campaign.owner_cache.bindings",
            message,
        )
    };
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(root.join("manifest.json")).map_err(|error| invalid(error.to_string()))?,
    )
    .map_err(|error| invalid(error.to_string()))?;
    if manifest.get("schema").and_then(serde_json::Value::as_str) != Some(CACHE_SCHEMA) {
        return Ok(false);
    }
    let resources = EnvironmentResources::load_with_banks(root, shared)
        .map_err(|error| invalid(error.to_string()))?;
    let profile = resources
        .profile
        .ok_or_else(|| invalid("environment profile missing".to_owned()))?;
    let selection = descriptor.identity;
    if profile.external_level != selection.external_level
        || profile.internal_level != selection.internal_level
        || profile.map_type.id != selection.map_type_id
        || profile.campaign_package_sha256 != descriptor.package_sha256
        || profile.owner_export_package_sha256 != export_sha256
    {
        return Err(invalid(
            "environment cache does not match the opened campaign package".to_owned(),
        ));
    }
    Ok(true)
}

pub(in crate::campaign) fn mc2_runtime_flow(
    selection: CampaignSelection,
    level: &sim_definition::level_definition::LevelDefinition,
    include_cave: bool,
) -> crate::game_definition::Result<RuntimeFlowDefinition> {
    if CampaignSelection::multiplayer(selection.internal_level) == Some(selection) {
        return runtime_catalog::compose_mc2_source_catalog(selection, 1, &[]);
    }
    let witnesses = super::super::mc2_level_definition::required_package_objective_ids(
        selection.external_level, include_cave,
    )
    .map_err(|message| definition_error(
        DefinitionErrorCode::InvalidSchema, "mc2_campaign.runtime_flow", message,
    ))?;
    for witness in witnesses {
        if level.objective(&witness).is_none() {
            return Err(definition_error(
                DefinitionErrorCode::InvalidSchema,
                "mc2_campaign.runtime_flow",
                format!("semantic level binding is missing package witness {}", witness.as_str()),
            ));
        }
    }

    let (ordinary_count, secrets) = if CampaignSelection::ordinary(selection.external_level)
        == Some(selection)
    {
        (
            selection
                .external_level
                .max(if include_cave { 4 } else { 3 }),
            Vec::new(),
        )
    } else {
        let origin = (1..=25)
            .filter_map(CampaignSelection::ordinary)
            .find(|origin| {
                super::super::mc2_secret_flow::association_for(*origin, selection.internal_level).is_some()
            })
            .ok_or_else(|| {
                definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "mc2_campaign.runtime_flow",
                    "secret package has no source portal association",
                )
            })?;
        (origin.external_level, vec![selection.internal_level])
    };
    runtime_catalog::compose_mc2_source_catalog(selection, ordinary_count, &secrets)
}

fn campaign_package_bytes(root: &Path) -> crate::game_definition::Result<(u64, u64)> {
    let mut total = 0_u64;
    let mut envelope = 0_u64;
    for entry in fs::read_dir(root).map_err(|error| {
        definition_error(
            DefinitionErrorCode::Io,
            "mc2_campaign.package",
            format!("cannot enumerate campaign package: {error}"),
        )
    })? {
        let entry = entry.map_err(|error| {
            definition_error(
                DefinitionErrorCode::Io,
                "mc2_campaign.package",
                format!("cannot inspect campaign package: {error}"),
            )
        })?;
        let metadata = entry.metadata().map_err(|error| {
            definition_error(
                DefinitionErrorCode::Io,
                "mc2_campaign.package",
                format!("cannot inspect campaign package member: {error}"),
            )
        })?;
        let file_type = entry.file_type().map_err(|error| {
            definition_error(
                DefinitionErrorCode::Io,
                "mc2_campaign.package",
                error.to_string(),
            )
        })?;
        if !metadata.is_file() || file_type.is_symlink() {
            return Err(definition_error(
                DefinitionErrorCode::PathEscape,
                entry.path().display().to_string(),
                "campaign package contains a non-regular or symlink member",
            ));
        }
        total = total.checked_add(metadata.len()).ok_or_else(|| {
            definition_error(
                DefinitionErrorCode::OutOfRange,
                "mc2_campaign.package",
                "campaign package byte total overflows u64",
            )
        })?;
        let name = entry.file_name();
        if name == "manifest.json" || name == "campaign-definition.json" {
            envelope += metadata.len();
        }
    }
    Ok((total, envelope))
}


use super::{
    Arc,
    Mutex,
    CampaignBackendError,
    GameCompletionStatus,
    RuntimeFlowDestination,
    SemanticLevelId,
    Mc2CampaignAdapter,
    Mc2CampaignInputs,
    Mc2CampaignBackend,
    Mc2LoadingPresentation,
    Mc2RuntimePackageResolver,
    ResolvedMc2RuntimePackage,
    Mc2PendingSpellCarry,
    Mc2SemanticSpellCarry,
    SourceProcessContext,
    authored_portal_content_base,
    default_catalog,
    mc2_spell_family,
    loading_artwork_profile,
};

impl Mc2CampaignBackend {
    fn install_mission_picker_spells(
        &mut self,
        pending: Option<&Mc2SemanticSpellCarry>,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        let mut spells = match pending {
            Some(carry) => carry.clone(),
            None => self.initial_semantic_spell_carry()?,
        };
        let player = self.campaign.simulation().shared_spells().player_entity();
        let wizard = self.campaign.definition().wizard_settings.get(usize::from(player.model))
            .ok_or_else(|| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "local wizard map settings are absent".to_owned(),
            })?;
        for &(family, kind, _) in &super::super::mc2_spell_catalog::MC2_SPELL_BINDINGS {
            let index = usize::from(family);
            if wizard.starting_spells[index] != 0
                && wizard.blocked_spells[index] == 0
                && !spells.acquired.contains(&kind)
            {
                spells.acquired.push(kind);
            }
        }
        self.apply_semantic_spell_carry(&spells)
    }
}

impl ResolvedMc2RuntimePackage {
    fn validate_sound_bank_roles(
        &self,
        definition: &GameDefinition,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        use crate::game_definition::CampaignSampleRole;
        if let Some(slots) = self.sound_bank_slots
            && let Some(index) = definition.mc2_sample_bindings().find_map(|role| match role {
                CampaignSampleRole::Bank(index) if usize::from(index) > slots => Some(index),
                _ => None,
            })
        {
            return Err(crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: format!("published sound sample {index} is outside the selected source bank (1..={slots})"),
            });
        }
        Ok(())
    }
}

impl Mc2RuntimePackageResolver {
    /// The attached campaign is authoritative. Only detached runtimes consult
    /// the retained process context; resolver clones never share live globals.
    pub fn source_process_context(
        &self,
        runtime: &crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
    ) -> Result<SourceProcessContext, crate::game_runtime::RuntimeTransitionError> {
        if let Some(session) = runtime.session() {
            return Ok(session.backend().process_context(runtime.identity().source_player_names_visible));
        }
        let contexts = self.detached_source_contexts.lock().map_err(|_| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        Ok(SourceProcessContext { source_player_names_visible: runtime.identity().source_player_names_visible, ..contexts
            .get(&runtime.identity().runtime_id)
            .copied()
            .unwrap_or_default() })
    }

    // Retained saves keep their exact closed catalog and receipt identities.
    // Reconstruct that canonical prefix from current package inputs rather
    // than rewriting a save to adopt an installed ordinary or secret suffix.
    pub(super) fn retained_catalog_definition(
        &self,
        package: &ResolvedMc2RuntimePackage,
        requested: &RuntimeFlowDefinition,
    ) -> crate::game_definition::Result<Option<GameDefinition>> {
        if !self.flow.continues_catalog(requested) {
            return Ok(None);
        }
        let (ordinary_count, secrets) = runtime_catalog::dimensions(requested)?;
        let canonical = runtime_catalog::compose_mc2_source_catalog(package.selection, ordinary_count, &secrets)?;
        if &canonical != requested {
            return Ok(None);
        }
        let level = package
            .definition
            .level_definition()
            .expect("campaign has a level")
            .clone();
        Ok(Some(with_level_and_runtime_flow(
            (*package.definition).clone(),
            level,
            canonical,
        )))
    }

    // A restored in-flight definition may belong to an earlier revision of
    // this exact workspace. Verify the original pre-catalog definition is
    // retained there and remains a legal variant of the installed package.
    fn is_retained_workspace_definition(
        &self,
        package: &ResolvedMc2RuntimePackage,
        definition: &GameDefinition,
    ) -> Result<bool, crate::game_runtime::RuntimeTransitionError> {
        let Some(workspace) = package.inputs.authored_workspace.as_ref() else { return Ok(false); };
        let reject = |error: String| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message: error };
        let catalog = default_catalog().map_err(|error| reject(error.to_string()))?;
        let (base, selection, _, _) = load_mc2_campaign_internal(
            &package.inputs.package_root,
            package.inputs.owner_cache.as_deref(),
            &catalog,
            None,
        )
        .map_err(|error| reject(error.to_string()))?;
        if selection != package.selection { return Ok(false); }
        let Some(level) = definition.level_definition().cloned() else { return Ok(false); };
        let Some(flow) = base.runtime_flow().cloned() else { return Ok(false); };
        let candidate = with_level_and_runtime_flow(definition.clone(), level, flow);
        let Some(retained) = crate::game_definition::WorkspaceStore::open(workspace)
            .retained_definition(candidate.definition_hash())
            .map_err(|error| reject(error.to_string()))?
        else {
            return Ok(false);
        };
        // Older portal definitions store read-only authoring access under the
        // same revision hash. Recheck the typed payload when that metadata differs.
        if candidate != retained && candidate.verify_semantic_variant_of(&retained, &catalog).is_err() {
            return Ok(false);
        }
        Ok(authored_portal_content_base(&candidate, &base, &package.inputs, &catalog).is_ok())
    }

    pub(super) fn exact_package_for_definition(
        &self,
        definition: &GameDefinition,
    ) -> Result<&ResolvedMc2RuntimePackage, crate::game_runtime::RuntimeTransitionError> {
        let level_id = definition
            .runtime_flow()
            .map(RuntimeFlowDefinition::bound_level_id)
            .ok_or_else(
                || crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "resolver-bound definition has no semantic runtime flow".to_owned(),
                },
            )?;
        let package = self.package(level_id).ok_or_else(|| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: format!(
                    "installed package resolver has no binding for {}",
                    level_id.as_str()
                ),
            }
        })?;
        package.validate_sound_bank_roles(definition)?;
        if definition.package_graph_hash() != package.definition.package_graph_hash()
            || definition.definition_hash() != package.definition.definition_hash()
            || definition.revision() != package.definition.revision()
        {
            let retained = self
                .retained_catalog_definition(
                    package,
                    definition.runtime_flow().expect("bound definition flow"),
                )
                .map_err(|error| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: error.to_string(),
                    }
                })?;
            if retained.as_ref().is_some_and(|base| {
                definition.package_graph_hash() == base.package_graph_hash()
                    && definition.definition_hash() == base.definition_hash()
                    && definition.revision() == base.revision()
            }) {
                return Ok(package);
            }
            let same_flow = definition.runtime_flow() == package.definition.runtime_flow();
            if (same_flow || retained.is_some())
                && self.is_retained_workspace_definition(package, definition)?
            {
                return Ok(package);
            }
            return Err(
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: format!(
                        "definition {} is not the resolver's exact installed binding",
                        level_id.as_str()
                    ),
                },
            );
        }
        Ok(package)
    }

    /// Resolve an in-flight save against its installed package. A workspace
    /// admits its exact retained publications, including earlier structures.
    /// Unbound packages continue to admit supported semantic replay variants.
    pub(super) fn package_for_flight_save(
        &self,
        definition: &GameDefinition,
    ) -> Result<&ResolvedMc2RuntimePackage, super::Mc2CampaignReplaySaveError> {
        use super::Mc2CampaignReplaySaveError as Error;

        let flow = definition.runtime_flow().ok_or_else(|| Error::InvalidSave {
            message: "saved definition has no semantic runtime flow".into(),
        })?;
        let package = self
            .package(flow.bound_level_id())
            .ok_or_else(|| Error::InvalidSave {
                message: format!(
                    "installed resolver has no package for {}",
                    flow.bound_level_id().as_str()
                ),
            })?;
        if package.inputs.authored_workspace.is_some() {
            return self
                .exact_package_for_definition(definition)
                .map_err(Error::Runtime);
        }

        let retained = if Some(flow) != package.definition.runtime_flow() {
            self.retained_catalog_definition(package, flow)
                .map_err(Error::Definition)?
        } else {
            None
        };
        let catalog = default_catalog().map_err(Error::Definition)?;
        definition
            .verify_semantic_variant_of(retained.as_ref().unwrap_or(&package.definition), &catalog)
            .map_err(Error::Definition)?;
        package.validate_sound_bank_roles(definition).map_err(Error::Runtime)?;
        Ok(package)
    }

    /// Replace one installed definition only for a resolver-binding negative.
    /// The returned exact binding must be restored before the positive route.
    #[cfg(test)]
    pub(crate) fn replace_exact_definition_for_test(
        &mut self,
        definition: Arc<GameDefinition>,
    ) -> Result<Arc<GameDefinition>, crate::game_runtime::RuntimeTransitionError> {
        let level_id = definition
            .runtime_flow()
            .map(|flow| flow.bound_level_id().clone())
            .ok_or_else(
                || crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "test replacement definition has no semantic runtime flow".to_owned(),
                },
            )?;
        let package = self.by_level.get_mut(&level_id).ok_or_else(|| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: format!(
                    "installed package resolver has no binding for {}",
                    level_id.as_str()
                ),
            }
        })?;
        Ok(std::mem::replace(&mut package.definition, definition))
    }

    /// Load and close one unordered installed package set over its declared
    /// semantic runtime flow.
    ///
    /// # Errors
    ///
    /// Returns a typed definition error when a package is invalid, a derived
    /// level identity is duplicated, flow identities disagree, or any
    /// declared playable level is absent.
    pub fn load(
        inputs: impl IntoIterator<Item = Mc2CampaignInputs>,
    ) -> crate::game_definition::Result<Self> {
        Self::load_catalog(inputs, false)
    }

    /// Build the full mission graph for the menu of an installed campaign.
    /// The installer has already checked the environment banks. Keep their
    /// locations in the resolver so the player can qualify the selected bank
    /// again at the guarded transition into play.
    pub fn load_for_menu(
        inputs: impl IntoIterator<Item = Mc2CampaignInputs>,
    ) -> crate::game_definition::Result<Self> {
        Self::load_catalog(inputs, true)
    }

    fn load_catalog(
        inputs: impl IntoIterator<Item = Mc2CampaignInputs>,
        defer_environment: bool,
    ) -> crate::game_definition::Result<Self> {
        let catalog = default_catalog()?;
        let inputs_vec: Vec<Mc2CampaignInputs> = inputs.into_iter().collect();
        let shared = (inputs_vec.len() > 1).then(SharedBanks::default);
        let load_one = |input: Mc2CampaignInputs| -> crate::game_definition::Result<_> {
            let mut cache = input.owner_cache.as_deref();
            if defer_environment {
                // Legacy owner caches contribute artifacts to the definition
                // itself, so only the standalone environment format is eligible.
                #[derive(serde::Deserialize)]
                struct Header {
                    schema: String,
                }
                let header = cache
                    .and_then(|root| fs::read(root.join("manifest.json")).ok())
                    .and_then(|raw| serde_json::from_slice::<Header>(&raw).ok());
                if !header.is_some_and(|h| h.schema == crate::presentation::environment_materials::CACHE_SCHEMA)
                    || input.authored_workspace.is_some()
                {
                    return Err(definition_error(
                        DefinitionErrorCode::InvalidSchema,
                        "mc2_campaign.owner_cache",
                        "menu loading requires an installed environment for each mission",
                    ));
                }
                cache = None;
            }
            let (mut definition, selection, source_package_sha256, runtime_capture_sha256) =
                load_mc2_campaign_internal(
                    &input.package_root,
                    cache,
                    &catalog,
                    shared.as_ref(),
                )?;
            if let Some(workspace) = &input.authored_workspace {
                let retained = crate::game_definition::WorkspaceStore::open(workspace)
                    .active_definition().map_err(|error| definition_error(
                        DefinitionErrorCode::InvalidSchema, "mc2_campaign.authored_workspace",
                        error.to_string(),
                    ))?;
                authored_portal_content_base(&retained, &definition, &input, &catalog)?;
                definition = retained;
            }
            Ok((
                input,
                definition,
                selection,
                source_package_sha256,
                runtime_capture_sha256,
            ))
        };
        let loaded = if cfg!(target_arch = "wasm32") || inputs_vec.len() <= 1 {
            inputs_vec.into_iter().map(load_one).collect::<crate::game_definition::Result<Vec<_>>>()?
        } else {
            let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(inputs_vec.len());
            let chunk_size = inputs_vec.len().div_ceil(workers);
            let mut results: Vec<Option<_>> = (0..inputs_vec.len()).map(|_| None).collect();
            let mut slots: Vec<_> = inputs_vec.into_iter().map(Some).collect();
            std::thread::scope(|s| -> crate::game_definition::Result<()> {
                let mut handles = Vec::new();
                for (slot_chunk, out_chunk) in slots.chunks_mut(chunk_size).zip(results.chunks_mut(chunk_size)) {
                    let load_one = &load_one;
                    handles.push(s.spawn(move || -> crate::game_definition::Result<()> {
                        for (slot, out) in slot_chunk.iter_mut().zip(out_chunk.iter_mut()) {
                            if let Some(input) = slot.take() {
                                *out = Some(load_one(input)?);
                            }
                        }
                        Ok(())
                    }));
                }
                for h in handles {
                    h.join().expect("package loader thread")?;
                }
                Ok(())
            })?;
            results.into_iter().map(|r| r.expect("loaded package")).collect()
        };
        drop(shared);
        let selections = loaded
            .iter()
            .map(|(_, _, selection, _, _)| *selection)
            .collect::<Vec<_>>();
        let (ordinary_count, secret_indices) = runtime_catalog::installed(&selections)?;
        let verify_one = |(input, mut definition, selection, source_package_sha256, runtime_capture_sha256): (Mc2CampaignInputs, crate::game_definition::GameDefinition, _, _, _)| -> crate::game_definition::Result<_> {
            let level = definition
                .level_definition()
                .expect("validated campaign has a level")
                .clone();
            let installed_flow =
                runtime_catalog::compose_mc2_source_catalog(selection, ordinary_count, &secret_indices)?;
            definition = with_level_and_runtime_flow(definition, level, installed_flow);
            let definition = Arc::new(definition);
            definition.verify_identity()?;
            Ok((input, definition, selection, source_package_sha256, runtime_capture_sha256))
        };
        let verified = if cfg!(target_arch = "wasm32") || loaded.len() <= 1 {
            loaded.into_iter().map(verify_one).collect::<crate::game_definition::Result<Vec<_>>>()?
        } else {
            let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(loaded.len());
            let chunk_size = loaded.len().div_ceil(workers);
            let mut results: Vec<Option<_>> = (0..loaded.len()).map(|_| None).collect();
            let mut slots: Vec<_> = loaded.into_iter().map(Some).collect();
            std::thread::scope(|s| -> crate::game_definition::Result<()> {
                let mut handles = Vec::new();
                for (slot_chunk, out_chunk) in slots.chunks_mut(chunk_size).zip(results.chunks_mut(chunk_size)) {
                    let verify_one = &verify_one;
                    handles.push(s.spawn(move || -> crate::game_definition::Result<()> {
                        for (slot, out) in slot_chunk.iter_mut().zip(out_chunk.iter_mut()) {
                            if let Some(item) = slot.take() {
                                *out = Some(verify_one(item)?);
                            }
                        }
                        Ok(())
                    }));
                }
                for h in handles {
                    h.join().expect("package verify thread")?;
                }
                Ok(())
            })?;
            results.into_iter().map(|r| r.expect("verified package")).collect()
        };
        let mut flow: Option<RuntimeFlowDefinition> = None;
        let mut by_level = BTreeMap::new();
        for (input, definition, selection, source_package_sha256, runtime_capture_sha256) in verified {
            let candidate = definition.runtime_flow().cloned().ok_or_else(|| {
                definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    "runtime_package_resolver.flow",
                    "installed campaign definition has no semantic runtime flow",
                )
            })?;
            if let Some(expected) = &flow {
                if candidate.game_id() != expected.game_id()
                    || candidate.entry_level_id() != expected.entry_level_id()
                    || candidate.entries() != expected.entries()
                    || candidate.secret_entries() != expected.secret_entries()
                {
                    return Err(definition_error(
                        DefinitionErrorCode::DependencyFailed,
                        "runtime_package_resolver.flow",
                        "installed campaign definitions do not share one ordered semantic flow",
                    ));
                }
            } else {
                flow = Some(candidate.clone());
            }
            let level_id = candidate.bound_level_id().clone();
            if by_level
                .insert(
                    level_id.clone(),
                    ResolvedMc2RuntimePackage {
                        definition,
                        inputs: input,
                        selection,
                        source_package_sha256,
                        runtime_capture_sha256,
                        sound_bank_slots: None,
                    },
                )
                .is_some()
            {
                return Err(definition_error(
                    DefinitionErrorCode::DuplicateBinding,
                    level_id.as_str(),
                    "installed campaign package set duplicates a semantic level binding",
                ));
            }
        }
        let observed_flow = flow.ok_or_else(|| {
            definition_error(
                DefinitionErrorCode::InvalidSchema,
                "runtime_package_resolver.packages",
                "installed campaign package set is empty",
            )
        })?;
        for entry in observed_flow.entries() {
            if !by_level.contains_key(entry.level_id()) {
                return Err(definition_error(
                    DefinitionErrorCode::DependencyFailed,
                    entry.level_id().as_str(),
                    "installed campaign package set is missing a declared playable level",
                ));
            }
        }
        for entry in observed_flow.secret_entries() {
            let origin = by_level
                .get(entry.origin_level_id())
                .expect("secret origin belongs to closed ordinary flow");
            let destination = by_level.get(entry.secret_level_id()).ok_or_else(|| {
                definition_error(
                    DefinitionErrorCode::DependencyFailed,
                    entry.secret_level_id().as_str(),
                    "installed campaign package set is missing a declared secret mission",
                )
            })?;
            if super::super::mc2_secret_flow::entry_for(
                origin.selection,
                destination.selection.internal_level,
                origin
                    .definition
                    .runtime_flow()
                    .expect("validated ordinary flow"),
                destination
                    .definition
                    .runtime_flow()
                    .expect("validated secret flow"),
            )
            .as_ref()
                != Some(entry)
            {
                return Err(definition_error(
                    DefinitionErrorCode::InvalidSchema,
                    entry.secret_level_id().as_str(),
                    "installed secret package disagrees with the source portal association",
                ));
            }
        }
        if by_level.len() != observed_flow.entries().len() + observed_flow.secret_entries().len() {
            return Err(definition_error(
                DefinitionErrorCode::InvalidSchema,
                "runtime_package_resolver.packages",
                "installed campaign package set contains a level outside its closed flow",
            ));
        }
        let flow = by_level
            .get(observed_flow.entry_level_id())
            .and_then(|package| package.definition.runtime_flow())
            .cloned()
            .expect("closed package set contains its validated entry definition");
        Ok(Self {
            flow,
            by_level,
            pending_spell_carries: Arc::new(Mutex::new(BTreeMap::new())),
            detached_source_contexts: Arc::new(Mutex::new(BTreeMap::new())),
            replay_checkpoints: Arc::new(Mutex::new(Vec::new())),
        })
    }

    #[must_use]
    pub const fn flow(&self) -> &RuntimeFlowDefinition {
        &self.flow
    }

    /// Owner export and campaign package identities for audio-bank preflight.
    #[must_use]
    pub fn installed_audio_identity(&self, selection: CampaignSelection) -> Option<(&str, &str)> {
        let package = self
            .by_level
            .values()
            .find(|package| package.selection == selection)?;
        let owner = package
            .definition
            .artifacts()
            .iter()
            .find(|artifact| artifact.id == "campaign.owner_export")?;
        Some((
            owner.sha256.as_str(),
            package.source_package_sha256.as_str(),
        ))
    }

    /// Attach verified native sample extents without changing package or save identity.
    pub fn bind_installed_sound_bank_slots(&mut self, banks: &[(CampaignSelection, usize)]) {
        for package in self.by_level.values_mut() {
            package.sound_bank_slots = banks.iter().find_map(|&(selection, slots)| {
                (selection == package.selection).then_some(slots)
            });
        }
    }

    pub(super) fn package(&self, level_id: &SemanticLevelId) -> Option<&ResolvedMc2RuntimePackage> {
        self.by_level.get(level_id)
    }

    /// Return the original installed root for an exact semantic level binding.
    pub fn installed_package_root(&self, level_id: &SemanticLevelId) -> Option<&Path> {
        self.package(level_id).map(|package| package.inputs.package_root.as_path())
    }

    /// Bind the resolver-derived entry package at the runtime's guarded
    /// new-game boundary.
    pub fn new_game(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
    ) -> Result<crate::game_runtime::RuntimeIdentity, crate::game_runtime::RuntimeTransitionError>
    {
        let package = self
            .package(self.flow.entry_level_id())
            .expect("closed installed package set contains its entry level");
        package.validate_sound_bank_roles(&package.definition)?;
        runtime.new_game(guard, Arc::clone(&package.definition))
    }

    /// NewGameDialog reopens the retained frontier; only the map's explicit
    /// reset command clears progress and learned spell carry.
    pub fn show_new_game_map(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
    ) -> Result<crate::game_runtime::RuntimeIdentity, crate::game_runtime::RuntimeTransitionError>
    {
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let identity = runtime.show_new_game_map_resolved(guard, |level_id| {
            self.package(level_id)
                .map(|package| Arc::clone(&package.definition))
                .ok_or_else(
                    || crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "retained campaign frontier is not installed".to_owned(),
                    },
                )
        })?;
        if let Some(carry) = pending.get_mut(&guard.runtime_id) {
            if let Some(selected) = identity
                .campaign_menu
                .as_ref()
                .and_then(|map| map.selected_level_id.as_ref())
            {
                carry.destination_level.clone_from(selected);
            }
            carry.session_generation = runtime
                .campaign_session_generation()
                .expect("map owns its generation");
        }
        Ok(identity)
    }

    /// Observe the current Loading destination without opening or mutating it.
    pub fn loading_presentation(
        &self,
        runtime: &crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
    ) -> Result<Mc2LoadingPresentation, crate::game_runtime::RuntimeTransitionError> {
        use crate::game_runtime::{RuntimeMode, RuntimeTransitionError};
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let identity = runtime.identity();
        if identity.mode != RuntimeMode::Loading {
            return Err(RuntimeTransitionError::InvalidMode {
                expected: RuntimeMode::Loading,
                actual: identity.mode,
            });
        }
        let invalid = |message: &str| RuntimeTransitionError::InvalidRuntimeFlow {
            message: message.to_owned(),
        };
        let pending = identity
            .pending_definition
            .as_ref()
            .ok_or_else(|| invalid("Loading has no pending definition"))?;
        self.definition_presentation(pending, identity.presentation.cue_id)
    }

    /// Observe the exact installed presentation binding of an active session.
    /// This reads Playing or Paused without fabricating a Loading mode.
    pub fn active_entry_presentation(
        &self,
        runtime: &crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
    ) -> Result<Mc2LoadingPresentation, crate::game_runtime::RuntimeTransitionError> {
        use crate::game_runtime::{RuntimeDefinitionIdentity, RuntimeMode, RuntimeTransitionError};
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let identity = runtime.identity();
        if !matches!(identity.mode, RuntimeMode::Playing | RuntimeMode::Paused) {
            return Err(RuntimeTransitionError::InvalidMode {
                expected: RuntimeMode::Playing,
                actual: identity.mode,
            });
        }
        let session =
            runtime
                .session()
                .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "active runtime has no session".to_owned(),
                })?;
        let definition = session.definition();
        self.definition_presentation(
            &RuntimeDefinitionIdentity {
                package_graph_hash: definition.package_graph_hash().to_owned(),
                definition_hash: definition.definition_hash().to_owned(),
                definition_revision: definition.revision(),
                runtime_flow: definition.runtime_flow().cloned(),
            },
            identity.presentation.cue_id,
        )
    }

    pub(super) fn definition_presentation(
        &self,
        pending: &crate::game_runtime::RuntimeDefinitionIdentity,
        cue_id: crate::game_definition::SemanticPresentationCueId,
    ) -> Result<Mc2LoadingPresentation, crate::game_runtime::RuntimeTransitionError> {
        let invalid =
            |message: &str| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: message.to_owned(),
            };
        let flow = pending
            .runtime_flow
            .as_ref()
            .ok_or_else(|| invalid("pending definition has no runtime flow"))?;
        let package = self
            .package(flow.bound_level_id())
            .ok_or_else(|| invalid("pending level is not installed"))?;
        if pending.package_graph_hash != package.definition.package_graph_hash()
            || pending.definition_hash != package.definition.definition_hash()
            || pending.definition_revision != package.definition.revision()
            || package.definition.runtime_flow() != Some(flow)
        {
            return Err(invalid(
                "pending definition is not the exact installed loading binding",
            ));
        }
        let environment = match package.selection.map_type_id {
            0 => "day",
            1 => "night",
            2 => "cave",
            _ => {
                return Err(invalid(
                    "installed loading binding has an invalid environment",
                ));
            }
        };
        let owner_export = package
            .definition
            .artifacts()
            .iter()
            .find(|artifact| artifact.id == "campaign.owner_export")
            .ok_or_else(|| invalid("installed loading binding has no owner-export artifact"))?;
        Ok(Mc2LoadingPresentation {
            schema: "mc2-loading-presentation/v1",
            level_id: flow.bound_level_id().clone(),
            source_selection: package.selection,
            cue_id,
            package_graph_hash: pending.package_graph_hash.clone(),
            definition_hash: pending.definition_hash.clone(),
            definition_revision: pending.definition_revision,
            source_package_sha256: package.source_package_sha256.clone(),
            runtime_capture_sha256: package.runtime_capture_sha256.clone(),
            owner_export_package_sha256: owner_export.sha256.clone(),
            environment,
            artwork_profile: loading_artwork_profile(package.selection),
        })
    }

    /// PresentLevelDescription_80C30 suppresses both text and narration when
    /// the ordinary frontier's associated secret portal has been discovered.
    #[must_use]
    pub fn campaign_map_briefing<'a>(
        &self,
        identity: &'a crate::game_runtime::RuntimeIdentity,
    ) -> Option<super::Mc2MapBriefing<'a>> {
        let menu = identity.campaign_menu.as_ref()?;
        if menu.phase != crate::game_runtime::CampaignMenuPhase::MissionSelect {
            return None;
        }
        let level_id = menu.briefing_level_id.as_ref()?;
        let package = self.package(level_id)?;
        let flow = package.definition.runtime_flow()?;
        if flow.secret_entry(level_id).is_some()
            || identity.secret_campaign.as_ref().is_some_and(|progress| {
                flow.secret_entries().iter().any(|entry| {
                    entry.origin_level_id() == level_id
                        && progress.discovered_levels.contains(entry.secret_level_id())
                })
            })
        {
            return None;
        }
        let source_level = u8::try_from(package.selection.internal_level).ok()?;
        Some(super::Mc2MapBriefing {
            level_id,
            speech: super::super::objective_speech::ordinary_speech_segment(source_level, 0),
        })
    }

    #[must_use]
    pub fn campaign_briefing_speech(
        &self,
        runtime: &crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
    ) -> Option<super::super::objective_speech::SpeechSegment> {
        self.campaign_map_briefing(&runtime.identity())?.speech
    }

    /// Restore the generic Loading origin atomically with resolver carry state.
    pub fn cancel_loading(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
    ) -> Result<crate::game_runtime::RuntimeIdentity, crate::game_runtime::RuntimeTransitionError>
    {
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(crate::game_runtime::RuntimeTransitionError::Guard)?;
        let _pending = self.pending_spell_carries.lock().map_err(|_| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let identity = runtime.cancel_loading(guard)?;
        Ok(identity)
    }

    /// Abandon keeps entry spells/experience and the player's live hand marks.
    /// Only the successful-completion path promotes new jars and runtime XP.
    pub fn close_to_title(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_guard: crate::game_session::SessionGuard,
    ) -> Result<crate::game_runtime::RuntimeIdentity, crate::game_runtime::RuntimeTransitionError>
    {
        use crate::game_runtime::RuntimeTransitionError;
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let session = runtime
            .session()
            .ok_or_else(|| RuntimeTransitionError::InvalidMode {
                expected: crate::game_runtime::RuntimeMode::Playing,
                actual: runtime.identity().mode,
            })?;
        session
            .completion_status(session_guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::SessionGuard)?;
        self.exact_package_for_definition(session.definition())?;
        let carry = session.backend().abandoned_spell_carry()?;
        let source_context = self.source_process_context(runtime)?;
        let source_secret_announcement_count = session.backend().campaign.simulation().secret_announcement().collected_count;
        let destination_level = session
            .definition()
            .runtime_flow()
            .expect("campaign owns a flow")
            .bound_level_id()
            .clone();
        let session_generation = session
            .identity()
            .generation
            .checked_add(1)
            .ok_or(RuntimeTransitionError::GenerationExhausted)?;
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let mut contexts = self.detached_source_contexts.lock().map_err(|_| {
            RuntimeTransitionError::InvalidRuntimeFlow {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        let identity = runtime.close(guard, session_guard)?;
        contexts.insert(guard.runtime_id, source_context);
        pending.insert(
            guard.runtime_id,
            Mc2PendingSpellCarry {
                session_generation,
                destination_level,
                carry,
                source_secret_announcement_count,
            },
        );
        Ok(identity)
    }

    pub(super) fn unfinished_parent_continuation(
        &self,
        definition: &GameDefinition,
        progress: &crate::game_runtime::secret_flow::SecretFlowState,
    ) -> Result<
        Option<sim_definition::runtime_flow::RuntimeFlowSecretEntry>,
        crate::game_runtime::RuntimeTransitionError,
    > {
        let parent_flow = definition.runtime_flow().ok_or_else(|| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "ordinary parent has no runtime flow".to_owned(),
            }
        })?;
        let source = self.package(parent_flow.bound_level_id()).ok_or_else(|| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "ordinary parent package is not installed".to_owned(),
            }
        })?;
        let Some(association) = super::super::mc2_secret_flow::association_for_origin(source.selection)
        else {
            return Ok(None);
        };
        let retained = if definition.runtime_flow() != source.definition.runtime_flow() {
            self.retained_catalog_definition(source, parent_flow)
                .map_err(|error| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: error.to_string(),
                    }
                })?
        } else {
            None
        };
        let catalog = default_catalog().map_err(|error| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: error.to_string(),
            }
        })?;
        definition
            .verify_semantic_variant_of(retained.as_ref().unwrap_or(&source.definition), &catalog)
            .map_err(
                |error| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: error.to_string(),
                },
            )?;
        progress.validate_for_flow(parent_flow)?;
        let Some(destination) = self.by_level.values().find(|package| {
            package.selection.internal_level == association.destination_level_index()
        }) else {
            return Ok(None);
        };
        let destination_flow = destination.definition.runtime_flow().ok_or_else(|| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "secret destination has no runtime flow".to_owned(),
            }
        })?;
        Ok(super::super::mc2_secret_flow::unfinished_parent_continuation(
            source.selection,
            parent_flow,
            destination_flow,
            progress,
        ))
    }

    pub(super) fn retained_exit_continuation(
        &self,
        definition: &GameDefinition,
        progress: &crate::game_runtime::secret_flow::SecretFlowState,
    ) -> Result<
        Option<(
            crate::world::portals::OrdinaryExitRoute,
            sim_definition::runtime_flow::RuntimeFlowSecretEntry,
        )>,
        crate::game_runtime::RuntimeTransitionError,
    > {
        use crate::world::portals::OrdinaryExitRoute;

        let flow = definition.runtime_flow().ok_or_else(|| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "exit continuation has no runtime flow".to_owned(),
            }
        })?;
        if let Some(entry) = flow.secret_entry(flow.bound_level_id()) {
            progress.validate_for_flow(flow)?;
            return Ok(progress
                .return_frame()
                .filter(|frame| {
                    progress.discovered_secret_levels().contains(entry.secret_level_id())
                        && frame
                        .parent_campaign()
                        .completed_levels
                        .contains(frame.origin_level_id())
                        && !progress
                            .completed_secret_levels()
                            .contains(entry.secret_level_id())
                })
                .map(|_| {
                    (
                        OrdinaryExitRoute::SecretReturnFromParentContinuation,
                        entry.clone(),
                    )
                }));
        }

        Ok(self
            .unfinished_parent_continuation(definition, progress)?
            .map(|entry| (OrdinaryExitRoute::UnfinishedSecretContinuation, entry)))
    }

    /// Open the currently pending resolver-owned package through the ordinary
    /// MC2 gameplay adapter.
    pub fn open_pending(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
    ) -> Result<
        crate::game_runtime::RuntimeIdentity,
        crate::game_runtime::OpenLevelError<CampaignBackendError>,
    > {
        self.open_pending_with_environment(runtime, guard, session_id, None)
    }

    /// Use the environment just validated for the pending mission by the
    /// installed player. Never retain this borrow across a level transition.
    ///
    /// # Errors
    ///
    /// Rejects stale guards, missing packages and mismatched material identities.
    pub fn open_pending_with_environment(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        frames: Option<&crate::day_indexed_frame::DayIndexedFrameAssets>,
    ) -> Result<
        crate::game_runtime::RuntimeIdentity,
        crate::game_runtime::OpenLevelError<CampaignBackendError>,
    > {
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            crate::game_runtime::OpenLevelError::Transition(
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "resolver spell-carry state is unavailable".to_owned(),
                },
            )
        })?;
        let carry = pending.get(&guard.runtime_id).cloned();
        let mut contexts = self.detached_source_contexts.lock().map_err(|_| {
            crate::game_runtime::OpenLevelError::Transition(
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "source context owner is unavailable".to_owned(),
                },
            )
        })?;
        let source_context = contexts.get(&guard.runtime_id).copied();
        let secret_progress = runtime.secret_flow_state().clone();
        let completed_levels = runtime.completed_levels().to_vec();
        let from_campaign_map = runtime.loading_from_campaign();
        let free_play_start = from_campaign_map && runtime.free_play_all_missions();
        let dynamic_lighting_enabled = runtime
            .identity()
            .display_settings
            .dynamic_lighting;
        let show_help = runtime.identity().player_preferences.preferences.show_help;
        let opened = runtime.open_level_resolved_with_candidate(
            guard,
            &super::session::EntryAdapter { frames },
            session_id,
            |definition| {
                self.exact_package_for_definition(definition)
                    .map(|package| {
                        package
                            .inputs
                            .clone()
                            .with_dynamic_lighting(dynamic_lighting_enabled)
                    })
            },
            |candidate| {
                use crate::world::portals::OrdinaryExitRoute;

                let final_reward = from_campaign_map
                    && self.exact_package_for_definition(candidate.definition())?.selection.internal_level == 24;
                candidate.backend_mut().initial_final_reward = final_reward;

                let exit_route = if self
                    .unfinished_parent_continuation(candidate.definition(), &secret_progress)?
                    .is_some()
                {
                    OrdinaryExitRoute::UnfinishedSecretContinuation
                } else {
                    OrdinaryExitRoute::CampaignMap
                };
                if let Some(pending) = &carry {
                    let destination = candidate
                        .definition()
                        .runtime_flow()
                        .map(RuntimeFlowDefinition::bound_level_id);
                    if pending.session_generation != candidate.identity().generation
                        || destination != Some(&pending.destination_level)
                    {
                        return Err(
                        crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                            message:
                                "pending spell carry does not bind this exact Loading transition"
                                    .to_owned(),
                        },
                    );
                    }
                }
                let entry_carry = carry.as_ref().map(|pending| &pending.carry);
                if free_play_start && entry_carry.is_none_or(|carry| carry.acquired.is_empty()) {
                    candidate.backend_mut().install_mission_picker_spells(entry_carry)?;
                } else if let Some(carry) = entry_carry {
                    candidate.backend_mut().apply_semantic_spell_carry(carry)?;
                }
                if let Some(context) = source_context {
                    candidate
                        .backend_mut()
                        .install_initial_process_context(context)?;
                }
                // Spell-carry installation can rebuild the unpublished
                // simulation. Bind the route only after that replacement.
                candidate
                    .backend_mut()
                    .install_initial_exit_route(exit_route)?;
                let level = candidate
                    .definition()
                    .runtime_flow()
                    .ok_or_else(|| {
                        crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                            message: "selected mission has no runtime flow".to_owned(),
                        }
                    })?
                    .bound_level_id();
                let policy = if completed_levels.contains(level)
                    || secret_progress.completed_secret_levels().contains(level)
                {
                    super::super::rewards::MissionRewards::Suppressed
                } else {
                    super::super::rewards::MissionRewards::Enabled
                };
                candidate
                    .backend_mut()
                    .install_initial_mission_rewards(policy)?;
                candidate.backend_mut().initialize_fresh_help_preference(show_help);
                Ok(())
            },
        );
        if opened.is_ok() && carry.is_some() {
            pending.remove(&guard.runtime_id);
        }
        if opened.is_ok() {
            contexts.remove(&guard.runtime_id);
            runtime.reset_panel_transparency_to_level_default();
        }
        opened.map(|_| runtime.identity())
    }

    /// Consume an authoritative secret entry or secret completion before the
    /// ordinary completion edge. Package resolution and candidate construction
    /// precede publication, so an unavailable secret leaves the parent live.
    pub fn advance_secret_if_ready(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_guard: crate::game_session::SessionGuard,
    ) -> Result<
        Option<crate::game_runtime::SecretTransitionReceipt>,
        crate::game_runtime::RuntimeTransitionError,
    > {
        use crate::game_runtime::{RuntimeTransitionError, secret_flow::SecretMissionOutcome};
        use crate::world::portals::OrdinaryExitRoute;
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let Some(session) = runtime.session() else {
            return Ok(None);
        };
        let status = session
            .completion_status(session_guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::SessionGuard)?
            .value;
        let source = self.exact_package_for_definition(session.definition())?;
        let simulation = session.backend().campaign.simulation();
        let returning = runtime.secret_flow_state().return_frame().is_some();
        if returning && simulation.secret_banishment_result() {
            return self.abandon_secret_if_active(runtime, guard, session_guard);
        }
        if !returning && simulation.secret_entry_ready() {
            let association = super::super::mc2_secret_flow::association_for_origin(source.selection)
                .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "secret trigger has no source campaign association".to_owned(),
                })?;
            let destination = self
                .by_level
                .values()
                .find(|package| {
                    package.selection.internal_level == association.destination_level_index()
                })
                .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "source secret destination package is not installed".to_owned(),
                })?;
            destination.validate_sound_bank_roles(&destination.definition)?;
            let source_flow = session.definition().runtime_flow().ok_or_else(|| {
                RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "secret source has no runtime flow".to_owned(),
                }
            })?;
            let destination_flow = destination.definition.runtime_flow().ok_or_else(|| {
                RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "secret destination has no runtime flow".to_owned(),
                }
            })?;
            let entry = super::super::mc2_secret_flow::entry_for(
                source.selection,
                association.destination_level_index(),
                source_flow,
                destination_flow,
            )
            .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                message: "installed secret definition does not match the source association"
                    .to_owned(),
            })?;
            let from_parent_continuation = simulation.level_exit_sequence().ordinary_exit_route
                == OrdinaryExitRoute::UnfinishedSecretContinuation;
            if from_parent_continuation
                && self.unfinished_parent_continuation(
                    session.definition(),
                    runtime.secret_flow_state(),
                )? != Some(entry.clone())
            {
                return Err(RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "secret continuation no longer matches the retained campaign"
                        .to_owned(),
                });
            }
            let secret_id = entry.secret_level_id().clone();
            let carry = session.backend().transition_spell_carry()?;
            let context = session.backend().process_context(runtime.identity().source_player_names_visible);
            let secret_announcement = session.backend().secret_announcement_after_statistics().after_level_init();
            let rewards = simulation.mission_rewards();
            let show_help = runtime.identity().player_preferences.preferences.show_help;
            let receipt =
                runtime.enter_secret_resolved(guard, session_guard, |source_session| {
                    let generation = source_session
                        .identity()
                        .generation
                        .checked_add(1)
                        .and_then(std::num::NonZeroU64::new)
                        .ok_or(RuntimeTransitionError::GenerationExhausted)?;
                    let mut candidate = crate::game_session::GameSession::open_with_generation(
                        &Mc2CampaignAdapter,
                        Arc::clone(&destination.definition),
                        source_session.identity().session_id,
                        generation,
                        destination.inputs.clone().with_dynamic_lighting(
                            source_session.backend().dynamic_lighting_enabled(),
                        ),
                    )
                    .map_err(|error| {
                        RuntimeTransitionError::InvalidNextDefinition {
                            message: error.to_string(),
                        }
                    })?;
                    candidate.backend_mut().apply_semantic_spell_carry(&carry)?;
                    candidate.backend_mut().install_initial_secret_announcement(secret_announcement)?;
                    candidate
                        .backend_mut()
                        .install_initial_process_context(context)?;
                    candidate
                        .backend_mut()
                        .install_initial_mission_rewards(rewards)?;
                    if from_parent_continuation {
                        // sub_46830 calls LevelInitGame directly here. Only
                        // its outer sub_48350 clears setting_38545 bit 0x10.
                        candidate.backend_mut().install_initial_exit_route(
                            OrdinaryExitRoute::SecretReturnFromParentContinuation,
                        )?;
                    }
                    candidate.backend_mut().initialize_fresh_help_preference(show_help);
                    Ok((secret_id, candidate, destination.selection.map_type_id == 2))
                })?;
            return Ok(Some(receipt));
        }
        if !returning || !matches!(status, GameCompletionStatus::Completed { .. }) {
            return Ok(None);
        }
        let carry = session.backend().transition_spell_carry()?;
        let source_secret_announcement_count = session.backend().secret_announcement_after_statistics().collected_count;
        let context = session.backend().process_context(runtime.identity().source_player_names_visible);
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let mut contexts = self.detached_source_contexts.lock().map_err(|_| {
            RuntimeTransitionError::InvalidRuntimeFlow {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        let preview = runtime.secret_flow_state().is_free_play_preview();
        let return_cutscene = (!preview).then(|| runtime.secret_flow_state().return_frame())
            .flatten()
            .and_then(|frame| self.package(frame.origin_level_id()))
            .and_then(|package| crate::game_runtime::ending::milestone(package.selection.internal_level));
        let receipt = runtime.return_from_secret_resolved(
            guard,
            session_guard,
            SecretMissionOutcome::Completed,
            return_cutscene,
            |parent| {
                self.exact_package_for_definition(&parent.definition)?;
                super::super::mc2_secret_flow::activate_parent_after_secret_return(
                    source.selection,
                    parent,
                    !preview,
                )?;
                parent
                    .selected_level_id
                    .as_ref()
                    .and_then(|id| self.package(id))
                    .map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "retained secret origin is not installed".to_owned(),
                    })
            },
        )?;
        let destination_level = receipt
            .after
            .campaign_menu
            .as_ref()
            .and_then(|menu| menu.selected_level_id.clone())
            .expect("validated secret parent retains its selected origin");
        pending.insert(
            guard.runtime_id,
            Mc2PendingSpellCarry {
                session_generation: runtime
                    .campaign_session_generation()
                    .expect("secret return owns map lifetime"),
                destination_level,
                carry,
                source_secret_announcement_count,
            },
        );
        contexts.insert(guard.runtime_id, context);
        Ok(Some(receipt))
    }

    /// Return an abandoned MC2 secret mission to its retained campaign.
    /// Abandonment retains entry inventory and XP, but source player-reset
    /// copies the live hand marks even when no statistics are collected.
    pub fn abandon_secret_if_active(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_guard: crate::game_session::SessionGuard,
    ) -> Result<
        Option<crate::game_runtime::SecretTransitionReceipt>,
        crate::game_runtime::RuntimeTransitionError,
    > {
        use crate::game_runtime::{RuntimeTransitionError, secret_flow::SecretMissionOutcome};

        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let session = runtime
            .session()
            .ok_or_else(|| RuntimeTransitionError::InvalidMode {
                expected: crate::game_runtime::RuntimeMode::Playing,
                actual: runtime.identity().mode,
            })?;
        session
            .completion_status(session_guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::SessionGuard)?;
        let source = self.exact_package_for_definition(session.definition())?;
        if runtime.secret_flow_state().return_frame().is_none() {
            return Ok(None);
        }

        let carry = session.backend().abandoned_spell_carry()?;
        let context = session.backend().process_context(runtime.identity().source_player_names_visible);
        let source_secret_announcement_count = session.backend().campaign.simulation().secret_announcement().collected_count;
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let mut contexts = self.detached_source_contexts.lock().map_err(|_| {
            RuntimeTransitionError::InvalidRuntimeFlow {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        let preview = runtime.secret_flow_state().is_free_play_preview();
        let return_cutscene = (!preview).then(|| runtime.secret_flow_state().return_frame())
            .flatten()
            .and_then(|frame| self.package(frame.origin_level_id()))
            .and_then(|package| crate::game_runtime::ending::milestone(package.selection.internal_level));
        let receipt = runtime.return_from_secret_resolved(
            guard,
            session_guard,
            SecretMissionOutcome::Abandoned,
            return_cutscene,
            |parent| {
                self.exact_package_for_definition(&parent.definition)?;
                super::super::mc2_secret_flow::activate_parent_after_secret_return(
                    source.selection,
                    parent,
                    !preview,
                )?;
                parent
                    .selected_level_id
                    .as_ref()
                    .and_then(|id| self.package(id))
                    .map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "retained secret origin is not installed".to_owned(),
                    })
            },
        )?;
        let destination_level = receipt
            .after
            .campaign_menu
            .as_ref()
            .and_then(|menu| menu.selected_level_id.clone())
            .expect("validated secret parent retains its selected origin");
        pending.insert(
            guard.runtime_id,
            Mc2PendingSpellCarry {
                session_generation: runtime
                    .campaign_session_generation()
                    .expect("abandoned secret return owns map lifetime"),
                destination_level,
                carry,
                source_secret_announcement_count,
            },
        );
        contexts.insert(guard.runtime_id, context);
        Ok(Some(receipt))
    }

    /// Resolve the active semantic completion edge and accept it without a
    /// caller-provided level identity, definition, or package path.
    pub fn accept_transition(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_guard: crate::game_session::SessionGuard,
    ) -> Result<
        crate::game_runtime::CompletionTransitionReceipt,
        crate::game_runtime::RuntimeTransitionError,
    > {
        // Reject stale outer identities before consulting resolver-owned state.
        // A successful completion leaves a pending carry for the same runtime,
        // so that carry must not mask a duplicate's generation mismatch.
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(crate::game_runtime::RuntimeTransitionError::Guard)?;
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        if pending.contains_key(&guard.runtime_id) {
            return Err(
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "resolver already owns a pending spell carry for this runtime"
                        .to_owned(),
                },
            );
        }
        let mut contexts = self.detached_source_contexts.lock().map_err(|_| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        let source = runtime.session().ok_or_else(|| crate::game_runtime::RuntimeTransitionError::InvalidMode {
            expected: crate::game_runtime::RuntimeMode::Playing,
            actual: runtime.identity().mode,
        })?;
        let source_package = self.exact_package_for_definition(source.definition())?;
        let source_index = source_package.selection.internal_level;
        let reward_enabled = source.backend().campaign.simulation().mission_rewards() != super::super::rewards::MissionRewards::Suppressed;
        let ordinary = source_index <= 24;
        let final_reward = source.backend().initial_final_reward;
        let source_player_names_visible = runtime.identity().source_player_names_visible;
        let source_secret_announcement_count = if reward_enabled || ordinary {
            source.backend().secret_announcement_after_statistics().collected_count
        } else { source.backend().campaign.simulation().secret_announcement().collected_count };
        // A repeat suppresses experience banking, not the source result bit.
        // Film history itself prevents a seen milestone from playing again;
        // final-level credits are entered on every successful completion.
        let campaign_return = (reward_enabled || ordinary).then(||
            (crate::game_runtime::ending::milestone(source_index), source_index == 24));
        let (receipt, (carry, source_context)) = runtime.accept_transition_resolved_with_source(
            guard,
            session_guard,
            |source_definition, destination| {
                self.exact_package_for_definition(source_definition)?;
                match destination {
                    RuntimeFlowDestination::Level { level_id } => self
                        .package(level_id)
                        .map(|package| {
                            crate::game_runtime::ResolvedCompletionTarget::Level(Arc::clone(
                                &package.definition,
                            ))
                        })
                        .ok_or_else(|| {
                            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                                message: format!(
                                    "installed package resolver has no binding for {}",
                                    level_id.as_str()
                                ),
                            }
                        }),
                    RuntimeFlowDestination::Title { .. } => {
                        Ok(crate::game_runtime::ResolvedCompletionTarget::Title)
                    }
                }
            },
            |session| {
                let mut carry = if final_reward {
                    session.backend().final_victory_spell_carry()
                } else if reward_enabled {
                    session.backend().transition_spell_carry()
                } else {
                    session.backend().initial_semantic_spell_carry().and_then(|mut carry| {
                        // CollectLevelStats retains spells picked up during a
                        // replay, although sub_6DB50 does not bank its XP.
                        let live = session.backend().semantic_spell_carry()?;
                        carry.hand_marks = live.hand_marks;
                        if ordinary {
                            for spell in live.acquired {
                                if !carry.acquired.contains(&spell) {
                                    carry.acquired.push(spell);
                                }
                            }
                            carry.acquired.sort_by_key(|spell| mc2_spell_family(*spell));
                        }
                        Ok(carry)
                    })
                }?;
                // A debug win can skip the triggers that spawn pickups. Read the
                // departing mission's placements, without awarding XP or tiers.
                if session.backend().campaign.simulation().debug_cheats.forced_win
                    && let Some(level) = session.definition().level_definition()
                {
                    for entity in level.entities() {
                        if let crate::level_definition::LevelEntityKind::SpellPickup(spell) = entity.kind()
                            && !carry.acquired.contains(&spell)
                        {
                            carry.acquired.push(spell);
                        }
                    }
                    carry.acquired.sort_by_key(|spell| mc2_spell_family(*spell));
                }
                Ok((carry, session.backend().process_context(source_player_names_visible)))
            },
            campaign_return,
            if reward_enabled || ordinary { crate::game_runtime::CompletionDisposition::Results }
            else { crate::game_runtime::CompletionDisposition::ReplayMap },
        )?;
        contexts.insert(guard.runtime_id, source_context);
        let destination_level = if receipt.disposition == crate::game_runtime::CompletionDisposition::ReplayMap {
            receipt.after.campaign_menu.as_ref().and_then(|menu| menu.selected_level_id.clone())
                .unwrap_or_else(|| receipt.completed_level_id.clone())
        } else {
            match &receipt.completion_destination {
                RuntimeFlowDestination::Level { level_id } => level_id.clone(),
                RuntimeFlowDestination::Title { .. } => receipt.completed_level_id.clone(),
            }
        };
        let replaced = pending.insert(
            guard.runtime_id,
            Mc2PendingSpellCarry {
                session_generation: receipt.source_session.generation + 1,
                destination_level,
                carry,
                source_secret_announcement_count,
            },
        );
        debug_assert!(replaced.is_none());
        Ok(receipt)
    }

    /// Apply a guarded campaign map action and resolve semantic selections
    /// through the same immutable installed package set used for loading.
    pub fn campaign_menu_command(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        command: crate::game_runtime::CampaignMenuCommand,
    ) -> Result<crate::game_runtime::RuntimeIdentity, crate::game_runtime::RuntimeTransitionError>
    {
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let reset = matches!(
            command,
            crate::game_runtime::CampaignMenuCommand::ResetCampaign
        );
        let identity = runtime.campaign_menu_command_resolved(guard, command, |level_id| {
            self.package(level_id)
                .map(|package| Arc::clone(&package.definition))
                .ok_or_else(
                    || crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "selected mission is not installed".to_owned(),
                    },
                )
        })?;
        if reset {
            pending.remove(&guard.runtime_id);
        } else if let Some(carry) = pending.get_mut(&guard.runtime_id) {
            let selected = identity
                .campaign_menu
                .as_ref()
                .and_then(|menu| menu.selected_level_id.as_ref())
                .or_else(|| {
                    identity
                        .pending_definition
                        .as_ref()
                        .and_then(|definition| definition.runtime_flow.as_ref())
                        .map(RuntimeFlowDefinition::bound_level_id)
                });
            if let Some(selected) = selected {
                carry.destination_level.clone_from(selected);
            }
        }
        Ok(identity)
    }
}
