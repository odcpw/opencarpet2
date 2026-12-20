//! Closed, agent-facing game-definition operations.
//!
//! The operation vocabulary names only engine-declared semantic concepts.
//! Raw source selectors and arbitrary semantic paths are intentionally not
//! representable here. More structural operations join this enum only with a
//! stable author identity and a real runtime consumer.

use crate::level_definition::{CreatureKind, LevelEntityKind, LevelObjectiveId, ObjectiveCondition};
use crate::{
    ARCHER_MAX_LIFE_CAPABILITY_ID, AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID,
    AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID, Access, BEE_MAX_LIFE_CAPABILITY_ID,
    CREATURE_POLICY_CAPABILITY_ID, DRAGON_MAX_LIFE_CAPABILITY_ID, DefinitionError,
    DefinitionErrorCode, EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID,
    EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID, FIREBALL_MANA_COST_CAPABILITY_ID,
    FIREFLY_MAX_LIFE_CAPABILITY_ID, GOAT_MAX_LIFE_CAPABILITY_ID, GameDefinition,
    HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID, HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID,
    SKELETON_MAX_LIFE_CAPABILITY_ID, SPEED_MULTIPLIERS_CAPABILITY_ID, SemanticId, SemanticValue,
    TRADER_MAX_LIFE_CAPABILITY_ID, VILLAGER_MAX_LIFE_CAPABILITY_ID, WORM_MAX_LIFE_CAPABILITY_ID,
    authored_class::AuthoredCreatureClass,
    level_definition::{LevelEntityId, TilePosition, is_private_source_identity_segment},
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Stable identifier of an artifact already retained by the immutable package.
/// Source selectors are deliberately not valid artifact vocabulary.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct ArtifactId(SemanticId);

impl ArtifactId {
    /// Parse one semantic retained-artifact identifier.
    ///
    /// # Errors
    ///
    /// Rejects non-semantic identifiers and source-selector vocabulary.
    pub fn parse(value: &str) -> crate::Result<Self> {
        let semantic = SemanticId::parse(value)?;
        let source_shaped = semantic.as_str().split('.').any(is_source_selector_segment);
        if source_shaped {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidSemanticId,
                value,
                "artifact ID must not expose source class/model/action/selector identity",
            ));
        }
        Ok(Self(semantic))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl<'de> Deserialize<'de> for ArtifactId {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegerParameter {
    #[serde(rename = "flight.player.max_forward_speed")]
    PlayerMaxForwardSpeed,
    #[serde(rename = "flight.player.forward_acceleration")]
    PlayerForwardAcceleration,
    #[serde(rename = "spell.fireball.mana_cost")]
    FireballManaCost,
    #[serde(rename = "spell.speed.tier0.multiplier")]
    SpeedTier0Multiplier,
    #[serde(rename = "spell.speed.tier1.multiplier")]
    SpeedTier1Multiplier,
    #[serde(rename = "spell.speed.tier2.multiplier")]
    SpeedTier2Multiplier,
}

impl IntegerParameter {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlayerMaxForwardSpeed => "flight.player.max_forward_speed",
            Self::PlayerForwardAcceleration => "flight.player.forward_acceleration",
            Self::FireballManaCost => "spell.fireball.mana_cost",
            Self::SpeedTier0Multiplier => "spell.speed.tier0.multiplier",
            Self::SpeedTier1Multiplier => "spell.speed.tier1.multiplier",
            Self::SpeedTier2Multiplier => "spell.speed.tier2.multiplier",
        }
    }

    pub(crate) fn semantic_id(self) -> SemanticId {
        SemanticId::parse(self.as_str()).expect("static integer parameter ID is valid")
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionParameter {
    #[serde(rename = "ai.enemy.default.policy")]
    EnemyDefaultPolicy,
}

impl OptionParameter {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        "ai.enemy.default.policy"
    }

    pub(crate) fn semantic_id(self) -> SemanticId {
        SemanticId::parse(self.as_str()).expect("static option parameter ID is valid")
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentationAssetSlot {
    #[serde(rename = "presentation.spell.fireball.projectile_asset")]
    FireballProjectile,
    #[serde(rename = "audio.spell.fireball.launch_sound")]
    FireballLaunchSound,
}

impl PresentationAssetSlot {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FireballProjectile => crate::SpellSpriteRole::FireballProjectile.as_str(),
            Self::FireballLaunchSound => crate::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID,
        }
    }

    pub(crate) fn semantic_id(self) -> SemanticId {
        SemanticId::parse(self.as_str()).expect("static presentation slot ID is valid")
    }
}

impl From<PresentationAssetSlot> for SemanticId {
    fn from(slot: PresentationAssetSlot) -> Self {
        slot.semantic_id()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DefinitionOperation {
    SetInteger {
        parameter: IntegerParameter,
        value: i64,
        #[serde(default)]
        expected_value: Option<i64>,
    },
    SelectOption {
        parameter: OptionParameter,
        option: String,
        #[serde(default)]
        expected_option: Option<String>,
    },
    BindAsset {
        slot: SemanticId,
        artifact: ArtifactId,
        #[serde(default)]
        expected_artifact: Option<ArtifactId>,
    },
    CreateEntity {
        entity: LevelEntityId,
        kind: LevelEntityKind,
        position: TilePosition,
        properties: crate::authored_world::EntityClassProperties,
    },
    RemoveEntity {
        entity: LevelEntityId,
    },
    SetGoatProperties {
        entity: LevelEntityId,
        properties: crate::authored_world::AuthoredGoatProperties,
    },
    /// Bind or clear one content-addressed MC2 Goat animation at session reset.
    SetMc2GoatVisual {
        asset: Option<crate::authored_world::ImportedAuthoredAsset>,
        #[serde(default)]
        expected_content_address: Option<String>,
    },
    ImportAuthoredAsset {
        artifact: SemanticId,
        asset: crate::authored_world::ImportedAuthoredAsset,
    },
    BindAuthoredAsset {
        slot: SemanticId,
        artifact: SemanticId,
    },
    SetBeeProperties {
        entity: LevelEntityId,
        properties: crate::authored_world::AuthoredBeeProperties,
    },
    PutCreatureClass {
        id: SemanticId,
        class: crate::authored_class::AuthoredCreatureClass,
    },
    AssignCreatureClass {
        entity: LevelEntityId,
        class: Option<SemanticId>,
    },
    SetRuntimeFlow {
        flow: crate::runtime_flow::RuntimeFlowDefinition,
    },
    PutAuthoredActivationGroup {
        group: crate::authored_world::AuthoredActivationGroup,
    },
    RemoveAuthoredActivationGroup {
        id: SemanticId,
    },
    SetPlayerStart {
        start: crate::authored_world::PlayerStart,
    },
    SetWizardClass {
        kind: crate::level_definition::PlayerKind,
        properties: crate::level_definition::WizardClassProperties,
    },
    SetTerrainRegion {
        region: crate::authored_world::TerrainRegion,
    },
    PutSpellLoadout {
        slot: u8,
        spell: crate::level_definition::SpellKind,
        tier: u8,
    },
    SetSpellManaCost {
        spell: crate::level_definition::SpellKind,
        tier: u8,
        mana_cost: i32,
    },
    SetSpellPower {
        spell: crate::level_definition::SpellKind,
        tier: u8,
        power: u16,
    },
    MoveEntity {
        entity: LevelEntityId,
        position: TilePosition,
        #[serde(default)]
        expected_position: Option<TilePosition>,
    },
    SetEntityMaxLife {
        entity: LevelEntityId,
        max_life: u32,
        #[serde(default)]
        expected_max_life: Option<u32>,
    },
    SetExperienceScrollAward {
        entity: LevelEntityId,
        experience_award: u32,
        #[serde(default)]
        expected_experience_award: Option<u32>,
    },
    SetHouseLifeManaScalar {
        entity: LevelEntityId,
        life_mana_scalar: u16,
        #[serde(default)]
        expected_life_mana_scalar: Option<u16>,
    },
    SetHouseConstructionVisits {
        entity: LevelEntityId,
        construction_visits: u16,
        #[serde(default)]
        expected_construction_visits: Option<u16>,
    },
    SetSwitchOverlapExtent {
        entity: LevelEntityId,
        overlap_extent_tiles: u16,
        #[serde(default)]
        expected_overlap_extent_tiles: Option<u16>,
    },
    PutObjective {
        objective: LevelObjectiveId,
        condition: ObjectiveCondition,
        #[serde(default)]
        expected_condition: Option<ObjectiveCondition>,
    },
    SetMechanicCountdown {
        entity: LevelEntityId,
        arming_ticks: u32,
        #[serde(default)]
        expected_arming_ticks: Option<u32>,
    },
}

impl DefinitionOperation {
    /// Machine-readable closed authoring vocabulary for discovery clients.
    #[must_use]
    pub fn schema_json() -> Value {
        let variants = vec![
            json!({
                "operation": "set_integer",
                "required_fields": ["parameter", "value"],
                "optional_fields": ["expected_value"],
                "parameter_ids": [
                    IntegerParameter::PlayerMaxForwardSpeed.as_str(),
                    IntegerParameter::PlayerForwardAcceleration.as_str(),
                    IntegerParameter::FireballManaCost.as_str(),
                    IntegerParameter::SpeedTier0Multiplier.as_str(),
                    IntegerParameter::SpeedTier1Multiplier.as_str(),
                    IntegerParameter::SpeedTier2Multiplier.as_str(),
                ],
                "parameter_requirements": {
                    IntegerParameter::FireballManaCost.as_str(): {
                        "required_capability": {
                            "id": FIREBALL_MANA_COST_CAPABILITY_ID,
                            "exact_version": 1,
                        },
                        "writable_when": "the active definition requires this exact capability",
                    },
                    IntegerParameter::SpeedTier0Multiplier.as_str(): {
                        "required_capability": { "id": SPEED_MULTIPLIERS_CAPABILITY_ID, "exact_version": 1 },
                        "writable_when": "the active definition requires this exact capability",
                    },
                    IntegerParameter::SpeedTier1Multiplier.as_str(): {
                        "required_capability": { "id": SPEED_MULTIPLIERS_CAPABILITY_ID, "exact_version": 1 },
                        "writable_when": "the active definition requires this exact capability",
                    },
                    IntegerParameter::SpeedTier2Multiplier.as_str(): {
                        "required_capability": { "id": SPEED_MULTIPLIERS_CAPABILITY_ID, "exact_version": 1 },
                        "writable_when": "the active definition requires this exact capability",
                    },
                },
            }),
            json!({
                "operation": "select_option",
                "required_fields": ["parameter", "option"],
                "optional_fields": ["expected_option"],
                "parameter_ids": [OptionParameter::EnemyDefaultPolicy.as_str()],
                "required_capability": {
                    "id": CREATURE_POLICY_CAPABILITY_ID,
                    "exact_version": 1,
                },
                "writable_when": "the active definition requires this exact capability and contains package-present Goats",
                "mutation_timing": "session_reset",
                "describe": "game describe --id ai.enemy.default.policy",
                "read_back": "game get --id ai.enemy.default.policy",
            }),
            json!({
                "operation": "bind_asset",
                "required_fields": ["slot", "artifact"],
                "optional_fields": ["expected_artifact"],
                "slot_ids": [
                    PresentationAssetSlot::FireballProjectile.as_str(),
                    PresentationAssetSlot::FireballLaunchSound.as_str(),
                ],
                "slot_requirements": {
                    PresentationAssetSlot::FireballProjectile.as_str(): {
                        "required_capability": {
                            "id": "engine.presentation.indexed_asset",
                            "exact_version": 1,
                        },
                    },
                    PresentationAssetSlot::FireballLaunchSound.as_str(): {
                        "required_capability": {
                            "id": "engine.audio.semantic_asset",
                            "exact_version": 1,
                        },
                    },
                },
                "artifact_ids": "target descriptor -> compatible_artifacts[].artifact_id",
                "expected_artifact": "target descriptor -> effective_artifact_id",
                "authored_slots": "Compiled presentation and audio roles and package-declared slots. Read a slot with game get --id <slot-id>. Authored changes require session_reset.",
                "writable_when": "the active definition supplies a compatible binding",
                "mutation_timing": "package_reload",
                "describe": "game describe --id <slot-id>",
                "read_back": "game get --id <slot-id>",
            }),
            json!({"operation":"set_runtime_flow","required_fields":["flow"],"target":"world.flow","mutation_timing":"session_reset","scope":"Authored game identity, ordered missions, optional secret links, completion destinations and presentation cues. The package keeps its bound mission ID."}),
            json!({"operation":"create_entity", "required_fields":["entity","kind","position","properties"], "mutation_timing":"session_reset"}),
            json!({"operation":"remove_entity", "required_fields":["entity"], "mutation_timing":"session_reset"}),
            json!({"operation":"set_mc2_goat_visual", "required_fields":["asset"], "optional_fields":["expected_content_address"], "slot":"presentation.creature.goat.animated_sprite", "asset":"content-addressed indexed sprite with 15 frames (three directions, five source-clock states); null restores owner art", "mutation_timing":"session_reset"}),
            json!({"operation":"set_goat_properties", "required_fields":["entity","properties"], "properties":{"speed":"optional positive i16", "perception_radius":"optional positive u16", "decision_cadence":"optional integer 1..=256", "max_life":"optional positive i32 within class bounds"}, "mutation_timing":"session_reset"}),
            json!({"operation":"import_authored_asset", "required_fields":["artifact","asset"], "asset":{"kind":["indexed_sprite","pcm_wave"],"content_address":"sha256:<digest>", "bytes":"original bytes as a JSON array of integers 0..255"}, "limits":{"artifacts":64,"total_bytes":16 * 1024 * 1024}, "mutation_timing":"session_reset"}),
            json!({"operation":"bind_authored_asset", "required_fields":["slot","artifact"], "slots":"Compiled creature, spell, item and audio roles or a package-declared presentation slot. Outdoor sky uses presentation.sky.backdrop (one 256x256 image). Each declared terrain material N in 0..152 accepts presentation.terrain.material_N.texture (one 32x32 image).",  "campaign_slots":{"presentation.spell.fireball.projectile_asset":"one indexed frame with binary transparency","audio.spell.fireball.launch":"nonempty mono or stereo 16-bit PCM WAVE at 8–192 kHz"},  "campaign_spell_pickup_slots":"presentation.spell.<spell>.pickup, one indexed frame with binary transparency", "campaign_spell_audio_slots":crate::CampaignSpellAudioRole::ALL.map(|role| role.as_str()), "campaign_spell_audio_format":"nonempty mono or stereo 16-bit PCM WAVE at 8–192 kHz", "mutation_timing":"session_reset"}),
            json!({"operation":"set_bee_properties", "required_fields":["entity","properties"], "mutation_timing":"session_reset"}),
            json!({"operation":"put_authored_activation_group", "required_fields":["group"], "group_fields":["id","trigger","members"], "mutation_timing":"session_reset"}),
            json!({"operation":"remove_authored_activation_group", "required_fields":["id"], "mutation_timing":"session_reset"}),
            json!({"operation":"put_creature_class", "required_fields":["id","class"], "families": AuthoredCreatureClass::FAMILIES.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(), "writable_when":"the package and runtime admit this creature family", "class_fields":["family","properties","sprite"], "mutation_timing":"session_reset"}),
            json!({"operation":"assign_creature_class", "required_fields":["entity","class"], "mutation_timing":"session_reset"}),
            json!({"operation":"set_player_start", "required_fields":["start"], "mutation_timing":"session_reset"}),
            json!({"operation":"set_terrain_region", "required_fields":["region"], "mutation_timing":"session_reset"}),
            json!({"operation":"put_spell_loadout", "required_fields":["slot","spell","tier"], "mutation_timing":"session_reset"}),
            json!({
                "operation": "set_spell_power",
                "required_fields": ["spell", "tier", "power"],
                "target": "spell.<spell>.tier<tier>.power",
                "original_tier_maximums": crate::level_definition::SpellKind::ALL.into_iter()
                    .filter_map(|spell| {
                        let limits = [0, 1, 2].map(|tier| spell.maximum_published_power(tier));
                        limits.iter().any(Option::is_some).then_some((spell.as_str(), limits))
                    })
                    .collect::<std::collections::BTreeMap<_, _>>(),
                "standalone_tier_maximums": crate::level_definition::SpellKind::ALL.into_iter()
                    .filter_map(|spell| {
                        let limits = [0, 1, 2].map(|tier| spell.maximum_standalone_published_power(tier));
                        limits.iter().any(Option::is_some).then_some((spell.as_str(), limits))
                    })
                    .collect::<std::collections::BTreeMap<_, _>>(),
                "power_minimum": 0,
                "mutation_timing": "session_reset"
            }),
            json!({"operation":"set_spell_mana_cost", "required_fields":["spell","tier","mana_cost"], "target":"spell.<spell>.tier<tier>.mana_cost", "spells":crate::level_definition::SpellKind::ALL.map(|spell| spell.as_str()),"tiers":[0,1,2],"mana_cost":{"minimum":0,"maximum":i32::MAX},"scope":"local participant in an original campaign mission", "mutation_timing":"session_reset"}),
            json!({
                "operation": "move_entity",
                "required_fields": ["entity", "position"],
                "optional_fields": ["expected_position"],
                "entity_ids": "game entities -> data.entities[].id",
                "target_id": "<entity-id>.position",
                "position": {
                    "shape": {"x": "integer", "y": "integer"},
                    "unit": "level_tile",
                    "bounds": {
                        "x": {"minimum": 0, "maximum": 255},
                        "y": {"minimum": 0, "maximum": 255},
                    },
                },
                "expected_position": "same shape, unit, and bounds as position",
                "writable_when": "entity.position_access == session_reset",
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.position",
                "read_back": "game get --id <entity-id>.position",
            }),
            json!({
                "operation": "set_entity_max_life",
                "required_fields": ["entity", "max_life"],
                "optional_fields": ["expected_max_life"],
                "entity_ids": "game entities -> data.entities[].id",
                "target_id": "<entity-id>.max_life",
                "max_life": {
                    "type": "integer",
                    "unit": "life_points",
                    "minimum": 1,
                    "maximum": "target descriptor -> maximum",
                },
                "expected_max_life": "same type, unit, and bounds as max_life",
                "required_capability_by_creature_kind": {
                    "archer": {
                        "id": ARCHER_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "bee": {
                        "id": BEE_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "dragon": {
                        "id": DRAGON_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "firefly": {
                        "id": FIREFLY_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "goat": {
                        "id": GOAT_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "skeleton": {
                        "id": SKELETON_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "trader": {
                        "id": TRADER_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "villager": {
                        "id": VILLAGER_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                    "worm": {
                        "id": WORM_MAX_LIFE_CAPABILITY_ID,
                        "exact_version": 1,
                    },
                },
                "writable_when": "entity carries a session-reset health configuration backed by an admitted package creature constructor",
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.max_life",
                "read_back": "game get --id <entity-id>.max_life",
            }),
            json!({
                "operation": "set_experience_scroll_award",
                "required_fields": ["entity", "experience_award"],
                "optional_fields": ["expected_experience_award"],
                "target_id": "<entity-id>.experience_award",
                "experience_award": {
                    "type": "integer",
                    "unit": "experience_points",
                    "minimum": 1,
                    "maximum": i32::MAX,
                },
                "expected_experience_award": "same type, unit, and bounds as experience_award",
                "required_capability": {
                    "id": EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID,
                    "exact_version": 1,
                },
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.experience_award",
                "read_back": "game get --id <entity-id>.experience_award",
            }),
            json!({
                "operation": "set_house_life_mana_scalar",
                "required_fields": ["entity", "life_mana_scalar"],
                "optional_fields": ["expected_life_mana_scalar"],
                "target_id": "<entity-id>.life_mana_scalar",
                "life_mana_scalar": {"type": "integer", "minimum": 1, "maximum": u16::MAX},
                "expected_life_mana_scalar": "same type and bounds as life_mana_scalar",
                "required_capability": {"id": HOUSE_LIFE_MANA_SCALAR_CAPABILITY_ID, "exact_version": 1},
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.life_mana_scalar",
                "read_back": "game get --id <entity-id>.life_mana_scalar",
            }),
            json!({
                "operation": "set_house_construction_visits",
                "required_fields": ["entity", "construction_visits"],
                "optional_fields": ["expected_construction_visits"],
                "target_id": "<entity-id>.construction_visits",
                "construction_visits": {"type": "integer", "unit": "entity_visits", "minimum": 1, "maximum": u16::MAX},
                "expected_construction_visits": "same type, unit, and bounds as construction_visits",
                "required_capability": {"id": HOUSE_CONSTRUCTION_VISITS_CAPABILITY_ID, "exact_version": 1},
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.construction_visits",
                "read_back": "game get --id <entity-id>.construction_visits",
            }),
            json!({
                "operation": "set_switch_overlap_extent",
                "required_fields": ["entity", "overlap_extent_tiles"],
                "optional_fields": ["expected_overlap_extent_tiles"],
                "target_id": "<entity-id>.overlap_extent_tiles",
                "overlap_extent_tiles": {"type": "integer", "unit": "tiles", "minimum": 1, "maximum": 127},
                "expected_overlap_extent_tiles": "same type, unit, and bounds as overlap_extent_tiles",
                "required_capability_by_switch_kind": {
                    "area_entry_trigger": {"id": AREA_ENTRY_OVERLAP_EXTENT_CAPABILITY_ID, "exact_version": 1},
                    "area_exit_trigger": {"id": AREA_EXIT_OVERLAP_EXTENT_CAPABILITY_ID, "exact_version": 1},
                    "exit_sequence_trigger": {"id": EXIT_SEQUENCE_OVERLAP_EXTENT_CAPABILITY_ID, "exact_version": 1}
                },
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.overlap_extent_tiles",
                "read_back": "game get --id <entity-id>.overlap_extent_tiles",
            }),
            json!({
                "operation": "put_objective",
                "required_fields": ["objective", "condition"],
                "optional_fields": ["expected_condition"],
                "objective_ids": "game objectives -> data.objectives[].id",
                "target_id": "<objective-id>.condition",
                "condition": {
                    "shapes": [
                        {
                            "reach_location": {"x": "integer", "y": "integer"},
                            "unit": "level_tile",
                            "bounds": {
                                "x": {"minimum": 0, "maximum": 255},
                                "y": {"minimum": 0, "maximum": 255}
                            }
                        },
                        {
                            "castle_mana_percent": "integer",
                            "unit": "percent",
                            "minimum": 0,
                            "maximum": 100
                        },
                        {
                            "no_living_creatures": "semantic_creature_kind",
                            "unit": "creature_kind",
                            "values": "target descriptor -> bounds_or_enum.values"
                        }
                    ]
                },
                "expected_condition": "same shape, unit, and bounds as condition",
                "writable_when": "objective.condition_access == session_reset",
                "mutation_timing": "session_reset",
                "describe": "game describe --id <objective-id>.condition",
                "read_back": "game get --id <objective-id>.condition"
            }),
            json!({
                "operation": "set_mechanic_countdown",
                "required_fields": ["entity", "arming_ticks"],
                "optional_fields": ["expected_arming_ticks"],
                "entity_ids": "game entities -> data.entities[].id",
                "target_id": "<entity-id>.arming_ticks",
                "arming_ticks": {
                    "type": "integer",
                    "unit": "entity_visits",
                    "minimum": 1,
                    "maximum": i32::MAX,
                },
                "expected_arming_ticks": "same type, unit, and bounds as arming_ticks",
                "writable_when": "entity carries a session-reset absence-countdown configuration",
                "mutation_timing": "session_reset",
                "describe": "game describe --id <entity-id>.arming_ticks",
                "read_back": "game get --id <entity-id>.arming_ticks",
            }),
        ];
        json!({"deny_unknown_fields":true, "tag_field":"operation", "variants":variants})
    }

    pub(crate) fn target_id(&self) -> SemanticId {
        match self {
            Self::SetInteger { parameter, .. } => parameter.semantic_id(),
            Self::SelectOption { parameter, .. } => parameter.semantic_id(),
            Self::BindAsset { slot, .. } => slot.clone(),
            Self::CreateEntity { entity, .. } | Self::RemoveEntity { entity } => {
                SemanticId::parse(&format!("{}.placement", entity.as_str()))
                    .expect("validated entity target")
            }
            Self::SetGoatProperties { entity, .. } => {
                SemanticId::parse(&format!("{}.goat_properties", entity.as_str()))
                    .expect("validated entity target")
            }
            Self::SetMc2GoatVisual { .. } => SemanticId::parse(crate::mc2_presentation::MC2_GOAT_VISUAL_SLOT)
                .expect("static Goat visual slot"),
            Self::ImportAuthoredAsset { artifact, .. } => {
                SemanticId::parse(&format!("world.import.{}", artifact.as_str()))
                    .expect("validated artifact target")
            }
            Self::BindAuthoredAsset { slot, .. } => {
                SemanticId::parse(&format!("world.binding.{}", slot.as_str()))
                    .expect("validated slot target")
            }
            Self::SetBeeProperties { entity, .. } => {
                SemanticId::parse(&format!("{}.bee_properties", entity.as_str()))
                    .expect("validated entity target")
            }
            Self::PutCreatureClass { id, .. } => {
                SemanticId::parse(&format!("world.classes.{}", id.as_str()))
                    .expect("validated class target")
            }
            Self::AssignCreatureClass { entity, .. } => {
                SemanticId::parse(&format!("{}.assigned_class", entity.as_str()))
                    .expect("validated class placement")
            }
            Self::PutAuthoredActivationGroup { group } => {
                SemanticId::parse(&format!("world.activation.{}", group.id.as_str()))
                    .expect("validated group target")
            }
            Self::RemoveAuthoredActivationGroup { id } => {
                SemanticId::parse(&format!("world.activation.{}", id.as_str()))
                    .expect("validated group target")
            }
            Self::SetRuntimeFlow { .. } => SemanticId::parse("world.flow").expect("static flow target"),
            Self::SetPlayerStart { .. } => SemanticId::parse("world.player.start").unwrap(),
            Self::SetWizardClass { kind, .. } => SemanticId::parse(kind.class_target()).unwrap(),
            Self::SetTerrainRegion { region } => SemanticId::parse(&format!(
                "world.terrain.x_{}.y_{}",
                region.origin.x, region.origin.y
            ))
            .unwrap(),
            Self::PutSpellLoadout { slot, .. } => {
                SemanticId::parse(&format!("world.loadout.slot_{slot}")).unwrap()
            }
            Self::SetSpellManaCost { spell, tier, .. } => {
                crate::level_definition::spell_price_target(*spell, *tier)
            }
            Self::SetSpellPower { spell, tier, .. } => {
                crate::level_definition::spell_power_target(*spell, *tier)
            }
            Self::MoveEntity { entity, .. } => {
                SemanticId::parse(&format!("{}.position", entity.as_str()))
                    .expect("validated entity ID plus position is a semantic target")
            }
            Self::SetEntityMaxLife { entity, .. } => {
                SemanticId::parse(&format!("{}.max_life", entity.as_str()))
                    .expect("validated entity ID plus max_life is a semantic target")
            }
            Self::SetExperienceScrollAward { entity, .. } => {
                SemanticId::parse(&format!("{}.experience_award", entity.as_str()))
                    .expect("validated entity ID plus experience_award is a semantic target")
            }
            Self::SetHouseLifeManaScalar { entity, .. } => {
                SemanticId::parse(&format!("{}.life_mana_scalar", entity.as_str()))
                    .expect("validated entity ID plus life_mana_scalar is a semantic target")
            }
            Self::SetHouseConstructionVisits { entity, .. } => {
                SemanticId::parse(&format!("{}.construction_visits", entity.as_str()))
                    .expect("validated entity ID plus construction_visits is a semantic target")
            }
            Self::SetSwitchOverlapExtent { entity, .. } => {
                SemanticId::parse(&format!("{}.overlap_extent_tiles", entity.as_str()))
                    .expect("validated entity ID plus overlap_extent_tiles is a semantic target")
            }
            Self::PutObjective { objective, .. } => {
                SemanticId::parse(&format!("{}.condition", objective.as_str()))
                    .expect("validated objective ID plus condition is a semantic target")
            }
            Self::SetMechanicCountdown { entity, .. } => {
                SemanticId::parse(&format!("{}.arming_ticks", entity.as_str()))
                    .expect("validated entity ID plus arming_ticks is a semantic target")
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn resolve(&self, definition: &GameDefinition) -> crate::Result<ResolvedOperation> {
        self.resolve_in_transaction(definition, &BTreeSet::new())
    }

    pub(crate) fn resolve_in_transaction(
        &self,
        definition: &GameDefinition,
        introduced_creature_kinds: &BTreeSet<CreatureKind>,
    ) -> crate::Result<ResolvedOperation> {
        if let Self::BindAsset {
            slot,
            artifact,
            expected_artifact,
        } = self
            && definition.authored_world_edits().is_some()
        {
            let binding = definition.authored_asset_binding(slot).ok_or_else(|| {
                DefinitionError::new(
                    DefinitionErrorCode::UnknownSemanticId,
                    slot.as_str(),
                    "definition has no such presentation slot",
                )
            })?;
            if let Some(expected) = expected_artifact
                && binding.effective_artifact_id.as_ref() != Some(&expected.0)
            {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::InvalidRequest,
                    slot.as_str(),
                    "expected artifact differs from the active binding",
                ));
            }
            let id = crate::asset_slot::authored_slot_id(slot);
            return Ok(ResolvedOperation::Authored {
                id: slot.clone(),
                operation: Self::BindAuthoredAsset {
                    slot: id,
                    artifact: artifact.0.clone(),
                },
            });
        }
        if let Self::SetMc2GoatVisual { asset, expected_content_address } = self {
            if !definition.supports_mc2_goat_visual() {
                return Err(DefinitionError::new(DefinitionErrorCode::DependencyFailed,
                    self.target_id().as_str(), "campaign has no compatible Goat visual consumer"));
            }
            let current = definition.mc2_goat_visual()?;
            if let Some(expected) = expected_content_address
                && current.as_ref().map(|bound| &bound.content_address) != Some(expected) {
                return Err(DefinitionError::new(DefinitionErrorCode::InvalidRequest,
                    self.target_id().as_str(), "expected Goat visual identity differs"));
            }
            definition.with_mc2_goat_visual(asset.clone(), definition.revision())?;
            return Ok(ResolvedOperation::Authored { id: self.target_id(), operation: self.clone() });
        }
        if definition.supports_mc2_asset_import()
            && let Self::BindAuthoredAsset { slot, artifact } = self
        {
            let binding = definition.mc2_asset_import_binding(slot).ok_or_else(|| {
                DefinitionError::new(
                    DefinitionErrorCode::UnknownSemanticId,
                    slot.as_str(),
                    "campaign has no such imported presentation slot",
                )
            })?;
            let operation = Self::BindAuthoredAsset {
                slot: binding.id,
                artifact: artifact.clone(),
            };
            return Ok(ResolvedOperation::Authored {
                id: operation.target_id(),
                operation,
            });
        }
        if let Self::SetWizardClass { kind, properties } = self {
            let id = self.target_id();
            if !definition.supports_wizard_class(*kind) {
                return Err(DefinitionError::new(DefinitionErrorCode::DependencyFailed, id.as_str(),
                    "wizard class has no compatible participant runtime in this package"));
            }
            properties.verify().map_err(|message| DefinitionError::new(
                DefinitionErrorCode::InvalidRequest, id.as_str(), message,
            ))?;
            return Ok(ResolvedOperation::Authored { id, operation: self.clone() });
        }
        if let Self::SetSpellPower { spell, tier, power } = self {
            let id = self.target_id();
            crate::level_definition::SpellPowers::validate(*spell, *tier, *power)
                .map_err(|message| DefinitionError::new(
                    DefinitionErrorCode::InvalidRequest, id.as_str(), message,
                ))?;
            if !definition.supports_spell_power(*spell, *tier) {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed, id.as_str(),
                    "spell tier power has no compatible runtime consumer in this package",
                ));
            }
            return Ok(ResolvedOperation::Authored { id, operation: self.clone() });
        }
        if let Self::SetSpellManaCost { tier, mana_cost, .. } = self {
            let id = self.target_id();
            if !definition.supports_hosted_spell_pickups() {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed, id.as_str(),
                    "spell prices require an original campaign spell runtime",
                ));
            }
            if *tier > 2 || *mana_cost < 0 {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::InvalidRequest, id.as_str(),
                    "spell tier must be 0..=2 and mana cost must be nonnegative",
                ));
            }
            return Ok(ResolvedOperation::Authored { id, operation: self.clone() });
        }
        if matches!(
            self,
            Self::CreateEntity { .. }
                | Self::RemoveEntity { .. }
                | Self::ImportAuthoredAsset { .. }
                | Self::BindAuthoredAsset { .. }
                | Self::SetBeeProperties { .. }
                | Self::SetGoatProperties { .. }
                | Self::PutCreatureClass { .. }
                | Self::AssignCreatureClass { .. }
                | Self::PutAuthoredActivationGroup { .. }
                | Self::RemoveAuthoredActivationGroup { .. }
                | Self::SetRuntimeFlow { .. }
                | Self::SetPlayerStart { .. }
                | Self::SetTerrainRegion { .. }
                | Self::PutSpellLoadout { .. }
        ) {
            if definition.authored_world_edits().is_none()
                && !definition.supports_owner_class_op(self)
                && !definition.supports_hosted_placement_op(self)
                && !(matches!(self, Self::ImportAuthoredAsset { .. }
                    | Self::SetPlayerStart { .. } | Self::SetTerrainRegion { .. })
                    && definition.supports_mc2_asset_import())
            {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    self.target_id().as_str(),
                    "operation requires an authored-world definition",
                ));
            }
            return Ok(ResolvedOperation::Authored {
                id: self.target_id(),
                operation: self.clone(),
            });
        }
        let fireball_cost_is_bound = definition
            .required_capabilities()
            .iter()
            .any(|requirement| {
                requirement.id.as_str() == FIREBALL_MANA_COST_CAPABILITY_ID
                    && requirement.exact_version == 1
            });
        let is_fireball_cost_operation = matches!(
            self,
            Self::SetInteger {
                parameter: IntegerParameter::FireballManaCost,
                ..
            }
        );
        if is_fireball_cost_operation && !fireball_cost_is_bound {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                self.target_id().as_str(),
                "definition has no package-qualified Fireball mana-cost runtime consumer",
            ));
        }
        let is_speed_operation = matches!(
            self,
            Self::SetInteger {
                parameter: IntegerParameter::SpeedTier0Multiplier
                    | IntegerParameter::SpeedTier1Multiplier
                    | IntegerParameter::SpeedTier2Multiplier,
                ..
            }
        );
        if is_speed_operation
            && !definition
                .required_capabilities()
                .iter()
                .any(|requirement| {
                    requirement.id.as_str() == SPEED_MULTIPLIERS_CAPABILITY_ID
                        && requirement.exact_version == 1
                })
        {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                self.target_id().as_str(),
                "definition has no package-qualified Speed multiplier runtime consumer",
            ));
        }
        let policy_descriptor = matches!(self, Self::SelectOption { .. }).then(|| {
            crate::default_catalog().and_then(|catalog| {
                definition
                    .semantic_descriptor(
                        &catalog,
                        &OptionParameter::EnemyDefaultPolicy.semantic_id(),
                    )
                    .ok_or_else(|| {
                        DefinitionError::new(
                            DefinitionErrorCode::UnknownSemanticId,
                            self.target_id().as_str(),
                            "definition has no enemy-policy descriptor",
                        )
                    })
            })
        });
        if matches!(policy_descriptor.transpose()?, Some(descriptor) if descriptor.access != Access::Writable)
        {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                self.target_id().as_str(),
                "definition has no package-qualified Goat policy runtime consumer",
            ));
        }
        let asset_descriptor = if let Self::BindAsset { slot, .. } = self {
            Some(crate::default_catalog().and_then(|catalog| {
                definition
                    .semantic_descriptor(&catalog, slot)
                    .filter(|descriptor| descriptor.kind == crate::DescriptorKind::AssetSlot)
                    .ok_or_else(|| {
                        DefinitionError::new(
                            DefinitionErrorCode::UnknownSemanticId,
                            self.target_id().as_str(),
                            "definition has no typed asset descriptor",
                        )
                    })
            }))
        } else {
            None
        };
        if matches!(asset_descriptor.transpose()?, Some(descriptor) if descriptor.access != Access::Writable)
        {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                self.target_id().as_str(),
                "definition has no package-qualified compatible typed-asset choice",
            ));
        }
        let playable_operation_is_supported = matches!(
            self,
            Self::SetInteger {
                parameter: IntegerParameter::PlayerMaxForwardSpeed
                    | IntegerParameter::PlayerForwardAcceleration,
                ..
            } | Self::MoveEntity { .. }
                | Self::SetEntityMaxLife { .. }
                | Self::SetExperienceScrollAward { .. }
                | Self::SetHouseLifeManaScalar { .. }
                | Self::SetHouseConstructionVisits { .. }
                | Self::SetSwitchOverlapExtent { .. }
                | Self::PutObjective { .. }
                | Self::SetMechanicCountdown { .. }
        ) || is_fireball_cost_operation
            || is_speed_operation
            || matches!(self, Self::BindAsset { .. } | Self::SelectOption { .. });
        if definition.level_definition().is_some() && !playable_operation_is_supported {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                self.target_id().as_str(),
                "playable campaign definitions have no runtime consumer for this operation yet",
            ));
        }
        if let Self::MoveEntity {
            entity,
            position,
            expected_position,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_entity_position_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "move names no entity in the active level definition",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "entity position has no runtime consumer in this package",
                ));
            }
            descriptor.validate_value(&SemanticValue::Position(*position), id.as_str())?;
            if let Some(expected_position) = expected_position {
                descriptor.validate_value(
                    &SemanticValue::Position(*expected_position),
                    "expected_position",
                )?;
            }
            return Ok(ResolvedOperation::EntityMove {
                id,
                entity: entity.clone(),
                position: *position,
                expected_position: *expected_position,
            });
        }
        if let Self::SetEntityMaxLife {
            entity,
            max_life,
            expected_max_life,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_creature_max_life_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "maximum-life update names no package-bound creature health target",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "creature maximum life has no runtime consumer in this package",
                ));
            }
            descriptor
                .validate_value(&SemanticValue::Integer(i64::from(*max_life)), id.as_str())?;
            if let Some(expected_max_life) = expected_max_life {
                descriptor.validate_value(
                    &SemanticValue::Integer(i64::from(*expected_max_life)),
                    "expected_max_life",
                )?;
            }
            return Ok(ResolvedOperation::EntityMaxLifeSet {
                id,
                entity: entity.clone(),
                max_life: *max_life,
                expected_max_life: *expected_max_life,
            });
        }
        if let Self::SetExperienceScrollAward {
            entity,
            experience_award,
            expected_experience_award,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_experience_scroll_award_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "reward update names no package-bound Experience Scroll",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "Experience Scroll reward has no runtime consumer in this package",
                ));
            }
            descriptor.validate_value(
                &SemanticValue::Integer(i64::from(*experience_award)),
                id.as_str(),
            )?;
            if let Some(expected) = expected_experience_award {
                descriptor.validate_value(
                    &SemanticValue::Integer(i64::from(*expected)),
                    "expected_experience_award",
                )?;
            }
            return Ok(ResolvedOperation::ExperienceScrollAwardSet {
                id,
                entity: entity.clone(),
                experience_award: *experience_award,
                expected_experience_award: *expected_experience_award,
            });
        }
        if let Self::SetHouseLifeManaScalar {
            entity,
            life_mana_scalar,
            expected_life_mana_scalar,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_house_life_mana_scalar_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "scalar update names no package-bound grouped House",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "grouped House scalar has no runtime consumer in this package",
                ));
            }
            descriptor.validate_value(
                &SemanticValue::Integer(i64::from(*life_mana_scalar)),
                id.as_str(),
            )?;
            if let Some(expected) = expected_life_mana_scalar {
                descriptor.validate_value(
                    &SemanticValue::Integer(i64::from(*expected)),
                    "expected_life_mana_scalar",
                )?;
            }
            return Ok(ResolvedOperation::HouseLifeManaScalarSet {
                id,
                entity: entity.clone(),
                life_mana_scalar: *life_mana_scalar,
                expected_life_mana_scalar: *expected_life_mana_scalar,
            });
        }
        if let Self::SetHouseConstructionVisits {
            entity,
            construction_visits,
            expected_construction_visits,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_house_construction_visits_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "construction countdown update names no package-bound grouped House",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "grouped House construction countdown has no runtime consumer in this package",
                ));
            }
            descriptor.validate_value(
                &SemanticValue::Integer(i64::from(*construction_visits)),
                id.as_str(),
            )?;
            if let Some(expected) = expected_construction_visits {
                descriptor.validate_value(
                    &SemanticValue::Integer(i64::from(*expected)),
                    "expected_construction_visits",
                )?;
            }
            return Ok(ResolvedOperation::HouseConstructionVisitsSet {
                id,
                entity: entity.clone(),
                construction_visits: *construction_visits,
                expected_construction_visits: *expected_construction_visits,
            });
        }
        if let Self::SetSwitchOverlapExtent {
            entity,
            overlap_extent_tiles,
            expected_overlap_extent_tiles,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_switch_overlap_extent_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "overlap update names no package-bound supported switch trigger",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "switch overlap extent has no runtime consumer in this package",
                ));
            }
            descriptor.validate_value(
                &SemanticValue::Integer(i64::from(*overlap_extent_tiles)),
                id.as_str(),
            )?;
            if let Some(expected) = expected_overlap_extent_tiles {
                descriptor.validate_value(
                    &SemanticValue::Integer(i64::from(*expected)),
                    "expected_overlap_extent_tiles",
                )?;
            }
            return Ok(ResolvedOperation::SwitchOverlapExtentSet {
                id,
                entity: entity.clone(),
                overlap_extent_tiles: *overlap_extent_tiles,
                expected_overlap_extent_tiles: *expected_overlap_extent_tiles,
            });
        }
        if let Self::PutObjective {
            objective,
            condition,
            expected_condition,
        } = self
        {
            let id = self.target_id();
            let mut descriptor = definition
                .level_objective_condition_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        objective.as_str(),
                        "put names no objective in the active level definition",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    objective.as_str(),
                    "objective condition has no authoring consumer in this package",
                ));
            }
            if matches!(condition, ObjectiveCondition::NoLivingCreatures(_)) {
                descriptor.enum_values.extend(
                    introduced_creature_kinds.iter().map(|kind| kind.as_str().to_owned()),
                );
            }
            descriptor.validate_value(
                &SemanticValue::ObjectiveCondition(condition.clone()),
                id.as_str(),
            )?;
            if let Some(expected_condition) = expected_condition {
                descriptor.validate_value(
                    &SemanticValue::ObjectiveCondition(expected_condition.clone()),
                    "expected_condition",
                )?;
            }
            return Ok(ResolvedOperation::ObjectivePut {
                id,
                objective: objective.clone(),
                condition: condition.clone(),
                expected_condition: expected_condition.clone(),
            });
        }
        if let Self::SetMechanicCountdown {
            entity,
            arming_ticks,
            expected_arming_ticks,
        } = self
        {
            let id = self.target_id();
            let descriptor = definition
                .level_countdown_arming_ticks_descriptor(&id)
                .ok_or_else(|| {
                    DefinitionError::new(
                        DefinitionErrorCode::UnknownSemanticId,
                        entity.as_str(),
                        "countdown update names no absence mechanic in the active level definition",
                    )
                })?;
            if descriptor.access != Access::Writable {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::DependencyFailed,
                    entity.as_str(),
                    "absence-countdown delay has no runtime consumer in this package",
                ));
            }
            descriptor.validate_value(
                &SemanticValue::Integer(i64::from(*arming_ticks)),
                id.as_str(),
            )?;
            if let Some(expected_arming_ticks) = expected_arming_ticks {
                descriptor.validate_value(
                    &SemanticValue::Integer(i64::from(*expected_arming_ticks)),
                    "expected_arming_ticks",
                )?;
            }
            return Ok(ResolvedOperation::MechanicCountdownSet {
                id,
                entity: entity.clone(),
                arming_ticks: *arming_ticks,
                expected_arming_ticks: *expected_arming_ticks,
            });
        }
        let (id, value, expected_value) = match self {
            Self::SetInteger {
                parameter,
                value,
                expected_value,
            } => (
                parameter.semantic_id(),
                SemanticValue::Integer(*value),
                expected_value.map(SemanticValue::Integer),
            ),
            Self::SelectOption {
                parameter,
                option,
                expected_option,
            } => (
                parameter.semantic_id(),
                SemanticValue::Enum(option.clone()),
                expected_option.clone().map(SemanticValue::Enum),
            ),
            Self::BindAsset {
                slot,
                artifact,
                expected_artifact,
            } => (
                slot.clone(),
                SemanticValue::Reference(content_address(definition, artifact)?),
                expected_artifact
                    .as_ref()
                    .map(|artifact| content_address(definition, artifact))
                    .transpose()?
                    .map(SemanticValue::Reference),
            ),
            Self::CreateEntity { .. }
            | Self::RemoveEntity { .. }
            | Self::SetMc2GoatVisual { .. }
            | Self::ImportAuthoredAsset { .. }
            | Self::BindAuthoredAsset { .. }
            | Self::SetBeeProperties { .. }
            | Self::SetGoatProperties { .. }
            | Self::PutCreatureClass { .. }
            | Self::AssignCreatureClass { .. }
            | Self::PutAuthoredActivationGroup { .. }
            | Self::RemoveAuthoredActivationGroup { .. }
            | Self::SetRuntimeFlow { .. }
            | Self::SetPlayerStart { .. }
            | Self::SetWizardClass { .. }
            | Self::SetTerrainRegion { .. }
            | Self::PutSpellLoadout { .. }
            | Self::SetSpellManaCost { .. }
            | Self::SetSpellPower { .. } => unreachable!("authored operations return above"),
            Self::MoveEntity { .. } => unreachable!("entity moves return above"),
            Self::SetEntityMaxLife { .. } => {
                unreachable!("entity maximum-life updates return above")
            }
            Self::SetExperienceScrollAward { .. } => {
                unreachable!("Experience Scroll reward updates return above")
            }
            Self::SetHouseLifeManaScalar { .. } => {
                unreachable!("grouped House scalar updates return above")
            }
            Self::SetHouseConstructionVisits { .. } => {
                unreachable!("grouped House construction countdown updates return above")
            }
            Self::SetSwitchOverlapExtent { .. } => {
                unreachable!("switch overlap updates return above")
            }
            Self::PutObjective { .. } => unreachable!("objective puts return above"),
            Self::SetMechanicCountdown { .. } => {
                unreachable!("mechanic countdown updates return above")
            }
        };
        Ok(ResolvedOperation::CatalogReplacement {
            id,
            value,
            expected_value,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ResolvedOperation {
    Authored {
        id: SemanticId,
        operation: DefinitionOperation,
    },
    CatalogReplacement {
        id: SemanticId,
        value: SemanticValue,
        expected_value: Option<SemanticValue>,
    },
    EntityMove {
        id: SemanticId,
        entity: LevelEntityId,
        position: TilePosition,
        expected_position: Option<TilePosition>,
    },
    EntityMaxLifeSet {
        id: SemanticId,
        entity: LevelEntityId,
        max_life: u32,
        expected_max_life: Option<u32>,
    },
    ExperienceScrollAwardSet {
        id: SemanticId,
        entity: LevelEntityId,
        experience_award: u32,
        expected_experience_award: Option<u32>,
    },
    HouseLifeManaScalarSet {
        id: SemanticId,
        entity: LevelEntityId,
        life_mana_scalar: u16,
        expected_life_mana_scalar: Option<u16>,
    },
    HouseConstructionVisitsSet {
        id: SemanticId,
        entity: LevelEntityId,
        construction_visits: u16,
        expected_construction_visits: Option<u16>,
    },
    SwitchOverlapExtentSet {
        id: SemanticId,
        entity: LevelEntityId,
        overlap_extent_tiles: u16,
        expected_overlap_extent_tiles: Option<u16>,
    },
    ObjectivePut {
        id: SemanticId,
        objective: LevelObjectiveId,
        condition: ObjectiveCondition,
        expected_condition: Option<ObjectiveCondition>,
    },
    MechanicCountdownSet {
        id: SemanticId,
        entity: LevelEntityId,
        arming_ticks: u32,
        expected_arming_ticks: Option<u32>,
    },
}

fn content_address(definition: &GameDefinition, artifact: &ArtifactId) -> crate::Result<String> {
    definition
        .artifacts()
        .iter()
        .find(|candidate| candidate.id == artifact.as_str())
        .map(|candidate| format!("sha256:{}", candidate.sha256))
        .ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                artifact.as_str(),
                "asset binding names no retained package artifact",
            )
        })
}

fn is_source_selector_segment(segment: &str) -> bool {
    is_private_source_identity_segment(segment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::{
        build_level_definition, creature_entity_definition, entity_definition, stable_entity_id,
        with_level_definition,
    };
    use crate::level_definition::{
        CreatureKind, LevelEntityKind, LevelEntityParameterAccess, LevelEntityPositionAccess,
        SceneryKind, TilePosition,
    };
    use crate::{GamePackage, default_catalog, engine_capabilities};
    use std::path::PathBuf;

    #[test]
    fn speed_multiplier_publication_requires_a_real_runtime_consumer() {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/custom-synthetic-v1");
        let catalog = default_catalog().unwrap();
        let definition = GameDefinition::from_package(
            GamePackage::load(root).unwrap(),
            &engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap();
        for parameter in [
            IntegerParameter::SpeedTier0Multiplier,
            IntegerParameter::SpeedTier1Multiplier,
            IntegerParameter::SpeedTier2Multiplier,
        ] {
            let descriptor = definition
                .semantic_descriptor(&catalog, &parameter.semantic_id())
                .unwrap();
            assert_eq!(descriptor.access, Access::ReadOnly);
            let operation = DefinitionOperation::SetInteger {
                parameter,
                value: 5,
                expected_value: None,
            };
            let error = operation.resolve(&definition).unwrap_err();
            assert_eq!(error.code, DefinitionErrorCode::DependencyFailed);
        }
    }

    #[test]
    fn operation_json_is_closed_against_raw_selectors_and_unimplemented_structure() {
        for value in [
            serde_json::json!({
                "operation": "set_integer",
                "parameter": "class5.archer",
                "value": 16
            }),
            serde_json::json!({
                "operation": "set_integer",
                "parameter": "flight.player.max_forward_speed",
                "value": 16,
                "source_slot": 111
            }),
            serde_json::json!({
                "operation": "move_entity",
                "entity": "creature.goat.1",
                "x": 10,
                "y": 20
            }),
            serde_json::json!({
                "operation": "bind_asset",
                "slot": "presentation.spell.fireball.projectile_asset",
                "artifact": "class5.archer"
            }),
            serde_json::json!({
                "operation": "bind_asset",
                "slot": "presentation.spell.fireball.projectile_asset",
                "artifact": "action17.firefly"
            }),
            serde_json::json!({
                "operation": "bind_asset",
                "slot": "presentation.spell.fireball.projectile_asset",
                "artifact": "asset.source48"
            }),
            serde_json::json!({
                "operation": "bind_asset",
                "slot": "presentation.spell.fireball.projectile_asset",
                "artifact": "asset.raw48"
            }),
            serde_json::json!({
                "operation": "bind_asset",
                "slot": "presentation.spell.fireball.projectile_asset",
                "artifact": "asset.level_1"
            }),
            serde_json::json!({
                "operation": "put_objective",
                "objective": "objective.source48",
                "condition": {"reach_location": {"x": 10, "y": 20}}
            }),
            serde_json::json!({
                "operation": "put_objective",
                "objective": "objective.reach.sight_beacon",
                "condition": {"reach_location": {"x": 10, "y": 20}},
                "source_slot": 48
            }),
        ] {
            assert!(serde_json::from_value::<DefinitionOperation>(value).is_err());
        }
    }

    #[test]
    fn forward_acceleration_operation_json_is_typed_and_closed() {
        let operation = serde_json::from_value::<DefinitionOperation>(serde_json::json!({
            "operation": "set_integer",
            "parameter": "flight.player.forward_acceleration",
            "value": 8,
            "expected_value": 16
        }))
        .unwrap();
        assert_eq!(
            operation,
            DefinitionOperation::SetInteger {
                parameter: IntegerParameter::PlayerForwardAcceleration,
                value: 8,
                expected_value: Some(16),
            }
        );
        assert!(
            serde_json::from_value::<DefinitionOperation>(serde_json::json!({
                "operation": "set_integer",
                "parameter": "flight.player.forward_acceleration",
                "value": 8,
                "source_step": 16
            }))
            .is_err()
        );
    }

    #[test]
    fn goat_policy_requires_a_package_present_goat_not_only_the_compiled_capability() {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/custom-synthetic-v1");
        let catalog = default_catalog().unwrap();
        let definition = GameDefinition::from_package(
            GamePackage::load(root).unwrap(),
            &engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap();
        let definition = with_level_definition(
            definition,
            build_level_definition(
                vec![entity_definition(
                    stable_entity_id("scenery.policy_witness_tree").unwrap(),
                    LevelEntityKind::Scenery(SceneryKind::Tree),
                    TilePosition { x: 1, y: 1 },
                    None,
                )],
                Vec::new(),
                Vec::new(),
            )
            .unwrap(),
        );
        let id = OptionParameter::EnemyDefaultPolicy.semantic_id();
        assert_eq!(
            definition
                .semantic_descriptor(&catalog, &id)
                .unwrap()
                .access,
            Access::ReadOnly
        );
        let operation = DefinitionOperation::SelectOption {
            parameter: OptionParameter::EnemyDefaultPolicy,
            option: "vigilant_goat_v1".to_owned(),
            expected_option: Some("classic_goat_v1".to_owned()),
        };
        let error = operation.resolve(&definition).unwrap_err();
        assert_eq!(error.code, DefinitionErrorCode::DependencyFailed);
    }

    #[test]
    fn goat_max_life_requires_the_exact_package_capability_not_only_a_writable_shape() {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/custom-synthetic-v1");
        let catalog = default_catalog().unwrap();
        let definition = GameDefinition::from_package(
            GamePackage::load(root).unwrap(),
            &engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap();
        let goat = stable_entity_id("creature.goat.synthetic").unwrap();
        let definition = with_level_definition(
            definition,
            build_level_definition(
                vec![creature_entity_definition(
                    goat.clone(),
                    CreatureKind::Goat,
                    TilePosition { x: 1, y: 1 },
                    None,
                    LevelEntityPositionAccess::SessionReset,
                    600,
                    LevelEntityParameterAccess::SessionReset,
                )],
                Vec::new(),
                Vec::new(),
            )
            .unwrap(),
        );
        let target = SemanticId::parse("creature.goat.synthetic.max_life").unwrap();
        assert_eq!(
            definition
                .level_creature_max_life_descriptor(&target)
                .unwrap()
                .access,
            Access::ReadOnly
        );
        let operation = DefinitionOperation::SetEntityMaxLife {
            entity: goat,
            max_life: 1_200,
            expected_max_life: Some(600),
        };
        let error = operation.resolve(&definition).unwrap_err();
        assert_eq!(error.code, DefinitionErrorCode::DependencyFailed);
    }
}
