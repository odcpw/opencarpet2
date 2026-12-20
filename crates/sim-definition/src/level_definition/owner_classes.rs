//! Named class defaults on imported placements. The source importer keeps its
//! original rows and identities. Qualified family settings and sprites may vary.
use super::{
    BeeClassProperties, CreatureKind, LevelDefinition, LevelEntityId, LevelEntityKind,
    LevelEntityParameterAccess,
};
use crate::{
    DefinitionOperation, GameDefinition, PackageProvenanceKind, creature_max_life_capability_id,
    authored_class::{AuthoredClasses, AuthoredCreatureClass, AuthoredGroundCreatureProperties},
    authored_world::{AuthoredBeeProperties, AuthoredGoatProperties},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(feature = "mc2")]
use std::collections::BTreeSet;

/// The effective Bee class and the fields the author explicitly set. Captured
/// instances retain their values for fields the class leaves unspecified.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BeeClassBinding {
    pub properties: BeeClassProperties,
    pub overrides: AuthoredBeeProperties,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct OwnerClassTable {
    classes: AuthoredClasses,
    placement_life: BTreeMap<LevelEntityId, u32>,
}

impl GameDefinition {
    pub(crate) fn supports_owner_class_op(&self, operation: &DefinitionOperation) -> bool {
        let family = match operation {
            DefinitionOperation::SetGoatProperties { .. } => CreatureKind::Goat,
            DefinitionOperation::PutCreatureClass { class, .. } => class.family(),
            DefinitionOperation::AssignCreatureClass { entity, .. } => {
                match self
                    .level_definition()
                    .and_then(|level| level.entity(entity))
                    .map(|row| row.kind())
                {
                    Some(LevelEntityKind::Creature(kind)) => kind,
                    _ => return false,
                }
            }
            _ => return false,
        };
        self.supports_owner_creature_class(family)
    }

    pub(crate) fn supports_owner_creature_class(&self, kind: CreatureKind) -> bool {
        // The validated original adapter owns the compiled constructors even
        // when a particular retail mission has no placements of that family.
        if cfg!(feature = "mc2")
            && self.package_id() == "mc2.campaign"
            && self.authored_world_edits().is_none()
            && self.provenance().kind == PackageProvenanceKind::OwnerDerived
            && self.level_definition().is_some()
            && self.artifacts().iter().any(|row| row.id == "campaign.package")
        {
            return true;
        }
        if let Some(capability) = creature_max_life_capability_id(kind) {
            return self.required_capabilities().iter().any(|cap| {
                cap.id.as_str() == capability && cap.exact_version == 1
            });
        }
        let standalone = kind.supports_standalone_placement() && self.authored_world_edits().is_some();
        standalone && self.level_definition().is_some_and(|level| {
            level.entities().iter().any(|row| {
                row.kind() == LevelEntityKind::Creature(kind)
                    && row.creature_health().is_some_and(|health| {
                        health.max_life_access() == LevelEntityParameterAccess::SessionReset
                    })
                })
        })
    }
}

impl LevelDefinition {
    pub fn owner_creature_classes(&self) -> Option<&AuthoredClasses> {
        self.owner_classes.as_ref().map(|table| &table.classes)
    }

    /// Resolve the selected family policy, named defaults and explicit placement
    /// fields independently. The health carrier retains the effective life.
    pub fn owner_goat_properties(&self, id: &LevelEntityId) -> Option<AuthoredGoatProperties> {
        let placement = self.entity(id)?;
        self.owner_goat_properties_for(placement)
    }

    pub fn owner_goat_properties_for(
        &self,
        placement: &super::LevelEntityDefinition,
    ) -> Option<AuthoredGoatProperties> {
        let defaults = self
            .owner_creature_classes()
            .and_then(|classes| classes.assigned(placement.id()));
        match defaults {
            Some(AuthoredCreatureClass::Goat { properties, .. }) => {
                Some(properties.with_overrides(&placement.goat_properties().unwrap_or_default()))
            }
            _ => placement.goat_properties(),
        }
    }

    /// Resolve the Bee policy shared by captured, hosted and group placements.
    pub fn owner_bee_policy(&self, id: &LevelEntityId) -> Option<BeeClassBinding> {
        let AuthoredCreatureClass::Bee { properties, .. } =
            self.owner_creature_classes()?.assigned(id)?
        else {
            return None;
        };
        Some(BeeClassBinding {
            properties: properties.resolve().ok()?,
            overrides: *properties,
        })
    }

    pub fn owner_ground_properties(&self, id: &LevelEntityId) -> Option<AuthoredGroundCreatureProperties> {
        self.owner_creature_classes()?.assigned(id)?.ground_properties()
    }

    #[cfg(feature = "mc2")]
    pub(crate) fn with_owner_creature_operations(
        &self,
        operations: &[DefinitionOperation],
    ) -> Result<Self, String> {
        let mut next = self.clone();
        let mut classes = self.owner_creature_classes().cloned().unwrap_or_default();
        for operation in operations {
            match operation {
                DefinitionOperation::PutCreatureClass { id, class } => {
                    classes.variants.insert(id.clone(), class.clone());
                }
                DefinitionOperation::AssignCreatureClass { entity, class } => match class {
                    Some(id) => {
                        classes.placements.insert(entity.clone(), id.clone());
                    }
                    None => {
                        if classes.placements.remove(entity).is_none() {
                            return Err(format!(
                                "{} has no assigned creature class",
                                entity.as_str()
                            ));
                        }
                    }
                },
                DefinitionOperation::SetGoatProperties { entity, properties } => {
                    next = next.with_goat_properties(entity, *properties)?;
                }
                DefinitionOperation::CreateEntity {
                    entity,
                    kind,
                    position,
                    properties,
                } => {
                    next.create_hosted_placement(entity, *kind, *position, properties.clone())?;
                }
                DefinitionOperation::RemoveEntity { entity } => {
                    next.remove_hosted_placement(entity)?;
                    classes.placements.remove(entity);
                }
                _ => return Err("unsupported owner-package edit".into()),
            }
        }
        if classes.variants.is_empty() && classes.placements.is_empty() {
            return Ok(next);
        }

        let previous = self.owner_creature_classes();
        let mut placement_life = next.owner_classes.take().unwrap_or_default().placement_life;
        placement_life.retain(|id, _| next.entity(id).is_some());
        let placements: BTreeSet<_> = classes
            .placements
            .keys()
            .chain(previous.into_iter().flat_map(|old| old.placements.keys()))
            .filter(|id| next.entity(id).is_some() || classes.placements.contains_key(*id))
            .cloned()
            .collect();
        for id in placements {
            let row = next
                .entities
                .iter_mut()
                .find(|row| row.id == id)
                .ok_or_else(|| format!("unknown class placement {}", id.as_str()))?;
            let health = row
                .creature_health
                .as_mut()
                .filter(|health| health.max_life_access == LevelEntityParameterAccess::SessionReset)
                .ok_or_else(|| format!("{} has no writable health carrier", id.as_str()))?;
            if previous.and_then(|old| old.assigned(&id)).is_none()
                && health.max_life != health.default_max_life
            {
                placement_life.insert(id.clone(), health.max_life);
            }
            // A life write in the same transaction takes precedence even when
            // the class and its assignment are also new.
            if let Some(value) = operations.iter().find_map(|op| match op {
                DefinitionOperation::SetGoatProperties { entity, properties } if *entity == id => {
                    properties.max_life
                }
                _ => None,
            }) {
                placement_life.insert(id.clone(), value);
            }
            let inherited = classes
                .assigned(&id)
                .and_then(AuthoredCreatureClass::starting_life)
                .unwrap_or(health.default_max_life);
            health.max_life = placement_life.get(&id).copied().unwrap_or(inherited);
            if !classes.placements.contains_key(&id) {
                placement_life.remove(&id);
            }
        }
        next.owner_classes = Some(OwnerClassTable {
            classes,
            placement_life,
        });
        next.verify_owner_classes()?;
        Ok(next)
    }

    pub(super) fn record_class_life_override(&mut self, id: &LevelEntityId, life: u32) {
        if let Some(table) = &mut self.owner_classes
            && table.classes.placements.contains_key(id)
        {
            table.placement_life.insert(id.clone(), life);
        }
    }

    pub(super) fn verify_owner_classes(&self) -> Result<(), String> {
        let Some(table) = &self.owner_classes else {
            return Ok(());
        };
        for class in table.classes.variants.values() {
            class
                .validate_properties()
                .map_err(|error| error.to_string())?;
        }
        for (id, class_id) in &table.classes.placements {
            let class = table
                .classes
                .variants
                .get(class_id)
                .ok_or_else(|| format!("unknown creature class {}", class_id.as_str()))?;
            let row = self
                .entity(id)
                .filter(|row| row.kind() == LevelEntityKind::Creature(class.family()))
                .ok_or_else(|| format!("class requires a matching placement at {}", id.as_str()))?;
            let health = row
                .creature_health()
                .filter(|health| {
                    health.max_life_access() == LevelEntityParameterAccess::SessionReset
                })
                .ok_or_else(|| format!("class requires a writable placement at {}", id.as_str()))?;
            let life = table
                .placement_life
                .get(id)
                .copied()
                .or_else(|| class.starting_life())
                .unwrap_or(health.default_max_life());
            if health.max_life() != life {
                return Err(format!(
                    "class and health carrier disagree at {}",
                    id.as_str()
                ));
            }
        }
        if table
            .placement_life
            .keys()
            .any(|id| !table.classes.placements.contains_key(id))
        {
            return Err("class life override requires an assigned placement".into());
        }
        Ok(())
    }
}
