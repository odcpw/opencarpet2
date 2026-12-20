//! Spell behavior owners, independent of the MC2 numeric dispatch tables.

#[cfg(feature = "mc2")]
pub mod cave;
pub mod castle;
#[cfg(feature = "mc2")]
pub mod disasters;
pub mod directional;
#[cfg(feature = "mc2")]
pub mod gravity_well;
#[cfg(feature = "mc2")]
pub(crate) mod late;
pub mod support;
#[cfg(feature = "mc2")]
pub mod whirlwind;

pub mod fireball;

pub mod possession;

pub mod speed;
