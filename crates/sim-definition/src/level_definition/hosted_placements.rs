//! Structural admissions for user-authored placements hosted by an imported level.

use super::{
    BuildingKind, ItemKind, LevelDefinition, LevelEntityDefinition, LevelEntityId, LevelEntityKind,
    SceneryKind,
};
use crate::{DefinitionOperation, GameDefinition};
#[cfg(feature = "mc2")]
use super::{
    CreatureKind, LevelEntityParameterAccess, LevelEntityPositionAccess, ManaSphereDefinition,
    SpellKind, TilePosition,
};
#[cfg(feature = "mc2")]
use crate::authored_world::EntityClassProperties;
#[cfg(feature = "mc2")]
use std::collections::BTreeSet;

impl GameDefinition {
    pub fn supports_hosted_world_placements(&self) -> bool {
        cfg!(feature = "mc2")
            && self.package_id() == "mc2.campaign"
            && self.authored_world_edits().is_none()
            && self.provenance().kind == crate::PackageProvenanceKind::OwnerDerived
            && self.level_definition().is_some()
            && self
                .artifacts()
                .iter()
                .any(|row| row.id == "campaign.package")
    }

    pub(crate) fn hosted_placement_target_value(
        &self,
        id: &crate::SemanticId,
    ) -> Option<crate::SemanticValue> {
        if !self.supports_hosted_placements() {
            return None;
        }
        let entity = LevelEntityId::parse(id.as_str().strip_suffix(".placement")?).ok()?;
        let level = self.level_definition()?;
        let row = level.entity(&entity);
        if row.is_some() && !level.is_hosted_placement(&entity) {
            return None;
        }
        Some(crate::SemanticValue::Structured(
            serde_json::to_value(row).ok()?,
        ))
    }

    /// The imported campaign provides ordinary class-15 constructors and pickup visits.
    pub fn supports_hosted_spell_pickups(&self) -> bool {
        cfg!(feature = "mc2")
            && self.package_id() == "mc2.campaign"
            && self.authored_world_edits().is_none()
            && self.provenance().kind == crate::PackageProvenanceKind::OwnerDerived
            && self.level_definition().is_some()
            && self.required_capabilities().iter().any(|capability| {
                capability.id.as_str() == "engine.spell.projectile" && capability.exact_version == 1
            })
    }

    pub(crate) fn supports_hosted_placement_kind(&self, kind: LevelEntityKind) -> bool {
        match kind {
            LevelEntityKind::Creature(family) => self.supports_owner_creature_class(family),
            LevelEntityKind::SpellPickup(_) => self.supports_hosted_spell_pickups(),
            _ => kind.supports_mc2_hosted_world() && self.supports_hosted_world_placements(),
        }
    }

    fn supports_hosted_placements(&self) -> bool {
        self.supports_hosted_creatures()
            || self.supports_hosted_spell_pickups()
            || self.supports_hosted_world_placements()
    }

    /// Whether this original package exposes a hosted creature constructor.
    pub fn supports_hosted_creatures(&self) -> bool {
        crate::authored_class::AuthoredCreatureClass::FAMILIES
            .iter()
            .any(|kind| self.supports_hosted_placement_kind(LevelEntityKind::Creature(*kind)))
    }

    pub(crate) fn supports_hosted_placement_op(&self, operation: &DefinitionOperation) -> bool {
        match operation {
            DefinitionOperation::CreateEntity { kind, .. } => {
                self.supports_hosted_placement_kind(*kind)
            }
            DefinitionOperation::RemoveEntity { .. } => self.supports_hosted_placements(),
            DefinitionOperation::AssignCreatureClass { entity, .. } => {
                // A newly created placement is resolved in the batched candidate.
                self.supports_hosted_creatures()
                    && self
                        .level_definition()
                        .is_some_and(|level| level.entity(entity).is_none())
            }
            _ => false,
        }
    }
}

impl LevelEntityKind {
    pub const MC2_HOSTED_WORLD_KINDS: &'static [Self] = &[
        Self::Scenery(SceneryKind::Tree),
        Self::Scenery(SceneryKind::Stone),
        Self::Scenery(SceneryKind::Mushroom),
        Self::Scenery(SceneryKind::Dolmen),
        Self::Scenery(SceneryKind::StaticObject),
        Self::Scenery(SceneryKind::BallisticObject),
        Self::Item(ItemKind::ExperienceScroll),
        Self::Item(ItemKind::PassiveItem),
        Self::Item(ItemKind::RewardJar),
        Self::Item(ItemKind::ManaSphere),
        Self::Building(BuildingKind::House),
    ];

    pub fn supports_mc2_hosted_world(self) -> bool {
        Self::MC2_HOSTED_WORLD_KINDS.contains(&self)
    }
}

impl LevelDefinition {
    pub fn is_hosted_placement(&self, id: &LevelEntityId) -> bool {
        self.hosted_placements.contains(id)
    }

    pub fn hosted_placements(&self) -> impl Iterator<Item = &LevelEntityDefinition> {
        self.entities
            .iter()
            .filter(|row| self.is_hosted_placement(row.id()))
    }

    pub fn hosted_source_template(&self, entity: &LevelEntityId) -> Option<&LevelEntityId> {
        self.hosted_source_templates.get(entity)
    }

    pub fn hosted_placement_slot_cost(&self) -> usize {
        self.hosted_placements()
            .map(|row| match row.kind() {
                LevelEntityKind::Creature(kind) => kind.hosted_slot_cost(),
                _ => 1,
            })
            .sum()
    }

    pub(super) fn inherited_entities(&self) -> impl Iterator<Item = &LevelEntityDefinition> {
        self.entities
            .iter()
            .filter(|row| !self.is_hosted_placement(row.id()))
    }

    #[cfg(feature = "mc2")]
    pub(super) fn create_hosted_placement(
        &mut self,
        id: &LevelEntityId,
        kind: LevelEntityKind,
        position: TilePosition,
        properties: EntityClassProperties,
    ) -> Result<(), String> {
        if self.entity(id).is_some() {
            return Err(format!("entity {} already exists", id.as_str()));
        }
        if position.x >= 256 || position.y >= 256 {
            return Err(format!("hosted placement {} exceeds terrain", id.as_str()));
        }
        let row = match (kind, properties) {
            (LevelEntityKind::Creature(family), EntityClassProperties::Creature { max_life }) => {
                hosted_creature(id.clone(), family, position, max_life)
            }
            (LevelEntityKind::SpellPickup(spell), EntityClassProperties::SpellPickup) => {
                hosted_spell_pickup(id.clone(), spell, position)
            }
            (kind, EntityClassProperties::SourceTemplate { entity }) => {
                let row = self.hosted_world_from_template(id, kind, position, &entity)?;
                self.hosted_source_templates.insert(id.clone(), entity);
                row
            }
            (kind, properties) if kind.supports_mc2_hosted_world() => {
                hosted_world_entity(id.clone(), kind, position, properties)
                    .ok_or_else(|| format!("invalid hosted world properties for {}", id.as_str()))?
            }
            _ => {
                return Err(format!(
                    "unsupported hosted placement or properties for {}",
                    id.as_str()
                ));
            }
        };
        self.entities.push(row);
        self.hosted_placements.insert(id.clone());
        Ok(())
    }

    #[cfg(feature = "mc2")]
    pub(super) fn remove_hosted_placement(&mut self, id: &LevelEntityId) -> Result<(), String> {
        if !self.hosted_placements.remove(id) {
            return Err(format!(
                "{} is not a removable hosted placement",
                id.as_str()
            ));
        }
        self.hosted_source_templates.remove(id);
        self.entities.retain(|row| row.id() != id);
        Ok(())
    }

    #[cfg(feature = "mc2")]
    pub(super) fn verify_hosted_placement_rows(&self, base: &Self) -> Result<(), String> {
        if self.hosted_placements.is_empty()
            && base.hosted_placements.is_empty()
            && self.hosted_source_templates.is_empty()
        {
            return Ok(());
        }
        let mut ids = BTreeSet::new();
        if self.entities.iter().any(|row| !ids.insert(row.id()))
            || self.hosted_placements.iter().any(|id| !ids.contains(id))
            || self
                .hosted_source_templates
                .keys()
                .any(|id| !self.is_hosted_placement(id))
            || base
                .inherited_entities()
                .any(|row| self.is_hosted_placement(row.id()))
        {
            return Err(
                "hosted placement identities must be unique and disjoint from the package".into(),
            );
        }
        for row in self.hosted_placements() {
            if [row.default_position(), row.position()]
                .iter()
                .any(|position| position.x >= 256 || position.y >= 256)
            {
                return Err(format!(
                    "hosted placement {} exceeds terrain",
                    row.id().as_str()
                ));
            }
            let expected = if let Some(template) = self.hosted_source_template(row.id()) {
                self.hosted_world_from_template(
                    row.id(),
                    row.kind(),
                    row.default_position(),
                    template,
                )?
            } else {
                match row.kind() {
                    LevelEntityKind::Creature(family) => {
                        let health = row.creature_health().ok_or_else(|| {
                            format!(
                                "hosted placement {} lacks creature health",
                                row.id().as_str()
                            )
                        })?;
                        hosted_creature(
                            row.id().clone(),
                            family,
                            row.default_position(),
                            health.default_max_life(),
                        )
                    }
                    LevelEntityKind::SpellPickup(spell) => {
                        hosted_spell_pickup(row.id().clone(), spell, row.default_position())
                    }
                    kind if kind.supports_mc2_hosted_world() => {
                        let properties = match kind {
                            LevelEntityKind::Scenery(SceneryKind::Tree | SceneryKind::Stone) => {
                                Some(EntityClassProperties::Scenery)
                            }
                            LevelEntityKind::Scenery(SceneryKind::Dolmen) => {
                                row.dolmen().map(EntityClassProperties::Dolmen)
                            }
                            LevelEntityKind::Scenery(SceneryKind::Mushroom) => {
                                row.mushroom().map(EntityClassProperties::Mushroom)
                            }
                            LevelEntityKind::Scenery(SceneryKind::StaticObject) => row
                                .static_scenery()
                                .map(EntityClassProperties::StaticScenery),
                            LevelEntityKind::Item(ItemKind::PassiveItem) => {
                                row.passive_item().map(EntityClassProperties::PassiveItem)
                            }
                            LevelEntityKind::Item(ItemKind::RewardJar) => {
                                row.reward_jar().map(EntityClassProperties::RewardJar)
                            }
                            LevelEntityKind::Item(ItemKind::ManaSphere) => {
                                row.mana_sphere()
                                    .map(|sphere| EntityClassProperties::ManaSphere {
                                        mana: sphere.mana,
                                        owned_by_player: sphere.owned_by_player,
                                    })
                            }
                            LevelEntityKind::Item(ItemKind::ExperienceScroll) => row
                                .experience_scroll()
                                .map(|scroll| EntityClassProperties::ExperienceScroll {
                                    experience_award: scroll.default_experience_award(),
                                }),
                            _ => None,
                        };
                        properties
                            .and_then(|properties| {
                                hosted_world_entity(
                                    row.id().clone(),
                                    kind,
                                    row.default_position(),
                                    properties,
                                )
                            })
                            .ok_or_else(|| {
                                format!("invalid hosted world placement at {}", row.id().as_str())
                            })?
                    }
                    _ => {
                        return Err(format!(
                            "unsupported hosted placement at {}",
                            row.id().as_str()
                        ));
                    }
                }
            };
            let default = Self::new(vec![expected], vec![], vec![])?;
            let actual = Self::new(vec![row.clone()], vec![], vec![])?;
            actual.verify_session_reset_variant_of(&default)?;
        }
        if base.hosted_placements().count() != base.hosted_placements.len() {
            return Err("base has an unbound hosted placement identity".into());
        }
        Ok(())
    }

    #[cfg(feature = "mc2")]
    fn hosted_world_from_template(
        &self,
        id: &LevelEntityId,
        kind: LevelEntityKind,
        position: TilePosition,
        source: &LevelEntityId,
    ) -> Result<LevelEntityDefinition, String> {
        use crate::adapter::{
            ballistic_scenery_entity_definition, entity_definition_with_position_access,
        };
        let template = self
            .entity(source)
            .filter(|row| row.kind() == kind && !self.is_hosted_placement(source))
            .ok_or_else(|| {
                format!(
                    "hosted placement {} requires a matching retained source template",
                    id.as_str()
                )
            })?;
        let access = LevelEntityPositionAccess::SessionReset;
        match kind {
            LevelEntityKind::Scenery(SceneryKind::BallisticObject) => {
                template.ballistic_scenery().map(|config| {
                    ballistic_scenery_entity_definition(id.clone(), position, None, access, config)
                })
            }
            LevelEntityKind::Building(BuildingKind::House)
                if template.house_construction().is_some() =>
            {
                Some(entity_definition_with_position_access(
                    id.clone(),
                    kind,
                    position,
                    None,
                    access,
                ))
            }
            _ => None,
        }
        .ok_or_else(|| {
            format!(
                "hosted placement {} has no admitted constructor for its source template",
                id.as_str()
            )
        })
    }
}

#[cfg(feature = "mc2")]
fn hosted_world_entity(
    id: LevelEntityId,
    kind: LevelEntityKind,
    position: TilePosition,
    properties: EntityClassProperties,
) -> Option<LevelEntityDefinition> {
    use crate::adapter::*;
    use EntityClassProperties as Properties;
    let access = LevelEntityPositionAccess::SessionReset;
    Some(match (kind, properties) {
        (LevelEntityKind::Scenery(SceneryKind::Tree | SceneryKind::Stone), Properties::Scenery) => {
            entity_definition_with_position_access(id, kind, position, None, access)
        }
        (LevelEntityKind::Scenery(SceneryKind::Mushroom), Properties::Mushroom(config)) => {
            mushroom_entity_definition(id, position, None, access, config)
        }
        (LevelEntityKind::Scenery(SceneryKind::Dolmen), Properties::Dolmen(config)) => {
            dolmen_entity_definition(id, position, None, access, config)
        }
        (
            LevelEntityKind::Scenery(SceneryKind::StaticObject),
            Properties::StaticScenery(config),
        ) => static_scenery_entity_definition(id, position, None, access, config),
        (LevelEntityKind::Item(ItemKind::PassiveItem), Properties::PassiveItem(config)) => {
            passive_item_entity_definition(id, position, None, access, config)
        }
        (LevelEntityKind::Item(ItemKind::RewardJar), Properties::RewardJar(config)) => {
            reward_jar_entity_definition(id, position, None, access, config)
        }
        (
            LevelEntityKind::Item(ItemKind::ManaSphere),
            Properties::ManaSphere {
                mana,
                owned_by_player,
            },
        ) => entity_definition_with_position_access(id, kind, position, None, access)
            .with_mana_sphere(ManaSphereDefinition {
                mana,
                owned_by_player,
            }),
        (
            LevelEntityKind::Item(ItemKind::ExperienceScroll),
            Properties::ExperienceScroll { experience_award },
        ) => experience_scroll_entity_definition(
            id,
            position,
            None,
            access,
            experience_award,
            LevelEntityParameterAccess::SessionReset,
        ),
        _ => return None,
    })
}

#[cfg(feature = "mc2")]
fn hosted_creature(
    id: LevelEntityId,
    family: CreatureKind,
    position: TilePosition,
    max_life: u32,
) -> LevelEntityDefinition {
    crate::adapter::creature_entity_definition(
        id,
        family,
        position,
        None,
        LevelEntityPositionAccess::SessionReset,
        max_life,
        LevelEntityParameterAccess::SessionReset,
    )
}

#[cfg(feature = "mc2")]
fn hosted_spell_pickup(
    id: LevelEntityId,
    spell: SpellKind,
    position: TilePosition,
) -> LevelEntityDefinition {
    crate::adapter::entity_definition_with_position_access(
        id,
        LevelEntityKind::SpellPickup(spell),
        position,
        None,
        LevelEntityPositionAccess::SessionReset,
    )
}
