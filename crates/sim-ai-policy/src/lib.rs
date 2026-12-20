//! Deterministic integer inference and bot control for the flying-carpet engine.
#![forbid(unsafe_code)]

pub mod ai_mod;
pub mod controller;
pub mod format;
pub mod lut;
pub mod quantized;

pub use ai_mod::{AiModManifest, AiModPolicyEntry, AiModRole, LoadedAiMod, load_ai_mod_dir};
pub use controller::{
    AiBotController, AiPersonality, AiSkillTier, SQUAD_ORDER_OBS_OFFSET, SquadOrder,
    action_to_command,
};
pub use format::{JsonPolicyCheckpoint, from_carpetai_bytes, from_json_bytes};
pub use quantized::{
    QuantizedLinear, QuantizedMlpPolicy, greedy_masked, quantize_obs_f32_to_i8, sample_masked,
};

pub const OBS_DIM: usize = 1587;
pub const ACTION_HEADS: [usize; 7] = [3, 3, 9, 9, 2, 2, 28];
pub const ACTION_LOGITS: usize = 56;
pub const POLICY_MAGIC: [u8; 4] = *b"CPAI";
pub const POLICY_VERSION: u8 = 1;
