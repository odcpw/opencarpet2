//! Morph's controlled creature selections and owner SPELLS.DAT holder rows.

use super::CreatureKind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MorphTierProperties {
    pub day_product: CreatureKind,
    pub night_cave_product: CreatureKind,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MorphProperties {
    pub tiers: [MorphTierProperties; 3],
}

impl MorphProperties {
    pub fn validate(self) -> Result<(), &'static str> {
        for tier in self.tiers {
            if tier.night_cave_product == CreatureKind::Bee {
                return Err("controlled Bee construction requires a Day map");
            }
            for product in [tier.day_product, tier.night_cave_product] {
                if !matches!(
                    product,
                    CreatureKind::Bee
                        | CreatureKind::Firefly
                        | CreatureKind::Cymmerian
                        | CreatureKind::Wyvern
                ) {
                    return Err("Morph product has no controlled creature constructor");
                }
            }
        }
        Ok(())
    }
}

/// Owner SPELLS.DAT family4, including LevelInit's Day-map Bee override.
pub const MORPH_PROPERTIES: MorphProperties = MorphProperties {
    tiers: [
        MorphTierProperties {
            day_product: CreatureKind::Bee,
            night_cave_product: CreatureKind::Firefly,
        },
        MorphTierProperties {
            day_product: CreatureKind::Cymmerian,
            night_cave_product: CreatureKind::Cymmerian,
        },
        MorphTierProperties {
            day_product: CreatureKind::Wyvern,
            night_cave_product: CreatureKind::Wyvern,
        },
    ],
};

/// Physical holder fields from the loaded owner SPELLS.DAT family 4.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MorphSpellTier {
    pub power: u16,
    pub cooldown: u16,
    pub castle_mana_required: i32,
    pub mana_cost: i32,
}

pub const MORPH_SPELL_TIERS: [MorphSpellTier; 3] = [
    MorphSpellTier {
        power: 100,
        cooldown: 201,
        castle_mana_required: 40_000,
        mana_cost: 10_000,
    },
    MorphSpellTier {
        power: 100,
        cooldown: 301,
        castle_mana_required: 120_000,
        mana_cost: 20_000,
    },
    MorphSpellTier {
        power: 100,
        cooldown: 455,
        castle_mana_required: 360_000,
        mana_cost: 40_000,
    },
];
