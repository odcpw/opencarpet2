use super::castle_construction::*;
use super::castle_projectile::*;
use super::castle_terrain::*;
use super::possession::*;
use super::projectile_targets::*;
use crate::native_world::tests::level_two_fixture_path;
use crate::native_world::*;

mod fixtures;
use fixtures::*;

mod castle_actions;
mod castle_auxiliaries;
mod castle_collection;
mod castle_construction;
mod castle_projectile;
mod combat_traces;
mod fireball;
mod mana;
mod possession;
mod runtime_integration;
