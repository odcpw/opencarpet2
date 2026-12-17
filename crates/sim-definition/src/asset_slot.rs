//! Semantic presentation slots shared by package admission, editing and rendering.
use crate::{
    CompiledCapabilityRegistry, DefinitionError, DefinitionErrorCode, GameDefinition,
    IndexedPresentationAsset, RequiredCapability, Result, SemanticId,
    authored_world::{
        AuthoredAssetKind, AuthoredWorldEdits, AuthoredWorldManifest, EnvironmentProfile,
        HudDefinition,
    },
    level_definition::{CreatureKind, SpellKind},
};

pub const INDEXED_MATERIAL_COUNT: u8 = 152;

/// Runtime-consumed semantic audio events. Their external identifiers remain
/// the package's existing semantic strings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticAudioEvent {
    FireballLaunch,
    FireballImpact,
    FireballPickup,
    HealCast,
    GoatBleat,
    BeeAcquire,
    BeeContact,
    DragonAttack,
    DragonFireballImpact,
    FireflyCharge,
    FireflyFireballImpact,
    ArcherArrowLaunch,
    ArcherArrowReflect,
    SkeletonArrowLaunch,
    SkeletonArrowReflect,
    DeathBurst,
    WaterSplash,
    Impact,
    SecretPortalEnter,
    SecretPortalAccelerate,
    CaveCreatureAttack,
}

impl SemanticAudioEvent {
    pub fn from_id(id: &SemanticId) -> Option<Self> {
        Self::from_name(id.as_str())
    }

    const ALL: [Self; 21] = [
        Self::FireballLaunch,
        Self::FireballImpact,
        Self::FireballPickup,
        Self::HealCast,
        Self::GoatBleat,
        Self::BeeAcquire,
        Self::BeeContact,
        Self::DragonAttack,
        Self::DragonFireballImpact,
        Self::FireflyCharge,
        Self::FireflyFireballImpact,
        Self::ArcherArrowLaunch,
        Self::ArcherArrowReflect,
        Self::SkeletonArrowLaunch,
        Self::SkeletonArrowReflect,
        Self::DeathBurst,
        Self::WaterSplash,
        Self::Impact,
        Self::SecretPortalEnter,
        Self::SecretPortalAccelerate,
        Self::CaveCreatureAttack,
    ];

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.as_str() == name)
    }

    /// Resolve the gameplay event name used by the native event stream.
    pub fn from_event_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|event| event.event_name() == name)
    }

    /// Gameplay events omit the binding's `audio.` namespace.
    pub fn event_name(self) -> &'static str {
        self.as_str()
            .strip_prefix("audio.")
            .expect("compiled audio namespace")
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FireballLaunch => "audio.spell.fireball.launch",
            Self::FireballImpact => "audio.spell.fireball.impact",
            Self::FireballPickup => "audio.spell.fireball.pickup",
            Self::HealCast => "audio.spell.heal.cast",
            Self::GoatBleat => "audio.creature.goat.bleat",
            Self::BeeAcquire => "audio.creature.bee.acquire",
            Self::BeeContact => "audio.creature.bee.contact",
            Self::DragonAttack => "audio.creature.dragon.attack",
            Self::DragonFireballImpact => "audio.projectile.dragon_fireball.impact",
            Self::FireflyCharge => "audio.creature.firefly.charge",
            Self::FireflyFireballImpact => "audio.projectile.firefly_fireball.impact",
            Self::ArcherArrowLaunch => "audio.creature.archer.arrow.launch",
            Self::ArcherArrowReflect => "audio.creature.archer.arrow.reflect",
            Self::SkeletonArrowLaunch => "audio.creature.skeleton.arrow.launch",
            Self::SkeletonArrowReflect => "audio.creature.skeleton.arrow.reflect",
            Self::DeathBurst => "audio.effect.death_burst",
            Self::WaterSplash => "audio.effect.water_splash",
            Self::Impact => "audio.effect.impact",
            Self::SecretPortalEnter => "audio.portal.secret.enter",
            Self::SecretPortalAccelerate => "audio.portal.secret.accelerate",
            Self::CaveCreatureAttack => "audio.creature.creature_24.attack",
        }
    }
}

/// Replaceable samples attached to the original campaign's spell call sites.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignSpellAudioRole {
    FireballLaunch,
    HealCast,
    SpeedCast,
    TeleportCast,
    PossessionLaunch,
    CastleLaunch,
    MorphCast,
    MorphExpiry,
    ProjectileDeliveryLaunch,
    SpellPickup,
}

impl CampaignSpellAudioRole {
    // Asset references in the native runtime use this stable order.
    pub const ALL: [Self; 10] = [
        Self::FireballLaunch,
        Self::HealCast,
        Self::SpeedCast,
        Self::TeleportCast,
        Self::PossessionLaunch,
        Self::CastleLaunch,
        Self::MorphCast,
        Self::MorphExpiry,
        Self::ProjectileDeliveryLaunch,
        Self::SpellPickup,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FireballLaunch => SemanticAudioEvent::FireballLaunch.as_str(),
            Self::HealCast => SemanticAudioEvent::HealCast.as_str(),
            Self::SpeedCast => "audio.spell.speed.cast",
            Self::TeleportCast => "audio.spell.teleport.cast",
            Self::PossessionLaunch => "audio.spell.possession.launch",
            Self::CastleLaunch => "audio.spell.castle.launch",
            Self::MorphCast => "audio.spell.morph.cast",
            Self::MorphExpiry => "audio.spell.morph.expiry",
            Self::ProjectileDeliveryLaunch => "audio.spell.projectile_delivery.launch",
            Self::SpellPickup => "audio.spell.pickup",
        }
    }

    pub(crate) fn from_id(id: &SemanticId) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.as_str() == id.as_str())
    }
}

/// The original sound banks number playable entries from one.
pub const MC2_MAX_SOUND_ID: u16 = 69;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CampaignSampleRole {
    Event(CampaignSpellAudioRole),
    Bank(u16),
}

impl CampaignSampleRole {
    pub(crate) fn parse(id: &SemanticId) -> Option<Self> {
        if let Some(role) = CampaignSpellAudioRole::from_id(id) {
            return Some(Self::Event(role));
        }
        let digits = id.as_str().strip_prefix("audio.mc2.sample_")?;
        let index = digits.parse::<u16>().ok()?;
        ((1..=MC2_MAX_SOUND_ID).contains(&index) && index.to_string() == digits)
            .then_some(Self::Bank(index))
    }

    pub fn slot(self) -> SemanticId {
        match self {
            Self::Event(role) => SemanticId::parse(role.as_str()),
            Self::Bank(index) => SemanticId::parse(&format!("audio.mc2.sample_{index}")),
        }.expect("campaign sample id")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetSlot {
    CreatureSprite(CreatureKind),
    ArcherAttack,
    ArcherArrow,
    SkeletonAttack,
    SkeletonArrow,
    DragonBody,
    DragonFireball,
    FireflyAttack,
    FireflyFireball,
    DeathBurst,
    ImpactEffect,
    WaterSplash,
    FireballProjectile,
    FireballImpact,
    FireballIcon,
    HealIcon,
    FireballPickup,
    AreaEntrySwitch,
    Stone,
    SecretPortal,
    House,
    ManaSphere,
    AudioSample(SemanticAudioEvent),
    CampaignSpellAudio(CampaignSpellAudioRole),
    CampaignBankSample(u16),
    CampaignSpellPickup(SpellKind),
    PackageAudio,
    TerrainTexture(u8),
    SkyBackdrop,
    PackageSprite,
    CreatureClassSprite,
    CampaignSprite(crate::CampaignSpriteRole),
}

/// Indexed visual roles with a live spell presentation consumer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpellSpriteRole {
    FireballProjectile,
    FireballImpact,
    FireballIcon,
    FireballPickup,
    HealIcon,
}

impl SpellSpriteRole {
    const ALL: [Self; 5] = [
        Self::FireballProjectile,
        Self::FireballImpact,
        Self::FireballIcon,
        Self::FireballPickup,
        Self::HealIcon,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FireballProjectile => "presentation.spell.fireball.projectile_asset",
            Self::FireballImpact => "presentation.spell.fireball.impact",
            Self::FireballIcon => "presentation.spell.fireball.icon",
            Self::FireballPickup => "presentation.spell.fireball.pickup",
            Self::HealIcon => "presentation.spell.heal.icon",
        }
    }

    const fn asset_slot(self) -> AssetSlot {
        match self {
            Self::FireballProjectile => AssetSlot::FireballProjectile,
            Self::FireballImpact => AssetSlot::FireballImpact,
            Self::FireballIcon => AssetSlot::FireballIcon,
            Self::FireballPickup => AssetSlot::FireballPickup,
            Self::HealIcon => AssetSlot::HealIcon,
        }
    }

    pub const fn icon(kind: SpellKind) -> Option<Self> {
        match kind {
            SpellKind::Fireball => Some(Self::FireballIcon),
            SpellKind::Heal => Some(Self::HealIcon),
            _ => None,
        }
    }
}

impl AssetSlot {
    /// Look up roles with a compiled runtime consumer. Packages may also declare
    /// their own sprite or audio slots, for example a HUD font selected by its manifest.
    pub fn compiled(id: &SemanticId) -> Option<Self> {
        if let Some(event) = SemanticAudioEvent::from_id(id) {
            return Some(Self::AudioSample(event));
        }
        if let Some(role) = SpellSpriteRole::ALL
            .into_iter()
            .find(|role| role.as_str() == id.as_str())
        {
            return Some(role.asset_slot());
        }
        if let Some(name) = id.as_str().strip_prefix("presentation.creature.")
            .and_then(|name| name.strip_suffix(".sprite"))
            .and_then(crate::CampaignSpriteRole::creature)
            .filter(|kind| kind.supports_standalone_placement())
        {
            return Some(Self::CreatureSprite(name));
        }
        Some(match id.as_str() {
            "presentation.creature.dragon.part.sprite" => Self::DragonBody,
            "presentation.projectile.dragon_fireball.sprite" => Self::DragonFireball,
            "presentation.creature.firefly.attack" => Self::FireflyAttack,
            "presentation.projectile.firefly_fireball.sprite" => Self::FireflyFireball,
            "presentation.creature.skeleton.attack" => Self::SkeletonAttack,
            "presentation.projectile.skeleton_arrow.sprite" => Self::SkeletonArrow,
            "presentation.creature.archer.attack" => Self::ArcherAttack,
            "presentation.projectile.archer_arrow.sprite" => Self::ArcherArrow,
            "presentation.effect.death_burst.sprite" => Self::DeathBurst,
            "presentation.effect.impact.sprite" => Self::ImpactEffect,
            "presentation.effect.water_splash.sprite" => Self::WaterSplash,
            "presentation.switch.area_entry.sprite" => Self::AreaEntrySwitch,
            "presentation.scenery.stone.sprite" => Self::Stone,
            "presentation.scenery.secret_portal.sprite" => Self::SecretPortal,
            "presentation.building.house.sprite" => Self::House,
            "presentation.item.mana_sphere.sprite" => Self::ManaSphere,
            "presentation.sky.backdrop" => Self::SkyBackdrop,
            name if name
                .strip_prefix("presentation.")
                .and_then(|s| s.strip_suffix(".sprite"))
                .is_some_and(|s| s.starts_with("class.") && SemanticId::parse(s).is_ok()) =>
            {
                Self::CreatureClassSprite
            }
            name => {
                let tile = name
                    .strip_prefix("presentation.terrain.material_")?
                    .strip_suffix(".texture")?;
                let material: u8 = tile.parse().ok()?;
                if material >= INDEXED_MATERIAL_COUNT || tile != material.to_string() {
                    return None;
                }
                Self::TerrainTexture(material)
            }
        })
    }

    pub(crate) fn resolve(id: &SemanticId, manifest: &AuthoredWorldManifest) -> Result<Self> {
        let sprite = manifest.presentation.sprites.iter().any(|b| b.slot == *id);
        let sound = manifest.presentation.sounds.iter().any(|b| b.slot == *id);
        let error =
            |reason| DefinitionError::new(DefinitionErrorCode::TypeMismatch, id.as_str(), reason);
        let slot = match Self::compiled(id) {
            Some(Self::TerrainTexture(material))
                if !manifest.materials.material_ids.contains(&material) =>
            {
                return Err(error("texture material is absent from this package"));
            }
            Some(Self::SkyBackdrop) if manifest.environment == EnvironmentProfile::Cave => {
                return Err(error("a cave has no sky backdrop"));
            }
            Some(slot) => slot,
            None if id.as_str().starts_with("presentation.terrain.material_") => {
                return Err(error(
                    "terrain texture needs a canonical material index in 0..152",
                ));
            }
            None if sprite => Self::PackageSprite,
            None if sound => Self::PackageAudio,
            None => return Err(error("unknown presentation slot")),
        };
        if sprite && slot.kind() != AuthoredAssetKind::IndexedSprite
            || sound && slot.kind() != AuthoredAssetKind::PcmWave
        {
            return Err(error(
                "presentation slot bound to an incompatible artifact kind",
            ));
        }
        Ok(slot)
    }

    pub(crate) fn require_capability(self, registry: &CompiledCapabilityRegistry) -> Result<()> {
        let name = match self.kind() {
            AuthoredAssetKind::IndexedSprite => "engine.presentation.indexed_asset",
            AuthoredAssetKind::PcmWave => "engine.audio.semantic_asset",
        };
        registry.require_all(&[RequiredCapability {
            id: SemanticId::parse(name)?,
            exact_version: 1,
        }])
    }

    pub(crate) fn kind(self) -> AuthoredAssetKind {
        match self {
            Self::AudioSample(_) | Self::CampaignSpellAudio(_) | Self::CampaignBankSample(_) | Self::PackageAudio => AuthoredAssetKind::PcmWave,
            _ => AuthoredAssetKind::IndexedSprite,
        }
    }

    pub(crate) fn validate_image(
        self,
        id: &SemanticId,
        image: &IndexedPresentationAsset,
    ) -> Result<()> {
        if self == Self::FireballIcon {
            if image.width > 64 || image.height > 64 || image.frame_count != 1 {
                return Err(DefinitionError::new(
                    DefinitionErrorCode::TypeMismatch,
                    id.as_str(),
                    "spell icon requires one indexed image no larger than 64 by 64",
                ));
            }
            return Ok(());
        }
        let side = match self {
            Self::TerrainTexture(_) => 32,
            Self::SkyBackdrop => 256,
            _ => return Ok(()),
        };
        if (image.width, image.height, image.frame_count) != (side, side, 1) {
            return Err(DefinitionError::new(
                DefinitionErrorCode::TypeMismatch,
                id.as_str(),
                format!("slot requires one {side} by {side} indexed image"),
            ));
        }
        Ok(())
    }
}

fn invalid(path: &str, reason: impl Into<String>) -> DefinitionError {
    DefinitionError::new(DefinitionErrorCode::InvalidSchema, path, reason)
}

impl HudDefinition {
    pub(crate) fn validate_font(&self, image: Option<&IndexedPresentationAsset>) -> Result<()> {
        match (
            &self.font_glyphs,
            self.glyph_width,
            self.glyph_height,
            image,
        ) {
            (None, None, None, _) => Ok(()),
            (Some(glyphs), Some(width), Some(height), Some(image))
                if width > 0
                    && height > 0
                    && !glyphs.is_empty()
                    && glyphs.is_ascii()
                    && glyphs
                        .bytes()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == glyphs.len()
                    && glyphs
                        .len()
                        .checked_mul(usize::from(width))
                        .is_some_and(|n| n <= usize::from(image.width))
                    && height <= image.height =>
            {
                Ok(())
            }
            _ => Err(invalid(
                "world.presentation.hud",
                "invalid font glyph layout",
            )),
        }
    }
}

pub(crate) fn validate_rebindings(
    definition: &GameDefinition,
    manifest: &AuthoredWorldManifest,
    edits: &AuthoredWorldEdits,
) -> Result<()> {
    if edits.asset_bindings.is_empty() {
        return Ok(());
    }
    let hud: Option<HudDefinition> = manifest
        .presentation
        .hud
        .as_ref()
        .map(|id| {
            let bytes = definition
                .artifact_payload(id.as_str())
                .ok_or_else(|| invalid(id.as_str(), "HUD bytes missing"))?;
            serde_json::from_slice(bytes)
                .map_err(|e| invalid(id.as_str(), format!("invalid HUD definition: {e}")))
        })
        .transpose()?;
    for (slot, artifact) in &edits.asset_bindings {
        let role = AssetSlot::resolve(slot, manifest)?;
        let required = role.kind();
        if let Some(import) = edits.imported_assets.get(artifact) {
            if import.kind != required {
                return Err(invalid(slot.as_str(), "asset kind does not match slot"));
            }
        } else {
            let references = match required {
                AuthoredAssetKind::IndexedSprite => &manifest.presentation.sprites,
                AuthoredAssetKind::PcmWave => &manifest.presentation.sounds,
            };
            if !references
                .iter()
                .any(|binding| &binding.artifact == artifact)
            {
                return Err(invalid(
                    slot.as_str(),
                    "unknown or incompatible retained artifact",
                ));
            }
        }
        let font = hud
            .as_ref()
            .filter(|hud| hud.font_sprite.as_ref() == Some(slot));
        if matches!(role, AssetSlot::TerrainTexture(_) | AssetSlot::SkyBackdrop | AssetSlot::FireballIcon) || font.is_some() {
            let (bytes, dependencies) = if let Some(import) = edits.imported_assets.get(artifact) {
                (import.bytes.as_slice(), &[][..])
            } else {
                let node = definition
                    .artifacts()
                    .iter()
                    .find(|node| node.id == artifact.as_str())
                    .ok_or_else(|| invalid(artifact.as_str(), "retained image is missing"))?;
                (
                    definition
                        .artifact_payload(&node.id)
                        .ok_or_else(|| invalid(&node.id, "image bytes missing"))?,
                    node.dependencies.as_slice(),
                )
            };
            let image = IndexedPresentationAsset::parse_and_validate(
                bytes,
                dependencies,
                artifact.as_str(),
            )?;
            role.validate_image(slot, &image)?;
            if let Some(hud) = font {
                hud.validate_font(Some(&image))?;
            }
        }
    }
    Ok(())
}

pub(crate) fn authored_slot_id(slot: &SemanticId) -> SemanticId {
    if slot.as_str() == crate::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID {
        SemanticId::parse(SemanticAudioEvent::FireballLaunch.as_str()).expect("static semantic event")
    } else {
        slot.clone()
    }
}

/// Current artifact bound to an authored slot. Optional roles can be bound for
/// the first time in the same transaction that imports the new artifact.
#[derive(Clone, Debug, serde::Serialize)]
pub struct AuthoredAssetBinding {
    pub id: SemanticId,
    pub artifact_kind: AuthoredAssetKind,
    pub effective_artifact_id: Option<SemanticId>,
}

impl GameDefinition {
    pub fn authored_asset_binding(&self, id: &SemanticId) -> Option<AuthoredAssetBinding> {
        let edits = self.authored_world_edits()?;
        let manifest: AuthoredWorldManifest = serde_json::from_slice(
            self.artifact_payload(crate::authored_world::WORLD_MANIFEST_ARTIFACT)?,
        )
        .ok()?;
        let slot = authored_slot_id(id);
        let role = AssetSlot::resolve(&slot, &manifest).ok()?;
        let artifact = edits.asset_bindings.get(&slot).or_else(|| {
            manifest
                .presentation
                .sprites
                .iter()
                .chain(&manifest.presentation.sounds)
                .find(|binding| binding.slot == slot)
                .map(|binding| &binding.artifact)
        });
        Some(AuthoredAssetBinding {
            id: id.clone(),
            artifact_kind: role.kind(),
            effective_artifact_id: artifact.cloned(),
        })
    }
}
