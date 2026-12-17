use serde::{Deserialize, Serialize};

/// Final encounter actor construction. Source selectors and sprite bindings
/// remain in its MC2 adapter.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FinalBossClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
}

/// Pinned sub_4BD00: NewEvent leaves mana at zero.
pub const FINAL_BOSS_CLASS_PROPERTIES: FinalBossClassProperties = FinalBossClassProperties {
    max_life: 300_000,
    initial_mana: 0,
};
