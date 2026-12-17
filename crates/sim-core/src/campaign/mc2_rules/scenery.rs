//! MC2 scenery source behavior and parameters.

pub const TREE_CLASS: u8 = 2;
pub const TREE_MODEL: u8 = 0;
pub const TREE_LIVE_ACTION: u8 = 0;
pub const TREE_DYING_ACTION: u8 = 1;
pub const TREE_DEAD_ACTION: u8 = 2;
pub const TREE_RENDER_INDEX_A: u16 = 83;
pub const TREE_RENDER_INDEX_B: u16 = 84;
pub const TREE_BASE_TMAP_A: u16 = 75;
pub const TREE_BASE_TMAP_B: u16 = 87;
pub const TREE_DEAD_RENDER_INDEX_A: u16 = 226;
pub const TREE_DEAD_RENDER_INDEX_B: u16 = 227;
pub const TREE_DEAD_BASE_TMAP_A: u16 = 178;
pub const TREE_DEAD_BASE_TMAP_B: u16 = 179;
pub const TREE_RENDER_MODE: u8 = 0;
pub const TREE_LOGICAL_HEIGHT: u16 = 400;
pub const TREE_COLLISION_HALF_WIDTH: i16 = 426;
pub const TREE_COLLISION_VERTICAL_OFFSET: i16 = 400;
pub const TREE_COLLISION_HALF_HEIGHT: i16 = 400;
pub const TREE_LIFE: i32 = 300;
pub(crate) const TREE_STUMP_LIFE_THRESHOLD: i32 = 60;

/// The two original live tree particles each have a matching burnt stump.
pub(crate) fn stump_particle(live: u16) -> Option<u16> {
    match live {
        TREE_RENDER_INDEX_A => Some(TREE_DEAD_RENDER_INDEX_A),
        TREE_RENDER_INDEX_B => Some(TREE_DEAD_RENDER_INDEX_B),
        _ => None,
    }
}
pub const TREE_DISCARDED_LIFE_RANGE: u16 = 5_000;
pub const STONE_CLASS: u8 = 2;
pub const STONE_MODEL: u8 = 1;
pub const STONE_ACTION: u8 = 3;
pub const STONE_RENDER_INDEX: u16 = 79;
pub const STONE_BASE_TMAP: u16 = 78;
pub const STONE_RENDER_MODE: u8 = 0;
pub const STONE_LOGICAL_HEIGHT: u16 = 250;
pub const STONE_COLLISION_HALF_WIDTH: i16 = 121;
pub const STONE_COLLISION_VERTICAL_OFFSET: i16 = 250;
pub const STONE_COLLISION_HALF_HEIGHT: i16 = 250;
pub const CHECKPOINT_EMITTER_CLASS: u8 = 10;
pub const CHECKPOINT_EMITTER_MODEL: u8 = 59;
pub const CHECKPOINT_EMITTER_ACTION: u8 = 64;
pub const CHECKPOINT_EMITTER_MIN_LIFE: i32 = 800;
pub const CHECKPOINT_SMOKE_CLASS: u8 = 10;
pub const CHECKPOINT_SMOKE_MODEL: u8 = 13;
pub const CHECKPOINT_SMOKE_ACTION: u8 = 13;
pub const CHECKPOINT_SMOKE_LIFE: i16 = 32;
pub const CHECKPOINT_SMOKE_BASE_TMAP: u16 = 57;
pub const CHECKPOINT_SMOKE_FIRST_RENDER_INDEX: u16 = 67;
pub const CHECKPOINT_SMOKE_LAST_RENDER_INDEX: u16 = 74;
pub const CHECKPOINT_SMOKE_RENDER_MODE: u8 = 21;
