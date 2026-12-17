//! CPAI v1: header, JSON metadata, SHA-256 of the entire payload, then payload.
//! The payload is a u8 layer count followed by each layer's u32 LE input and
//! output dimensions, i32 LE Q16 scale, row-major i8 weights and i32 LE biases.
use crate::{POLICY_MAGIC, POLICY_VERSION, QuantizedLinear, QuantizedMlpPolicy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JsonPolicyCheckpoint {
    pub metadata: Value,
    pub layers: Vec<QuantizedLinear>,
}

impl JsonPolicyCheckpoint {
    /// # Errors
    /// Returns an error for invalid JSON or an invalid policy.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, String> {
        from_json_bytes(bytes)
    }

    /// # Errors
    /// Returns an error if the checkpoint is invalid or too large.
    pub fn to_carpetai_bytes(&self) -> Result<Vec<u8>, String> {
        QuantizedMlpPolicy::new(self.layers.clone())?;
        let metadata = serde_json::to_vec(&self.metadata).map_err(|e| e.to_string())?;
        let metadata_len = u32::try_from(metadata.len()).map_err(|_| "metadata too large")?;
        let mut payload = vec![u8::try_from(self.layers.len()).map_err(|_| "too many layers")?];
        for layer in &self.layers {
            payload.extend_from_slice(
                &u32::try_from(layer.in_dim)
                    .map_err(|_| "input dimension too large")?
                    .to_le_bytes(),
            );
            payload.extend_from_slice(
                &u32::try_from(layer.out_dim)
                    .map_err(|_| "output dimension too large")?
                    .to_le_bytes(),
            );
            payload.extend_from_slice(&layer.scale_q16.to_le_bytes());
            payload.extend(layer.weights.iter().map(|&w| w.to_le_bytes()[0]));
            for bias in &layer.bias {
                payload.extend_from_slice(&bias.to_le_bytes());
            }
        }
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&POLICY_MAGIC);
        bytes.push(POLICY_VERSION);
        bytes.extend_from_slice(&metadata_len.to_le_bytes());
        bytes.extend_from_slice(&metadata);
        bytes.extend_from_slice(&Sha256::digest(&payload));
        bytes.extend_from_slice(&payload);
        Ok(bytes)
    }
}

/// Parse and validate a JSON checkpoint.
///
/// # Errors
/// Returns an error for invalid JSON or an invalid policy.
pub fn from_json_bytes(bytes: &[u8]) -> Result<JsonPolicyCheckpoint, String> {
    let checkpoint: JsonPolicyCheckpoint =
        serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    QuantizedMlpPolicy::new(checkpoint.layers.clone())?;
    Ok(checkpoint)
}

fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8], String> {
    if bytes.len() < len {
        return Err("truncated checkpoint".into());
    }
    let (head, tail) = bytes.split_at(len);
    *bytes = tail;
    Ok(head)
}
fn read_u32(bytes: &mut &[u8]) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        take(bytes, 4)?.try_into().expect("four bytes"),
    ))
}
fn read_i32(bytes: &mut &[u8]) -> Result<i32, String> {
    Ok(i32::from_le_bytes(
        take(bytes, 4)?.try_into().expect("four bytes"),
    ))
}

/// Parse and validate a CPAI checkpoint.
///
/// # Errors
/// Returns an error on invalid, truncated, or corrupt checkpoints.
pub fn from_carpetai_bytes(mut bytes: &[u8]) -> Result<(Value, QuantizedMlpPolicy), String> {
    if take(&mut bytes, 4)? != POLICY_MAGIC {
        return Err("invalid checkpoint magic".into());
    }
    if take(&mut bytes, 1)?[0] != POLICY_VERSION {
        return Err("unsupported checkpoint version".into());
    }
    let meta_len = usize::try_from(read_u32(&mut bytes)?).map_err(|_| "metadata too large")?;
    let metadata = serde_json::from_slice(take(&mut bytes, meta_len)?)
        .map_err(|e| format!("invalid metadata: {e}"))?;
    let checksum = take(&mut bytes, 32)?;
    if Sha256::digest(bytes).as_slice() != checksum {
        return Err("checkpoint payload checksum mismatch".into());
    }
    let count = take(&mut bytes, 1)?[0];
    let mut layers = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let in_dim =
            usize::try_from(read_u32(&mut bytes)?).map_err(|_| "input dimension too large")?;
        let out_dim =
            usize::try_from(read_u32(&mut bytes)?).map_err(|_| "output dimension too large")?;
        let scale_q16 = read_i32(&mut bytes)?;
        let weight_count = in_dim
            .checked_mul(out_dim)
            .ok_or("layer dimensions overflow")?;
        let weights = take(&mut bytes, weight_count)?
            .iter()
            .map(|&w| i8::from_le_bytes([w]))
            .collect();
        let bias_bytes = take(
            &mut bytes,
            out_dim.checked_mul(4).ok_or("bias size overflow")?,
        )?;
        let bias = bias_bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| i32::from_le_bytes(*b))
            .collect();
        layers.push(QuantizedLinear {
            in_dim,
            out_dim,
            weights,
            bias,
            scale_q16,
        });
    }
    if !bytes.is_empty() {
        return Err("trailing checkpoint bytes".into());
    }
    Ok((metadata, QuantizedMlpPolicy::new(layers)?))
}
