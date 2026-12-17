//! Creature families and the properties used by their constructors and behavior.

use serde::{Deserialize, Serialize};

mod archer;
pub use archer::{ARCHER_CLASS_PROPERTIES, ArcherClassProperties};
mod bee;
pub use bee::{BEE_CLASS_PROPERTIES, BeeClassProperties};
mod castle_defender;
pub use castle_defender::{CASTLE_DEFENDER_CLASS_PROPERTIES, CastleDefenderClassProperties};
mod creature_17;
pub use creature_17::{CREATURE17_CLASS_PROPERTIES, Creature17ClassProperties};
mod creature_18;
pub use creature_18::{CREATURE18_CLASS_PROPERTIES, Creature18ClassProperties};
mod creature_21;
pub use creature_21::{CREATURE21_CLASS_PROPERTIES, Creature21ClassProperties};
mod creature_22;
pub use creature_22::{CREATURE22_CLASS_PROPERTIES, Creature22ClassProperties};
mod creature_23;
pub use creature_23::{CREATURE23_CLASS_PROPERTIES, Creature23ClassProperties};
mod creature_24;
pub use creature_24::{CREATURE24_CLASS_PROPERTIES, Creature24ClassProperties};
mod creature_26;
pub use creature_26::{CREATURE26_CLASS_PROPERTIES, Creature26ClassProperties};
mod creature_27;
pub use creature_27::{CREATURE27_CLASS_PROPERTIES, Creature27ClassProperties};
mod creature_28;
pub use creature_28::{CREATURE28_CLASS_PROPERTIES, Creature28ClassProperties};
mod cymmerian;
pub use cymmerian::{CYMMERIAN_CLASS_PROPERTIES, CymmerianClassProperties};
mod dragon;
pub use dragon::{DRAGON_CLASS_PROPERTIES, DragonClassProperties};
mod final_boss;
pub use final_boss::{FINAL_BOSS_CLASS_PROPERTIES, FinalBossClassProperties};
mod firefly;
pub use firefly::{FIREFLY_CLASS_PROPERTIES, FireflyClassProperties};
mod goat;
pub use goat::{GoatClassProperties, GOAT_CLASS_PROPERTIES};
mod settlements;
pub use settlements::{
    BUILDER_CLASS_PROPERTIES, SettlementClassProperties, TRADER_CLASS_PROPERTIES,
    VILLAGER_CLASS_PROPERTIES,
};
mod skeleton;
pub use skeleton::{SKELETON_CLASS_PROPERTIES, SkeletonClassProperties};
mod spider;
pub use spider::{SPIDER_CLASS_PROPERTIES, SpiderClassProperties};
mod worm;
pub use worm::{WORM_PROPERTIES, WormProperties};
mod wyvern;
pub use wyvern::{WYVERN_CLASS_PROPERTIES, WyvernClassProperties};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CreatureKind {
    Dragon,
    Goat,
    Bee,
    Worm,
    Archer,
    CastleDefender,
    Skeleton,
    Builder,
    Villager,
    Trader,
    Wyvern,
    #[serde(rename = "creature_17")]
    Creature17,
    #[serde(rename = "creature_18")]
    Creature18,
    #[serde(rename = "creature_26")]
    Creature26,
    #[serde(rename = "creature_27")]
    Creature27,
    Cymmerian,
    Firefly,
    Spider,
    #[serde(rename = "creature_22")]
    Creature22,
    #[serde(rename = "creature_23")]
    Creature23,
    #[serde(rename = "creature_24")]
    Creature24,
    FinalBoss,
    #[serde(rename = "creature_21")]
    Creature21,
    #[serde(rename = "creature_28")]
    Creature28,
}

impl CreatureKind {
    /// Creature families with a production lifecycle in an owner-free world.
    pub const fn supports_standalone_placement(self) -> bool {
        matches!(self, Self::Goat | Self::Bee | Self::Archer | Self::Skeleton | Self::Firefly
            | Self::Dragon | Self::Creature24)
    }

    /// Slots occupied by the ordinary constructor in an MC2 hosted placement.
    pub const fn hosted_slot_cost(self) -> usize {
        match self {
            Self::Goat | Self::Bee | Self::Archer | Self::Skeleton | Self::Firefly
            | Self::Spider | Self::Trader | Self::Wyvern | Self::Creature17 | Self::Creature18
            | Self::Creature21 | Self::Creature23 | Self::Creature24 | Self::Cymmerian
            | Self::Creature26 | Self::Creature28 | Self::Builder | Self::Villager
            | Self::CastleDefender | Self::FinalBoss => 1,
            Self::Dragon => 1 + DRAGON_CLASS_PROPERTIES.part_spacing.len(),
            Self::Worm => 1 + WORM_PROPERTIES.body_count,
            Self::Creature22 => 1 + (CREATURE22_CLASS_PROPERTIES.default_length as usize & !1),
            Self::Creature27 => CREATURE27_CLASS_PROPERTIES.roots_require_free_slots,
        }
    }

    /// Default maximum life of the ordinary constructor's root actor.
    #[must_use]
    pub const fn constructor_max_life(self) -> u32 {
        match self {
            Self::Dragon => DRAGON_CLASS_PROPERTIES.max_life as u32,
            Self::Goat => GOAT_CLASS_PROPERTIES.max_life as u32,
            Self::Bee => BEE_CLASS_PROPERTIES.max_life as u32,
            Self::Worm => WORM_PROPERTIES.max_life as u32,
            Self::Archer => ARCHER_CLASS_PROPERTIES.max_life as u32,
            Self::CastleDefender => CASTLE_DEFENDER_CLASS_PROPERTIES.max_life,
            Self::Skeleton => SKELETON_CLASS_PROPERTIES.max_life as u32,
            Self::Builder => BUILDER_CLASS_PROPERTIES.max_life as u32,
            Self::Villager => VILLAGER_CLASS_PROPERTIES.max_life as u32,
            Self::Trader => TRADER_CLASS_PROPERTIES.max_life as u32,
            Self::Wyvern => WYVERN_CLASS_PROPERTIES.max_life as u32,
            Self::Creature17 => CREATURE17_CLASS_PROPERTIES.max_life as u32,
            Self::Creature18 => CREATURE18_CLASS_PROPERTIES.max_life as u32,
            Self::Creature26 => CREATURE26_CLASS_PROPERTIES.max_life as u32,
            Self::Creature27 => CREATURE27_CLASS_PROPERTIES.root_max_life as u32,
            Self::Cymmerian => CYMMERIAN_CLASS_PROPERTIES.max_life as u32,
            Self::Firefly => FIREFLY_CLASS_PROPERTIES.max_life as u32,
            Self::Spider => SPIDER_CLASS_PROPERTIES.max_life as u32,
            Self::Creature22 => CREATURE22_CLASS_PROPERTIES.max_life as u32,
            Self::Creature23 => CREATURE23_CLASS_PROPERTIES.max_life as u32,
            Self::Creature24 => CREATURE24_CLASS_PROPERTIES.max_life as u32,
            Self::FinalBoss => FINAL_BOSS_CLASS_PROPERTIES.max_life as u32,
            Self::Creature21 => CREATURE21_CLASS_PROPERTIES.max_life as u32,
            Self::Creature28 => CREATURE28_CLASS_PROPERTIES.maximum_life as u32,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dragon => "dragon",
            Self::Goat => "goat",
            Self::Bee => "bee",
            Self::Worm => "worm",
            Self::Archer => "archer",
            Self::CastleDefender => "castle_defender",
            Self::Skeleton => "skeleton",
            Self::Builder => "builder",
            Self::Villager => "villager",
            Self::Trader => "trader",
            Self::Wyvern => "wyvern",
            Self::Creature17 => "creature_17",
            Self::Creature18 => "creature_18",
            Self::Creature26 => "creature_26",
            Self::Creature27 => "creature_27",
            Self::Cymmerian => "cymmerian",
            Self::Firefly => "firefly",
            Self::Spider => "spider",
            Self::Creature22 => "creature_22",
            Self::Creature23 => "creature_23",
            Self::Creature24 => "creature_24",
            Self::FinalBoss => "final_boss",
            Self::Creature21 => "creature_21",
            Self::Creature28 => "creature_28",
        }
    }
}

/// Whether the shared runtime has a complete production, damage, hide, and
/// following-pass cleanup lifecycle for this authored creature family.
#[must_use]
pub const fn supports_complete_creature_lifecycle(kind: CreatureKind) -> bool {
    matches!(
        kind,
        CreatureKind::Bee
            | CreatureKind::Dragon
            | CreatureKind::Goat
            | CreatureKind::Archer
            | CreatureKind::Firefly
            | CreatureKind::Skeleton
            | CreatureKind::Spider
            | CreatureKind::Wyvern
            | CreatureKind::Creature17
            | CreatureKind::Creature18
            | CreatureKind::Creature21
            | CreatureKind::Creature22
            | CreatureKind::Creature23
            | CreatureKind::Cymmerian
            | CreatureKind::Creature26
            | CreatureKind::Creature24
            | CreatureKind::Creature28
    )
}

/// Whether a package-present creature placement can be rebound to the shared
/// runtime carrier without claiming that family as an objective-absence target.
#[must_use]
pub const fn supports_authorable_creature_placement(kind: CreatureKind) -> bool {
    supports_complete_creature_lifecycle(kind)
        || matches!(
            kind,
            CreatureKind::FinalBoss
                | CreatureKind::Worm
                | CreatureKind::Villager
                | CreatureKind::Trader
        )
}

/// Largest authored maximum-life value supported by the family's ordinary
/// constructor and damage carrier.
#[must_use]
pub const fn creature_max_life_upper_bound(kind: CreatureKind) -> Option<u32> {
    match kind {
        CreatureKind::Bee
        | CreatureKind::Archer
        | CreatureKind::CastleDefender
        | CreatureKind::Creature22
        | CreatureKind::Creature23
        | CreatureKind::Creature24
        | CreatureKind::FinalBoss
        | CreatureKind::Creature21
        | CreatureKind::Creature28
        | CreatureKind::Dragon
        | CreatureKind::Firefly
        | CreatureKind::Goat
        | CreatureKind::Skeleton
        | CreatureKind::Spider
        | CreatureKind::Trader
        | CreatureKind::Villager
        | CreatureKind::Builder
        | CreatureKind::Worm
        | CreatureKind::Wyvern
        | CreatureKind::Creature17
        | CreatureKind::Creature18
        | CreatureKind::Creature26
        | CreatureKind::Creature27
        | CreatureKind::Cymmerian => Some(i32::MAX as u32),
    }
}
