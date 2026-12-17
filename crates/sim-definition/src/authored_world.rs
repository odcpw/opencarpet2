//! Standalone authored-world admission using the existing content-addressed
//! GamePackage. This draft has no MC2 package or owner-cache dependency.
use crate::{
    ArtifactKind, AssetSlot, CompiledCapabilityRegistry, DefinitionError, DefinitionErrorCode,
    GameDefinition, GamePackage, IndexedPresentationAsset, PackageProvenanceKind, PcmWaveAsset,
    Result, SemanticCatalog, SemanticId,
    authored_class::{AuthoredClasses, AuthoredCreatureClass},
    authored_house::AuthoredHouseFootprint,
    level_definition::{LevelDefinition, PlayerKind, SpellKind, WizardClassProperties},
    runtime_flow::{RuntimeFlowDefinition, SemanticGameId, SemanticLevelId},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path},
};

fn default_player_max_life() -> i32 {
    crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES.revival_max_life
}

pub const AUTHORED_WORLD_SCHEMA: &str = "authored-world-package/v1";
pub const WORLD_MANIFEST_ARTIFACT: &str = "world.authored_manifest";
const CELLS: usize = 256 * 256;
const MAX_PACKAGE_JSON: u64 = 2 * 1024 * 1024;
const MAX_ARTIFACT: u64 = 16 * 1024 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredWorldManifest {
    pub schema: String,
    pub game_id: SemanticGameId,
    pub level_id: SemanticLevelId,
    pub runtime_flow: RuntimeFlowDefinition,
    pub level_definition: LevelDefinition,
    pub terrain: TerrainReferences,
    pub player_start: PlayerStart,
    pub environment: EnvironmentProfile,
    pub materials: MaterialReferences,
    pub presentation: PresentationReferences,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_profile: Option<AuthoredVisualProfile>,
    #[serde(default)]
    pub classes: AuthoredClasses,
    /// Opt into placement-over-class inheritance for newly authored packages.
    /// Omission retains the behavior of already published v1 packages.
    #[serde(default, skip_serializing_if = "is_false")]
    pub placement_overrides_classes: bool,
    pub initial_mana: u32,
    #[serde(default = "default_player_max_life")]
    pub player_max_life: i32,
    pub initial_loadout: Vec<InitialSpell>,
    #[serde(default)]
    pub activation_groups: Vec<AuthoredActivationGroup>,
    /// Each secret portal names its destination in this game's flow graph.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secret_portals: BTreeMap<crate::level_definition::LevelEntityId, SemanticLevelId>,
    /// Named placements constructed as allies of the player on initial or group spawn.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub player_summons: BTreeSet<crate::level_definition::LevelEntityId>,
    #[serde(default)]
    pub goat_properties: BTreeMap<crate::level_definition::LevelEntityId, AuthoredGoatProperties>,
    #[serde(default)]
    pub bee_properties: BTreeMap<crate::level_definition::LevelEntityId, AuthoredBeeProperties>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub house_footprints: BTreeMap<crate::level_definition::LevelEntityId, AuthoredHouseFootprint>,
}

/// A semantic group activated once by its area-entry controller.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AuthoredActivationGroup {
    pub id: SemanticId,
    pub trigger: crate::level_definition::LevelEntityId,
    pub members: Vec<crate::level_definition::LevelEntityId>,
}

/// Optional presentation preferences; omitted profiles retain the classic renderer.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AuthoredSkyMode { #[default] Classic, Enhanced, HighResolution }

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AuthoredVisualProfile {
    pub visual_pack_id: Option<String>,
    pub resolution_hint: Option<[u32; 2]>,
    pub reflections: bool,
    pub dynamic_lighting: bool,
    pub voxels_enabled: bool,
    pub sky_mode: AuthoredSkyMode,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainReferences {
    pub width: u16,
    pub height: u16,
    pub ground: SemanticId,
    pub material: SemanticId,
    pub shade: Option<SemanticId>,
    pub angles: Option<SemanticId>,
    pub water: Option<SemanticId>,
    pub ceiling: Option<SemanticId>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialReferences {
    pub palette_rgb8: SemanticId,
    pub terrain_atlas: Option<SemanticId>,
    pub shade_tables: Option<SemanticId>,
    pub color_table: Option<SemanticId>,
    pub sky: Option<SemanticId>,
    /// The admitted terrain material indices; every plane value must bind one.
    pub material_ids: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PresentationReferences {
    pub sprites: Vec<AssetBinding>,
    pub sounds: Vec<AssetBinding>,
    #[serde(default)]
    pub hud: Option<SemanticId>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssetBinding {
    pub slot: SemanticId,
    pub artifact: SemanticId,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HudDefinition {
    #[serde(default)]
    pub health_label: String,
    #[serde(default)]
    pub mana_label: String,
    #[serde(default)]
    pub font_sprite: Option<SemanticId>,
    #[serde(default)]
    pub objective_text: BTreeMap<String, String>,
    #[serde(default)]
    pub font_glyphs: Option<String>,
    #[serde(default)]
    pub glyph_width: Option<u16>,
    #[serde(default)]
    pub glyph_height: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct AuthoredPcm {
    pub artifact_id: SemanticId,
    pub content_address: String,
    pub metadata: PcmWaveAsset,
    pub wav: Box<[u8]>,
}

#[derive(Clone, Debug)]
pub struct AuthoredSprite {
    pub artifact_id: SemanticId,
    pub content_address: String,
    pub asset: IndexedPresentationAsset,
    pub bytes: Box<[u8]>,
}

#[derive(Clone, Debug)]
pub struct AuthoredPresentation {
    pub sprites: BTreeMap<SemanticId, AuthoredSprite>,
    pub sounds: BTreeMap<SemanticId, AuthoredPcm>,
    pub hud: Option<HudDefinition>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InitialSpell {
    pub slot: u8,
    pub spell: SpellKind,
    pub tier: u8,
}

/// Validate the spell identities and slot layout shared by published and live loadouts.
pub fn validate_initial_loadout(loadout: &[InitialSpell]) -> Result<()> {
    let mut slots = BTreeSet::new();
    let mut spells = BTreeSet::new();
    if loadout.iter().any(|entry| {
        !entry.spell.has_standalone_holder()
            || entry.slot >= 26
            || entry.tier > 2
            || !slots.insert(entry.slot)
            || !spells.insert(entry.spell)
    }) {
        return Err(invalid(
            "world.initial_loadout",
            "invalid or duplicate slot, spell or tier",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlayerStart {
    pub x: u16,
    pub y: u16,
    pub z: i16,
    pub yaw: i16,
    pub pitch: i16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentProfile {
    Day,
    Night,
    Cave,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredTerrain {
    pub ground: Box<[u8]>,
    pub material: Box<[u8]>,
    pub shade: Option<Box<[u8]>>,
    pub angles: Option<Box<[u8]>>,
    pub water: Option<Box<[u8]>>,
    pub ceiling: Option<Box<[u8]>>,
}

#[derive(Clone, Debug)]
pub struct AuthoredMaterials {
    pub material_ids: Vec<u8>,
    pub palette_rgb8: Box<[u8]>,
    pub terrain_atlas: Option<Box<[u8]>>,
    pub shade_tables: Option<Box<[u8]>>,
    pub color_table: Option<Box<[u8]>>,
    pub sky: Option<Box<[u8]>>,
}

/// Optional per-entity Goat behavior overrides. Unspecified values retain runtime defaults.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AuthoredGoatProperties {
    pub speed: Option<i16>,
    pub perception_radius: Option<u16>,
    pub decision_cadence: Option<u16>,
    pub max_life: Option<u32>,
}

/// Optional overrides over the existing, source-qualified Bee class defaults.
/// Fields without a traced consumer, including turn_response, are intentionally absent.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AuthoredBeeProperties {
    pub max_life: Option<i32>,
    pub initial_mana: Option<i32>,
    pub minimum_speed: Option<i16>,
    pub maximum_speed: Option<i16>,
    pub initial_speed: Option<i16>,
    pub attack_damage: Option<u16>,
    pub scan_period: Option<u8>,
    pub target_range: Option<u32>,
    pub target_half_angle: Option<i16>,
    pub turn_limit: Option<i16>,
    pub ground_clearance: Option<i16>,
    pub descent: Option<i16>,
    pub maximum_slope: Option<i32>,
    pub collision_half_width: Option<i16>,
    pub collision_half_height: Option<i16>,
    pub collision_vertical_offset: Option<i16>,
    pub behavior_flags: Option<u8>,
}

impl AuthoredBeeProperties {
    pub(crate) fn resolve(self) -> Result<crate::level_definition::BeeClassProperties> {
        let mut result = crate::level_definition::BEE_CLASS_PROPERTIES;
        macro_rules! apply { ($($field:ident),*) => { $(if let Some(value) = self.$field { result.$field = value; })* }; }
        apply!(
            max_life,
            initial_mana,
            minimum_speed,
            maximum_speed,
            initial_speed,
            attack_damage,
            scan_period,
            target_range,
            target_half_angle,
            turn_limit,
            ground_clearance,
            descent,
            maximum_slope,
            collision_half_width,
            collision_half_height,
            collision_vertical_offset,
            behavior_flags
        );
        if result.max_life <= 0
            || result.initial_mana < 0
            || !(1..=6_553).contains(&result.minimum_speed)
            || !(1..=16_383).contains(&result.maximum_speed)
            || !(1..=16_383).contains(&result.initial_speed)
            || result.attack_damage == 0
            || result.scan_period == 0
            || !(1..=65_535).contains(&result.target_range)
            || !(0..=1024).contains(&result.target_half_angle)
            || !(1..=1024).contains(&result.turn_limit)
            || result.ground_clearance < 0
            || result.descent > 0
            || !(0..=i16::MAX as i32).contains(&result.maximum_slope)
            || result.collision_half_width <= 0
            || result.collision_half_height <= 0
            || result.collision_vertical_offset < 0
        {
            return Err(invalid(
                "world.bee_properties",
                "Bee property is out of range",
            ));
        }
        Ok(result)
    }
}

/// The two presentation formats currently consumed by authored missions.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AuthoredAssetKind {
    IndexedSprite,
    PcmWave,
}

/// Imported source bytes and the caller-supplied content digest; both are
/// verified before publication and again when an immutable revision reopens.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImportedAuthoredAsset {
    pub kind: AuthoredAssetKind,
    pub content_address: String,
    pub bytes: Vec<u8>,
}

/// Bounded immutable overrides over content-addressed original world planes.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AuthoredWorldEdits {
    #[serde(default, skip_serializing_if = "is_false")]
    placement_overrides_classes: bool,
    /// Provenance only: the health value itself remains on the level entity.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) explicit_creature_health: BTreeSet<crate::level_definition::LevelEntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_start: Option<PlayerStart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terrain_regions: Vec<TerrainRegion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terrain_edit_policy: Option<TerrainEditPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_loadout: Option<Vec<InitialSpell>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activation_groups: BTreeMap<SemanticId, Option<AuthoredActivationGroup>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub goat_properties: BTreeMap<crate::level_definition::LevelEntityId, AuthoredGoatProperties>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bee_properties: BTreeMap<crate::level_definition::LevelEntityId, AuthoredBeeProperties>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub house_footprints: BTreeMap<crate::level_definition::LevelEntityId, AuthoredHouseFootprint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classes: Option<AuthoredClasses>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub imported_assets: BTreeMap<SemanticId, ImportedAuthoredAsset>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub asset_bindings: BTreeMap<SemanticId, SemanticId>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum TerrainEditPolicy {
    PreservePlanes,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TerrainRegion {
    pub origin: crate::level_definition::TilePosition,
    pub width: u16,
    pub height: u16,
    pub heights: Vec<u8>,
    pub materials: Vec<u8>,
    pub water: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct EffectiveAuthoredWorld {
    pub player_summons: BTreeSet<crate::level_definition::LevelEntityId>,
    pub house_footprints: BTreeMap<crate::level_definition::LevelEntityId, AuthoredHouseFootprint>,
    bee_properties: BTreeMap<
        crate::level_definition::LevelEntityId,
        crate::level_definition::BeeClassProperties,
    >,
    goat_properties: BTreeMap<crate::level_definition::LevelEntityId, AuthoredGoatProperties>,
    pub classes: AuthoredClasses,
    pub terrain: AuthoredTerrain,
    pub player_start: PlayerStart,
    pub initial_mana: u32,
    pub player_max_life: i32,
    pub player_mana_capacity: i32,
    pub player_class: WizardClassProperties,
    pub initial_loadout: Vec<InitialSpell>,
    pub activation_groups: Vec<AuthoredActivationGroup>,
    pub secret_portals: BTreeMap<crate::level_definition::LevelEntityId, SemanticLevelId>,
}

impl EffectiveAuthoredWorld {
    pub fn bee_properties(
        &self,
        id: &crate::level_definition::LevelEntityId,
    ) -> Option<&crate::level_definition::BeeClassProperties> {
        self.bee_properties.get(id)
    }
    pub fn goat_properties(
        &self,
        id: &crate::level_definition::LevelEntityId,
    ) -> Option<&AuthoredGoatProperties> {
        self.goat_properties.get(id)
    }
}

#[derive(Clone, Debug)]
pub struct AuthoredWorldPackage {
    catalog: SemanticCatalog,
    pub definition: GameDefinition,
    pub terrain: AuthoredTerrain,
    pub materials: AuthoredMaterials,
    pub presentation: AuthoredPresentation,
    pub player_start: PlayerStart,
    pub environment: EnvironmentProfile,
    pub visual_profile: Option<AuthoredVisualProfile>,
    pub initial_mana: u32,
    pub player_max_life: i32,
    pub initial_loadout: Vec<InitialSpell>,
}

fn invalid(path: &str, message: impl Into<String>) -> DefinitionError {
    DefinitionError::new(DefinitionErrorCode::InvalidSchema, path, message)
}

fn validate_runtime_level(
    level: &LevelDefinition,
    player_summons: &BTreeSet<crate::level_definition::LevelEntityId>,
    environment: EnvironmentProfile,
) -> Result<()> {
    use crate::level_definition::{
        CreatureKind, ItemKind, LevelEntityKind, ObjectiveCondition, SceneryKind, SwitchKind,
    };
    if level.entities().iter().any(|entity| {
        match entity.kind() {
            LevelEntityKind::Creature(CreatureKind::Creature24) =>
                environment != EnvironmentProfile::Cave,
            LevelEntityKind::Creature(kind) => !kind.supports_standalone_placement(),
            LevelEntityKind::Scenery(SceneryKind::Stone | SceneryKind::SecretPortal)
                | LevelEntityKind::SpellPickup(SpellKind::Fireball)
                | LevelEntityKind::Item(ItemKind::ManaSphere)
                | LevelEntityKind::Building(crate::level_definition::BuildingKind::House)
                | LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger) => false,
            _ => true,
        }
    }) || level.activation_groups().next().is_some()
    {
        return Err(invalid(
            "world.level_definition",
            "unsupported authored entity or activation group",
        ));
    }
    for id in player_summons {
        if environment != EnvironmentProfile::Day
            || level.entity(id).is_none_or(|e| e.kind() != LevelEntityKind::Creature(CreatureKind::Bee))
        {
            return Err(invalid(
                id.as_str(),
                "player summon requires a Day-map Bee placement",
            ));
        }
    }
    for objective in level.objectives() {
        for condition in [objective.default_condition(), objective.condition()] {
            match condition {
                ObjectiveCondition::ReachLocation(p) if p.x < 256 && p.y < 256 => {}
                ObjectiveCondition::OwnedTargetAtLocation { target, location }
                    if location.x < 256
                        && location.y < 256
                        && (player_summons.contains(&target)
                            || level.entity(&target).is_some_and(|entity| {
                                entity.kind() == LevelEntityKind::SpellPickup(SpellKind::Fireball)
                            })) => {}
                ObjectiveCondition::TargetDeath(id)
                    if level.entity(&id).is_some_and(|e| {
                        matches!(
                            e.kind(),
                            LevelEntityKind::Creature(_)
                                | LevelEntityKind::Building(
                                    crate::level_definition::BuildingKind::House
                                )
                        )
                    }) => {}
                ObjectiveCondition::NoLivingCreatures(kind) if kind.supports_standalone_placement() => {}
                _ => {
                    return Err(invalid(
                        "world.level_definition",
                        "unsupported authored objective",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_activation_groups(
    groups: &[AuthoredActivationGroup],
    level: &LevelDefinition,
) -> Result<()> {
    use crate::level_definition::{ItemKind, LevelEntityKind, SceneryKind, SwitchKind};
    if groups.len() > 256 {
        return Err(invalid("world.activation_groups", "too many groups"));
    }
    let mut ids = BTreeSet::new();
    let mut triggers = BTreeSet::new();
    let mut members = BTreeSet::new();
    for group in groups {
        if !ids.insert(&group.id)
            || !triggers.insert(&group.trigger)
            || group.members.is_empty()
            || group.members.len() > 1024
        {
            return Err(invalid(
                group.id.as_str(),
                "duplicate group/trigger or invalid member count",
            ));
        }
        let trigger = level
            .entity(&group.trigger)
            .ok_or_else(|| invalid(group.id.as_str(), "missing trigger"))?;
        if trigger.kind() != LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger)
            || trigger.switch_overlap().is_none()
        {
            return Err(invalid(
                group.id.as_str(),
                "group trigger must be an area-entry switch",
            ));
        }
        for id in &group.members {
            if !members.insert(id) {
                return Err(invalid(
                    id.as_str(),
                    "entity belongs to more than one group",
                ));
            }
            let entity = level
                .entity(id)
                .ok_or_else(|| invalid(id.as_str(), "group member is missing"))?;
            if !matches!(
                entity.kind(),
                LevelEntityKind::Scenery(SceneryKind::Stone | SceneryKind::SecretPortal)
                    | LevelEntityKind::SpellPickup(SpellKind::Fireball)
                    | LevelEntityKind::Item(ItemKind::ManaSphere)
                    | LevelEntityKind::Creature(_)
                    | LevelEntityKind::Building(crate::level_definition::BuildingKind::House)
            ) {
                return Err(invalid(id.as_str(), "unsupported group member class"));
            }
        }
    }
    for entity in level.entities() {
        if entity.kind() == LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger)
            && !triggers.contains(entity.id())
        {
            return Err(invalid(
                entity.id().as_str(),
                "area-entry switch lacks a named group",
            ));
        }
    }
    Ok(())
}

fn validate_secret_portals(
    portals: &BTreeMap<crate::level_definition::LevelEntityId, SemanticLevelId>,
    level: &LevelDefinition,
    flow: &RuntimeFlowDefinition,
) -> Result<()> {
    use crate::level_definition::{LevelEntityKind, SceneryKind};
    for entity in level
        .entities()
        .iter()
        .filter(|entity| entity.kind() == LevelEntityKind::Scenery(SceneryKind::SecretPortal))
    {
        let destination = portals
            .get(entity.id())
            .ok_or_else(|| invalid(entity.id().as_str(), "secret portal lacks a destination"))?;
        if !flow
            .secret_entry(destination)
            .is_some_and(|entry| entry.origin_level_id() == flow.bound_level_id())
        {
            return Err(invalid(
                entity.id().as_str(),
                "secret portal destination does not belong to this mission",
            ));
        }
    }
    if portals.keys().any(|id| {
        level.entity(id).is_none_or(|entity| {
            entity.kind() != LevelEntityKind::Scenery(SceneryKind::SecretPortal)
        })
    }) {
        return Err(invalid(
            "world.secret_portals",
            "portal binding does not name a secret portal",
        ));
    }
    Ok(())
}

pub(crate) fn validate_imported_assets(
    assets: &BTreeMap<SemanticId, ImportedAuthoredAsset>,
) -> Result<()> {
    if assets.len() > 64 {
        return Err(invalid("world.assets", "too many imported assets"));
    }
    let mut total = 0usize;
    for (id, asset) in assets {
        total = total
            .checked_add(asset.bytes.len())
            .ok_or_else(|| invalid("world.assets", "asset budget overflow"))?;
        if total > 16 * 1024 * 1024 {
            return Err(invalid(
                "world.assets",
                "imported assets exceed byte budget",
            ));
        }
        let actual = format!("sha256:{:x}", Sha256::digest(&asset.bytes));
        if asset.content_address != actual {
            return Err(invalid(
                id.as_str(),
                "import digest differs from source bytes",
            ));
        }
        match asset.kind {
            AuthoredAssetKind::IndexedSprite => {
                IndexedPresentationAsset::parse_and_validate(&asset.bytes, &[], id.as_str())?;
            }
            AuthoredAssetKind::PcmWave => {
                PcmWaveAsset::parse_authored(&asset.bytes, id.as_str())?;
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_goat_properties(properties: &AuthoredGoatProperties) -> Result<()> {
    if properties.speed.is_some_and(|n| n <= 0)
        || properties.perception_radius == Some(0)
        || properties
            .decision_cadence
            .is_some_and(|n| n == 0 || n > 256)
        || properties
            .max_life
            .is_some_and(|n| n == 0 || n > i32::MAX as u32)
    {
        return Err(invalid(
            "world.goat_properties",
            "Goat property is out of range",
        ));
    }
    Ok(())
}

fn set_creature_life(
    level: LevelDefinition,
    id: &crate::level_definition::LevelEntityId,
    kind: crate::level_definition::CreatureKind,
    life: u32,
) -> Result<LevelDefinition> {
    let entity = level
        .entity(id)
        .ok_or_else(|| invalid(id.as_str(), "creature does not exist"))?;
    if entity.kind() != crate::level_definition::LevelEntityKind::Creature(kind) {
        return Err(invalid(
            id.as_str(),
            "properties require the matching creature",
        ));
    }
    if entity
        .creature_health()
        .is_some_and(|health| health.max_life() == life)
    {
        return Ok(level);
    }
    level
        .with_creature_max_life(id, life)
        .map_err(|message| invalid(id.as_str(), message))
}

fn read_bounded(path: &Path, label: &str, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|e| invalid(label, e.to_string()))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(label, e.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(invalid(label, "input exceeds byte budget"));
    }
    Ok(bytes)
}

/// Bound lengths before the existing GamePackage loader reads any member.
/// GamePackage then owns schema, hashes, graph, symlink and path validation.
fn preflight_bounds(root: &Path) -> Result<()> {
    let manifest_path = root.join("package.json");
    let metadata =
        fs::symlink_metadata(&manifest_path).map_err(|e| invalid("package.json", e.to_string()))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_PACKAGE_JSON
    {
        return Err(invalid(
            "package.json",
            "manifest is not a bounded regular file",
        ));
    }
    let raw = read_bounded(&manifest_path, "package.json", MAX_PACKAGE_JSON)?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|e| invalid("package.json", e.to_string()))?;
    let rows = manifest
        .get("artifacts")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| invalid("package.json.artifacts", "missing artifact array"))?;
    if rows.len() > 256 {
        return Err(invalid("package.json.artifacts", "too many artifacts"));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|e| invalid("package", e.to_string()))?;
    let mut total = 0_u64;
    for row in rows {
        let path = row
            .get("path")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("artifact.path", "missing path"))?;
        let path = Path::new(path);
        if path.as_os_str().is_empty()
            || path.is_absolute()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(invalid("artifact.path", "path must remain within package"));
        }
        let declared = row
            .get("bytes")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| invalid("artifact.bytes", "missing byte count"))?;
        total = total
            .checked_add(declared)
            .ok_or_else(|| invalid("artifact.bytes", "total overflow"))?;
        if declared > MAX_ARTIFACT || total > MAX_TOTAL {
            return Err(invalid("artifact.bytes", "package byte budget exceeded"));
        }
        let mut current = canonical_root.clone();
        for component in path.components() {
            current.push(component.as_os_str());
            let metadata = fs::symlink_metadata(&current)
                .map_err(|e| invalid("artifact.path", e.to_string()))?;
            if metadata.file_type().is_symlink() {
                return Err(invalid("artifact.path", "symlink not allowed"));
            }
        }
        let metadata =
            fs::metadata(&current).map_err(|e| invalid("artifact.path", e.to_string()))?;
        if !metadata.is_file()
            || metadata.len() != declared
            || !current
                .canonicalize()
                .map_err(|e| invalid("artifact.path", e.to_string()))?
                .starts_with(&canonical_root)
        {
            return Err(invalid(
                "artifact.path",
                "artifact extent or location differs",
            ));
        }
    }
    Ok(())
}

impl AuthoredWorldPackage {
    /// Admit an authored world through the ordinary package/capability owners.
    pub fn load(
        root: &Path,
        capabilities: &CompiledCapabilityRegistry,
        catalog: &SemanticCatalog,
    ) -> Result<Self> {
        let manifest_path = root.join("manifest.json");
        let metadata = fs::symlink_metadata(&manifest_path)
            .map_err(|e| invalid("manifest.json", e.to_string()))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > MAX_PACKAGE_JSON
        {
            return Err(invalid(
                "manifest.json",
                "manifest is not a bounded regular file",
            ));
        }
        let root_manifest = read_bounded(&manifest_path, "manifest.json", MAX_PACKAGE_JSON)?;
        if root_manifest.len() > MAX_PACKAGE_JSON as usize {
            return Err(invalid("manifest.json", "manifest exceeds budget"));
        }
        let content_root = root.join("content");
        if fs::symlink_metadata(&content_root)
            .map_err(|e| invalid("content", e.to_string()))?
            .file_type()
            .is_symlink()
        {
            return Err(invalid("content", "content root cannot be a symlink"));
        }
        preflight_bounds(&content_root)?;
        let package = GamePackage::load_bounded(
            &content_root,
            crate::package::PackageReadBudget {
                manifest_bytes: MAX_PACKAGE_JSON,
                artifact_bytes: MAX_ARTIFACT,
                total_bytes: MAX_TOTAL,
                artifact_count: 256,
            },
        )?;
        if package.provenance.kind != PackageProvenanceKind::Synthetic {
            return Err(invalid(
                "provenance",
                "authored world must use synthetic provenance",
            ));
        }
        let find = |id: &str, kind: ArtifactKind, bytes: Option<usize>| -> Result<Vec<u8>> {
            let node = package
                .artifacts
                .iter()
                .find(|node| node.id == id)
                .filter(|node| node.kind == kind)
                .ok_or_else(|| invalid(id, "missing or wrong-kind artifact"))?;
            let payload = package
                .artifact_payloads
                .get(&node.id)
                .ok_or_else(|| invalid(id, "artifact payload missing"))?;
            if bytes.is_some_and(|size| size != payload.len()) {
                return Err(invalid(id, "artifact extent differs"));
            }
            Ok(payload.clone())
        };
        let manifest_bytes = find(WORLD_MANIFEST_ARTIFACT, ArtifactKind::World, None)?;
        if manifest_bytes != root_manifest {
            return Err(invalid(
                "manifest.json",
                "manifest differs from retained package artifact",
            ));
        }
        let manifest: AuthoredWorldManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|e| invalid("world", e.to_string()))?;
        if manifest.schema != AUTHORED_WORLD_SCHEMA
            || manifest.runtime_flow.game_id() != &manifest.game_id
            || manifest.runtime_flow.bound_level_id() != &manifest.level_id
        {
            return Err(invalid("world.identity", "schema or flow identity differs"));
        }
        if (manifest.terrain.width, manifest.terrain.height) != (256, 256) {
            return Err(invalid(
                "world.terrain",
                "current runtime requires a 256 by 256 plane",
            ));
        }
        let plane = |id: &SemanticId| {
            find(id.as_str(), ArtifactKind::World, Some(CELLS)).map(Vec::into_boxed_slice)
        };
        let terrain = AuthoredTerrain {
            ground: plane(&manifest.terrain.ground)?,
            material: plane(&manifest.terrain.material)?,
            shade: manifest.terrain.shade.as_ref().map(plane).transpose()?,
            angles: manifest.terrain.angles.as_ref().map(plane).transpose()?,
            water: manifest.terrain.water.as_ref().map(plane).transpose()?,
            ceiling: manifest.terrain.ceiling.as_ref().map(plane).transpose()?,
        };
        let assets = |id: &SemanticId, size| {
            find(id.as_str(), ArtifactKind::Asset, Some(size)).map(Vec::into_boxed_slice)
        };
        let materials = AuthoredMaterials {
            material_ids: manifest.materials.material_ids.clone(),
            palette_rgb8: assets(&manifest.materials.palette_rgb8, 768)?,
            terrain_atlas: manifest
                .materials
                .terrain_atlas
                .as_ref()
                .map(|id| assets(id, 155_648))
                .transpose()?,
            shade_tables: manifest
                .materials
                .shade_tables
                .as_ref()
                .map(|id| assets(id, 83_456))
                .transpose()?,
            color_table: manifest
                .materials
                .color_table
                .as_ref()
                .map(|id| assets(id, 4_096))
                .transpose()?,
            sky: manifest
                .materials
                .sky
                .as_ref()
                .map(|id| assets(id, 65_536))
                .transpose()?,
        };
        let mut sprites = BTreeMap::new();
        for binding in &manifest.presentation.sprites {
            let slot = &binding.slot;
            let artifact = &binding.artifact;
            if sprites.contains_key(slot) {
                return Err(invalid(slot.as_str(), "duplicate sprite binding"));
            }
            let node = package
                .artifacts
                .iter()
                .find(|node| node.id == artifact.as_str() && node.kind == ArtifactKind::Asset)
                .ok_or_else(|| invalid(artifact.as_str(), "missing sprite artifact"))?;
            let bytes = package
                .artifact_payloads
                .get(&node.id)
                .ok_or_else(|| invalid(artifact.as_str(), "missing sprite payload"))?;
            let asset = IndexedPresentationAsset::parse_and_validate(
                bytes,
                &node.dependencies,
                &node.logical_path,
            )?;
            let role = AssetSlot::resolve(slot, &manifest)?;
            role.require_capability(capabilities)?;
            role.validate_image(slot, &asset)?;
            sprites.insert(
                slot.clone(),
                AuthoredSprite {
                    artifact_id: artifact.clone(),
                    content_address: format!("sha256:{}", node.sha256),
                    asset,
                    bytes: bytes.clone().into_boxed_slice(),
                },
            );
        }
        let mut sounds = BTreeMap::new();
        for binding in &manifest.presentation.sounds {
            let slot = &binding.slot;
            let artifact = &binding.artifact;
            if sounds.contains_key(slot) {
                return Err(invalid(slot.as_str(), "duplicate sound binding"));
            }
            let bytes = find(artifact.as_str(), ArtifactKind::Asset, None)?;
            let node = package
                .artifacts
                .iter()
                .find(|node| node.id == artifact.as_str())
                .expect("validated audio artifact exists");
            AssetSlot::resolve(slot, &manifest)?.require_capability(capabilities)?;
            let metadata = PcmWaveAsset::parse_authored(&bytes, artifact.as_str())?;
            sounds.insert(
                slot.clone(),
                AuthoredPcm {
                    artifact_id: artifact.clone(),
                    content_address: format!("sha256:{}", node.sha256),
                    metadata,
                    wav: bytes.into_boxed_slice(),
                },
            );
        }
        let hud = if let Some(id) = &manifest.presentation.hud {
            let hud_bytes = find(id.as_str(), ArtifactKind::Presentation, None)?;
            if hud_bytes.len() > 16_384 {
                return Err(invalid("world.presentation.hud", "HUD exceeds budget"));
            }
            let hud: HudDefinition = serde_json::from_slice(&hud_bytes)
                .map_err(|e| invalid("world.presentation.hud", e.to_string()))?;
            if hud.health_label.len() > 64
                || hud.mana_label.len() > 64
                || hud
                    .font_sprite
                    .as_ref()
                    .is_some_and(|font| !sprites.contains_key(font))
            {
                return Err(invalid(
                    "world.presentation.hud",
                    "HUD labels or font binding invalid",
                ));
            }
            if hud.objective_text.len() > 64
                || hud.objective_text.iter().any(|(id, text)| {
                    SemanticId::parse(id).is_err() || text.is_empty() || text.len() > 160
                })
            {
                return Err(invalid(
                    "world.presentation.hud",
                    "invalid objective text binding",
                ));
            }
            hud.validate_font(
                hud.font_sprite
                    .as_ref()
                    .and_then(|id| sprites.get(id))
                    .map(|s| &s.asset),
            )?;
            Some(hud)
        } else {
            None
        };
        let presentation = AuthoredPresentation {
            sprites,
            sounds,
            hud,
        };
        let ids = manifest
            .materials
            .material_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if ids.is_empty()
            || ids
                .iter()
                .any(|&id| id >= crate::asset_slot::INDEXED_MATERIAL_COUNT)
            || ids.len() != manifest.materials.material_ids.len()
            || terrain.material.iter().any(|id| !ids.contains(id))
        {
            return Err(invalid(
                "world.materials",
                "missing, out-of-range or repeated terrain material binding",
            ));
        }
        if terrain
            .water
            .as_ref()
            .is_some_and(|mask| mask.iter().any(|v| *v > 1))
        {
            return Err(invalid(
                "world.terrain.water",
                "water mask must contain only 0 or 1",
            ));
        }
        if (manifest.environment == EnvironmentProfile::Cave) != terrain.ceiling.is_some()
            || (manifest.environment == EnvironmentProfile::Cave && materials.sky.is_some())
        {
            return Err(invalid(
                "world.environment",
                "ceiling or sky does not match environment",
            ));
        }
        if terrain.ceiling.as_ref().is_some_and(|ceiling| {
            terrain
                .ground
                .iter()
                .zip(ceiling.iter())
                .any(|(g, c)| g >= c)
        }) {
            return Err(invalid(
                "world.terrain.ceiling",
                "ceiling must exceed ground",
            ));
        }
        let start = manifest.player_start;
        validate_player_start(&terrain, start)?;
        // Re-run the existing LevelDefinition constructor validation after
        // deserialization; never treat raw serde input as validated content.
        let mut level = LevelDefinition::new(
            manifest.level_definition.entities().to_vec(),
            manifest.level_definition.objectives().to_vec(),
            manifest.level_definition.activation_groups().collect(),
        )
        .map_err(|message| invalid("world.level_definition", message))?;
        level.bind_wizard_classes(manifest.level_definition.wizard_classes())
            .and_then(|()| level.verify_standalone_wizard_classes())
            .map_err(|message| invalid("world.wizard_class", message))?;
        validate_runtime_level(&level, &manifest.player_summons, manifest.environment)?;
        crate::authored_house::validate_footprints(
            &level,
            &manifest.house_footprints,
            manifest.presentation.sprites.iter().any(|binding|
                binding.slot.as_str() == crate::authored_house::SPRITE_SLOT),
            &manifest.materials.material_ids,
        )?;
        validate_activation_groups(&manifest.activation_groups, &level)?;
        validate_secret_portals(&manifest.secret_portals, &level, &manifest.runtime_flow)?;
        manifest.classes.validate(&level, &manifest, None)?;
        for (entity, id) in &manifest.classes.placements {
            let class = &manifest.classes.variants[id];
            if let Some(life) = class.starting_life() {
                level = set_creature_life(level, entity, class.family(), life)?;
            }
        }
        for (id, properties) in &manifest.goat_properties {
            validate_goat_properties(properties)?;
            let entity = level
                .entity(id)
                .ok_or_else(|| invalid(id.as_str(), "Goat does not exist"))?;
            if entity.kind()
                != crate::level_definition::LevelEntityKind::Creature(
                    crate::level_definition::CreatureKind::Goat,
                )
            {
                return Err(invalid(id.as_str(), "properties require a Goat"));
            }
            if let Some(life) = properties.max_life
                && (manifest.placement_overrides_classes || manifest.classes.assigned(id).is_none())
            {
                level = set_creature_life(
                    level,
                    id,
                    crate::level_definition::CreatureKind::Goat,
                    life,
                )?;
            }
        }
        for (id, properties) in &manifest.bee_properties {
            let resolved = properties.resolve()?;
            let entity = level
                .entity(id)
                .ok_or_else(|| invalid(id.as_str(), "Bee does not exist"))?;
            if entity.kind()
                != crate::level_definition::LevelEntityKind::Creature(
                    crate::level_definition::CreatureKind::Bee,
                )
            {
                return Err(invalid(id.as_str(), "properties require a Bee"));
            }
            if properties.max_life.is_some()
                && (manifest.placement_overrides_classes || manifest.classes.assigned(id).is_none())
            {
                level = set_creature_life(
                    level,
                    id,
                    crate::level_definition::CreatureKind::Bee,
                    resolved.max_life as u32,
                )?;
            }
        }
        if level.entities().iter().any(|entity| {
            let current = entity.position();
            let default = entity.default_position();
            current.x >= 256 || current.y >= 256 || default.x >= 256 || default.y >= 256
        }) {
            return Err(invalid(
                "world.level_definition",
                "entity position exceeds terrain",
            ));
        }
        for objective in level.objectives() {
            for condition in [objective.default_condition(), objective.condition()] {
                let position = match condition {
                    crate::level_definition::ObjectiveCondition::ReachLocation(position)
                    | crate::level_definition::ObjectiveCondition::OwnedTargetAtLocation {
                        location: position,
                        ..
                    } => Some(position),
                    _ => None,
                };
                if position.is_some_and(|position| position.x >= 256 || position.y >= 256) {
                    return Err(invalid(
                        "world.level_definition",
                        "objective position exceeds terrain",
                    ));
                }
            }
        }
        let definition = GameDefinition::from_package(package, capabilities, catalog)?
            .with_level_and_runtime_flow(level, manifest.runtime_flow)
            .with_authored_world_edits(AuthoredWorldEdits::default());
        definition.verify_identity()?;
        if manifest.player_max_life <= 0 {
            return Err(invalid(
                "world.player_max_life",
                "player max life must be positive",
            ));
        }
        if manifest.initial_mana > i32::MAX as u32 {
            return Err(invalid("world.initial_mana", "mana exceeds runtime range"));
        }
        validate_initial_loadout(&manifest.initial_loadout)?;
        Ok(Self {
            catalog: catalog.clone(),
            definition,
            terrain,
            materials,
            presentation,
            player_start: start,
            environment: manifest.environment,
            visual_profile: manifest.visual_profile,
            initial_mana: manifest.initial_mana,
            player_max_life: manifest.player_max_life,
            initial_loadout: manifest.initial_loadout,
        })
    }
}

impl AuthoredWorldPackage {
    /// Resolve immutable base bytes and the current definition's bounded edits
    /// at reopen. A package from another graph can never supply this world.
    pub fn effective_world(&self, definition: &GameDefinition) -> Result<EffectiveAuthoredWorld> {
        definition.verify_authored_variant_of(&self.definition, &self.catalog)?;
        effective_world_from_definition(definition)
    }

    /// Resolve presentation assets from the exact retained definition, including
    /// imported content and semantic slot rebinding at session reset.
    pub fn effective_presentation(
        &self,
        definition: &GameDefinition,
    ) -> Result<AuthoredPresentation> {
        self.effective_world(definition)?;
        let edits = definition
            .authored_world_edits()
            .ok_or_else(|| invalid("world", "not authored"))?;
        let mut result = self.presentation.clone();
        for (slot, id) in &edits.asset_bindings {
            let role = AssetSlot::compiled(slot);
            // A package-defined extension was admitted in its original binding table.
            if role.is_some_and(|r| r.kind() == AuthoredAssetKind::IndexedSprite)
                || result.sprites.contains_key(slot)
            {
                let bound = if let Some(import) = edits.imported_assets.get(id) {
                    AuthoredSprite {
                        artifact_id: id.clone(),
                        content_address: import.content_address.clone(),
                        asset: IndexedPresentationAsset::parse_and_validate(
                            &import.bytes,
                            &[],
                            id.as_str(),
                        )?,
                        bytes: import.bytes.clone().into_boxed_slice(),
                    }
                } else {
                    self.presentation
                        .sprites
                        .values()
                        .find(|bound| &bound.artifact_id == id)
                        .cloned()
                        .ok_or_else(|| invalid(id.as_str(), "missing sprite"))?
                };
                result.sprites.insert(slot.clone(), bound);
            } else if role.is_some_and(|r| r.kind() == AuthoredAssetKind::PcmWave)
                || result.sounds.contains_key(slot)
            {
                let bound = if let Some(import) = edits.imported_assets.get(id) {
                    AuthoredPcm {
                        artifact_id: id.clone(),
                        content_address: import.content_address.clone(),
                        metadata: PcmWaveAsset::parse_authored(&import.bytes, id.as_str())?,
                        wav: import.bytes.clone().into_boxed_slice(),
                    }
                } else {
                    self.presentation
                        .sounds
                        .values()
                        .find(|bound| &bound.artifact_id == id)
                        .cloned()
                        .ok_or_else(|| invalid(id.as_str(), "missing sound"))?
                };
                result.sounds.insert(slot.clone(), bound);
            } else {
                return Err(invalid(slot.as_str(), "missing presentation slot"));
            }
        }
        Ok(result)
    }
}

pub(crate) fn validate_player_orientation(start: PlayerStart) -> Result<()> {
    if !(0..2048).contains(&start.yaw) || !(-512..=512).contains(&start.pitch) {
        return Err(invalid(
            "world.player_start",
            "orientation outside supported range",
        ));
    }
    Ok(())
}

pub(crate) fn validate_player_start(terrain: &AuthoredTerrain, start: PlayerStart) -> Result<()> {
    use crate::terrain_geometry::{
        PLAYER_CEILING_CLEARANCE, PLAYER_GROUND_CLEARANCE, interpolate_cave, interpolate_ground,
    };

    validate_player_orientation(start)?;
    let ground = interpolate_ground(&terrain.ground, start.x, start.y);
    let ceiling = terrain
        .ceiling
        .as_ref()
        .map(|plane| interpolate_cave(plane, start.x, start.y));
    let blocked = ceiling.is_some()
        && terrain.angles.as_ref().is_some_and(|angles| {
            let tile = usize::from(start.x >> 8) + 256 * usize::from(start.y >> 8);
            angles[tile] & 8 != 0
        });
    let z = i32::from(start.z);
    if z < ground + i32::from(PLAYER_GROUND_CLEARANCE)
        || ceiling.is_some_and(|top| z + i32::from(PLAYER_CEILING_CLEARANCE) > top)
        || blocked
    {
        return Err(invalid(
            "world.player_start",
            "player start lacks flight clearance at its interpolated position",
        ));
    }
    Ok(())
}

pub(crate) fn effective_world_from_definition(
    definition: &GameDefinition,
) -> Result<EffectiveAuthoredWorld> {
    definition.verify_identity()?;
    let level = definition
        .level_definition()
        .ok_or_else(|| invalid("world.level_definition", "level missing"))?;
    level.verify_standalone_wizard_classes()
        .map_err(|message| invalid("world.wizard_class", message))?;
    let checked = LevelDefinition::new(
        level.entities().to_vec(),
        level.objectives().to_vec(),
        level.activation_groups().collect(),
    )
    .map_err(|message| invalid("world.level_definition", message))?;
    if checked.entities().iter().any(|entity| {
        let position = entity.position();
        let default = entity.default_position();
        position.x >= 256 || position.y >= 256 || default.x >= 256 || default.y >= 256
    }) {
        return Err(invalid(
            "world.level_definition",
            "entity position exceeds terrain",
        ));
    }
    let edits = definition
        .authored_world_edits()
        .ok_or_else(|| invalid("world", "definition is not an authored world"))?;
    if edits.terrain_regions.len() > 32 {
        return Err(invalid("world.terrain", "too many terrain regions"));
    }
    let manifest: AuthoredWorldManifest = serde_json::from_slice(
        definition
            .artifact_payload(WORLD_MANIFEST_ARTIFACT)
            .ok_or_else(|| invalid("world", "retained authored manifest missing"))?,
    )
    .map_err(|e| invalid("world", e.to_string()))?;
    validate_runtime_level(&checked, &manifest.player_summons, manifest.environment)?;
    if manifest.player_max_life <= 0 {
        return Err(invalid(
            "world.player_max_life",
            "player max life must be positive",
        ));
    }
    validate_imported_assets(&edits.imported_assets)?;
    if edits.imported_assets.keys().any(|id| {
        definition
            .artifacts()
            .iter()
            .any(|node| node.id == id.as_str())
    }) {
        return Err(invalid(
            "world.assets",
            "imported identifier conflicts with package artifact",
        ));
    }
    crate::asset_slot::validate_rebindings(definition, &manifest, edits)?;
    let plane = |id: &SemanticId| -> Result<Box<[u8]>> {
        let node = definition
            .artifacts()
            .iter()
            .find(|node| node.id == id.as_str() && node.kind == ArtifactKind::World)
            .ok_or_else(|| invalid(id.as_str(), "missing terrain artifact"))?;
        let bytes = definition
            .artifact_payload(&node.id)
            .ok_or_else(|| invalid(id.as_str(), "terrain payload missing"))?;
        if bytes.len() != CELLS {
            return Err(invalid(id.as_str(), "terrain plane extent differs"));
        }
        Ok(bytes.into())
    };
    let mut terrain = AuthoredTerrain {
        ground: plane(&manifest.terrain.ground)?,
        material: plane(&manifest.terrain.material)?,
        shade: manifest.terrain.shade.as_ref().map(plane).transpose()?,
        angles: manifest.terrain.angles.as_ref().map(plane).transpose()?,
        water: manifest.terrain.water.as_ref().map(plane).transpose()?,
        ceiling: manifest.terrain.ceiling.as_ref().map(plane).transpose()?,
    };
    let allowed = manifest
        .materials
        .material_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let base_ground = (!edits.terrain_regions.is_empty()
        && edits.terrain_edit_policy == Some(TerrainEditPolicy::PreservePlanes))
        .then(|| terrain.ground.clone());
    crate::hosted_terrain::apply_regions(&mut terrain, &edits.terrain_regions, &allowed)?;
    if let Some(base_ground) = base_ground {
        crate::terrain_shading::refresh_edited_shading(
            &mut terrain,
            &base_ground,
            manifest.environment == EnvironmentProfile::Day,
        );
    } else if !edits.terrain_regions.is_empty() {
        // Definitions published before the terrain policy retain their old
        // effective planes and exact gameplay receipts on restore.
        terrain.shade = None;
        terrain.angles = None;
    }
    if terrain.ceiling.as_ref().is_some_and(|ceiling| {
        terrain
            .ground
            .iter()
            .zip(ceiling.iter())
            .any(|(g, c)| g >= c)
    }) {
        return Err(invalid(
            "world.terrain.ceiling",
            "edited ground intersects ceiling",
        ));
    }
    let start = edits.player_start.unwrap_or(manifest.player_start);
    validate_player_start(&terrain, start)?;
    let classes = edits.classes.as_ref().unwrap_or(&manifest.classes);
    classes.validate(&checked, &manifest, Some(edits))?;
    let loadout = edits
        .initial_loadout
        .clone()
        .unwrap_or(manifest.initial_loadout);
    validate_initial_loadout(&loadout)?;
    let mut activation_groups = manifest.activation_groups.clone();
    for (id, replacement) in &edits.activation_groups {
        activation_groups.retain(|group| &group.id != id);
        if let Some(group) = replacement {
            activation_groups.push(group.clone());
        }
    }
    validate_activation_groups(&activation_groups, &checked)?;
    let flow = definition
        .runtime_flow()
        .ok_or_else(|| invalid("world.runtime_flow", "missing authored flow"))?;
    validate_secret_portals(&manifest.secret_portals, &checked, flow)?;
    let mut goat_properties = BTreeMap::new();
    let mut bee_properties = BTreeMap::new();
    let placement_overrides_classes =
        manifest.placement_overrides_classes || edits.placement_overrides_classes;
    for entity in checked.entities() {
        use crate::level_definition::{CreatureKind, LevelEntityKind};
        match entity.kind() {
            LevelEntityKind::Creature(CreatureKind::Goat) => {
                let mut properties = match classes.assigned(entity.id()) {
                    Some(AuthoredCreatureClass::Goat { properties, .. }) => *properties,
                    _ => Default::default(),
                };
                if (placement_overrides_classes || classes.assigned(entity.id()).is_none())
                    && let Some(overrides) = manifest.goat_properties.get(entity.id())
                {
                    properties = properties.with_overrides(overrides);
                }
                if let Some(overrides) = edits.goat_properties.get(entity.id()) {
                    properties =
                        if placement_overrides_classes || classes.assigned(entity.id()).is_some() {
                            properties.with_overrides(overrides)
                        } else {
                            *overrides
                        };
                }
                validate_goat_properties(&properties)?;
                properties.max_life = entity.creature_health().map(|health| health.max_life());
                goat_properties.insert(entity.id().clone(), properties);
            }
            LevelEntityKind::Creature(CreatureKind::Bee) => {
                let mut properties = match classes.assigned(entity.id()) {
                    Some(AuthoredCreatureClass::Bee { properties, .. }) => *properties,
                    _ => Default::default(),
                };
                if (placement_overrides_classes || classes.assigned(entity.id()).is_none())
                    && let Some(overrides) = manifest.bee_properties.get(entity.id())
                {
                    properties = properties.with_overrides(overrides);
                }
                if let Some(overrides) = edits.bee_properties.get(entity.id()) {
                    properties =
                        if placement_overrides_classes || classes.assigned(entity.id()).is_some() {
                            properties.with_overrides(overrides)
                        } else {
                            *overrides
                        };
                }
                let mut resolved = properties.resolve()?;
                if let Some(health) = entity.creature_health() {
                    resolved.max_life = health.max_life() as i32;
                }
                bee_properties.insert(entity.id().clone(), resolved);
            }
            // Other admitted classes have no Goat or Bee property overrides.
            _ => (),
        }
    }
    if edits
        .goat_properties
        .keys()
        .any(|id| !goat_properties.contains_key(id))
        || edits
            .bee_properties
            .keys()
            .any(|id| !bee_properties.contains_key(id))
    {
        return Err(invalid(
            "world.creature_properties",
            "override targets an absent or incompatible creature",
        ));
    }
    let mut house_footprints = manifest.house_footprints;
    house_footprints.retain(|id, _| {
        checked
            .entity(id)
            .is_some_and(crate::authored_house::is_house)
    });
    house_footprints.extend(
        edits
            .house_footprints
            .iter()
            .map(|(id, footprint)| (id.clone(), *footprint)),
    );
    crate::authored_house::validate_footprints(
        &checked,
        &house_footprints,
        manifest.presentation.sprites.iter().any(|binding| binding.slot.as_str() == crate::authored_house::SPRITE_SLOT)
            || edits.asset_bindings.keys().any(|slot| slot.as_str() == crate::authored_house::SPRITE_SLOT),
        &manifest.materials.material_ids,
    )?;
    let player_class = level.wizard_classes().get(PlayerKind::Human);
    let legacy_mana = i32::try_from(manifest.initial_mana)
        .map_err(|_| invalid("world.initial_mana", "mana exceeds runtime range"))?;
    let player_mana_capacity = player_class.base_mana_capacity.unwrap_or(legacy_mana);
    let initial_mana = player_class.initial_mana.unwrap_or(legacy_mana).min(player_mana_capacity);
    Ok(EffectiveAuthoredWorld {
        player_summons: manifest.player_summons,
        house_footprints,
        classes: classes.clone(),
        goat_properties,
        bee_properties,
        terrain,
        player_start: start,
        initial_mana: initial_mana.cast_unsigned(),
        player_max_life: player_class.max_life.unwrap_or(manifest.player_max_life),
        player_mana_capacity,
        player_class,
        initial_loadout: loadout,
        activation_groups,
        secret_portals: manifest.secret_portals,
    })
}

/// Typed inputs to supported hosted and standalone placement constructors.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntityClassProperties {
    Creature {
        max_life: u32,
    },
    House {
        life_mana_scalar: u16,
        construction_visits: u16,
        footprint: AuthoredHouseFootprint,
    },
    Scenery,
    Mushroom(crate::level_definition::MushroomDefinition),
    Dolmen(crate::level_definition::DolmenDefinition),
    StaticScenery(crate::level_definition::StaticSceneryDefinition),
    PassiveItem(crate::level_definition::PassiveItemDefinition),
    RewardJar(crate::level_definition::RewardJarDefinition),
    ExperienceScroll { experience_award: u32 },
    SourceTemplate { entity: crate::level_definition::LevelEntityId },
    SpellPickup,
    AreaEntry {
        extent_tiles: u16,
    },
    ManaSphere {
        mana: i32,
        #[serde(default)]
        owned_by_player: bool,
    },
}

/// Apply all structural edits as one candidate, then validate their final
/// objective references and world geometry before WorkspaceStore publishes it.
pub(crate) fn apply_authored_batch(
    definition: &GameDefinition,
    operations: &[crate::DefinitionOperation],
    revision: u64,
) -> Result<GameDefinition> {
    use crate::level_definition::{
        CreatureKind, LevelDefinition, LevelEntityKind, LevelEntityParameterAccess,
        LevelEntityPositionAccess,
    };
    if revision < definition.revision() {
        return Err(invalid(
            "world.revision",
            "candidate revision moves backward",
        ));
    }
    let level = definition
        .level_definition()
        .ok_or_else(|| invalid("world.level_definition", "level missing"))?;
    if definition.authored_world_edits().is_none() {
        use crate::DefinitionOperation;
        let mut class_operations = Vec::new();
        let mut asset_operations = Vec::new();
        let mut terrain_operations = Vec::new();
        let mut spell_operations = Vec::new();
        let mut spell_power_operations = Vec::new();
        let mut wizard_classes = level.wizard_classes();
        let mut candidate = definition.clone();
        let mut visual_seen = false;
        for operation in operations {
            match operation {
                DefinitionOperation::SetMc2GoatVisual { asset, .. } => {
                    if visual_seen {
                        return Err(invalid(
                            crate::mc2_presentation::MC2_GOAT_VISUAL_SLOT,
                            "Goat visual is bound twice",
                        ));
                    }
                    visual_seen = true;
                    candidate = candidate.with_mc2_goat_visual(asset.clone(), revision)?;
                }
                DefinitionOperation::ImportAuthoredAsset { .. }
                | DefinitionOperation::BindAuthoredAsset { .. } => {
                    asset_operations.push(operation.clone());
                }
                DefinitionOperation::SetPlayerStart { .. }
                | DefinitionOperation::SetTerrainRegion { .. } => {
                    terrain_operations.push(operation)
                }
                DefinitionOperation::SetSpellManaCost { spell, tier, mana_cost } => {
                    spell_operations.push((*spell, *tier, *mana_cost));
                }
                DefinitionOperation::SetSpellPower { spell, tier, power } => {
                    spell_power_operations.push((*spell, *tier, *power));
                }
                DefinitionOperation::SetWizardClass { kind, properties } => {
                    wizard_classes.set(*kind, *properties)
                        .map_err(|message| invalid(kind.class_target(), message))?;
                }
                _ => class_operations.push(operation.clone()),
            }
        }
        if !class_operations.is_empty() {
            let level_candidate = level
                .with_owner_creature_operations(&class_operations)
                .map_err(|message| invalid("world.classes", message))?;
            level_candidate
                .verify_session_reset_variant_of(level)
                .map_err(|message| invalid("world.placements", message))?;
            candidate.level_definition = Some(level_candidate);
        }
        candidate.level_definition.as_mut().expect("campaign level")
            .bind_wizard_classes(wizard_classes)
            .map_err(|message| invalid("world.wizard_class", message))?;
        if !terrain_operations.is_empty() {
            let mut level = candidate.level_definition.take().expect("campaign level");
            for operation in terrain_operations {
                level.apply_hosted_terrain_operation(operation)?;
            }
            candidate.level_definition = Some(level);
        }
        if !spell_operations.is_empty() {
            let level = candidate.level_definition.as_mut().expect("campaign level");
            for (spell, tier, mana_cost) in spell_operations {
                level.set_spell_mana_cost(spell, tier, mana_cost)
                    .map_err(|message| invalid("world.spell_mana_costs", message))?;
            }
        }
        if !spell_power_operations.is_empty() {
            let level = candidate.level_definition.as_mut().expect("campaign level");
            for (spell, tier, power) in spell_power_operations {
                level.spell_powers_mut().set(spell, tier, power)
                    .map_err(|message| invalid("world.spell_powers", message))?;
            }
        }
        if !asset_operations.is_empty() {
            candidate.mc2_imported_presentation =
                Some(crate::mc2_presentation::ImportedPresentation::apply(
                    &candidate,
                    &asset_operations,
                )?);
        }
        candidate.verify_mc2_creature_class_sprites()?;
        candidate.revision = revision;
        candidate.definition_hash = candidate.compute_hash();
        return Ok(candidate);
    }
    let mut entities = level.entities().to_vec();
    let mut spell_powers = level.spell_powers().clone();
    let mut wizard_classes = level.wizard_classes();
    let mut edits = definition
        .authored_world_edits()
        .cloned()
        .ok_or_else(|| invalid("world", "not an authored world"))?;
    let manifest: AuthoredWorldManifest = serde_json::from_slice(
        definition
            .artifact_payload(WORLD_MANIFEST_ARTIFACT)
            .ok_or_else(|| invalid("world", "retained authored manifest missing"))?,
    )
    .map_err(|error| invalid("world", error.to_string()))?;
    let already_inherits_placement =
        manifest.placement_overrides_classes || edits.placement_overrides_classes;
    if operations.iter().any(|operation| {
        matches!(
            operation,
            crate::DefinitionOperation::PutCreatureClass { .. }
                | crate::DefinitionOperation::AssignCreatureClass { .. }
                | crate::DefinitionOperation::SetGoatProperties { .. }
                | crate::DefinitionOperation::SetBeeProperties { .. }
        )
    }) {
        edits.placement_overrides_classes = true;
    }
    let effective = effective_world_from_definition(definition)?;
    let mut runtime_flow = definition.runtime_flow.clone();
    let mut loadout = effective.initial_loadout;
    let mut bound_slots = BTreeSet::new();
    let mut groups = effective.activation_groups;
    let old_classes = effective.classes;
    let mut classes = old_classes.clone();
    for operation in operations {
        match operation {
            crate::DefinitionOperation::CreateEntity {
                entity,
                kind,
                position,
                properties,
            } => {
                if entities.iter().any(|row| row.id() == entity) {
                    return Err(invalid(entity.as_str(), "entity already exists"));
                }
                if position.x >= 256 || position.y >= 256 {
                    return Err(invalid(entity.as_str(), "entity position exceeds terrain"));
                }
                use crate::level_definition::{ItemKind, ManaSphereDefinition, SceneryKind};
                let row = match (*kind, properties.clone()) {
                    (
                        LevelEntityKind::Creature(
                            creature @ (CreatureKind::Goat
                            | CreatureKind::Bee
                            | CreatureKind::Archer
                            | CreatureKind::Skeleton
                            | CreatureKind::Firefly
                            | CreatureKind::Dragon),
                        ),
                        EntityClassProperties::Creature { max_life },
                    ) => crate::adapter::creature_entity_definition(
                        entity.clone(),
                        creature,
                        *position,
                        None,
                        LevelEntityPositionAccess::SessionReset,
                        max_life,
                        LevelEntityParameterAccess::SessionReset,
                    ),
                    (
                        LevelEntityKind::Building(crate::level_definition::BuildingKind::House),
                        EntityClassProperties::House {
                            life_mana_scalar,
                            construction_visits,
                            footprint,
                        },
                    ) => {
                        edits.house_footprints.insert(entity.clone(), footprint);
                        crate::authored_house::placement(
                            entity.clone(),
                            *position,
                            life_mana_scalar,
                            construction_visits,
                        )
                    }
                    (
                        LevelEntityKind::Scenery(SceneryKind::Stone),
                        EntityClassProperties::Scenery,
                    )
                    | (
                        LevelEntityKind::SpellPickup(SpellKind::Fireball),
                        EntityClassProperties::SpellPickup,
                    ) => crate::adapter::entity_definition_with_position_access(
                        entity.clone(),
                        *kind,
                        *position,
                        None,
                        LevelEntityPositionAccess::SessionReset,
                    ),
                    (
                        LevelEntityKind::Switch(
                            crate::level_definition::SwitchKind::AreaEntryTrigger,
                        ),
                        EntityClassProperties::AreaEntry { extent_tiles },
                    ) => crate::adapter::area_entry_trigger_entity_definition(
                        entity.clone(),
                        *position,
                        None,
                        LevelEntityPositionAccess::SessionReset,
                        extent_tiles,
                        LevelEntityParameterAccess::SessionReset,
                    ),
                    (
                        LevelEntityKind::Item(ItemKind::ManaSphere),
                        EntityClassProperties::ManaSphere {
                            mana,
                            owned_by_player,
                        },
                    ) => crate::adapter::entity_definition_with_position_access(
                        entity.clone(),
                        *kind,
                        *position,
                        None,
                        LevelEntityPositionAccess::SessionReset,
                    )
                    .with_mana_sphere(ManaSphereDefinition {
                        mana,
                        owned_by_player,
                    }),
                    _ => {
                        return Err(invalid(
                            entity.as_str(),
                            "unsupported authored class or incompatible properties",
                        ));
                    }
                };
                entities.push(row);
            }
            crate::DefinitionOperation::RemoveEntity { entity } => {
                let Some(index) = entities.iter().position(|row| row.id() == entity) else {
                    return Err(invalid(entity.as_str(), "entity does not exist"));
                };
                entities.remove(index);
                classes.placements.remove(entity);
                edits.goat_properties.remove(entity);
                edits.bee_properties.remove(entity);
                edits.explicit_creature_health.remove(entity);
                edits.house_footprints.remove(entity);
            }
            crate::DefinitionOperation::PutCreatureClass { id, class } => {
                classes.variants.insert(id.clone(), class.clone());
            }
            crate::DefinitionOperation::AssignCreatureClass { entity, class } => {
                if let Some(class) = class {
                    classes.placements.insert(entity.clone(), class.clone());
                } else {
                    if !entities.iter().any(|row| row.id() == entity) {
                        return Err(invalid(entity.as_str(), "placement does not exist"));
                    }
                    classes.placements.remove(entity);
                }
            }
            crate::DefinitionOperation::SetGoatProperties { entity, properties } => {
                validate_goat_properties(properties)?;
                if properties.max_life.is_some() {
                    edits.explicit_creature_health.insert(entity.clone());
                }
                // Resolve against the final level so creation and configuration
                // may coexist in one atomic change set.
                // Apply health to the single authoritative creature-health field below.
                edits.goat_properties.insert(entity.clone(), *properties);
            }
            crate::DefinitionOperation::ImportAuthoredAsset { artifact, asset } => {
                if edits.imported_assets.contains_key(artifact)
                    || definition
                        .artifacts()
                        .iter()
                        .any(|node| node.id == artifact.as_str())
                {
                    return Err(invalid(
                        artifact.as_str(),
                        "artifact identifier already exists",
                    ));
                }
                edits
                    .imported_assets
                    .insert(artifact.clone(), asset.clone());
            }
            crate::DefinitionOperation::BindAuthoredAsset { slot, artifact } => {
                if !bound_slots.insert(slot) {
                    return Err(invalid(
                        slot.as_str(),
                        "slot is bound twice in one transaction",
                    ));
                }
                edits.asset_bindings.insert(slot.clone(), artifact.clone());
            }
            crate::DefinitionOperation::SetBeeProperties { entity, properties } => {
                properties.resolve()?;
                if properties.max_life.is_some() {
                    edits.explicit_creature_health.insert(entity.clone());
                }
                edits.bee_properties.insert(entity.clone(), *properties);
            }
            crate::DefinitionOperation::SetRuntimeFlow { flow } => {
                if definition.runtime_flow()
                    .is_none_or(|base| base.bound_level_id() != flow.bound_level_id())
                {
                    return Err(invalid(
                        "world.flow",
                        "flow must retain the mission ID of this package",
                    ));
                }
                flow.verify()?;
                runtime_flow = Some(flow.clone());
            }
            crate::DefinitionOperation::SetPlayerStart { start } => {
                edits.player_start = Some(*start)
            }
            crate::DefinitionOperation::SetWizardClass { kind, properties } => {
                wizard_classes.set(*kind, *properties)
                    .map_err(|message| invalid(kind.class_target(), message))?;
            }
            crate::DefinitionOperation::SetTerrainRegion { region } => {
                edits.terrain_regions.push(region.clone());
                edits.terrain_edit_policy = Some(TerrainEditPolicy::PreservePlanes);
            }
            crate::DefinitionOperation::PutAuthoredActivationGroup { group } => {
                groups.retain(|row| row.id != group.id);
                groups.push(group.clone());
                edits
                    .activation_groups
                    .insert(group.id.clone(), Some(group.clone()));
            }
            crate::DefinitionOperation::RemoveAuthoredActivationGroup { id } => {
                if !groups.iter().any(|group| &group.id == id) {
                    return Err(invalid(id.as_str(), "activation group does not exist"));
                }
                groups.retain(|group| &group.id != id);
                edits.activation_groups.insert(id.clone(), None);
            }
            crate::DefinitionOperation::PutSpellLoadout { slot, spell, tier } => {
                loadout.retain(|entry| entry.slot != *slot);
                loadout.push(InitialSpell {
                    slot: *slot,
                    spell: *spell,
                    tier: *tier,
                });
                loadout.sort_by_key(|entry| entry.slot);
                edits.initial_loadout = Some(loadout.clone());
            }
            crate::DefinitionOperation::SetSpellPower { spell, tier, power } => {
                spell_powers.set(*spell, *tier, *power)
                    .map_err(|message| invalid("world.spell_powers", message))?;
            }
            _ => return Err(invalid("world.operation", "not an authored operation")),
        }
    }
    let mut level = LevelDefinition::new(
        entities,
        level.objectives().to_vec(),
        level.activation_groups().collect(),
    )
    .map_err(|message| invalid("world.level_definition", message))?;
    *level.spell_powers_mut() = spell_powers;
    level.bind_wizard_classes(wizard_classes)
        .map_err(|message| invalid("world.wizard_class", message))?;
    if classes != old_classes || (!already_inherits_placement && edits.placement_overrides_classes)
    {
        // Write variant health into the same placement field used by damage and
        // set_entity_max_life. Editing only art must preserve a placement health edit.
        let ids: BTreeSet<_> = classes
            .placements
            .keys()
            .chain(old_classes.placements.keys())
            .collect();
        for entity in ids {
            let Some(row) = level.entity(entity) else {
                continue;
            };
            let old = old_classes.assigned(entity);
            let new = classes.assigned(entity);
            let old_life = old.and_then(AuthoredCreatureClass::starting_life);
            let new_life = new.and_then(AuthoredCreatureClass::starting_life);
            let manifest_life = manifest
                .goat_properties
                .get(entity)
                .and_then(|p| p.max_life)
                .or_else(|| {
                    manifest
                        .bee_properties
                        .get(entity)
                        .and_then(|p| p.max_life.and_then(|n| u32::try_from(n).ok()))
                });
            if !already_inherits_placement && !edits.explicit_creature_health.contains(entity) {
                // Old revisions did not record provenance. Retain a value that differs
                // from the inherited value instead of silently discarding that edit.
                let inherited = old_life
                    .or(manifest_life)
                    .or_else(|| row.creature_health().map(|h| h.default_max_life()));
                if row
                    .creature_health()
                    .is_some_and(|health| Some(health.max_life()) != inherited)
                {
                    edits.explicit_creature_health.insert(entity.clone());
                }
            }
            if old_life != new_life
                || (new_life.is_some()
                    && old_classes.placements.get(entity) != classes.placements.get(entity))
                || (!already_inherits_placement
                    && edits.placement_overrides_classes
                    && manifest_life.is_some())
            {
                let LevelEntityKind::Creature(family) = row.kind() else {
                    return Err(invalid(
                        entity.as_str(),
                        "class assignment requires a creature",
                    ));
                };
                let current = row.creature_health().map(|h| h.max_life());
                let life = (edits
                    .explicit_creature_health
                    .contains(entity)
                    .then_some(current)
                    .flatten())
                .or_else(|| {
                    edits
                        .placement_overrides_classes
                        .then_some(manifest_life)
                        .flatten()
                })
                .or(new_life)
                .or_else(|| row.creature_health().map(|h| h.default_max_life()))
                .ok_or_else(|| invalid(entity.as_str(), "placement has no health carrier"))?;
                level = set_creature_life(level, entity, family, life)?;
            }
        }
        edits.classes = Some(classes);
    }
    for (id, properties) in &mut edits.goat_properties {
        if let Some(life) = properties.max_life.take() {
            level =
                set_creature_life(level, id, crate::level_definition::CreatureKind::Goat, life)?;
        }
    }
    for (id, properties) in &mut edits.bee_properties {
        if let Some(life) = properties.max_life.take() {
            level = set_creature_life(level, id, CreatureKind::Bee, life as u32)?;
        }
    }
    level
        .verify_authored_variant_of(definition.level_definition().expect("checked level"))
        .map_err(|message| invalid("world.level_definition", message))?;
    let mut candidate = definition.clone();
    candidate.level_definition = Some(level);
    candidate.authored_world_edits = Some(edits);
    candidate.runtime_flow = runtime_flow;
    candidate.revision = revision;
    candidate.definition_hash = candidate.compute_hash();
    // Validates every accumulated stamp against retained base data and the
    // final start/loadout, not a transient operation ordering.
    effective_world_from_definition(&candidate)?;
    Ok(candidate)
}

/// Structured semantic readback for workspace diff and durable receipts.
pub(crate) fn authored_target_value(
    definition: &GameDefinition,
    id: &SemanticId,
) -> Option<crate::SemanticValue> {
    let edits = definition.authored_world_edits()?;
    let name = id.as_str();
    let value = if name == "world.flow" {
        serde_json::to_value(definition.runtime_flow()?).ok()?
    } else if let Some(name) = name.strip_suffix(".placement") {
        let entity = crate::level_definition::LevelEntityId::parse(name).ok()?;
        let row = definition.level_definition()?.entity(&entity);
        let mut value = serde_json::to_value(row).ok()?;
        if row.is_some_and(crate::authored_house::is_house) {
            let world = effective_world_from_definition(definition).ok()?;
            value.as_object_mut()?.insert(
                "footprint".into(),
                serde_json::to_value(world.house_footprints.get(&entity)?).ok()?,
            );
        }
        value
    } else if let Some(name) = name.strip_suffix(".goat_properties") {
        let entity = crate::level_definition::LevelEntityId::parse(name).ok()?;
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .goat_properties(&entity),
        )
        .ok()?
    } else if let Some(id) = name.strip_prefix("world.classes.") {
        let class = SemanticId::parse(id).ok()?;
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .classes
                .variants
                .get(&class),
        )
        .ok()?
    } else if let Some(name) = name.strip_suffix(".assigned_class") {
        let entity = crate::level_definition::LevelEntityId::parse(name).ok()?;
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .classes
                .placements
                .get(&entity),
        )
        .ok()?
    } else if let Some(name) = name.strip_prefix("world.activation.") {
        let group = SemanticId::parse(name).ok()?;
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .activation_groups
                .into_iter()
                .find(|row| row.id == group),
        )
        .ok()?
    } else if let Some(name) = name.strip_prefix("world.import.") {
        let id = SemanticId::parse(name).ok()?;
        serde_json::to_value(
            edits
                .imported_assets
                .get(&id)
                .map(|asset| &asset.content_address),
        )
        .ok()?
    } else if let Some(name) = name.strip_prefix("world.binding.") {
        let id = SemanticId::parse(name).ok()?;
        serde_json::to_value(edits.asset_bindings.get(&id)).ok()?
    } else if let Some(name) = name.strip_suffix(".bee_properties") {
        let entity = crate::level_definition::LevelEntityId::parse(name).ok()?;
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .bee_properties(&entity),
        )
        .ok()?
    } else if name == "world.player.start" {
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .player_start,
        )
        .ok()?
    } else if let Some(suffix) = name.strip_prefix("world.loadout.slot_") {
        let slot: u8 = suffix.parse().ok()?;
        serde_json::to_value(
            effective_world_from_definition(definition)
                .ok()?
                .initial_loadout
                .into_iter()
                .find(|entry| entry.slot == slot),
        )
        .ok()?
    } else if let Some(suffix) = name.strip_prefix("world.terrain.x_") {
        let (x, y) = suffix.split_once(".y_")?;
        let (x, y): (u16, u16) = (x.parse().ok()?, y.parse().ok()?);
        serde_json::to_value(
            edits
                .terrain_regions
                .iter()
                .rev()
                .find(|region| region.origin.x == x && region.origin.y == y),
        )
        .ok()?
    } else {
        serde_json::to_value(definition.authored_asset_binding(id)?.effective_artifact_id).ok()?
    };
    Some(crate::SemanticValue::Structured(value))
}
