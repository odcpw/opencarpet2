//! Resolve named placement art, original atlas frames and family defaults for each live actor.
//! Raster ordering and animation timing remain owned by the source draw path.

use std::collections::BTreeMap;

use sim_definition::{
    CampaignSpriteRole, GameDefinition, SemanticId,
    level_definition::{CreatureKind, LevelEntityKind},
};

use super::{goat_visual::GoatVisual, source_indexed_visual::SourceIndexedVisual};
use crate::{
    campaign::{
        source_arena::{CreatureRootOrigin, CreatureRuntimeRole},
        spec::{CampaignDefinition, Mc2EntityRuntimeBinding},
    },
    goat_sprite_raster::GOAT_MODE20_BASE_SELECTOR,
    native_world::{CampaignEntityPresentation, Mc2Simulation},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CampaignSprite {
    Goat(GoatVisual),
    Bee(SourceIndexedVisual),
    Static(SourceIndexedVisual),
    Animated(SourceIndexedVisual),
}

impl CampaignSprite {
    pub(crate) fn pixels(
        &self,
        source: &CampaignEntityPresentation,
        frame: usize,
        width: usize,
        height: usize,
    ) -> Option<Vec<u8>> {
        match self {
            Self::Goat(visual) => visual.source_frame(source.selected_tmap, frame, width, height),
            Self::Bee(visual) => {
                let direction = source.selected_tmap.checked_sub(source.base_tmap)?;
                visual.resized_frame(usize::from(direction), width, height)
            }
            Self::Animated(visual) => {
                visual.resized_frame(frame % visual.frame_count(), width, height)
            }
            Self::Static(visual) => visual.resized_frame(0, width, height),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CampaignSprites {
    pub(crate) definition_hash: String,
    initial: BTreeMap<u16, SemanticId>,
    authored: BTreeMap<u16, SemanticId>,
    hosted: BTreeMap<u16, SemanticId>,
    assets: BTreeMap<CreatureKind, BTreeMap<SemanticId, CampaignSprite>>,
    defaults: BTreeMap<CampaignSpriteRole, CampaignSprite>,
}

impl CampaignSprites {
    pub(crate) fn bind(
        definition: &GameDefinition,
        campaign: &CampaignDefinition,
        owner_palette: &[u8],
    ) -> Result<Option<Self>, String> {
        let Some(hash) = definition.mc2_entity_sprite_identity() else {
            return Ok(None);
        };
        let level = definition
            .level_definition()
            .expect("a class sprite identity requires a level definition");
        let hosted_ordinals: BTreeMap<_, _> = level
            .hosted_placements()
            .enumerate()
            .map(|(ordinal, row)| (row.id(), ordinal))
            .collect();
        let mut bound = Self {
            definition_hash: hash.to_owned(),
            initial: BTreeMap::new(),
            authored: BTreeMap::new(),
            hosted: BTreeMap::new(),
            assets: BTreeMap::new(),
            defaults: BTreeMap::new(),
        };
        for (role, asset) in definition.mc2_entity_sprites().map_err(|e| e.to_string())? {
            let visual = SourceIndexedVisual::from_bound(&asset, owner_palette)?;
            bound
                .defaults
                .insert(role, CampaignSprite::Animated(visual));
        }
        let Some(classes) = level.owner_creature_classes() else {
            return Ok(Some(bound));
        };
        for (placement, id) in &classes.placements {
            let class = &classes.variants[id];
            let Some(slot) = class.sprite() else {
                continue;
            };
            if let std::collections::btree_map::Entry::Vacant(entry) = bound
                .assets
                .entry(class.family())
                .or_default()
                .entry(slot.clone())
            {
                let asset = definition
                    .mc2_creature_class_sprite(slot)
                    .map_err(|error| error.to_string())?;
                let visual = match class.family() {
                    CreatureKind::Goat => {
                        CampaignSprite::Goat(GoatVisual::from_class_bound(&asset, owner_palette)?)
                    }
                    CreatureKind::Bee => {
                        CampaignSprite::Bee(SourceIndexedVisual::from_bound(&asset, owner_palette)?)
                    }
                    _ => CampaignSprite::Static(SourceIndexedVisual::from_bound(
                        &asset,
                        owner_palette,
                    )?),
                };
                entry.insert(visual);
            }
            if let Some(ordinal) = hosted_ordinals.get(placement) {
                let ordinal = u16::try_from(*ordinal)
                    .map_err(|_| "hosted class sprite placement exceeds source width")?;
                bound.hosted.insert(ordinal, slot.clone());
                continue;
            }
            match campaign.movable_entity_binding(placement) {
                Some(Mc2EntityRuntimeBinding::InitialSource {
                    initial_source_slot,
                    ..
                }) => {
                    bound.initial.insert(*initial_source_slot, slot.clone());
                }
                Some(Mc2EntityRuntimeBinding::InitialMultipartFamily {
                    root_source_slot, ..
                }) => {
                    bound.initial.insert(*root_source_slot, slot.clone());
                }
                Some(Mc2EntityRuntimeBinding::AuthoredFeature {
                    authored_record, ..
                }) => {
                    bound.authored.insert(*authored_record, slot.clone());
                }
                _ => {
                    return Err(format!(
                        "creature class sprite has no campaign placement at {}",
                        placement.as_str()
                    ));
                }
            }
        }
        Ok(Some(bound))
    }

    pub(crate) fn for_actor(
        &self,
        simulation: &Mc2Simulation,
        row: &CampaignEntityPresentation,
    ) -> Option<&CampaignSprite> {
        let frame = self
            .defaults
            .get(&CampaignSpriteRole::Tmap(row.selected_tmap));
        if let Some(actor) = simulation.creature_identity_for_source_slot(row.entity_index) {
            if actor.role != CreatureRuntimeRole::Root {
                return frame;
            }
            let slot = match actor.origin {
                CreatureRootOrigin::InitialPackage => self.initial.get(&actor.handle.source_slot),
                CreatureRootOrigin::AuthoredRecord { authored_record } => {
                    self.authored.get(&authored_record)
                }
                CreatureRootOrigin::HostedPlacement { ordinal } => self.hosted.get(&ordinal),
                _ => None,
            };
            let class_frame = match actor.kind {
                CreatureKind::Goat => {
                    (row.render_mode, row.base_tmap) == (20, GOAT_MODE20_BASE_SELECTOR)
                }
                CreatureKind::Bee => row.render_mode == 17,
                _ => true,
            };
            if class_frame
                && let Some(visual) = slot.and_then(|slot| self.assets.get(&actor.kind)?.get(slot))
            {
                return Some(visual);
            }
            return frame.or_else(|| {
                self.defaults
                    .get(&CampaignSpriteRole::Entity(LevelEntityKind::Creature(
                        actor.kind,
                    )))
            });
        }
        if self.defaults.is_empty() {
            return None;
        }
        frame.or_else(|| {
            let kind = simulation.world_sprite_kind(row.entity_index)?;
            self.defaults.get(&CampaignSpriteRole::Entity(kind))
        })
    }

    pub(crate) fn bound_tmaps(&self) -> impl Iterator<Item = u16> + '_ {
        self.defaults.keys().filter_map(|role| match role {
            CampaignSpriteRole::Tmap(index) => Some(*index),
            _ => None,
        })
    }
}
