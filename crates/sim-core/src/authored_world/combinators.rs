//! Deterministic, order-independent declarative combination matching.
use sim_definition::spell_combinator::{
    CombinatorElement, SpellCombinatorCatalog, SpellCombinatorRecipe,
};

/// `last_trigger_tick` is specific to the matched recipe; a missing value means ready.
pub fn evaluate_spell_combinator(
    catalog: &SpellCombinatorCatalog,
    first: CombinatorElement,
    second: CombinatorElement,
    tick: u64,
    last_trigger_tick: Option<u64>,
) -> Option<&SpellCombinatorRecipe> {
    let mut inputs = [first, second];
    inputs.sort();
    let recipe = catalog.0.iter().find(|recipe| {
        let mut pair = recipe.inputs;
        pair.sort();
        pair == inputs
    })?;
    if last_trigger_tick.is_some_and(|last| {
        tick.checked_sub(last)
            .is_none_or(|elapsed| elapsed < u64::from(recipe.cooldown_ticks))
    }) {
        return None;
    }
    Some(recipe)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_world_combinators_match_and_enforce_cooldowns() {
        use CombinatorElement::*;
        let c = SpellCombinatorCatalog::iconic();
        c.validate().unwrap();
        for (a, b, id) in [
            (FireWall, Whirlwind, "fire_tornado"),
            (Freeze, Meteor, "shatter_nova"),
            (Lightning, Water, "arc_storm"),
            (Lightning, Rain, "arc_storm_rain"),
            (Shield, Heal, "sanctuary_pulse"),
        ] {
            let r = evaluate_spell_combinator(&c, a, b, 100, None).unwrap();
            assert_eq!(r.id, id);
            assert_eq!(Some(r), evaluate_spell_combinator(&c, b, a, 100, None));
            assert!(evaluate_spell_combinator(&c, a, b, 100, Some(100)).is_none());
            assert!(evaluate_spell_combinator(&c, a, b, 99, Some(100)).is_none());
            assert!(
                evaluate_spell_combinator(&c, a, b, 100 + u64::from(r.cooldown_ticks), Some(100))
                    .is_some()
            );
        }
        assert!(evaluate_spell_combinator(&c, Heal, Meteor, 100, None).is_none());
    }
}
