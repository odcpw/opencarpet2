//! Wrapping MC2 random-number steps for entity and global source streams.


/// Identifies each source-global random draw for ordered trace checks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GlobalRngSite {
    UpdateEntities,
    BuilderSelection,
    Model60Smoke,
    CheckpointSmoke,
    ArcherArrowSound,
    GroundFireSmoke,
}

pub(crate) use crate::world::rng::{next_rng16, next_rng32};
