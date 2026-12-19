//! Package-present creature-family behavior modules.

#[cfg(feature = "mc2")]
pub(crate) mod worm;

pub(crate) mod authored;
pub(crate) mod dragon;
pub(crate) mod firefly;

pub mod goat;

pub(crate) mod archer;
pub(crate) mod bee;
#[cfg(feature = "mc2")]
pub(crate) mod creature_10;
#[cfg(feature = "mc2")]
pub(crate) mod creature_15;
#[cfg(feature = "mc2")]
pub(crate) mod creature_16;
#[cfg(feature = "mc2")]
pub(crate) mod creature_17;
#[cfg(feature = "mc2")]
pub(crate) mod creature_18;
#[cfg(feature = "mc2")]
pub(crate) mod creature_21;
#[cfg(feature = "mc2")]
pub(crate) mod creature_22;
#[cfg(feature = "mc2")]
pub(crate) mod creature_23;
pub(crate) mod creature_24;
#[cfg(feature = "mc2")]
pub(crate) mod creature_25;
#[cfg(feature = "mc2")]
pub(crate) mod creature_26;
#[cfg(feature = "mc2")]
pub(crate) mod creature_27;
#[cfg(feature = "mc2")]
pub(crate) mod creature_28;
#[cfg(feature = "mc2")]
pub(crate) mod morph;
pub(crate) mod player_lifecycle;
#[cfg(feature = "mc2")]
pub(crate) mod raw_lifecycle;
pub(crate) mod proximity;
#[cfg(feature = "mc2")]
pub(crate) mod rival_wizards;
#[cfg(feature = "mc2")]
pub mod settlements;
pub(crate) mod skeleton;
#[cfg(feature = "mc2")]
pub(crate) mod spider;
#[cfg(feature = "mc2")]
pub(crate) mod stage_route;
#[cfg(feature = "mc2")]
mod target_rows;
