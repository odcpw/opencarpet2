//! Standalone, fixed-tick flying-carpet skirmishes for headless training.

pub mod action;
pub mod arena;
pub mod obs;
pub mod reward;
pub mod teacher;
pub mod vec_env;

pub use action::{ACTION_HEADS, ACTION_LOGITS, FactoredAction};
pub use arena::{ArenaConfig, Biome, Mode, PerceptionConfig, SkirmishArena, StepOutcome};
pub use obs::OBS_DIM;
pub use reward::RewardProfile;
pub use teacher::ScriptedTeacher;
pub use vec_env::{BatchOutput, VecEnv};

/// Invalid inputs are rejected before any arena in a batch can advance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EnvError(pub(crate) &'static str);

impl std::fmt::Display for EnvError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for EnvError {}
