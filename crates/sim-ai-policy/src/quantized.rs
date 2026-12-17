//! Quantized dense layers. Weights are row-major, one row per output.
use crate::{ACTION_HEADS, ACTION_LOGITS, OBS_DIM, controller::AiPersonality, lut::EXP_LUT_U16};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuantizedLinear {
    pub in_dim: usize,
    pub out_dim: usize,
    pub weights: Vec<i8>,
    pub bias: Vec<i32>,
    pub scale_q16: i32,
}

/// Construct via `new` to validate dimensions and accumulator bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuantizedMlpPolicy {
    layers: Vec<QuantizedLinear>,
}

impl QuantizedMlpPolicy {
    /// Reject malformed layers and any bias/dimension that could overflow an i32 accumulator.
    ///
    /// # Errors
    /// Returns an error for malformed dimensions, scales, or unsafe accumulator bounds.
    pub fn new(layers: Vec<QuantizedLinear>) -> Result<Self, String> {
        if layers.is_empty() || layers.len() > usize::from(u8::MAX) {
            return Err("layer count must be 1..=255".into());
        }
        let mut expected = OBS_DIM;
        for layer in &layers {
            if layer.in_dim != expected
                || layer.in_dim == 0
                || layer.out_dim == 0
                || layer.in_dim > u32::MAX as usize
                || layer.out_dim > u32::MAX as usize
                || layer.in_dim.checked_mul(layer.out_dim) != Some(layer.weights.len())
                || layer.bias.len() != layer.out_dim
                || layer.scale_q16 < 0
            {
                return Err("invalid layer shape or scale".into());
            }
            // i8 products can reach 16384; this bound is conservative for hidden ReLU values.
            let bound = i64::try_from(layer.in_dim).map_err(|_| "layer too large")? * 16_384;
            if layer
                .bias
                .iter()
                .any(|&bias| i64::from(bias).abs() + bound > i64::from(i32::MAX))
            {
                return Err("layer may overflow an i32 accumulator".into());
            }
            expected = layer.out_dim;
        }
        if expected != ACTION_LOGITS {
            return Err("invalid output dimension".into());
        }
        Ok(Self { layers })
    }

    #[must_use]
    pub fn layers(&self) -> &[QuantizedLinear] {
        &self.layers
    }

    /// Integer-only forward pass; final logits are the unscaled i32 accumulators.
    ///
    /// # Panics
    /// Panics only if the validated policy invariants are violated.
    #[must_use]
    pub fn forward_q8(&self, obs_q8: &[i8; OBS_DIM]) -> [i32; ACTION_LOGITS] {
        let mut input = obs_q8.to_vec();
        for layer in &self.layers[..self.layers.len() - 1] {
            let mut output = Vec::with_capacity(layer.out_dim);
            for (weights, &bias) in layer.weights.chunks_exact(layer.in_dim).zip(&layer.bias) {
                let acc = dot(weights, &input, bias);
                let scaled = (i64::from(acc) * i64::from(layer.scale_q16)) >> 16;
                output.push(i8::try_from(scaled.clamp(0, 127)).expect("clamped"));
            }
            input = output;
        }
        let layer = self.layers.last().expect("validated nonempty");
        let mut result = [0; ACTION_LOGITS];
        for ((out, weights), &bias) in result
            .iter_mut()
            .zip(layer.weights.chunks_exact(layer.in_dim))
            .zip(&layer.bias)
        {
            *out = dot(weights, &input, bias);
        }
        result
    }

    /// Stable untrained fallback. Its small seeded weights vary by personality.
    ///
    /// # Panics
    /// Panics if the fixed built-in architecture fails validation.
    #[must_use]
    pub fn builtin_seed_policy(personality: AiPersonality) -> Self {
        let mut state = match personality {
            AiPersonality::AggressiveDuelist => 0x1234_5678_u32,
            AiPersonality::CastleRusher => 0x2345_6789,
            AiPersonality::CoopWingman => 0x3456_789a,
        };
        let layers = [(OBS_DIM, 128), (128, 128), (128, ACTION_LOGITS)]
            .into_iter()
            .map(|(input, output)| {
                let weights = (0..input * output)
                    .map(|_| {
                        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        i8::try_from((state >> 24) % 7).expect("small") - 3
                    })
                    .collect();
                QuantizedLinear {
                    in_dim: input,
                    out_dim: output,
                    weights,
                    bias: vec![0; output],
                    scale_q16: 4096,
                }
            })
            .collect();
        Self::new(layers).expect("built-in dimensions are valid")
    }

    pub(crate) fn hash_into(&self, hash: &mut Sha256) {
        hash.update((self.layers.len() as u64).to_le_bytes());
        for layer in &self.layers {
            hash.update((layer.in_dim as u64).to_le_bytes());
            hash.update((layer.out_dim as u64).to_le_bytes());
            hash.update(layer.scale_q16.to_le_bytes());
            for &w in &layer.weights {
                hash.update(w.to_le_bytes());
            }
            for &b in &layer.bias {
                hash.update(b.to_le_bytes());
            }
        }
    }
}

fn dot(weights: &[i8], input: &[i8], bias: i32) -> i32 {
    weights
        .iter()
        .zip(input)
        .fold(bias, |acc, (&w, &x)| acc + i32::from(w) * i32::from(x))
}

/// Quantize normalized observations by 127, rounding halfway away from zero;
/// NaN becomes zero and infinities saturate. This is the only floating-point bridge.
#[must_use]
#[allow(clippy::cast_possible_truncation)] // Clamping makes the conversion intentional and bounded.
pub fn quantize_obs_f32_to_i8(obs: &[f32; OBS_DIM]) -> [i8; OBS_DIM] {
    obs.map(|x| {
        if x.is_nan() {
            0
        } else {
            (x.clamp(-1.0, 1.0) * 127.0).round() as i8
        }
    })
}

/// Masked argmax with lowest-index tie breaking. An empty/all-masked head is an error.
///
/// # Errors
/// Returns an error for mismatched lengths or an entirely masked head.
pub fn greedy_masked(logits: &[i32], mask: &[bool]) -> Result<usize, String> {
    if logits.len() != mask.len() {
        return Err("mask length mismatch".into());
    }
    let mut best: Option<usize> = None;
    for (i, (&value, &valid)) in logits.iter().zip(mask).enumerate() {
        if valid && best.is_none_or(|b| value > logits[b]) {
            best = Some(i);
        }
    }
    best.ok_or_else(|| "all actions masked".into())
}

/// Sample weights exp(-delta / temperature), approximated at 1/16 intervals.
/// `temperature_q8` uses 256 for temperature 1. No implicit RNG is used.
///
/// # Errors
/// Returns an error for mismatched lengths or an entirely masked head.
///
/// # Panics
/// Panics only if the bounded integer calculations violate their invariants.
pub fn sample_masked(
    logits: &[i32],
    mask: &[bool],
    temperature_q8: u16,
    rng_u32: u32,
) -> Result<usize, String> {
    let best = greedy_masked(logits, mask)?;
    if temperature_q8 == 0 {
        return Ok(best);
    }
    let mut weights = Vec::with_capacity(logits.len());
    let mut total = 0_u64;
    for (&value, &valid) in logits.iter().zip(mask) {
        let weight = if valid {
            let delta = i64::from(logits[best]) - i64::from(value);
            let index = usize::try_from((delta * 4096 / i64::from(temperature_q8)).min(255))
                .expect("bounded");
            u64::from(EXP_LUT_U16[index])
        } else {
            0
        };
        weights.push(weight);
        total += weight;
    }
    let mut ticket =
        u64::try_from((u128::from(rng_u32) * u128::from(total)) >> 32).expect("ticket below total");
    for (i, weight) in weights.into_iter().enumerate() {
        if ticket < weight {
            return Ok(i);
        }
        ticket -= weight;
    }
    unreachable!("positive best weight")
}

/// Decode all seven independent heads using one explicit RNG word per head.
///
/// # Errors
/// Returns an error if any head has no valid action.
pub fn select_actions(
    logits: &[i32; ACTION_LOGITS],
    mask: &[bool; ACTION_LOGITS],
    temperature_q8: u16,
    rng: [u32; 7],
) -> Result<[usize; 7], String> {
    let mut actions = [0; 7];
    let mut offset = 0;
    for (head, &len) in ACTION_HEADS.iter().enumerate() {
        actions[head] = sample_masked(
            &logits[offset..offset + len],
            &mask[offset..offset + len],
            temperature_q8,
            rng[head],
        )?;
        offset += len;
    }
    Ok(actions)
}
