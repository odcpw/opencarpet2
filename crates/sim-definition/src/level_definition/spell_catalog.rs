//! Stable spell identities shared by campaign and standalone content.

use crate::SemanticId;
use serde::{Deserialize, Serialize};

macro_rules! spell_catalog {
    ($($kind:ident => ($key:literal, $name:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
        pub enum SpellKind {
            $(#[serde(rename = $key)] $kind),+
        }

        impl SpellKind {
            pub const ALL: [Self; 26] = [$(Self::$kind),+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$kind => $key),+
                }
            }

            #[must_use]
            pub const fn semantic_name(self) -> &'static str {
                match self {
                    $(Self::$kind => concat!("spell.", $key)),+
                }
            }

            #[must_use]
            pub const fn display_name(self) -> &'static str {
                match self {
                    $(Self::$kind => $name),+
                }
            }
        }
    };
}

// Preserve the enum order used by existing authored loadout and save visitors.
spell_catalog! {
    Fireball => ("fireball", "Fireball"),
    Possession => ("possession", "Possession"),
    Castle => ("castle", "Castle"),
    Speed => ("speed", "Speed"),
    Morph => ("morph", "Morph"),
    Heal => ("heal", "Heal"),
    Shield => ("shield", "Shield"),
    Rebound => ("rebound", "Rebound"),
    Lightning => ("lightning", "Lightning"),
    Meteor => ("meteor", "Meteor"),
    Teleport => ("teleport", "Teleport"),
    Invisibility => ("invisibility", "Invisibility"),
    BeyondSight => ("beyond_sight", "Beyond Sight"),
    StealMana => ("steal_mana", "Steal Mana"),
    Duel => ("duel", "Duel"),
    Tremor => ("tremor", "Tremor"),
    Crater => ("crater", "Crater"),
    Earthquake => ("earthquake", "Earthquake"),
    Volcano => ("volcano", "Volcano"),
    SummonArmy => ("summon_army", "Summon Army"),
    GravityWell => ("gravity_well", "Gravity Well"),
    Whirlwind => ("whirlwind", "Whirlwind"),
    FoolsMana => ("fools_mana", "Fool's Mana"),
    MagicMine => ("magic_mine", "Magic Mine"),
    Alliance => ("alliance", "Alliance"),
    CaveIn => ("cave_in", "Cave In"),
}

impl SpellKind {
    #[must_use]
    pub fn semantic_id(self) -> SemanticId {
        SemanticId::parse(self.semantic_name()).expect("static semantic spell identity")
    }

    pub fn from_semantic_id(id: &SemanticId) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.semantic_name() == id.as_str())
    }

    /// Bounds for the tier's numeric effect payload. Mode selectors and
    /// product identities retain their separately owned rules.
    pub const fn maximum_published_power(self, tier: u8) -> Option<u16> {
        if tier > 2 {
            return None;
        }
        match self {
            Self::Heal => Some(100),
            Self::StealMana if tier == 2 => Some(100),
            // The basic Possession delivery uses a fixed radius. Its tiered
            // counterpart squares a radius expressed in 256-unit tiles.
            Self::Possession if tier > 0 => Some(181),
            Self::Fireball | Self::Lightning | Self::Meteor
            | Self::StealMana | Self::Tremor | Self::Crater
            | Self::Earthquake | Self::Volcano | Self::GravityWell | Self::Whirlwind
            | Self::FoolsMana | Self::Alliance | Self::CaveIn => Some(i16::MAX as u16),
            _ => None,
        }
    }

    pub const fn maximum_standalone_published_power(self, tier: u8) -> Option<u16> {
        match self {
            Self::Fireball => self.maximum_published_power(tier),
            Self::Heal if tier == 0 => self.maximum_published_power(tier),
            _ => None,
        }
    }

    /// Standalone loadouts require a live holder implementation in that world.
    #[must_use]
    pub const fn has_standalone_holder(self) -> bool {
        matches!(self, Self::Fireball | Self::Heal)
    }
}

/// Explicit per-tier prices for the local original campaign participant.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SpellManaCosts(std::collections::BTreeMap<SpellKind, [Option<i32>; 3]>);

impl SpellManaCosts {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, spell: SpellKind, tier: u8) -> Option<i32> {
        self.0
            .get(&spell)?
            .get(usize::from(tier))
            .copied()
            .flatten()
    }

    pub fn prices(&self) -> impl Iterator<Item = (SpellKind, u8, i32)> + '_ {
        self.0.iter().flat_map(|(&spell, tiers)| {
            tiers
                .iter()
                .enumerate()
                .filter_map(move |(tier, price)| price.map(|price| (spell, tier as u8, price)))
        })
    }

    pub(crate) fn set(&mut self, spell: SpellKind, tier: u8, cost: i32) -> Result<(), String> {
        if tier > 2 || cost < 0 {
            return Err("spell tier must be 0..=2 and mana cost must be nonnegative".into());
        }
        self.0.entry(spell).or_default()[usize::from(tier)] = Some(cost);
        Ok(())
    }

    pub(crate) fn verify(&self) -> Result<(), String> {
        if self.0.values().any(|tiers| {
            tiers.iter().all(Option::is_none) || tiers.iter().flatten().any(|cost| *cost < 0)
        }) {
            return Err("invalid published spell mana costs".into());
        }
        Ok(())
    }
}

pub(crate) fn spell_price_target(spell: SpellKind, tier: u8) -> SemanticId {
    SemanticId::parse(&format!("{}.tier{tier}.mana_cost", spell.semantic_name()))
        .expect("static spell semantic target")
}

pub(crate) fn spell_price_target_value(
    costs: &SpellManaCosts,
    id: &SemanticId,
) -> Option<crate::SemanticValue> {
    let (name, tier) = id
        .as_str()
        .strip_suffix(".mana_cost")?
        .rsplit_once(".tier")?;
    let tier: u8 = tier.parse().ok()?;
    let spell = SpellKind::from_semantic_id(&SemanticId::parse(name).ok()?)?;
    if tier > 2 || spell_price_target(spell, tier) != *id {
        return None;
    }
    Some(costs.get(spell, tier).map_or(
        crate::SemanticValue::Structured(serde_json::Value::Null),
        |cost| crate::SemanticValue::Integer(i64::from(cost)),
    ))
}


/// Mission-wide per-tier effect payloads. These apply to existing and
/// newly constructed holders independently of participant ownership.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SpellPowers(std::collections::BTreeMap<SpellKind, [Option<u16>; 3]>);

impl SpellPowers {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, spell: SpellKind, tier: u8) -> Option<u16> {
        self.0.get(&spell)?.get(usize::from(tier)).copied().flatten()
    }

    pub fn tiers(&self, spell: SpellKind) -> Option<[Option<u16>; 3]> {
        self.0.get(&spell).copied()
    }

    pub fn powers(&self) -> impl Iterator<Item = (SpellKind, u8, u16)> + '_ {
        self.0.iter().flat_map(|(&spell, tiers)| {
            tiers.iter().enumerate().filter_map(move |(tier, power)| {
                power.map(|power| (spell, tier as u8, power))
            })
        })
    }

    pub(crate) fn validate(spell: SpellKind, tier: u8, power: u16) -> Result<(), String> {
        let max = spell.maximum_published_power(tier)
            .ok_or_else(|| format!("{} has no configurable power for tier {tier}", spell.display_name()))?;
        if power > max {
            return Err(format!(
                "{} tier {tier} power must be 0..={max}",
                spell.display_name(),
            ));
        }
        Ok(())
    }

    pub(crate) fn set(&mut self, spell: SpellKind, tier: u8, power: u16) -> Result<(), String> {
        Self::validate(spell, tier, power)?;
        self.0.entry(spell).or_default()[usize::from(tier)] = Some(power);
        Ok(())
    }

    pub(crate) fn verify(&self) -> Result<(), String> {
        if self.0.values().any(|tiers| tiers.iter().all(Option::is_none)) {
            return Err("published spell power contains an empty tier list".into());
        }
        for (spell, tier, power) in self.powers() {
            Self::validate(spell, tier, power)?;
        }
        Ok(())
    }
}

pub(crate) fn spell_power_target(spell: SpellKind, tier: u8) -> SemanticId {
    SemanticId::parse(&format!("{}.tier{tier}.power", spell.semantic_name()))
        .expect("static spell semantic target")
}

pub(crate) fn spell_power_target_value(
    powers: &SpellPowers,
    id: &SemanticId,
) -> Option<(SpellKind, u8, crate::SemanticValue)> {
    let (name, tier) = id.as_str().strip_suffix(".power")?.rsplit_once(".tier")?;
    let tier: u8 = tier.parse().ok()?;
    let spell = SpellKind::from_semantic_id(&SemanticId::parse(name).ok()?)?;
    spell.maximum_published_power(tier)?;
    if spell_power_target(spell, tier) != *id {
        return None;
    }
    let value = powers.get(spell, tier).map_or(
        crate::SemanticValue::Structured(serde_json::Value::Null),
        |power| crate::SemanticValue::Integer(i64::from(power)),
    );
    Some((spell, tier, value))
}
