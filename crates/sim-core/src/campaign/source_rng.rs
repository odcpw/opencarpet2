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

pub(crate) const fn next_rng16(seed: u16) -> u16 {
    seed.wrapping_mul(9_377).wrapping_add(9_439)
}

pub(crate) const fn next_rng32(seed: u32) -> u32 {
    seed.wrapping_mul(9_377).wrapping_add(9_439)
}
