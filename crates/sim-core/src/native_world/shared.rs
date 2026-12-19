//! Simulation types used by independently authored games.
use crate::{
    FlightProfile, FlightWorld, Position, angle_distance,
    combat::collision::CollisionTarget,
    heading_for_positions,
    mc2_terrain::{interpolate_cave, interpolate_ground, material_mask},
    world::mana::MANA_SPHERE_SEARCH_OFFSETS,
    world::mana::ManaSphere,
};
mod world_types;
pub use world_types::*;
pub(crate) mod campaign_shared_families;
pub(crate) mod countdown_switch;
pub mod creatures;
mod guided_projectile;
pub(crate) mod mana_sphere;
pub(crate) mod summon_army;
pub(crate) use guided_projectile::centre as guided_projectile_centre;
#[path = "economy/projectile_targets.rs"]
mod projectile_targets;
use crate::world::SOURCE_DISABLED_FLAG as ENTITY_DRAW_DISABLED_BIT;
pub(crate) use crate::world::rng::next_rng16;
pub(crate) use crate::world::terrain::cave_features;
pub use creatures::{
    archer::{ArcherProjectile, ArcherRuntime},
    authored::{ImportedCreature, ImportedCreatureRuntime},
    dragon::{AuthoredDragonPart, AuthoredDragonRuntime},
    firefly::AuthoredFireflyRuntime,
};
pub(crate) use projectile_targets::FireballCollisionTarget;
use std::fmt;
mod splash;
use crate::spells::castle::source::CastleBuildFootprint;
pub use splash::AuthoredModel5WaterSplashSource;
