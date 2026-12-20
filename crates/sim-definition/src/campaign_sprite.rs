//! Original campaign sprite bindings. Semantic families select live actors, while
//! an atlas binding replaces one original direction, body part, or effect.
use crate::SemanticId;
use crate::authored_class::AuthoredCreatureClass;
use crate::level_definition::{BuildingKind, CreatureKind, ItemKind, LevelEntityKind, SceneryKind};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CampaignSpriteRole {
    Entity(LevelEntityKind),
    Tmap(u16),
}

impl CampaignSpriteRole {
    pub(crate) fn parse(slot: &SemanticId) -> Option<Self> {
        let name = slot
            .as_str()
            .strip_prefix("presentation.")?
            .strip_suffix(".sprite")?;
        let (domain, role) = name.split_once('.')?;
        let entity = match domain {
            "creature" => LevelEntityKind::Creature(Self::creature(role)?),
            "item" => LevelEntityKind::Item(serde_json::from_value::<ItemKind>(role.into()).ok()?),
            "scenery" => {
                LevelEntityKind::Scenery(serde_json::from_value::<SceneryKind>(role.into()).ok()?)
            }
            "building" => {
                LevelEntityKind::Building(serde_json::from_value::<BuildingKind>(role.into()).ok()?)
            }
            "mc2" => {
                let digits = role.strip_prefix("tmap_")?;
                let index: u16 = digits.parse().ok()?;
                return (index.to_string() == digits).then_some(Self::Tmap(index));
            }
            _ => return None,
        };
        Some(Self::Entity(entity))
    }

    pub(crate) fn creature(name: &str) -> Option<CreatureKind> {
        AuthoredCreatureClass::FAMILIES
            .iter()
            .copied()
            .find(|kind| kind.as_str() == name)
    }
}
