//! Authoritative world systems, independent of campaign session orchestration.

pub(crate) mod effects;
#[cfg(feature = "mc2")]
pub(crate) mod fields;
#[cfg(feature = "mc2")]
pub(crate) mod items;
pub mod portals;
pub(crate) mod rng;
#[cfg(feature = "mc2")]
pub(crate) mod scenery;
pub(crate) mod terrain;

pub mod mana;

#[cfg(feature = "mc2")]
pub mod settlement;

pub const SOURCE_DISABLED_FLAG: u32 = 0x0000_0400;
pub(crate) const SOURCE_FADING_FLAG: u32 = 0x0000_2000;
