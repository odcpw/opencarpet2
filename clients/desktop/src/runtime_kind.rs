//! Runtime discrimination and authored indexed-frame handoff.
//! Draft against Secret's proposed additive C ABI; not linked or verified.
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeKind {
    Mc2,
    Authored,
}

impl RuntimeKind {
    /// Old MC2 identity packets predate the discriminator and remain valid.
    pub fn from_identity(identity: &Value) -> Result<Self, String> {
        match identity.get("package_kind") {
            None | Some(Value::Null) => Ok(Self::Mc2),
            Some(Value::String(kind)) if kind == "mc2" => Ok(Self::Mc2),
            Some(Value::String(kind)) if kind == "authored" => Ok(Self::Authored),
            Some(other) => Err(format!("unsupported runtime package kind {other}")),
        }
    }
}

unsafe extern "C" {
    fn mc_game_runtime_indexed_frame_copy_v1(
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
        indices: *mut u8,
        indices_capacity: u32,
        palette: *mut u8,
        palette_capacity: u32,
        out_indices: *mut u32,
        out_palette: *mut u32,
    ) -> i32;
}

/// Copy one guarded indexed frame. The engine owns terrain, actor ordering,
/// palette and camera; this method has no MC2 asset assumptions.
pub fn authored_indexed_frame(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    tick: u64,
    indices: &mut [u8],
    palette: &mut [u8],
) -> Result<(), String> {
    if indices.len() != 320 * 200 || palette.len() != 256 * 3 {
        return Err("authored indexed output must be 320x200 with a 256-colour RGB palette".into());
    }
    let (mut written, mut colors) = (0_u32, 0_u32);
    // SAFETY: both arrays are writable for their declared capacities and the
    // generation/tick are forwarded to the engine's guard.
    let status = unsafe {
        mc_game_runtime_indexed_frame_copy_v1(
            handle,
            runtime_generation,
            session_generation,
            tick,
            indices.as_mut_ptr(),
            indices.len() as u32,
            palette.as_mut_ptr(),
            palette.len() as u32,
            &mut written,
            &mut colors,
        )
    };
    if status != 0 {
        return Err(format!("authored indexed frame status {status}"));
    }
    if written != 64_000 || colors != 768 {
        return Err("authored indexed frame returned incomplete output".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_supported_runtime_kinds_are_admitted() {
        assert_eq!(
            RuntimeKind::from_identity(&json!({})).unwrap(),
            RuntimeKind::Mc2
        );
        assert_eq!(
            RuntimeKind::from_identity(&json!({"package_kind":"authored"})).unwrap(),
            RuntimeKind::Authored
        );
        assert!(RuntimeKind::from_identity(&json!({"package_kind":"unknown"})).is_err());
    }
}
