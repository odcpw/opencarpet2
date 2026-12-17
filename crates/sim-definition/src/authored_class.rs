//! An authored class selects one compiled creature family and its bounded
//! settings. Placements retain their own identities, health and lifetimes.
use crate::{
    AssetSlot, DefinitionError, DefinitionErrorCode, Result, SemanticId,
    authored_world::{
        AuthoredAssetKind, AuthoredBeeProperties, AuthoredGoatProperties, AuthoredWorldEdits,
        AuthoredWorldManifest,
    },
    level_definition::{CreatureKind, LevelDefinition, LevelEntityId, LevelEntityKind},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The common constructor input supported by creature roots with standard health.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthoredCreatureProperties {
    pub max_life: Option<u32>,
}

/// Shared authorable movement and contact policy for ground creatures.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthoredGroundCreatureProperties {
    pub max_life: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_speed: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_speed: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum_speed: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attack_damage: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub melee_range: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_period: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_range: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_half_angle: Option<i16>,
}

macro_rules! ground_creature_policy {
    ($method:ident, $family:path, $retail:ident; $($field:ident => $rule:ident),+ $(,)?) => {
        pub fn $method(&self) -> $family {
            let mut rules = crate::level_definition::$retail;
            $(if let Some(value) = self.$field { rules.$rule = value; })+
            rules
        }
    };
    ($method:ident, $family:path, $retail:ident) => {
        ground_creature_policy!($method, $family, $retail;
            minimum_speed => minimum_speed,
            maximum_speed => maximum_speed,
            attack_damage => attack_damage,
            melee_range => melee_range,
            scan_period => scan_period,
            target_range => target_range,
            target_half_angle => target_half_angle,
        );
    };
}

impl AuthoredGroundCreatureProperties {
    ground_creature_policy!(spider_rules, crate::level_definition::SpiderClassProperties, SPIDER_CLASS_PROPERTIES);
    ground_creature_policy!(cave_rules, crate::level_definition::Creature24ClassProperties, CREATURE24_CLASS_PROPERTIES);
    ground_creature_policy!(amphibian_rules, crate::level_definition::Creature28ClassProperties, CREATURE28_CLASS_PROPERTIES;
        initial_speed => initial_speed,
        minimum_speed => minimum_speed,
        maximum_speed => maximum_speed,
        attack_damage => attack_damage,
        melee_range => melee_radius,
        scan_period => scan_period,
        target_range => target_radius,
        target_half_angle => target_half_angle,
    );

    fn validate(&self) -> Result<()> {
        let maximum_distance = u32::from(u16::MAX);
        // Both families double a class speed in one of their actions.
        let doubled_speed = 0..=i16::MAX / 2;
        let bounds = [
            ("initial_speed", self.initial_speed.is_none_or(|value| value >= 0)),
            ("minimum_speed", self.minimum_speed.is_none_or(|value| doubled_speed.contains(&value))),
            ("maximum_speed", self.maximum_speed.is_none_or(|value| doubled_speed.contains(&value))),
            ("scan_period", self.scan_period != Some(0)),
            ("target_range", self.target_range.is_none_or(|value| value <= maximum_distance)),
            ("melee_range", self.melee_range.is_none_or(|value| value <= maximum_distance)),
            ("target_half_angle", self.target_half_angle.is_none_or(|value| (0..=1024).contains(&value))),
        ];
        if let Some((field, _)) = bounds.into_iter().find(|(_, valid)| !valid) {
            return Err(DefinitionError::new(
                DefinitionErrorCode::InvalidSchema,
                format!("creature.{field}"),
                "value exceeds the ground creature simulation range",
            ));
        }
        Ok(())
    }
}

macro_rules! creature_classes {
    ($($(#[serde(rename = $name:literal)])? $family:ident($properties:ty)),+ $(,)?) => {
        #[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
        #[serde(tag = "family", rename_all = "snake_case", deny_unknown_fields)]
        pub enum AuthoredCreatureClass {
            $(
                $(#[serde(rename = $name)])?
                $family {
                    #[serde(default)]
                    properties: $properties,
                    #[serde(default)]
                    sprite: Option<SemanticId>,
                },
            )+
        }

        impl AuthoredCreatureClass {
            pub const FAMILIES: &'static [CreatureKind] = &[$(CreatureKind::$family),+];

            pub fn family(&self) -> CreatureKind {
                match self {
                    $(Self::$family { .. } => CreatureKind::$family),+
                }
            }

            pub(crate) fn starting_life(&self) -> Option<u32> {
                match self {
                    $(Self::$family { properties, .. } =>
                        properties.max_life.and_then(|value| u32::try_from(value).ok())),+
                }
            }

            pub fn sprite(&self) -> Option<&SemanticId> {
                match self {
                    $(Self::$family { sprite, .. })|+ => sprite.as_ref(),
                }
            }
        }
    };
}

creature_classes! {
    Goat(AuthoredGoatProperties),
    Bee(AuthoredBeeProperties),
    Archer(AuthoredCreatureProperties),
    Skeleton(AuthoredCreatureProperties),
    Firefly(AuthoredCreatureProperties),
    Dragon(AuthoredCreatureProperties),
    Worm(AuthoredCreatureProperties),
    CastleDefender(AuthoredCreatureProperties),
    Builder(AuthoredCreatureProperties),
    Villager(AuthoredCreatureProperties),
    Trader(AuthoredCreatureProperties),
    Wyvern(AuthoredCreatureProperties),
    #[serde(rename = "creature_17")]
    Creature17(AuthoredCreatureProperties),
    #[serde(rename = "creature_18")]
    Creature18(AuthoredCreatureProperties),
    #[serde(rename = "creature_21")]
    Creature21(AuthoredCreatureProperties),
    #[serde(rename = "creature_22")]
    Creature22(AuthoredCreatureProperties),
    #[serde(rename = "creature_23")]
    Creature23(AuthoredCreatureProperties),
    #[serde(rename = "creature_24")]
    Creature24(AuthoredGroundCreatureProperties),
    #[serde(rename = "creature_26")]
    Creature26(AuthoredCreatureProperties),
    #[serde(rename = "creature_27")]
    Creature27(AuthoredCreatureProperties),
    #[serde(rename = "creature_28")]
    Creature28(AuthoredGroundCreatureProperties),
    Cymmerian(AuthoredCreatureProperties),
    Spider(AuthoredGroundCreatureProperties),
    FinalBoss(AuthoredCreatureProperties),
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthoredClasses {
    pub variants: BTreeMap<SemanticId, AuthoredCreatureClass>,
    pub placements: BTreeMap<LevelEntityId, SemanticId>,
}

impl AuthoredCreatureClass {
    pub fn ground_properties(&self) -> Option<AuthoredGroundCreatureProperties> {
        match self {
            Self::Creature24 { properties, .. }
            | Self::Creature28 { properties, .. }
            | Self::Spider { properties, .. } => Some(*properties),
            _ => None,
        }
    }

    pub(crate) fn validate_properties(&self) -> Result<()> {
        match self {
            Self::Goat { properties, .. } => {
                crate::authored_world::validate_goat_properties(properties)
            }
            Self::Bee { properties, .. } => properties.resolve().map(|_| ()),
            _ => {
                if let Some(properties) = self.ground_properties() {
                    properties.validate()?;
                }
                let max = crate::level_definition::creature_max_life_upper_bound(self.family());
                if self
                    .starting_life()
                    .is_some_and(|life| life == 0 || max.is_none_or(|max| life > max))
                {
                    return Err(DefinitionError::new(
                        DefinitionErrorCode::InvalidSchema,
                        "creature.max_life",
                        format!("maximum life must be between 1 and {}", max.unwrap_or(0)),
                    ));
                }
                Ok(())
            }
        }
    }
}

impl AuthoredClasses {
    pub fn assigned(&self, entity: &LevelEntityId) -> Option<&AuthoredCreatureClass> {
        self.placements
            .get(entity)
            .and_then(|id| self.variants.get(id))
    }

    pub(crate) fn validate(
        &self,
        level: &LevelDefinition,
        manifest: &AuthoredWorldManifest,
        edits: Option<&AuthoredWorldEdits>,
    ) -> Result<()> {
        let invalid = |id: &str, message| {
            DefinitionError::new(DefinitionErrorCode::InvalidSchema, id, message)
        };
        for (id, class) in &self.variants {
            if !class.family().supports_standalone_placement() {
                return Err(invalid(id.as_str(), "creature family requires the original campaign runtime"));
            }
            class.validate_properties()?;
            if let Some(slot) = class.sprite() {
                if AssetSlot::resolve(slot, manifest)?.kind() != AuthoredAssetKind::IndexedSprite
                    || !manifest
                        .presentation
                        .sprites
                        .iter()
                        .any(|b| b.slot == *slot)
                        && !edits.is_some_and(|e| e.asset_bindings.contains_key(slot))
                {
                    return Err(invalid(
                        id.as_str(),
                        "creature class requires a bound indexed sprite",
                    ));
                }
                if matches!(
                    AssetSlot::compiled(slot),
                    Some(AssetSlot::TerrainTexture(_) | AssetSlot::SkyBackdrop)
                ) {
                    return Err(invalid(
                        id.as_str(),
                        "terrain and sky are not creature sprite roles",
                    ));
                }
            }
        }
        for (entity, id) in &self.placements {
            let class = self
                .variants
                .get(id)
                .ok_or_else(|| invalid(id.as_str(), "unknown creature class"))?;
            if level.entity(entity).map(|row| row.kind())
                != Some(LevelEntityKind::Creature(class.family()))
            {
                return Err(invalid(
                    entity.as_str(),
                    "class requires a placement of its behavior family",
                ));
            }
        }
        Ok(())
    }
}

macro_rules! merge_placement_properties {
    ($properties:ty; $($field:ident),+ $(,)?) => {
        impl $properties {
            pub(crate) fn with_overrides(mut self, placement: &Self) -> Self {
                $(if let Some(value) = placement.$field { self.$field = Some(value); })+
                self
            }
        }
    };
}

merge_placement_properties!(AuthoredGoatProperties; speed, perception_radius, decision_cadence, max_life);
merge_placement_properties!(AuthoredBeeProperties; max_life, initial_mana, minimum_speed,
    maximum_speed, initial_speed, attack_damage, scan_period, target_range, target_half_angle,
    turn_limit, ground_clearance, descent, maximum_slope, collision_half_width,
    collision_half_height, collision_vertical_offset, behavior_flags);

impl crate::GameDefinition {
    /// Class definitions and placement assignments from this immutable revision.
    pub fn authored_classes(&self) -> Result<Option<AuthoredClasses>> {
        let Some(edits) = self.authored_world_edits() else {
            return Ok(self
                .level_definition()
                .and_then(LevelDefinition::owner_creature_classes)
                .cloned());
        };
        if let Some(classes) = &edits.classes {
            return Ok(Some(classes.clone()));
        }
        let path = crate::authored_world::WORLD_MANIFEST_ARTIFACT;
        let bytes = self.artifact_payload(path).ok_or_else(|| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                path,
                "world manifest missing",
            )
        })?;
        #[derive(Deserialize)]
        struct ClassTable {
            #[serde(default)]
            classes: AuthoredClasses,
        }
        serde_json::from_slice::<ClassTable>(bytes)
            .map(|table| Some(table.classes))
            .map_err(|error| {
                DefinitionError::new(DefinitionErrorCode::InvalidSchema, path, error.to_string())
            })
    }
}
