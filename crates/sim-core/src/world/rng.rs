//! Wrapping per-actor and global random streams.

pub(crate) const fn next_rng16(seed: u16) -> u16 {
    seed.wrapping_mul(9_377).wrapping_add(9_439)
}

pub(crate) const fn next_rng32(seed: u32) -> u32 {
    seed.wrapping_mul(9_377).wrapping_add(9_439)
}
