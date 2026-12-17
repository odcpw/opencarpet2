//! Data-driven spell combination recipes. Multipliers use thousandths.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum CombinatorElement {
    FireWall,
    Whirlwind,
    Freeze,
    Meteor,
    Lightning,
    Water,
    Rain,
    Shield,
    Heal,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SpellCombinatorRecipe {
    pub id: String,
    pub inputs: [CombinatorElement; 2],
    pub cooldown_ticks: u32,
    pub radius_multiplier_milli: u32,
    pub damage_multiplier_milli: u32,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(transparent)]
pub struct SpellCombinatorCatalog(pub Vec<SpellCombinatorRecipe>);

impl SpellCombinatorCatalog {
    pub fn validate(&self) -> Result<(), &'static str> {
        let mut ids = std::collections::BTreeSet::new();
        let mut pairs = std::collections::BTreeSet::new();
        for recipe in &self.0 {
            let mut pair = recipe.inputs;
            pair.sort();
            if recipe.id.is_empty()
                || !ids.insert(&recipe.id)
                || !pairs.insert(pair)
                || recipe.radius_multiplier_milli == 0
                || recipe.damage_multiplier_milli == 0
            {
                return Err("duplicate or invalid combinator recipe");
            }
        }
        Ok(())
    }
    pub fn iconic() -> Self {
        use CombinatorElement::*;
        let make =
            |id: &str, inputs, cooldown_ticks, radius_multiplier_milli, damage_multiplier_milli| {
                SpellCombinatorRecipe {
                    id: id.into(),
                    inputs,
                    cooldown_ticks,
                    radius_multiplier_milli,
                    damage_multiplier_milli,
                }
            };
        Self(vec![
            make("fire_tornado", [FireWall, Whirlwind], 90, 1500, 1750),
            make("shatter_nova", [Freeze, Meteor], 120, 1600, 2000),
            make("arc_storm", [Lightning, Water], 90, 1800, 1500),
            make("arc_storm_rain", [Lightning, Rain], 90, 1800, 1500),
            make("sanctuary_pulse", [Shield, Heal], 120, 1500, 1000),
        ])
    }
}
