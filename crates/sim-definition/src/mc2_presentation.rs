//! Optional, content-addressed MC2 presentation overrides.
//! Owner package identity and source animation clocks are never changed.
use crate::asset_slot::{AssetSlot, AuthoredAssetBinding, CampaignSpellAudioRole, SpellSpriteRole, authored_slot_id};
use crate::authored_world::{AuthoredAssetKind, ImportedAuthoredAsset};
use crate::{BoundAudioAsset, DefinitionOperation, SemanticId, level_definition::{CreatureKind, SpellKind}};
use crate::{
    BoundPresentationAsset, DefinitionError, DefinitionErrorCode, GameDefinition, Result,
    SemanticValue,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const MC2_GOAT_VISUAL_SLOT: &str = "presentation.creature.goat.animated_sprite";
pub(crate) const FIREBALL_PROJECTILE: &str = SpellSpriteRole::FireballProjectile.as_str();

/// Artifacts added by a campaign workspace, separate from the installed
/// package graph. Workspace history owns their content-addressed storage.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportedPresentation {
    pub(crate) imported_assets: BTreeMap<SemanticId, ImportedAuthoredAsset>,
    bindings: BTreeMap<SemanticId, SemanticId>,
}

fn invalid(id: &SemanticId, message: &str) -> DefinitionError {
    DefinitionError::new(DefinitionErrorCode::InvalidSchema, id.as_str(), message)
}

impl ImportedPresentation {
    pub(crate) fn apply(
        definition: &GameDefinition,
        operations: &[DefinitionOperation],
    ) -> Result<Self> {
        let mut candidate = definition
            .mc2_imported_presentation
            .clone()
            .unwrap_or_default();
        let mut bound = BTreeSet::new();
        for operation in operations {
            match operation {
                DefinitionOperation::ImportAuthoredAsset { artifact, asset } => {
                    if candidate.imported_assets.contains_key(artifact)
                        || definition
                            .artifacts()
                            .iter()
                            .any(|node| node.id == artifact.as_str())
                    {
                        return Err(invalid(artifact, "artifact identifier already exists"));
                    }
                    candidate
                        .imported_assets
                        .insert(artifact.clone(), asset.clone());
                }
                DefinitionOperation::BindAuthoredAsset { slot, artifact } => {
                    let slot = authored_slot_id(slot);
                    if !bound.insert(slot.clone()) {
                        return Err(invalid(&slot, "slot is bound twice in one transaction"));
                    }
                    candidate.bindings.insert(slot, artifact.clone());
                }
                _ => {
                    return Err(DefinitionError::new(
                        DefinitionErrorCode::InvalidSchema,
                        "definition.mc2_imported_presentation",
                        "operation does not edit campaign presentation",
                    ));
                }
            }
        }
        candidate.verify(definition)?;
        Ok(candidate)
    }

    pub(crate) fn verify(&self, definition: &GameDefinition) -> Result<()> {
        if !definition.supports_mc2_asset_import() || self.imported_assets.is_empty() {
            return Err(DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                "definition.mc2_imported_presentation",
                "retained presentation requires a compatible campaign package and an imported artifact",
            ));
        }
        crate::authored_world::validate_imported_assets(&self.imported_assets)?;
        for id in self.imported_assets.keys() {
            if definition
                .artifacts()
                .iter()
                .any(|node| node.id == id.as_str())
            {
                return Err(invalid(id, "imported asset shadows an installed artifact"));
            }
        }
        for slot in self.bindings.keys() {
            let role = campaign_asset_slot(slot)
                .filter(|role| {
                    *role != AssetSlot::CreatureClassSprite
                        || definition.supports_mc2_creature_class_sprite_slot(slot)
                })
                .ok_or_else(|| invalid(slot, "unsupported campaign presentation slot"))?;
            let asset = self.bound(slot, role.kind())?.expect("binding key exists");
            match role {
                AssetSlot::CampaignSprite(_) => { campaign_sprite(slot, asset)?; }
                AssetSlot::FireballProjectile => {
                    projectile_sprite(slot, asset)?;
                }
                AssetSlot::CampaignSpellPickup(_) => {
                    spell_pickup_sprite(slot, asset)?;
                }
                AssetSlot::CreatureClassSprite => {
                    class_sprite(slot, asset)?;
                }
                AssetSlot::TerrainTexture(_) => {
                    hosted_terrain_texture(slot, role, asset)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn bound(
        &self,
        slot: &SemanticId,
        kind: AuthoredAssetKind,
    ) -> Result<Option<&ImportedAuthoredAsset>> {
        let Some(artifact) = self.bindings.get(slot) else {
            return Ok(None);
        };
        let asset = self.imported_assets.get(artifact).ok_or_else(|| {
            invalid(
                slot,
                "binding does not identify a retained imported artifact",
            )
        })?;
        if asset.kind != kind {
            return Err(invalid(
                slot,
                "imported artifact kind does not match the slot",
            ));
        }
        Ok(Some(asset))
    }

    pub(crate) fn target_value(edits: Option<&Self>, id: &SemanticId) -> Option<SemanticValue> {
        if let Some(name) = id.as_str().strip_prefix("world.import.") {
            let artifact = SemanticId::parse(name).ok()?;
            let address = edits
                .and_then(|edits| edits.imported_assets.get(&artifact))
                .map(|asset| &asset.content_address);
            return Some(SemanticValue::Structured(
                serde_json::to_value(address).ok()?,
            ));
        }
        let slot = SemanticId::parse(id.as_str().strip_prefix("world.binding.")?).ok()?;
        let slot = authored_slot_id(&slot);
        campaign_asset_slot(&slot)?;
        let artifact = edits.and_then(|edits| edits.bindings.get(&slot));
        Some(SemanticValue::Structured(
            serde_json::to_value(artifact).ok()?,
        ))
    }
}

fn campaign_asset_slot(slot: &SemanticId) -> Option<AssetSlot> {
    if let Some(role) = crate::CampaignSpriteRole::parse(slot) {
        return Some(AssetSlot::CampaignSprite(role));
    }
    if let Some(role) = crate::CampaignSampleRole::parse(slot) {
        return Some(match role {
            crate::CampaignSampleRole::Event(event) => AssetSlot::CampaignSpellAudio(event),
            crate::CampaignSampleRole::Bank(index) => AssetSlot::CampaignBankSample(index),
        });
    }
    if let Some(name) = slot.as_str().strip_prefix("presentation.")
        .and_then(|name| name.strip_suffix(".pickup"))
        && let Some(spell) = SemanticId::parse(name).ok().as_ref().and_then(SpellKind::from_semantic_id)
    {
        return Some(AssetSlot::CampaignSpellPickup(spell));
    }
    let role = AssetSlot::compiled(slot)?;
    match role {
        AssetSlot::FireballProjectile
        | AssetSlot::CreatureClassSprite
        | AssetSlot::TerrainTexture(_)
        => Some(role),
        _ => None,
    }
}

fn indexed_sprite(
    slot: &SemanticId,
    asset: &ImportedAuthoredAsset,
    frames: impl FnOnce(u16) -> bool,
    layout_error: &str,
) -> Result<BoundPresentationAsset> {
    let image = crate::presentation_asset::IndexedPresentationAsset::parse_and_validate(
        &asset.bytes,
        &[],
        slot.as_str(),
    )?;
    if !frames(image.frame_count)
        || image
            .palette_rgba8
            .chunks_exact(4)
            .any(|color| !matches!(color[3], 0 | 255))
    {
        return Err(invalid(slot, layout_error));
    }
    Ok(BoundPresentationAsset {
        slot_id: slot.as_str().to_owned(),
        content_address: asset.content_address.clone(),
        asset: image,
    })
}

fn projectile_sprite(
    slot: &SemanticId,
    asset: &ImportedAuthoredAsset,
) -> Result<BoundPresentationAsset> {
    indexed_sprite(
        slot,
        asset,
        |frames| frames == 1,
        "campaign Fireball projectile requires one frame with binary transparency",
    )
}

fn spell_pickup_sprite(
    slot: &SemanticId,
    asset: &ImportedAuthoredAsset,
) -> Result<BoundPresentationAsset> {
    indexed_sprite(
        slot,
        asset,
        |frames| frames == 1,
        "campaign spell pickup requires one frame with binary transparency",
    )
}

fn campaign_sprite(slot: &SemanticId, asset: &ImportedAuthoredAsset) -> Result<BoundPresentationAsset> {
    indexed_sprite(slot, asset, |_| true, "campaign sprite requires binary transparency")
}

fn class_sprite(
    slot: &SemanticId,
    asset: &ImportedAuthoredAsset,
) -> Result<BoundPresentationAsset> {
    indexed_sprite(
        slot,
        asset,
        |frames| matches!(frames, 1 | 8 | 15),
        "campaign class sprite requires one, eight or fifteen frames with binary transparency",
    )
}

fn hosted_terrain_texture(
    slot: &SemanticId,
    role: AssetSlot,
    asset: &ImportedAuthoredAsset,
) -> Result<BoundPresentationAsset> {
    let parsed = indexed_sprite(
        slot,
        asset,
        |frames| frames == 1,
        "campaign terrain material requires one opaque indexed tile",
    )?;
    role.validate_image(slot, &parsed.asset)?;
    if parsed
        .asset
        .indices
        .iter()
        .any(|color| parsed.asset.palette_rgba8[4 * usize::from(*color) + 3] != 255)
    {
        return Err(invalid(
            slot,
            "campaign terrain material contains a transparent pixel",
        ));
    }
    Ok(parsed)
}

impl GameDefinition {
    pub(crate) fn supports_mc2_asset_import(&self) -> bool {
        self.package_id() == "mc2.campaign"
            && self.authored_world_edits().is_none()
            && self.provenance().kind == crate::PackageProvenanceKind::OwnerDerived
            && self.level_definition().is_some()
            && self.required_capabilities().iter().any(|requirement| {
                requirement.id.as_str() == "engine.spell.projectile"
                    && requirement.exact_version == 1
            })
    }

    /// Describe a supported slot in the campaign's local publication layer.
    pub fn mc2_asset_import_binding(&self, id: &SemanticId) -> Option<AuthoredAssetBinding> {
        if !self.supports_mc2_asset_import() {
            return None;
        }
        let slot = authored_slot_id(id);
        let role = campaign_asset_slot(&slot)?;
        if role == AssetSlot::CreatureClassSprite
            && !self.supports_mc2_creature_class_sprite_slot(&slot)
        {
            return None;
        }
        let effective_artifact_id = self
            .mc2_imported_presentation
            .as_ref()
            .and_then(|edits| edits.bindings.get(&slot))
            .cloned();
        Some(AuthoredAssetBinding {
            id: slot,
            artifact_kind: role.kind(),
            effective_artifact_id,
        })
    }

    /// Whether the installed campaign has a hosted terrain or material override.
    pub fn has_mc2_hosted_terrain(&self) -> bool {
        self.authored_world_edits().is_none()
            && (self
                .level_definition()
                .and_then(|level| level.hosted_terrain_edits())
                .is_some()
                || self.mc2_hosted_terrain_material_identity().is_some())
    }

    /// Identity of the authored material set, when the source atlas needs changes.
    pub fn mc2_hosted_terrain_material_identity(&self) -> Option<&str> {
        self.mc2_imported_presentation
            .as_ref()?
            .bindings
            .keys()
            .any(|slot| {
                matches!(
                    campaign_asset_slot(slot),
                    Some(AssetSlot::TerrainTexture(_))
                )
            })
            .then(|| self.definition_hash())
    }

    /// Read the retained authored material tiles, keyed separately from source art.
    pub fn mc2_hosted_terrain_textures(&self) -> Result<BTreeMap<u8, BoundPresentationAsset>> {
        let mut textures = BTreeMap::new();
        if let Some(edits) = self.mc2_imported_presentation.as_ref() {
            for slot in edits.bindings.keys() {
                if let Some(role @ AssetSlot::TerrainTexture(tile)) = campaign_asset_slot(slot) {
                    let asset = edits
                        .bound(slot, AuthoredAssetKind::IndexedSprite)?
                        .expect("binding key exists");
                    textures.insert(tile, hosted_terrain_texture(slot, role, asset)?);
                }
            }
        }
        Ok(textures)
    }

    /// Whether this imported campaign admits retained named-class sprite slots.
    pub fn supports_mc2_creature_class_sprite_slot(&self, slot: &SemanticId) -> bool {
        self.supports_mc2_asset_import()
            && campaign_asset_slot(slot) == Some(AssetSlot::CreatureClassSprite)
            && crate::authored_class::AuthoredCreatureClass::FAMILIES
                .iter()
                .any(|kind| self.supports_owner_creature_class(*kind))
    }

    /// Resolve a retained sprite for one named class slot.
    pub fn mc2_creature_class_sprite(&self, slot: &SemanticId) -> Result<BoundPresentationAsset> {
        if !self.supports_mc2_creature_class_sprite_slot(slot) {
            return Err(invalid(
                slot,
                "unsupported campaign creature class sprite slot",
            ));
        }
        let asset = self
            .mc2_imported_presentation
            .as_ref()
            .map(|edits| edits.bound(slot, AuthoredAssetKind::IndexedSprite))
            .transpose()?
            .flatten()
            .ok_or_else(|| {
                invalid(
                    slot,
                    "campaign creature class sprite needs a bound indexed asset",
                )
            })?;
        class_sprite(slot, asset)
    }

    pub fn mc2_entity_sprites(&self) -> Result<BTreeMap<crate::CampaignSpriteRole, BoundPresentationAsset>> {
        let mut sprites = BTreeMap::new();
        if let Some(edits) = &self.mc2_imported_presentation {
            for slot in edits.bindings.keys() {
                if let Some(role) = crate::CampaignSpriteRole::parse(slot) {
                    let asset = edits.bound(slot, AuthoredAssetKind::IndexedSprite)?.expect("bound key");
                    sprites.insert(role, campaign_sprite(slot, asset)?);
                }
            }
        }
        Ok(sprites)
    }

    pub fn mc2_entity_sprite_identity(&self) -> Option<&str> {
        if self.mc2_imported_presentation.as_ref().is_some_and(|edits|
            edits.bindings.keys().any(|slot| crate::CampaignSpriteRole::parse(slot).is_some()))
        {
            return Some(self.definition_hash());
        }
        self.mc2_creature_class_sprite_identity()
    }

    /// Active campaign class sprites are cached with their immutable definition.
    pub fn mc2_creature_class_sprite_identity(&self) -> Option<&str> {
        let classes = self.level_definition()?.owner_creature_classes()?;
        classes
            .placements
            .values()
            .any(|id| {
                classes
                    .variants
                    .get(id)
                    .and_then(|class| class.sprite())
                    .is_some()
            })
            .then(|| self.definition_hash())
    }

    pub(crate) fn verify_mc2_creature_class_sprites(&self) -> Result<()> {
        let classes = self
            .level_definition()
            .and_then(crate::level_definition::LevelDefinition::owner_creature_classes);
        for class in classes
            .into_iter()
            .flat_map(|classes| classes.variants.values())
        {
            let Some(slot) = class.sprite() else {
                continue;
            };
            let sprite = self.mc2_creature_class_sprite(slot)?;
            let expected = match class.family() {
                CreatureKind::Goat => 15,
                CreatureKind::Bee => 8,
                _ => 1,
            };
            if sprite.asset.frame_count != expected {
                return Err(invalid(
                    slot,
                    "creature class sprite frame layout differs from its family",
                ));
            }
        }
        Ok(())
    }

    /// The active original spell-jar sprites when the publisher replaced them.
    pub fn mc2_spell_pickup_visuals(&self) -> Result<BTreeMap<SpellKind, BoundPresentationAsset>> {
        let mut visuals = BTreeMap::new();
        if let Some(edits) = &self.mc2_imported_presentation {
            for slot in edits.bindings.keys() {
                if let Some(AssetSlot::CampaignSpellPickup(spell)) = campaign_asset_slot(slot) {
                    let asset = edits.bound(slot, AuthoredAssetKind::IndexedSprite)?
                        .expect("known binding");
                    visuals.insert(spell, spell_pickup_sprite(slot, asset)?);
                }
            }
        }
        Ok(visuals)
    }

    pub fn mc2_spell_pickup_visual_identity(&self) -> Option<&str> {
        self.mc2_imported_presentation.as_ref()?.bindings.keys()
            .any(|slot| matches!(campaign_asset_slot(slot), Some(AssetSlot::CampaignSpellPickup(_))))
            .then(|| self.definition_hash())
    }

    /// Read the session's imported sprite. Absent bindings leave source art in use.
    pub fn mc2_fireball_projectile_override(&self) -> Result<Option<BoundPresentationAsset>> {
        let Some(edits) = self.mc2_imported_presentation.as_ref() else {
            return Ok(None);
        };
        let slot = SemanticId::parse(FIREBALL_PROJECTILE).expect("static Fireball projectile slot");
        edits
            .bound(&slot, AuthoredAssetKind::IndexedSprite)?
            .map(|asset| projectile_sprite(&slot, asset))
            .transpose()
    }

    pub fn mc2_sample_bindings(&self) -> impl Iterator<Item = crate::CampaignSampleRole> + '_ {
        self.mc2_imported_presentation.iter().flat_map(|edits| edits.bindings.keys())
            .filter_map(crate::CampaignSampleRole::parse)
    }

    pub fn mc2_sample_bytes(&self, role: crate::CampaignSampleRole) -> Result<Option<&[u8]>> {
        let Some(edits) = &self.mc2_imported_presentation else { return Ok(None); };
        Ok(edits.bound(&role.slot(), AuthoredAssetKind::PcmWave)?.map(|asset| asset.bytes.as_slice()))
    }

    /// Read the session's imported sample and its immutable WAVE bytes.
    pub fn mc2_spell_audio_override(
        &self,
        role: CampaignSpellAudioRole,
    ) -> Result<Option<(BoundAudioAsset, &[u8])>> {
        let Some(edits) = self.mc2_imported_presentation.as_ref() else {
            return Ok(None);
        };
        let slot = role.as_str();
        let id = SemanticId::parse(slot).expect("static campaign spell audio slot");
        let Some(asset) = edits.bound(&id, AuthoredAssetKind::PcmWave)? else {
            return Ok(None);
        };
        Ok(Some((
            BoundAudioAsset {
                slot_id: slot.to_owned(),
                content_address: asset.content_address.clone(),
                asset: crate::PcmWaveAsset::parse_authored(&asset.bytes, slot)?,
            },
            &asset.bytes,
        )))
    }

    /// Read the existing Fireball launch sample binding.
    pub fn mc2_fireball_launch_override(&self) -> Result<Option<(BoundAudioAsset, &[u8])>> {
        self.mc2_spell_audio_override(CampaignSpellAudioRole::FireballLaunch)
    }

}

#[cfg(test)]
#[path = "mc2_presentation_tests.rs"]
mod tests;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mc2GoatVisual {
    pub asset: ImportedAuthoredAsset,
    reference: SemanticValue,
}

impl Mc2GoatVisual {
    pub(crate) fn new(asset: ImportedAuthoredAsset) -> Self {
        Self {
            reference: SemanticValue::Reference(asset.content_address.clone()),
            asset,
        }
    }

    pub(crate) fn bound(&self, definition: &GameDefinition) -> Result<BoundPresentationAsset> {
        let error = |message: &str| {
            DefinitionError::new(
                DefinitionErrorCode::DependencyFailed,
                MC2_GOAT_VISUAL_SLOT,
                message,
            )
        };
        if definition.package_id() != "mc2.campaign" || definition.authored_world_edits().is_some()
        {
            return Err(error(
                "Goat visual requires a descriptor-backed MC2 campaign",
            ));
        }
        if self.asset.kind != AuthoredAssetKind::IndexedSprite
            || self.asset.content_address
                != format!("sha256:{:x}", Sha256::digest(&self.asset.bytes))
            || self.reference != SemanticValue::Reference(self.asset.content_address.clone())
        {
            return Err(error("Goat visual content identity or kind differs"));
        }
        let image = crate::presentation_asset::IndexedPresentationAsset::parse_and_validate(
            &self.asset.bytes,
            &[],
            MC2_GOAT_VISUAL_SLOT,
        )?;
        if image.frame_count != 15
            || image
                .palette_rgba8
                .chunks_exact(4)
                .any(|color| !matches!(color[3], 0 | 255))
        {
            return Err(error(
                "Goat visual requires three five-state directions and binary transparency",
            ));
        }
        Ok(BoundPresentationAsset {
            slot_id: MC2_GOAT_VISUAL_SLOT.to_owned(),
            content_address: self.asset.content_address.clone(),
            asset: image,
        })
    }

    pub(crate) fn reference(&self) -> &SemanticValue {
        &self.reference
    }
}
