//! Gameplay owners for Castle, mana and physical spell arena products.

pub(crate) mod carriers;
pub(crate) mod castle_actions;
pub(crate) mod castle_children;
pub(crate) mod castle_construction;
pub(crate) mod castle_defenders;
pub(crate) mod castle_projectile;
pub(crate) mod castle_state;
pub(crate) mod castle_terrain;
pub(crate) mod damage;
pub(crate) mod death;
pub(crate) mod fireball;
pub(crate) mod fireball_state;
pub(crate) mod mana;
pub(crate) mod possession;
pub(crate) mod possession_source;
pub(crate) mod possession_state;
pub(crate) mod projectile_targets;
pub(crate) mod state;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod wind;

#[cfg(test)]
mod tests;
