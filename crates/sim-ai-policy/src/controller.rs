//! Human-paced bot controller. The caller owns and supplies simulation RNG.
use crate::{ACTION_HEADS, ACTION_LOGITS, OBS_DIM, QuantizedMlpPolicy, quantized::select_actions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sim_input::PlayerCommand;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiPersonality {
    AggressiveDuelist,
    CastleRusher,
    CoopWingman,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiSkillTier {
    Apprentice,
    Sorcerer,
    Archmage,
}
impl AiSkillTier {
    #[must_use]
    pub const fn frame_skip(self) -> u8 {
        match self {
            Self::Apprentice => 4,
            Self::Sorcerer => 3,
            Self::Archmage => 2,
        }
    }
    #[must_use]
    pub const fn temperature_q8(self) -> u16 {
        match self {
            Self::Apprentice => 384,
            Self::Sorcerer => 256,
            Self::Archmage => 128,
        }
    }
}

/// Head indices: coast/accelerate/decelerate; neutral/negative/positive;
/// roll and pitch bins -128,-96,-64,-32,0,32,64,96,127; cast off/on;
/// spell op 0=none, 1..=26=select spell UI slot 0..=25, 27=cast selected.
/// Selection uses opcode 40, as in the campaign input adapter.
///
/// # Errors
/// Returns an error if an index is outside its action head.
///
/// # Panics
/// Panics only if a validated spell slot cannot fit in an input byte.
pub fn action_to_command(action: [usize; 7]) -> Result<PlayerCommand, String> {
    if action.iter().zip(ACTION_HEADS).any(|(&a, n)| a >= n) {
        return Err("action index out of range".into());
    }
    let axes = [-128, -96, -64, -32, 0, 32, 64, 96, 127];
    let mut flags: u8 = [0, 1, 2][action[0]] | [0, 4, 8][action[1]];
    flags |= if action[4] == 1 { 0x10 } else { 0 };
    flags |= if action[5] == 1 { 0x20 } else { 0 };
    flags |= if action[6] == 27 { 0x40 } else { 0 };
    Ok(PlayerCommand {
        opcode: if (1..=26).contains(&action[6]) { 40 } else { 0 },
        argument_1: if (1..=26).contains(&action[6]) {
            i8::try_from(action[6] - 1).expect("slot fits")
        } else {
            0
        },
        roll: axes[action[2]],
        pitch: axes[action[3]],
        flags: flags.cast_signed(),
        ..PlayerCommand::default()
    })
}

/// Offset of the 4 X-Wing style squad order one-hot flags inside `objective[12]` (`[708..720]`).
pub const SQUAD_ORDER_OBS_OFFSET: usize = 716;

/// X-Wing style wingman squad orders encoded into `obs[716..720]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SquadOrder {
    #[default]
    None,
    /// Cover/escort the player, peel aggro, and Heal-revive when downed.
    Escort,
    /// Sweep loose mana spheres and feed/upgrade the shared castle.
    GatherMana,
    /// Focus-fire hostiles near the player's target / crosshair.
    AttackTarget,
    /// Patrol and protect the allied castle from raiders and monsters.
    DefendCastle,
}

impl SquadOrder {
    /// Writes the active order as a 4-element one-hot vector into `obs[716..720]` (`0` or `127`).
    pub fn apply_to_obs_q8(self, obs: &mut [i8; OBS_DIM]) {
        obs[SQUAD_ORDER_OBS_OFFSET..SQUAD_ORDER_OBS_OFFSET + 4].fill(0);
        match self {
            Self::None => {}
            Self::Escort => obs[SQUAD_ORDER_OBS_OFFSET] = 127,
            Self::GatherMana => obs[SQUAD_ORDER_OBS_OFFSET + 1] = 127,
            Self::AttackTarget => obs[SQUAD_ORDER_OBS_OFFSET + 2] = 127,
            Self::DefendCastle => obs[SQUAD_ORDER_OBS_OFFSET + 3] = 127,
        }
    }

    /// Writes the active order as a 4-element one-hot vector into `obs[716..720]` (`0.0` or `1.0`).
    pub fn apply_to_obs_f32(self, obs: &mut [f32; OBS_DIM]) {
        obs[SQUAD_ORDER_OBS_OFFSET..SQUAD_ORDER_OBS_OFFSET + 4].fill(0.0);
        match self {
            Self::None => {}
            Self::Escort => obs[SQUAD_ORDER_OBS_OFFSET] = 1.0,
            Self::GatherMana => obs[SQUAD_ORDER_OBS_OFFSET + 1] = 1.0,
            Self::AttackTarget => obs[SQUAD_ORDER_OBS_OFFSET + 2] = 1.0,
            Self::DefendCastle => obs[SQUAD_ORDER_OBS_OFFSET + 3] = 1.0,
        }
    }

    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Escort => 1,
            Self::GatherMana => 2,
            Self::AttackTarget => 3,
            Self::DefendCastle => 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AiBotController {
    policy: QuantizedMlpPolicy,
    tier: AiSkillTier,
    order: SquadOrder,
    remaining: u8,
    action: Option<[usize; 7]>,
    roll: i8,
    pitch: i8,
}
impl AiBotController {
    #[must_use]
    pub fn new(policy: QuantizedMlpPolicy, tier: AiSkillTier) -> Self {
        Self {
            policy,
            tier,
            order: SquadOrder::None,
            remaining: 0,
            action: None,
            roll: 0,
            pitch: 0,
        }
    }
    pub fn set_squad_order(&mut self, order: SquadOrder) {
        if self.order != order {
            self.order = order;
            // Re-evaluate promptly on the next tick when the player issues a new squad order.
            self.remaining = 0;
        }
    }
    #[must_use]
    pub const fn squad_order(&self) -> SquadOrder {
        self.order
    }
    /// Advances one simulation tick. `rng` is consumed only when a decision is made.
    /// Any newly invalid held action triggers an immediate masked decision.
    ///
    /// # Errors
    /// Returns an error if any action head is entirely masked.
    ///
    /// # Panics
    /// Panics only if the controller's validated action state is invalid.
    pub fn step(
        &mut self,
        obs: &[i8; OBS_DIM],
        mask: &[bool; ACTION_LOGITS],
        rng: [u32; 7],
    ) -> Result<PlayerCommand, String> {
        let mut offset = 0;
        let valid = self.action.is_some_and(|action| {
            ACTION_HEADS.iter().enumerate().all(|(i, &len)| {
                let ok = mask[offset + action[i]];
                offset += len;
                ok
            })
        });
        let decision = self.remaining == 0 || !valid;
        if decision {
            let logits = if self.order == SquadOrder::None {
                self.policy.forward_q8(obs)
            } else {
                let mut conditioned = *obs;
                self.order.apply_to_obs_q8(&mut conditioned);
                self.policy.forward_q8(&conditioned)
            };
            self.action = Some(select_actions(
                &logits,
                mask,
                self.tier.temperature_q8(),
                rng,
            )?);
            self.remaining = self.tier.frame_skip();
        }
        self.remaining -= 1;
        let mut cmd = action_to_command(self.action.expect("decision selected"))?;
        // Smooth axes on every tick, including between decisions.
        self.roll = smooth(self.roll, cmd.roll);
        self.pitch = smooth(self.pitch, cmd.pitch);
        cmd.roll = self.roll;
        cmd.pitch = self.pitch;
        // A selection is a one-shot event, while movement and cast remain held.
        if !decision && cmd.opcode == 40 {
            cmd.opcode = 0;
            cmd.argument_1 = 0;
        }
        Ok(cmd)
    }
    /// Hashes the policy and all state that influences future output.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"sim-ai-controller/v1\0");
        self.policy.hash_into(&mut h);
        h.update([
            match self.tier {
                AiSkillTier::Apprentice => 0,
                AiSkillTier::Sorcerer => 1,
                AiSkillTier::Archmage => 2,
            },
            self.order.tag(),
            self.remaining,
            self.roll.to_le_bytes()[0],
            self.pitch.to_le_bytes()[0],
        ]);
        match self.action {
            Some(action) => {
                h.update([1]);
                for a in action {
                    h.update((a as u64).to_le_bytes());
                }
            }
            None => h.update([0]),
        }
        h.finalize().into()
    }
}
fn smooth(current: i8, target: i8) -> i8 {
    let delta = i16::from(target) - i16::from(current);
    let step = if delta == 0 {
        0
    } else if delta.abs() < 4 {
        delta.signum()
    } else {
        delta / 4
    };
    i8::try_from(i16::from(current) + step).expect("bounded by endpoints")
}
