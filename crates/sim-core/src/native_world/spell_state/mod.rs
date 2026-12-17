//! Campaign spell inventory, activation, effects, and progression.

mod activation;
pub(super) use activation::ProjectileLaunch;
mod effects;
mod initialization;
mod participants;
mod pickups;
mod progression;
mod receipt;
pub(super) mod state;
