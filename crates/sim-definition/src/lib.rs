//! Neutral, immutable game-package and definition domain.
//!
//! This module owns definition identity, semantic discovery, and atomic
//! definition transactions. It does not own a live gameplay session,
//! transport, or gameplay scheduler.

mod asset_slot;
mod campaign_sprite;
pub use campaign_sprite::CampaignSpriteRole;
mod audio_asset;
pub mod authored_class;
pub mod authored_game;
pub mod authored_house;
pub mod authored_world;
pub mod procedural;
pub mod meta_progression;
pub mod spell_combinator;
mod catalog;
pub mod coop;
pub use coop::{CastleSharingMode, CoopConfig, CoopDifficultyScaling, CoopRevivePolicy, FriendlyFireMode};
pub mod mc2_presentation;
mod operation;
mod package;
mod presentation_asset;
pub mod terrain_geometry;
pub mod hosted_terrain;
pub mod terrain_shading;
mod transaction;

#[cfg(test)]
mod authored_world_tests;

#[cfg(feature = "mc2")]
#[doc(hidden)]
pub mod adapter;

#[must_use]
pub fn definition_error(
    code: DefinitionErrorCode,
    path_or_id: impl Into<String>,
    message: impl Into<String>,
) -> DefinitionError {
    DefinitionError::new(code, path_or_id, message)
}
pub mod game_manifest;
pub mod visual_pack;
pub use visual_pack::{VisualPack, VisualBanks, BankDescriptor, VisualFile, IndexedLayer, VISUAL_PACK_SCHEMA};
pub mod game_discovery;
pub mod level_definition;
pub mod runtime_flow;

pub use asset_slot::{AssetSlot, AuthoredAssetBinding, CampaignSampleRole, MC2_MAX_SOUND_ID, CampaignSpellAudioRole, SemanticAudioEvent, SpellSpriteRole};
pub use audio_asset::{AdaptiveMusicDeck, BoundAudioAsset, PcmWaveAsset, SpatialAudioParams};
pub use catalog::{
    Access, ApplyBinding, DescriptorKind, MutationTiming, ReadBackBinding, ReadBinding,
    SemanticBinding, SemanticCatalog, SemanticDescriptor, SemanticId, SemanticValue,
    TemporalContract, ValidateBinding, ValueType, default_catalog,
};
pub use operation::{
    ArtifactId, DefinitionOperation, IntegerParameter, OptionParameter, PresentationAssetSlot,
};
pub use package::{
    ARCHER_MAX_LIFE_CAPABILITY_ID, AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID,
    AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID, ArtifactKind, ArtifactNode, BEE_MAX_LIFE_CAPABILITY_ID,
    CREATURE_POLICY_CAPABILITY_ID, CompiledCapability, CompiledCapabilityRegistry,
    DRAGON_MAX_LIFE_CAPABILITY_ID, EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID,
    EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID, FIREBALL_MANA_COST_CAPABILITY_ID,
    FIREFLY_MAX_LIFE_CAPABILITY_ID, GOAT_MAX_LIFE_CAPABILITY_ID, GamePackage,
    HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID, HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID,
    PackageProvenance, PackageProvenanceKind, RequiredCapability, SKELETON_MAX_LIFE_CAPABILITY_ID,
    SPEED_MULTIPLIERS_CAPABILITY_ID, TRADER_MAX_LIFE_CAPABILITY_ID,
    VILLAGER_MAX_LIFE_CAPABILITY_ID, WORM_MAX_LIFE_CAPABILITY_ID, creature_max_life_capability_id,
    engine_capabilities,
};
pub use presentation_asset::{
    BoundPresentationAsset, CompatiblePresentationArtifact, INDEXED_SPRITE_SCHEMA,
    IndexedPresentationAsset, PresentationAssetBudgets,
};
pub use transaction::{
    APPLY_RECEIPT_SCHEMA, ApplyReceipt, ApplyStatus, CHANGE_SET_SCHEMA, ChangeSet,
    ChangeSetBuilder, DefinitionDiff, Diagnostic, HostedPlacementLimits, PublicationFault, RequestedTiming,
    TransactionError, TransactionErrorCode, VALIDATION_RECEIPT_SCHEMA, ValidationReceipt,
    WORKSPACE_SCHEMA, WorkspaceInspection, WorkspaceStore,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
};

use level_definition::{CreatureKind, LevelDefinition, LevelEntityKind};
use runtime_flow::RuntimeFlowDefinition;

pub const GAME_PACKAGE_SCHEMA: &str = "carpet-flight-game-package/v1";
pub const GAME_DEFINITION_SCHEMA: &str = "carpet-flight-game-definition/v11";
pub const SEMANTIC_CONTRACT_VERSION: &str = "36.0";

pub const FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID: &str = "audio.spell.fireball.launch_sound";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DefinitionErrorCode {
    InvalidRequest,
    InvalidSchema,
    UnknownMember,
    PathEscape,
    HashMismatch,
    InvalidProvenance,
    ExecutableCapabilityForbidden,
    CapabilityUnavailable,
    DependencyCycle,
    ArtifactCollision,
    InvalidSemanticId,
    SemanticIdCollision,
    DuplicateDescriptor,
    DuplicateBinding,
    CatalogBindingMismatch,
    UndiscoverableSetter,
    IncompleteWritableBinding,
    UnknownSemanticId,
    TypeMismatch,
    OutOfRange,
    DependencyFailed,
    Io,
}

impl DefinitionErrorCode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::InvalidSchema => "PACKAGE_INVALID",
            Self::UnknownMember => "PACKAGE_UNKNOWN_MEMBER",
            Self::PathEscape => "PACKAGE_PATH_ESCAPE",
            Self::HashMismatch => "HASH_MISMATCH",
            Self::InvalidProvenance => "PROVENANCE_INVALID",
            Self::ExecutableCapabilityForbidden => "PACKAGE_EXECUTABLE_CAPABILITY_FORBIDDEN",
            Self::CapabilityUnavailable => "CAPABILITY_UNAVAILABLE",
            Self::DependencyCycle => "PACKAGE_DEPENDENCY_CYCLE",
            Self::ArtifactCollision => "PACKAGE_ARTIFACT_COLLISION",
            Self::InvalidSemanticId => "INVALID_SEMANTIC_ID",
            Self::SemanticIdCollision => "SEMANTIC_ID_COLLISION",
            Self::DuplicateDescriptor => "DUPLICATE_DESCRIPTOR",
            Self::DuplicateBinding => "DUPLICATE_BINDING",
            Self::CatalogBindingMismatch => "CATALOG_BINDING_MISMATCH",
            Self::UndiscoverableSetter => "UNDISCOVERABLE_SETTER",
            Self::IncompleteWritableBinding => "INCOMPLETE_WRITABLE_BINDING",
            Self::UnknownSemanticId => "UNKNOWN_ID",
            Self::TypeMismatch => "TYPE_MISMATCH",
            Self::OutOfRange => "OUT_OF_RANGE",
            Self::DependencyFailed => "DEPENDENCY_FAILED",
            Self::Io => "IO",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefinitionError {
    pub code: DefinitionErrorCode,
    pub path_or_id: String,
    pub message: String,
}

impl DefinitionError {
    pub(crate) fn new(
        code: DefinitionErrorCode,
        path_or_id: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            path_or_id: path_or_id.into(),
            message: message.into(),
        }
    }

    #[must_use]
    pub fn to_json(&self, operation: &str) -> Value {
        json!({
            "code": self.code.as_str(),
            "message": self.message,
            "path_or_id": self.path_or_id,
            "operation": operation,
            "retryable": false,
            "state_changed": false,
            "remediation": "repair the named input, then rerun the same read-only operation",
            "safe_alternative": "capabilities",
            "expected_identity": Value::Null,
            "actual_identity": Value::Null,
        })
    }
}

impl fmt::Display for DefinitionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} at {}: {}",
            self.code.as_str(),
            self.path_or_id,
            self.message
        )
    }
}

impl Error for DefinitionError {}

pub type Result<T> = std::result::Result<T, DefinitionError>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GameDefinition {
    schema: String,
    revision: u64,
    definition_hash: String,
    package_id: String,
    package_version: u64,
    package_graph_hash: String,
    artifact_graph_hash: String,
    required_capabilities: Vec<RequiredCapability>,
    values: BTreeMap<SemanticId, SemanticValue>,
    artifacts: Vec<ArtifactNode>,
    #[serde(default)]
    artifact_payloads: BTreeMap<String, Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level_definition: Option<LevelDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runtime_flow: Option<RuntimeFlowDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_game_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_world_edits: Option<authored_world::AuthoredWorldEdits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mc2_goat_visual: Option<mc2_presentation::Mc2GoatVisual>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mc2_imported_presentation: Option<mc2_presentation::ImportedPresentation>,
    provenance: PackageProvenance,
}

impl GameDefinition {
    /// Project one catalog descriptor through the capabilities of this
    /// immutable definition.
    ///
    /// Engine-wide catalog entries can be writable for one package while any
    /// definition without the matching runtime consumer must advertise the
    /// same semantic value as read-only.
    #[must_use]
    pub fn semantic_descriptor(
        &self,
        catalog: &SemanticCatalog,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        if id.as_str() == mc2_presentation::MC2_GOAT_VISUAL_SLOT && self.supports_mc2_goat_visual() {
            return Some(SemanticDescriptor {
                id: id.clone(), descriptor_version: 1, kind: DescriptorKind::AssetSlot,
                value_type: ValueType::Reference, unit: None,
                default_value: SemanticValue::Structured(serde_json::Value::Null),
                minimum: None, maximum: None, enum_values: Vec::new(), access: Access::Writable,
                mutation_timing: MutationTiming::SessionReset,
                determinism_role: "presentation only; source selector clocks and gameplay remain unchanged".into(),
                dependencies: vec!["descriptor-backed MC2 campaign".into()],
                side_effects: vec!["reopen binds the immutable replacement".into()],
                scope: "MC2 Goat directional animation".into(),
                provenance_origin: "owner-local MC2 campaign".into(),
                provenance_content_hash: self.package_graph_hash.clone(), temporal_contract: None,
                summary: "Optional indexed Goat sprite: three direction groups of five source-clock frames.".into(),
            });
        }
        let mut descriptor = catalog.descriptor(id)?.clone();
        if id.as_str() == OptionParameter::EnemyDefaultPolicy.as_str() {
            let capability_present = self.required_capabilities.iter().any(|requirement| {
                requirement.id.as_str() == CREATURE_POLICY_CAPABILITY_ID
                    && requirement.exact_version == 1
            });
            let package_has_goats = self.level_definition.as_ref().is_none_or(|level| {
                level
                    .entities()
                    .iter()
                    .any(|entity| entity.kind() == LevelEntityKind::Creature(CreatureKind::Goat))
            });
            if !capability_present || !package_has_goats {
                descriptor.access = Access::ReadOnly;
            }
        }
        if id.as_str() == IntegerParameter::FireballManaCost.as_str()
            && !self.required_capabilities.iter().any(|requirement| {
                requirement.id.as_str() == FIREBALL_MANA_COST_CAPABILITY_ID
                    && requirement.exact_version == 1
            })
        {
            descriptor.access = Access::ReadOnly;
        }
        if matches!(
            id.as_str(),
            "spell.speed.tier0.multiplier"
                | "spell.speed.tier1.multiplier"
                | "spell.speed.tier2.multiplier"
        ) && !self.required_capabilities.iter().any(|requirement| {
            requirement.id.as_str() == SPEED_MULTIPLIERS_CAPABILITY_ID
                && requirement.exact_version == 1
        }) {
            descriptor.access = Access::ReadOnly;
        }
        if matches!(
            id.as_str(),
            "presentation.spell.fireball.projectile_asset" | FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID
        ) {
            let required_capability = if id.as_str() == FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID {
                "engine.audio.semantic_asset"
            } else {
                "engine.presentation.indexed_asset"
            };
            let capability_present = self.required_capabilities.iter().any(|requirement| {
                requirement.id.as_str() == required_capability && requirement.exact_version == 1
            });
            let has_choice = matches!(
                self.compatible_presentation_artifacts(id),
                Ok(artifacts) if artifacts.len() >= 2
            );
            if !capability_present || !has_choice {
                descriptor.access = Access::ReadOnly;
            }
        }
        Some(descriptor)
    }

    /// Project every engine catalog descriptor through this definition's
    /// package-specific runtime capabilities.
    #[must_use]
    pub fn semantic_descriptors(&self, catalog: &SemanticCatalog) -> Vec<SemanticDescriptor> {
        let mut rows: Vec<_> = catalog.descriptors()
            .filter_map(|descriptor| self.semantic_descriptor(catalog, &descriptor.id)).collect();
        if self.supports_mc2_goat_visual() {
            let id = SemanticId::parse(mc2_presentation::MC2_GOAT_VISUAL_SLOT).expect("static Goat visual slot");
            if let Some(descriptor) = self.semantic_descriptor(catalog, &id) { rows.push(descriptor); }
        }
        rows
    }

    /// Materialize an immutable definition from one validated package.
    ///
    /// # Errors
    ///
    /// Returns an error before construction if a required capability, binding,
    /// semantic value, or catalog relationship is invalid.
    pub fn from_package(
        package: GamePackage,
        capabilities: &CompiledCapabilityRegistry,
        catalog: &SemanticCatalog,
    ) -> Result<Self> {
        capabilities.require_all(&package.required_capabilities)?;
        let mut values = catalog
            .descriptors()
            .map(|descriptor| (descriptor.id.clone(), descriptor.default_value.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut observed = BTreeSet::new();
        for (id, value) in &package.bindings {
            if !observed.insert(id.clone()) {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::SemanticIdCollision,
                    id.as_str(),
                    "package binds the same semantic ID more than once",
                ));
            }
            let descriptor = catalog.descriptor(id).ok_or_else(|| {
                DefinitionError::new(
                    DefinitionErrorCode::UnknownSemanticId,
                    id.as_str(),
                    "package binding is not declared by the engine catalog",
                )
            })?;
            descriptor.validate_value(value, id.as_str())?;
            values.insert(id.clone(), value.clone());
        }

        let mut definition = Self {
            schema: GAME_DEFINITION_SCHEMA.to_owned(),
            revision: 1,
            definition_hash: String::new(),
            package_id: package.package_id,
            package_version: package.package_version,
            package_graph_hash: package.package_graph_hash,
            artifact_graph_hash: package.artifact_graph_hash,
            required_capabilities: package.required_capabilities,
            values,
            artifacts: package.artifacts,
            artifact_payloads: package.artifact_payloads,
            level_definition: None,
            runtime_flow: None,
            authored_game_revision: None,
            authored_world_edits: None,
            mc2_goat_visual: None,
            mc2_imported_presentation: None,
            provenance: package.provenance,
        };
        definition.verify_bound_presentation_assets(catalog)?;
        definition.definition_hash = definition.compute_hash();
        Ok(definition)
    }

    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn definition_hash(&self) -> &str {
        &self.definition_hash
    }

    #[must_use]
    pub fn package_id(&self) -> &str {
        &self.package_id
    }

    #[must_use]
    pub const fn package_version(&self) -> u64 {
        self.package_version
    }

    #[must_use]
    pub fn package_graph_hash(&self) -> &str {
        &self.package_graph_hash
    }

    #[must_use]
    pub fn artifact_graph_hash(&self) -> &str {
        &self.artifact_graph_hash
    }

    #[must_use]
    pub fn required_capabilities(&self) -> &[RequiredCapability] {
        &self.required_capabilities
    }

    #[must_use]
    pub fn artifacts(&self) -> &[ArtifactNode] {
        &self.artifacts
    }

    /// Package-authored semantic level content, when the package defines a
    /// playable level rather than only reusable engine values or assets.
    #[must_use]
    pub const fn level_definition(&self) -> Option<&LevelDefinition> {
        self.level_definition.as_ref()
    }

    /// Package-bound semantic identity and declared completion destination for
    /// this playable definition, when its adapter supplies one.
    #[must_use]
    pub const fn runtime_flow(&self) -> Option<&RuntimeFlowDefinition> {
        self.runtime_flow.as_ref()
    }

    /// The immutable game publication that selected this mission definition.
    #[must_use]
    pub fn authored_game_revision(&self) -> Option<&str> {
        self.authored_game_revision.as_deref()
    }

    /// Bind an exact authored mission definition to a published game revision.
    /// The source definition itself remains unchanged and must be the revision's
    /// recorded input for this mission.
    pub fn bind_authored_game(
        &self,
        revision: &authored_game::AuthoredGameRevision,
    ) -> Result<Self> {
        self.verify_identity()?;
        revision.verify().map_err(|message| {
            DefinitionError::new(DefinitionErrorCode::InvalidRequest, "authored_game", message)
        })?;
        if self.authored_world_edits.is_none() || self.authored_game_revision.is_some() {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "authored_game",
                "game publication requires an unbound authored mission definition",
            ));
        }
        let level = self.runtime_flow.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "authored_game",
                "mission has no runtime flow",
            )
        })?
            .bound_level_id();
        if revision.definitions().get(level).map(String::as_str) != Some(self.definition_hash()) {
            return Err(DefinitionError::new(
                DefinitionErrorCode::HashMismatch,
                level.as_str(),
                "mission definition does not match the published game revision",
            ));
        }
        let mut bound = self.clone();
        bound.runtime_flow = Some(revision.flow().bound_to(level)?);
        bound.authored_game_revision = Some(revision.hash().to_owned());
        bound.definition_hash = bound.compute_hash();
        bound.verify_identity()?;
        Ok(bound)
    }

    /// Verify a structural authored variant while retaining the original
    /// package, flow, catalog and imported-row invariants.
    pub fn verify_authored_variant_of(&self, base: &Self, catalog: &SemanticCatalog) -> Result<()> {
        self.verify_identity()?;
        base.verify_identity()?;
        if self.authored_world_edits.is_none() || base.authored_world_edits.is_none() {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                "definition.authored_world",
                "both definitions must be authored worlds",
            ));
        }
        let candidate = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                "definition.level_definition",
                "authored level missing",
            )
        })?;
        let original = base.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                "definition.level_definition",
                "base level missing",
            )
        })?;
        candidate
            .verify_authored_variant_of(original)
            .map_err(|message| {
                DefinitionError::new(
                    DefinitionErrorCode::HashMismatch,
                    "definition.level_definition",
                    message,
                )
            })?;
        let mut normalized = self.clone();
        normalized.level_definition = base.level_definition.clone();
        normalized.authored_world_edits = base.authored_world_edits.clone();
        match (self.runtime_flow(), base.runtime_flow()) {
            (Some(current), Some(original))
                if current.bound_level_id() == original.bound_level_id() =>
            {
                current.verify()?;
                normalized.runtime_flow = base.runtime_flow.clone();
            }
            _ => {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    "world.flow",
                    "authored flow must retain the package mission ID",
                ));
            }
        }
        normalized.definition_hash = normalized.compute_hash();
        normalized.verify_semantic_variant_of(base, catalog)?;
        authored_world::effective_world_from_definition(self)?;
        Ok(())
    }

    /// The immutable authored-world overrides published with this definition.
    #[must_use]
    pub fn authored_world_edits(&self) -> Option<&authored_world::AuthoredWorldEdits> {
        self.authored_world_edits.as_ref()
    }

    pub(crate) fn with_authored_world_edits(
        mut self,
        edits: authored_world::AuthoredWorldEdits,
    ) -> Self {
        self.authored_world_edits = Some(edits);
        self.definition_hash = self.compute_hash();
        self
    }

    pub(crate) fn with_level_definition(mut self, level_definition: LevelDefinition) -> Self {
        self.level_definition = Some(level_definition);
        self.definition_hash = self.compute_hash();
        self
    }

    pub(crate) fn with_level_and_runtime_flow(
        mut self,
        level_definition: LevelDefinition,
        runtime_flow: RuntimeFlowDefinition,
    ) -> Self {
        self.level_definition = Some(level_definition);
        self.runtime_flow = Some(runtime_flow);
        self.definition_hash = self.compute_hash();
        self
    }

    /// Resolve and validate one typed presentation asset bound by semantic ID.
    /// Adapter-backed owner assets may be external; portable package assets
    /// must carry their verified payload in the immutable definition.
    pub fn presentation_asset(&self, id: &SemanticId) -> Result<BoundPresentationAsset> {
        if id.as_str() == mc2_presentation::MC2_GOAT_VISUAL_SLOT {
            return self.mc2_goat_visual()?.ok_or_else(|| DefinitionError::new(
                DefinitionErrorCode::DependencyFailed, id.as_str(), "Goat visual uses the owner default"));
        }
        if id.as_str() == mc2_presentation::FIREBALL_PROJECTILE
            && let Some(asset) = self.mc2_fireball_projectile_override()?
        {
            return Ok(asset);
        }
        if self.supports_mc2_creature_class_sprite_slot(id) {
            return self.mc2_creature_class_sprite(id);
        }
        if let Some(AssetSlot::TerrainTexture(material)) = AssetSlot::compiled(id)
            && let Some(asset) = self.mc2_hosted_terrain_textures()?.remove(&material)
        {
            return Ok(asset);
        }
        presentation_asset::resolve(self, id)
    }

    /// Enumerate package-retained, typed alternatives compatible with the
    /// current presentation slot. No path or source selector crosses this
    /// definition-owned discovery surface.
    pub fn compatible_presentation_artifacts(
        &self,
        id: &SemanticId,
    ) -> Result<Vec<CompatiblePresentationArtifact>> {
        if id.as_str() == FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID {
            audio_asset::compatible_artifacts(self, id)
        } else {
            presentation_asset::compatible_artifacts(self, id)
        }
    }

    /// Resolve one owner-qualified semantic audio slot.
    pub fn audio_asset(&self, id: &SemanticId) -> Result<BoundAudioAsset> {
        audio_asset::resolve(self, id)
    }

    pub(crate) fn validate_presentation_asset_value(
        &self,
        id: &SemanticId,
        value: &SemanticValue,
    ) -> Result<()> {
        let SemanticValue::Reference(reference) = value else {
            return Err(DefinitionError::new(
                DefinitionErrorCode::TypeMismatch,
                id.as_str(),
                "presentation replacement is not a content reference",
            ));
        };
        if id.as_str() == FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID {
            let _ = audio_asset::resolve_reference(self, id, reference)?;
        } else {
            let _ = presentation_asset::resolve_reference(self, id, reference)?;
        }
        if !self
            .compatible_presentation_artifacts(id)?
            .iter()
            .any(|artifact| artifact.content_address == *reference)
        {
            return Err(DefinitionError::new(
                DefinitionErrorCode::TypeMismatch,
                id.as_str(),
                "presentation replacement is not structurally compatible with the active slot",
            ));
        }
        Ok(())
    }

    pub(crate) fn artifact_payload(&self, artifact_id: &str) -> Option<&[u8]> {
        self.artifact_payloads.get(artifact_id).map(Vec::as_slice)
    }

    #[must_use]
    pub const fn provenance(&self) -> &PackageProvenance {
        &self.provenance
    }

    #[must_use]
    pub fn value(&self, id: &SemanticId) -> Option<&SemanticValue> {
        if id.as_str() == mc2_presentation::MC2_GOAT_VISUAL_SLOT {
            return self.mc2_goat_visual.as_ref().map(mc2_presentation::Mc2GoatVisual::reference);
        }
        self.values.get(id)
    }

    /// Verify that this definition is a transaction-published semantic
    /// variant of `base`, with no package, artifact, provenance, capability,
    /// or read-only value substitution.
    ///
    /// # Errors
    ///
    /// Returns a typed error for identity corruption, incompatible package
    /// roots, undeclared values, or any change outside a writable binding.
    pub fn supports_mc2_goat_visual(&self) -> bool {
        self.package_id == "mc2.campaign" && self.authored_world_edits.is_none()
            && self.level_definition.as_ref().is_some_and(|level| level.entities().iter().any(|entity|
                entity.kind() == level_definition::LevelEntityKind::Creature(level_definition::CreatureKind::Goat)))
    }

    pub fn mc2_goat_visual(&self) -> Result<Option<BoundPresentationAsset>> {
        self.mc2_goat_visual.as_ref().map(|visual| visual.bound(self)).transpose()
    }

    pub(crate) fn with_mc2_goat_visual(&self, asset: Option<authored_world::ImportedAuthoredAsset>, revision: u64) -> Result<Self> {
        if !self.supports_mc2_goat_visual() || revision < self.revision {
            return Err(DefinitionError::new(DefinitionErrorCode::DependencyFailed,
                mc2_presentation::MC2_GOAT_VISUAL_SLOT, "campaign has no compatible Goat visual consumer"));
        }
        let mut next = self.clone();
        next.mc2_goat_visual = asset.map(mc2_presentation::Mc2GoatVisual::new);
        if let Some(visual) = &next.mc2_goat_visual { visual.bound(&next)?; }
        next.revision = revision;
        next.definition_hash = next.compute_hash();
        Ok(next)
    }

    pub fn verify_semantic_variant_of(&self, base: &Self, catalog: &SemanticCatalog) -> Result<()> {
        self.verify_identity()?;
        base.verify_identity()?;
        if self.package_id != base.package_id
            || self.package_version != base.package_version
            || self.package_graph_hash != base.package_graph_hash
            || self.artifact_graph_hash != base.artifact_graph_hash
            || self.required_capabilities != base.required_capabilities
            || self.artifacts != base.artifacts
            || self.artifact_payloads != base.artifact_payloads
            || self.provenance != base.provenance
        {
            return Err(DefinitionError::new(
                DefinitionErrorCode::HashMismatch,
                "definition.package_graph_hash",
                "semantic variant cannot substitute package, artifact, capability, or provenance roots",
            ));
        }
        if self.runtime_flow != base.runtime_flow {
            return Err(DefinitionError::new(
                DefinitionErrorCode::HashMismatch,
                "definition.runtime_flow",
                "semantic variant cannot substitute game, level, or completion-flow identity",
            ));
        }
        if let Some(classes) = self.level_definition().and_then(level_definition::LevelDefinition::owner_creature_classes)
            && (self.authored_world_edits().is_some() || classes.variants.values().any(|class| !self.supports_owner_creature_class(class.family())))
        {
            return Err(DefinitionError::new(DefinitionErrorCode::DependencyFailed, "world.classes", "package lacks the required creature-class capability"));
        }
        if let Some(level) = &self.level_definition
            && level.hosted_placements().any(|entity| {
                self.authored_world_edits().is_some()
                    || !self.supports_hosted_placement_kind(entity.kind())
            })
        {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                "world.placements",
                "package lacks the required hosted placement capability",
            ));
        }
        match (&self.level_definition, &base.level_definition) {
            (Some(candidate), Some(original)) => candidate
                .verify_session_reset_variant_of(original)
                .map_err(|message| {
                    DefinitionError::new(
                        DefinitionErrorCode::HashMismatch,
                        "definition.level_definition",
                        message,
                    )
                })?,
            (None, None) => {}
            _ => {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::HashMismatch,
                    "definition.level_definition",
                    "semantic variant cannot add or remove a level definition",
                ));
            }
        }
        if self.values.keys().ne(base.values.keys()) {
            return Err(DefinitionError::new(
                DefinitionErrorCode::CatalogBindingMismatch,
                "definition.values",
                "semantic variant value set differs from its package base",
            ));
        }
        for (id, value) in &self.values {
            let descriptor = catalog.descriptor(id).ok_or_else(|| {
                DefinitionError::new(
                    DefinitionErrorCode::UnknownSemanticId,
                    id.as_str(),
                    "semantic variant contains a value outside the engine catalog",
                )
            })?;
            descriptor.validate_value(value, id.as_str())?;
            if base.values.get(id) != Some(value) {
                catalog.validate_replacement(base, id, value)?;
            }
        }
        Ok(())
    }

    pub(crate) fn with_replacement(
        &self,
        id: &SemanticId,
        value: SemanticValue,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        if !self.values.contains_key(id) {
            return Err(DefinitionError::new(
                DefinitionErrorCode::UnknownSemanticId,
                id.as_str(),
                "definition contains no value for semantic replacement",
            ));
        }
        let mut candidate = self.clone();
        candidate.revision = revision;
        candidate.values.insert(id.clone(), value);
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_moved_level_entity(
        &self,
        id: &level_definition::LevelEntityId,
        position: level_definition::TilePosition,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic level placement consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition =
            Some(level.with_moved_entity(id, position).map_err(|message| {
                DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
            })?);
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_put_level_objective(
        &self,
        id: &level_definition::LevelObjectiveId,
        condition: level_definition::ObjectiveCondition,
        introduced_creature_kinds: &BTreeSet<level_definition::CreatureKind>,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic objective consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition =
            Some(level.with_put_objective(id, condition, introduced_creature_kinds).map_err(|message| {
                DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
            })?);
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_countdown_arming_ticks(
        &self,
        id: &level_definition::LevelEntityId,
        arming_ticks: u32,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic mechanic consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition = Some(
            level
                .with_countdown_arming_ticks(id, arming_ticks)
                .map_err(|message| {
                    DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
                })?,
        );
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_creature_max_life(
        &self,
        id: &level_definition::LevelEntityId,
        max_life: u32,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic creature-health consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition = Some(level.with_creature_max_life(id, max_life).map_err(
            |message| {
                DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
            },
        )?);
        if let Some(edits) = candidate.authored_world_edits.as_mut() {
            edits.explicit_creature_health.insert(id.clone());
        }
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_experience_scroll_award(
        &self,
        id: &level_definition::LevelEntityId,
        experience_award: u32,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic Experience Scroll consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition = Some(
            level
                .with_experience_scroll_award(id, experience_award)
                .map_err(|message| {
                    DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
                })?,
        );
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_house_life_mana_scalar(
        &self,
        id: &level_definition::LevelEntityId,
        life_mana_scalar: u16,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic grouped-House consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition = Some(
            level
                .with_house_life_mana_scalar(id, life_mana_scalar)
                .map_err(|message| {
                    DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
                })?,
        );
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_house_construction_visits(
        &self,
        id: &level_definition::LevelEntityId,
        construction_visits: u16,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic grouped-House consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition = Some(
            level
                .with_house_construction_visits(id, construction_visits)
                .map_err(|message| {
                    DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
                })?,
        );
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    pub(crate) fn with_switch_overlap_extent_tiles(
        &self,
        id: &level_definition::LevelEntityId,
        overlap_extent_tiles: u16,
        revision: u64,
    ) -> Result<Self> {
        if revision < self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "candidate definition revision must not move backward",
            ));
        }
        let level = self.level_definition.as_ref().ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                id.as_str(),
                "definition has no semantic switch overlap consumer",
            )
        })?;
        let mut candidate = self.clone();
        candidate.level_definition = Some(
            level
                .with_switch_overlap_extent_tiles(id, overlap_extent_tiles)
                .map_err(|message| {
                    DefinitionError::new(DefinitionErrorCode::InvalidRequest, id.as_str(), message)
                })?,
        );
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    /// Read one semantic authoring target from the immutable definition.
    pub(crate) fn supports_spell_power(&self, spell: level_definition::SpellKind, tier: u8) -> bool {
        (self.supports_hosted_spell_pickups() && spell.maximum_published_power(tier).is_some())
            || (self.authored_world_edits.is_some()
                && spell.maximum_standalone_published_power(tier).is_some())
    }

    #[must_use]
    pub fn semantic_target_value(&self, id: &SemanticId) -> Option<SemanticValue> {
        for kind in [level_definition::PlayerKind::Human, level_definition::PlayerKind::Rival] {
            if id.as_str() == kind.class_target() && self.supports_wizard_class(kind) {
                let properties = self.level_definition()?.wizard_classes().get(kind);
                return Some(SemanticValue::Structured(serde_json::to_value(properties)
                    .expect("typed wizard class serializes")));
            }
        }
        if let Some((spell, tier, value)) =
            self.level_definition().and_then(|level| level_definition::spell_power_target_value(level.spell_powers(), id))
            && self.supports_spell_power(spell, tier)
        {
            return Some(value);
        }
        if self.supports_mc2_asset_import()
            && let Some(value) = mc2_presentation::ImportedPresentation::target_value(
                self.mc2_imported_presentation.as_ref(),
                id,
            )
        {
            return Some(value);
        }
        if id.as_str() == mc2_presentation::MC2_GOAT_VISUAL_SLOT && self.supports_mc2_goat_visual() {
            return Some(self.value(id).cloned().unwrap_or(SemanticValue::Structured(serde_json::Value::Null)));
        }
        if let Some(value) = self.value(id) {
            return Some(value.clone());
        }
        if id.as_str() == "world.flow" {
            return crate::authored_world::authored_target_value(self, id);
        }
        if self.authored_world_edits().is_none() {
            if self.supports_hosted_spell_pickups()
                && let Some(value) = level_definition::spell_price_target_value(
                    self.level_definition()?.spell_mana_costs(), id,
                )
            {
                return Some(value);
            }
            if self.supports_mc2_asset_import()
                && let Some(value) = hosted_terrain::HostedTerrainEdits::read_target(
                    self.level_definition().and_then(level_definition::LevelDefinition::hosted_terrain_edits), id,
                )
            {
                return Some(value);
            }
            if let Some(placement) = self.hosted_placement_target_value(id) {
                return Some(placement);
            }
            if let Some(name) = id.as_str().strip_prefix("world.classes.") {
                let name = SemanticId::parse(name).ok()?;
                let value = self.level_definition()?.owner_creature_classes().and_then(|classes| classes.variants.get(&name));
                return Some(SemanticValue::Structured(serde_json::to_value(value).ok()?));
            }
            if let Some(name) = id.as_str().strip_suffix(".assigned_class") {
                let name = level_definition::LevelEntityId::parse(name).ok()?;
                let level = self.level_definition()?;
                level.entity(&name)?;
                let value = level.owner_creature_classes().and_then(|classes| classes.placements.get(&name));
                return Some(SemanticValue::Structured(serde_json::to_value(value).ok()?));
            }
        }
        if let Some(entity) = id.as_str().strip_suffix(".goat_properties") {
            if self.authored_world_edits().is_some() {
                return crate::authored_world::authored_target_value(self, id);
            }
            let entity = self.level_definition.as_ref()?.entity(&level_definition::LevelEntityId::parse(entity).ok()?)?;
            if entity.kind() != level_definition::LevelEntityKind::Creature(level_definition::CreatureKind::Goat) {
                return None;
            }
            let mut properties = self.level_definition()?.owner_goat_properties(entity.id()).unwrap_or_default();
            properties.max_life = entity.creature_health().map(|health| health.max_life());
            return Some(SemanticValue::Structured(serde_json::to_value(properties).ok()?));
        }
        if let Some(entity) = id.as_str().strip_suffix(".position") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .map(|entity| SemanticValue::Position(entity.position()));
        }
        if let Some(entity) = id.as_str().strip_suffix(".arming_ticks") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .and_then(level_definition::LevelEntityDefinition::absence_countdown)
                .map(|config| SemanticValue::Integer(i64::from(config.arming_ticks())));
        }
        if let Some(entity) = id.as_str().strip_suffix(".max_life") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .and_then(level_definition::LevelEntityDefinition::creature_health)
                .map(|config| SemanticValue::Integer(i64::from(config.max_life())));
        }
        if let Some(entity) = id.as_str().strip_suffix(".experience_award") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .and_then(level_definition::LevelEntityDefinition::experience_scroll)
                .map(|config| SemanticValue::Integer(i64::from(config.experience_award())));
        }
        if let Some(entity) = id.as_str().strip_suffix(".life_mana_scalar") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .and_then(level_definition::LevelEntityDefinition::house_construction)
                .map(|config| SemanticValue::Integer(i64::from(config.life_mana_scalar())));
        }
        if let Some(entity) = id.as_str().strip_suffix(".construction_visits") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .and_then(level_definition::LevelEntityDefinition::house_construction)
                .map(|config| SemanticValue::Integer(i64::from(config.construction_visits())));
        }
        if let Some(entity) = id.as_str().strip_suffix(".overlap_extent_tiles") {
            let entity_id = level_definition::LevelEntityId::parse(entity).ok()?;
            return self
                .level_definition
                .as_ref()?
                .entity(&entity_id)
                .and_then(level_definition::LevelEntityDefinition::switch_overlap)
                .map(|config| SemanticValue::Integer(i64::from(config.overlap_extent_tiles())));
        }
        if let Some(objective) = id.as_str().strip_suffix(".condition") {
            let objective_id = level_definition::LevelObjectiveId::parse(objective).ok()?;
            return self
                .level_definition
                .as_ref()?
                .objective(&objective_id)
                .map(|objective| SemanticValue::ObjectiveCondition(objective.condition()));
        }
        None
    }

    pub(crate) fn supports_wizard_class(&self, kind: level_definition::PlayerKind) -> bool {
        self.level_definition.is_some()
            && ((self.package_id() == "mc2.campaign"
                && self.provenance.kind == PackageProvenanceKind::OwnerDerived
                && self.required_capabilities.iter().any(|capability|
                    capability.id.as_str() == "engine.flight.fixed_point" && capability.exact_version == 1))
                || (self.authored_world_edits.is_some()
                    && kind == level_definition::PlayerKind::Human))
    }

    /// Describe one stable semantic level-entity position target.
    #[must_use]
    pub fn level_entity_position_descriptor(&self, id: &SemanticId) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".position")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let writable = matches!(
            entity.position_access(),
            level_definition::LevelEntityPositionAccess::SessionReset
        );
        let target_id = id.as_str().to_owned();
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::Placement,
            value_type: ValueType::Position,
            unit: Some("level_tile".to_owned()),
            default_value: SemanticValue::Position(entity.default_position()),
            minimum: Some(0),
            maximum: Some(i64::from(u8::MAX)),
            enum_values: Vec::new(),
            access: if writable {
                Access::Writable
            } else {
                Access::ReadOnly
            },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable package placement authoring target".to_owned(),
            dependencies: vec![
                entity.id().as_str().to_owned(),
                "package runtime carrier binding".to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "explicit reopen/reset materializes a new runtime position".to_owned(),
                    "new runtime generation updates map membership and semantic projections"
                        .to_owned(),
                ]
            } else {
                Vec::new()
            },
            scope: format!(
                "stable level entity {} ({:?})",
                entity.id().as_str(),
                entity.kind()
            ),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated MoveEntity candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue:
                    "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: "explicit reset/reopen creates a new runtime generation and materializes position, map membership, and semantic projections before gameplay".to_owned(),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec!["immutable LevelDefinition position".to_owned()],
                rng_and_event_effects:
                    "none during definition publication or placement materialization".to_owned(),
            }),
            summary: "Tile position of one stable semantic level entity.".to_owned(),
        })
    }

    /// Describe every position target in stable level-definition order.
    #[must_use]
    pub fn level_entity_position_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.position", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_entity_position_descriptor(&id))
            })
            .collect()
    }

    /// Describe one package-present absence-countdown arming delay.
    #[must_use]
    pub fn level_countdown_arming_ticks_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".arming_ticks")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let config = entity.absence_countdown()?;
        let writable = matches!(
            config.arming_ticks_access(),
            level_definition::LevelEntityParameterAccess::SessionReset
        );
        let target_id = id.as_str().to_owned();
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::Mechanic,
            value_type: ValueType::Integer,
            unit: Some("entity_visits".to_owned()),
            default_value: SemanticValue::Integer(i64::from(config.default_arming_ticks())),
            minimum: Some(1),
            maximum: Some(i64::from(i32::MAX)),
            enum_values: Vec::new(),
            access: if writable {
                Access::Writable
            } else {
                Access::ReadOnly
            },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable per-instance mechanic configuration".to_owned(),
            dependencies: vec![
                entity.id().as_str().to_owned(),
                "package absence-countdown runtime binding".to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "already-open sessions remain unchanged until explicit reopen/reset".to_owned(),
                    "ordinary countdown callbacks use the authored arming delay".to_owned(),
                ]
            } else {
                Vec::new()
            },
            scope: format!("stable absence countdown {}", entity.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated SetMechanicCountdown candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue:
                    "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: "explicit reset/reopen creates a new runtime generation; the package-bound countdown reads the authored delay on its next arming visit"
                    .to_owned(),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec![
                    "immutable LevelDefinition absence-countdown configuration".to_owned(),
                ],
                rng_and_event_effects:
                    "none during publication; countdown audio/group effects remain scheduler-owned"
                        .to_owned(),
            }),
            summary: "Clear-family visits loaded when this absence countdown arms.".to_owned(),
        })
    }

    /// Describe every absence-countdown arming target in level order.
    #[must_use]
    pub fn level_countdown_arming_ticks_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter(|entity| entity.absence_countdown().is_some())
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.arming_ticks", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_countdown_arming_ticks_descriptor(&id))
            })
            .collect()
    }

    /// Describe one package-present creature maximum-life target.
    #[must_use]
    pub fn level_creature_max_life_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".max_life")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let config = entity.creature_health()?;
        let creature = match entity.kind() {
            level_definition::LevelEntityKind::Creature(kind) => kind,
            _ => return None,
        };
        let capability_id = creature_max_life_capability_id(creature);
        let family_bound = self.supports_owner_creature_class(creature);
        if capability_id.is_none() && !family_bound {
            return None;
        }
        let writable = matches!(
            config.max_life_access(),
            level_definition::LevelEntityParameterAccess::SessionReset
        ) && family_bound;
        let target_id = id.as_str().to_owned();
        let mut side_effects = Vec::new();
        if writable {
            side_effects.push(format!(
                "already-open sessions retain their original {} health",
                creature.as_str()
            ));
            if creature == level_definition::CreatureKind::Creature27 {
                side_effects.push(
                    "explicit reopen/reset sets the root maximum life; the heads have independent health"
                        .to_owned(),
                );
            } else {
                side_effects.push(
                    "explicit reopen/reset initializes both life and maximum life from this value"
                        .to_owned(),
                );
            }
            if creature == level_definition::CreatureKind::Bee {
                side_effects.push(
                    "the authored Bee constructor derives its death-conversion mana as half this value"
                        .to_owned(),
                );
            }
        }
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::EntityParameter,
            value_type: ValueType::Integer,
            unit: Some("life_points".to_owned()),
            default_value: SemanticValue::Integer(i64::from(config.default_max_life())),
            minimum: Some(1),
            maximum: Some(i64::from(
                level_definition::creature_max_life_upper_bound(creature)?,
            )),
            enum_values: Vec::new(),
            access: if writable {
                Access::Writable
            } else {
                Access::ReadOnly
            },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable per-instance creature constructor parameter".to_owned(),
            dependencies: std::iter::once(entity.id().as_str().to_owned())
                .chain(capability_id.map(|id| format!("{id}@1")))
                .chain(std::iter::once(format!(
                    "package {} constructor and live health carrier",
                    creature.as_str()
                )))
                .collect(),
            side_effects,
            scope: format!("stable {} instance {}", creature.as_str(), entity.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated SetEntityMaxLife candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue:
                    "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: format!(
                    "explicit reopen/reset binds the authored value before the package group constructs this {}; ordinary damage, pre-kill, hide, and reclaim consume that carrier",
                    creature.as_str()
                ),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec![
                    format!(
                        "immutable LevelDefinition {} max_life configuration",
                        creature.as_str()
                    ),
                ],
                rng_and_event_effects:
                    "none during publication or construction; damage and death event order remains scheduler-owned"
                        .to_owned(),
            }),
            summary: format!(
                "Initial and maximum life of one package-bound {}.",
                creature.as_str()
            ),
        })
    }

    /// Describe every package-bound creature maximum-life target in level order.
    #[must_use]
    pub fn level_creature_max_life_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter(|entity| entity.creature_health().is_some())
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.max_life", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_creature_max_life_descriptor(&id))
            })
            .collect()
    }

    /// Describe one package-bound Experience Scroll reward target.
    #[must_use]
    pub fn level_experience_scroll_award_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".experience_award")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let config = entity.experience_scroll()?;
        let writable = matches!(
            config.experience_award_access(),
            level_definition::LevelEntityParameterAccess::SessionReset
        ) && self.required_capabilities.iter().any(|requirement| {
            requirement.id.as_str() == EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID
                && requirement.exact_version == 1
        });
        let target_id = id.as_str().to_owned();
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::EntityParameter,
            value_type: ValueType::Integer,
            unit: Some("experience_points".to_owned()),
            default_value: SemanticValue::Integer(i64::from(config.default_experience_award())),
            minimum: Some(1),
            maximum: Some(i64::from(i32::MAX)),
            enum_values: Vec::new(),
            access: if writable { Access::Writable } else { Access::ReadOnly },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable per-instance Experience Scroll reward".to_owned(),
            dependencies: vec![
                entity.id().as_str().to_owned(),
                format!("{EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID}@1"),
                "package Experience Scroll constructor and collector".to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "already-open sessions retain the package reward".to_owned(),
                    "explicit reopen/reset binds the authored award before collection".to_owned(),
                ]
            } else { Vec::new() },
            scope: format!("stable Experience Scroll {}", entity.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated SetExperienceScrollAward candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue: "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: "explicit reopen/reset binds the reward into the authored row; ordinary overlap awards XP, hides the row, and following-boundary reclaim removes it".to_owned(),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec!["immutable LevelDefinition Experience Scroll reward".to_owned()],
                rng_and_event_effects: "none during publication; collection event order remains scheduler-owned".to_owned(),
            }),
            summary: "Experience awarded by one package-bound Experience Scroll.".to_owned(),
        })
    }

    #[must_use]
    pub fn level_experience_scroll_award_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter(|entity| entity.experience_scroll().is_some())
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.experience_award", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_experience_scroll_award_descriptor(&id))
            })
            .collect()
    }

    /// Describe one package-bound grouped House construction scalar target.
    #[must_use]
    pub fn level_house_life_mana_scalar_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".life_mana_scalar")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let config = entity.house_construction()?;
        let writable = matches!(
            config.life_mana_scalar_access(),
            level_definition::LevelEntityParameterAccess::SessionReset
        ) && self.required_capabilities.iter().any(|requirement| {
            requirement.id.as_str() == HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID
                && requirement.exact_version == 1
        });
        let target_id = id.as_str().to_owned();
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::EntityParameter,
            value_type: ValueType::Integer,
            unit: Some("life_mana_scalar".to_owned()),
            default_value: SemanticValue::Integer(i64::from(config.default_life_mana_scalar())),
            minimum: Some(1),
            maximum: Some(i64::from(u16::MAX)),
            enum_values: Vec::new(),
            access: if writable { Access::Writable } else { Access::ReadOnly },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable grouped House construction-to-live scalar".to_owned(),
            dependencies: vec![
                entity.id().as_str().to_owned(),
                format!("{HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID}@1"),
                "package grouped House constructor and action-51/action-52 lifecycle".to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "already-open sessions retain the package scalar".to_owned(),
                    "explicit reopen/reset binds the authored scalar before construction".to_owned(),
                ]
            } else { Vec::new() },
            scope: format!("stable grouped House {}", entity.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated SetHouseLifeManaScalar candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue: "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: "explicit reopen/reset binds the scalar into grouped House construction; action 51 publishes live life and action 52 consumes damage".to_owned(),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec!["immutable LevelDefinition grouped House scalar".to_owned()],
                rng_and_event_effects: "none during publication; construction and damage ordering remain scheduler-owned".to_owned(),
            }),
            summary: "Construction-to-live life and mana scalar for one package-bound grouped House.".to_owned(),
        })
    }

    #[must_use]
    pub fn level_house_life_mana_scalar_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter(|entity| entity.house_construction().is_some())
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.life_mana_scalar", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_house_life_mana_scalar_descriptor(&id))
            })
            .collect()
    }

    /// Describe one package-bound grouped House construction countdown.
    #[must_use]
    pub fn level_house_construction_visits_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".construction_visits")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let config = entity.house_construction()?;
        let writable = matches!(
            config.construction_visits_access(),
            level_definition::LevelEntityParameterAccess::SessionReset
        ) && self.required_capabilities.iter().any(|requirement| {
            requirement.id.as_str() == HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID
                && requirement.exact_version == 1
        });
        let target_id = id.as_str().to_owned();
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::EntityParameter,
            value_type: ValueType::Integer,
            unit: Some("entity_visits".to_owned()),
            default_value: SemanticValue::Integer(i64::from(
                config.default_construction_visits(),
            )),
            minimum: Some(1),
            maximum: Some(i64::from(u16::MAX)),
            enum_values: Vec::new(),
            access: if writable {
                Access::Writable
            } else {
                Access::ReadOnly
            },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable grouped House construction countdown".to_owned(),
            dependencies: vec![
                entity.id().as_str().to_owned(),
                format!("{HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID}@1"),
                "package grouped House constructor and action-51 completion lifecycle".to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "already-open sessions retain the package construction countdown".to_owned(),
                    "explicit reopen/reset binds the authored countdown before construction"
                        .to_owned(),
                ]
            } else {
                Vec::new()
            },
            scope: format!("stable grouped House {}", entity.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated SetHouseConstructionVisits candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue:
                    "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: "explicit reopen/reset binds the countdown into grouped House construction; action 51 completes after the authored number of visits and publishes the unchanged live House".to_owned(),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec![
                    "immutable LevelDefinition grouped House construction visits".to_owned(),
                ],
                rng_and_event_effects: "none during publication; construction and damage ordering remain scheduler-owned".to_owned(),
            }),
            summary: "Action-51 construction visits for one package-bound grouped House."
                .to_owned(),
        })
    }

    #[must_use]
    pub fn level_house_construction_visits_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter(|entity| entity.house_construction().is_some())
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.construction_visits", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_house_construction_visits_descriptor(&id))
            })
            .collect()
    }

    /// Describe one package-bound supported switch strict-overlap extent.
    #[must_use]
    pub fn level_switch_overlap_extent_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let entity_id = id.as_str().strip_suffix(".overlap_extent_tiles")?;
        let entity_id = level_definition::LevelEntityId::parse(entity_id).ok()?;
        let entity = self.level_definition.as_ref()?.entity(&entity_id)?;
        let config = entity.switch_overlap()?;
        let (capability_id, switch_family, consumer) = match entity.kind() {
            level_definition::LevelEntityKind::Switch(
                level_definition::SwitchKind::AreaEntryTrigger,
            ) => (
                AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID,
                "Area Entry",
                "package Area Entry constructor/import and authored-group overlap consumer",
            ),
            level_definition::LevelEntityKind::Switch(
                level_definition::SwitchKind::AreaExitTrigger,
            ) => (
                AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID,
                "Area Exit",
                "package Area Exit constructor/import and authored-group non-overlap consumer",
            ),
            level_definition::LevelEntityKind::Switch(
                level_definition::SwitchKind::ExitSequenceTrigger,
            ) => (
                EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID,
                "Exit Sequence",
                "package Exit Sequence constructor and transition overlap consumer",
            ),
            _ => return None,
        };
        let writable = matches!(
            config.overlap_extent_tiles_access(),
            level_definition::LevelEntityParameterAccess::SessionReset
        ) && self.required_capabilities.iter().any(|requirement| {
            requirement.id.as_str() == capability_id && requirement.exact_version == 1
        });
        let target_id = id.as_str().to_owned();
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::EntityParameter,
            value_type: ValueType::Integer,
            unit: Some("tiles".to_owned()),
            default_value: SemanticValue::Integer(i64::from(
                config.default_overlap_extent_tiles(),
            )),
            minimum: Some(1),
            maximum: Some(127),
            enum_values: Vec::new(),
            access: if writable {
                Access::Writable
            } else {
                Access::ReadOnly
            },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: format!("immutable {switch_family} strict-overlap extent"),
            dependencies: vec![
                entity.id().as_str().to_owned(),
                format!("{capability_id}@1"),
                consumer.to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "already-open sessions retain the package overlap extent".to_owned(),
                    "explicit reopen/reset binds the authored extent before grouped construction"
                        .to_owned(),
                ]
            } else {
                Vec::new()
            },
            scope: format!("stable {switch_family} trigger {}", entity.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated SetSwitchOverlapExtent candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue:
                    "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: format!("explicit reopen/reset binds the extent into {switch_family} construction/import; strict overlap reaches the ordinary consumer and advances its lifecycle"),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec![
                    format!("immutable LevelDefinition {switch_family} overlap extent"),
                ],
                rng_and_event_effects:
                    "none during publication; overlap cadence and transition events remain scheduler-owned"
                        .to_owned(),
            }),
            summary: format!("Strict XY overlap extent for one package-bound {switch_family} trigger."),
        })
    }

    #[must_use]
    pub fn level_switch_overlap_extent_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::entities)
            .filter(|entity| entity.switch_overlap().is_some())
            .filter_map(|entity| {
                SemanticId::parse(&format!("{}.overlap_extent_tiles", entity.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_switch_overlap_extent_descriptor(&id))
            })
            .collect()
    }

    /// Describe one stable semantic objective-condition target.
    #[must_use]
    pub fn level_objective_condition_descriptor(
        &self,
        id: &SemanticId,
    ) -> Option<SemanticDescriptor> {
        let objective_id = id.as_str().strip_suffix(".condition")?;
        let objective_id = level_definition::LevelObjectiveId::parse(objective_id).ok()?;
        let objective = self.level_definition.as_ref()?.objective(&objective_id)?;
        let writable = matches!(
            objective.condition_access(),
            level_definition::LevelObjectiveConditionAccess::SessionReset
        );
        let target_id = id.as_str().to_owned();
        let (unit, minimum, maximum, enum_values, runtime_effect) = match objective
            .default_condition()
        {
            level_definition::ObjectiveCondition::ReachLocation(_) => (
                Some("level_tile".to_owned()),
                Some(0),
                Some(i64::from(u8::MAX)),
                Vec::new(),
                "new runtime generations evaluate the authored location in the ordinary objective pass",
            ),
            level_definition::ObjectiveCondition::CastleManaPercent(_) => (
                Some("percent".to_owned()),
                Some(0),
                Some(100),
                Vec::new(),
                "new runtime generations evaluate the authored Castle-mana threshold in the ordinary objective pass",
            ),
            level_definition::ObjectiveCondition::NoLivingCreatures(_) => (
                Some("creature_kind".to_owned()),
                None,
                None,
                self.level_definition
                    .as_ref()?
                    .no_living_creatures_objective_kinds()
                    .into_iter()
                    .map(|kind| kind.as_str().to_owned())
                    .collect(),
                "new runtime generations evaluate the declared creature's absence in the ordinary objective pass",
            ),
            _ => (
                None,
                None,
                None,
                Vec::new(),
                "read-only package objective condition",
            ),
        };
        Some(SemanticDescriptor {
            id: id.clone(),
            descriptor_version: 1,
            kind: DescriptorKind::Objective,
            value_type: ValueType::ObjectiveCondition,
            unit,
            default_value: SemanticValue::ObjectiveCondition(objective.default_condition()),
            minimum,
            maximum,
            enum_values,
            access: if writable {
                Access::Writable
            } else {
                Access::ReadOnly
            },
            mutation_timing: MutationTiming::SessionReset,
            determinism_role: "immutable package objective authoring target".to_owned(),
            dependencies: vec![
                objective.id().as_str().to_owned(),
                "ordered runtime objective-stage binding".to_owned(),
            ],
            side_effects: if writable {
                vec![
                    "already-open sessions remain unchanged until explicit reopen/reset".to_owned(),
                    runtime_effect.to_owned(),
                ]
            } else {
                Vec::new()
            },
            scope: format!("stable level objective {}", objective.id().as_str()),
            provenance_origin: "package semantic level definition".to_owned(),
            provenance_content_hash: self.package_graph_hash.clone(),
            temporal_contract: Some(TemporalContract {
                dispatch_phase: "definition_publication".to_owned(),
                dispatch_key: target_id.clone(),
                ordinary_producer: "validated PutObjective candidate".to_owned(),
                handler: "guarded atomic definition compare-and-swap".to_owned(),
                same_pass_epilogue:
                    "receipt/read-back commit; already-open sessions remain unchanged".to_owned(),
                following_pass_cleanup: "explicit reset/reopen creates a new runtime generation; the ordinary objective evaluator reads the authored condition"
                    .to_owned(),
                authoritative_reads: vec![target_id],
                authoritative_writes: vec!["immutable LevelDefinition objective condition".to_owned()],
                rng_and_event_effects:
                    "none during publication; gameplay effects remain owned by the objective scheduler"
                        .to_owned(),
            }),
            summary: "Condition of one stable semantic level objective.".to_owned(),
        })
    }

    /// Describe every objective-condition target in stable stage order.
    #[must_use]
    pub fn level_objective_condition_descriptors(&self) -> Vec<SemanticDescriptor> {
        self.level_definition
            .as_ref()
            .into_iter()
            .flat_map(level_definition::LevelDefinition::objectives)
            .filter_map(|objective| {
                SemanticId::parse(&format!("{}.condition", objective.id().as_str()))
                    .ok()
                    .and_then(|id| self.level_objective_condition_descriptor(&id))
            })
            .collect()
    }

    pub(crate) fn reissue_at_revision(&self, revision: u64) -> Result<Self> {
        if revision <= self.revision {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidRequest,
                "definition.revision",
                "forward publication must advance the definition revision",
            ));
        }
        let mut candidate = self.clone();
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        Ok(candidate)
    }

    /// Verify the complete persisted schema, hash, capability, artifact, and
    /// semantic-flow identity without mutating this definition.
    ///
    /// # Errors
    ///
    /// Returns the first typed identity or schema violation.
    pub fn verify_identity(&self) -> Result<()> {
        if self.schema != GAME_DEFINITION_SCHEMA {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidSchema,
                "definition.schema",
                "unsupported persisted definition schema",
            ));
        }
        if self.runtime_flow.is_some() && self.level_definition.is_none() {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidSchema,
                "definition.runtime_flow",
                "runtime flow identity requires a playable level definition",
            ));
        }
        if let Some(runtime_flow) = &self.runtime_flow {
            runtime_flow.verify()?;
        }
        if let Some(revision) = &self.authored_game_revision {
            lower_content_hash(revision, "definition.authored_game_revision")?;
            if self.authored_world_edits.is_none() || self.runtime_flow.is_none() {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::InvalidSchema,
                    "definition.authored_game_revision",
                    "game publication requires an authored mission and flow",
                ));
            }
        }
        if let Some(visual) = &self.mc2_goat_visual {
            if !self.supports_mc2_goat_visual() { return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed, mc2_presentation::MC2_GOAT_VISUAL_SLOT,
                "campaign has no compatible Goat visual consumer")); }
            visual.bound(self)?;
        }
        if let Some(presentation) = &self.mc2_imported_presentation {
            presentation.verify(self)?;
        }
        self.verify_mc2_creature_class_sprites()?;
        if let Some(terrain) = self.level_definition().and_then(level_definition::LevelDefinition::hosted_terrain_edits) {
            if !self.supports_mc2_asset_import() {
                return Err(DefinitionError::new(DefinitionErrorCode::DependencyFailed, "world.terrain",
                    "hosted terrain requires an owner-derived campaign"));
            }
            terrain.verify()?;
        }
        if let Some(level) = &self.level_definition
            && !level.spell_mana_costs().is_empty()
        {
            if !self.supports_hosted_spell_pickups() {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed, "world.spell_mana_costs",
                    "spell prices require an original campaign spell runtime",
                ));
            }
            level.spell_mana_costs().verify().map_err(|message| {
                DefinitionError::new(DefinitionErrorCode::InvalidSchema, "world.spell_mana_costs", message)
            })?;
        }
        if let Some(level) = &self.level_definition {
            level.spell_powers().verify().map_err(|message| {
                DefinitionError::new(DefinitionErrorCode::InvalidSchema, "world.spell_powers", message)
            })?;
            if level.spell_powers().powers().any(|(spell, tier, _)| !self.supports_spell_power(spell, tier)) {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed, "world.spell_powers",
                    "spell tier power has no compatible runtime consumer in this package",
                ));
            }
        }
        if self.definition_hash != self.compute_hash() {
            return Err(DefinitionError::new(
                DefinitionErrorCode::HashMismatch,
                "definition.definition_hash",
                "persisted definition identity does not match its canonical payload",
            ));
        }
        let artifact_payload =
            Value::Array(self.artifacts.iter().map(ArtifactNode::to_json).collect());
        let actual_artifact_graph_hash = format!(
            "sha256:{:x}",
            Sha256::digest(
                serde_json::to_vec(&artifact_payload)
                    .expect("artifact identity payload is serializable")
            )
        );
        if self.artifact_graph_hash != actual_artifact_graph_hash {
            return Err(DefinitionError::new(
                DefinitionErrorCode::HashMismatch,
                "definition.artifact_graph_hash",
                "persisted artifact nodes do not match the retained artifact graph identity",
            ));
        }
        for (artifact_id, payload) in &self.artifact_payloads {
            let artifact = self
                .artifacts
                .iter()
                .find(|artifact| &artifact.id == artifact_id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::HashMismatch,
                        artifact_id,
                        "retained payload has no artifact node",
                    )
                })?;
            if payload.len() as u64 != artifact.bytes
                || format!("{:x}", Sha256::digest(payload)) != artifact.sha256
            {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::HashMismatch,
                    artifact_id,
                    "retained artifact payload does not match its content identity",
                ));
            }
        }
        Ok(())
    }

    fn verify_bound_presentation_assets(&self, catalog: &SemanticCatalog) -> Result<()> {
        for descriptor in catalog
            .descriptors()
            .filter(|descriptor| descriptor.kind == DescriptorKind::AssetSlot)
        {
            let Some(SemanticValue::Reference(reference)) = self.value(&descriptor.id) else {
                continue;
            };
            let Some(artifact) = self
                .artifacts
                .iter()
                .find(|artifact| format!("sha256:{}", artifact.sha256) == *reference)
            else {
                continue;
            };
            if self.artifact_payload(&artifact.id).is_some() {
                if descriptor.id.as_str() == FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID {
                    let _ = self.audio_asset(&descriptor.id)?;
                } else {
                    let _ = self.presentation_asset(&descriptor.id)?;
                }
            }
        }
        Ok(())
    }

    fn compute_hash(&self) -> String {
        let mut definition_payload = json!({
            "schema": self.schema,
            "revision": self.revision,
            "package_id": self.package_id,
            "package_version": self.package_version,
            "package_graph_hash": self.package_graph_hash,
            "artifact_graph_hash": self.artifact_graph_hash,
            "required_capabilities": self.required_capabilities.iter().map(RequiredCapability::to_json).collect::<Vec<_>>(),
            "values": self.values.iter().map(|(id, value)| json!({"id": id.as_str(), "value": value.to_json()})).collect::<Vec<_>>(),
        });
        if let Some(level_definition) = &self.level_definition {
            let mut encoded = serde_json::to_value(level_definition)
                .expect("semantic level definition is serializable");
            if self.package_id == "mc2.campaign"
                && self.provenance.kind == PackageProvenanceKind::OwnerDerived
            {
                // Portal edit access is derived from the original source pair.
                // Existing MC2 saves hashed these rows with implicit read-only
                // access. Their placement and group still contribute to identity.
                let entities = encoded["entities"].as_array_mut().expect("semantic entities");
                for (entity, value) in level_definition.entities().iter().zip(entities) {
                    if entity.is_original_secret_portal_part() {
                        value.as_object_mut().expect("semantic entity").remove("position_access");
                    }
                }
            }
            definition_payload
                .as_object_mut()
                .expect("definition identity payload is an object")
                .insert(
                    "level_definition".to_owned(),
                    encoded,
                );
        }
        if let Some(runtime_flow) = &self.runtime_flow {
            definition_payload
                .as_object_mut()
                .expect("definition identity payload is an object")
                .insert(
                    "runtime_flow".to_owned(),
                    serde_json::to_value(runtime_flow).expect("runtime flow is serializable"),
                );
        }
        if let Some(revision) = &self.authored_game_revision {
            definition_payload.as_object_mut().expect("definition identity payload is an object")
                .insert("authored_game_revision".to_owned(), Value::String(revision.clone()));
        }
        if let Some(edits) = &self.authored_world_edits {
            definition_payload
                .as_object_mut()
                .expect("definition identity payload is an object")
                .insert(
                    "authored_world_edits".to_owned(),
                    serde_json::to_value(edits).expect("authored world edits are serializable"),
                );
        }
        if let Some(visual) = &self.mc2_goat_visual {
            definition_payload.as_object_mut().expect("definition identity payload is an object")
                .insert("mc2_goat_visual".to_owned(), serde_json::to_value(visual).expect("Goat visual is serializable"));
        }
        if let Some(presentation) = &self.mc2_imported_presentation {
            definition_payload
                .as_object_mut()
                .expect("definition identity payload is an object")
                .insert(
                    "mc2_imported_presentation".to_owned(),
                    serde_json::to_value(presentation)
                        .expect("campaign presentation is serializable"),
                );
        }
        format!(
            "sha256:{:x}",
            Sha256::digest(
                serde_json::to_vec(&definition_payload)
                    .expect("definition identity payload is serializable")
            )
        )
    }
}

pub(crate) fn exact_object<'a>(
    value: &'a Value,
    expected: &[&str],
    path: &str,
) -> Result<&'a serde_json::Map<String, Value>> {
    let object = value.as_object().ok_or_else(|| {
        DefinitionError::new(
            DefinitionErrorCode::InvalidSchema,
            path,
            "value is not a JSON object",
        )
    })?;
    let actual = object.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        let unknown = actual.difference(&expected).copied().collect::<Vec<_>>();
        return Err(DefinitionError::new(
            DefinitionErrorCode::UnknownMember,
            path,
            format!("object member set differs; unknown={unknown:?}"),
        ));
    }
    Ok(object)
}

pub(crate) fn required_string<'a>(
    object: &'a serde_json::Map<String, Value>,
    key: &str,
    path: &str,
) -> Result<&'a str> {
    object[key].as_str().ok_or_else(|| {
        DefinitionError::new(
            DefinitionErrorCode::InvalidSchema,
            format!("{path}.{key}"),
            "value is not a string",
        )
    })
}

pub(crate) fn lower_sha256(value: &str, path: &str) -> Result<()> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(DefinitionError::new(
            DefinitionErrorCode::HashMismatch,
            path,
            "value is not a lowercase SHA-256",
        ));
    }
    Ok(())
}

pub(crate) fn lower_content_hash(value: &str, path: &str) -> Result<()> {
    let Some(hash) = value.strip_prefix("sha256:") else {
        return Err(DefinitionError::new(
            DefinitionErrorCode::HashMismatch,
            path,
            "content reference must use sha256:<lowercase-hex>",
        ));
    };
    lower_sha256(hash, path)
}
