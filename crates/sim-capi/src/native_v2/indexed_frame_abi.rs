use super::*;

// Draft additive endpoint. The runtime-kind dispatch helper must retain the
// registry lock until both buffers are written; this authored branch uses the
// same installed session identity as the MCPO observation.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_indexed_frame_copy_v1(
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
) -> i32 {
    boundary(|| {
        require_output(out_indices, "indexed frame out_indices")?;
        require_output(out_palette, "indexed frame out_palette")?;
        with_authored_runtime(handle, |record| {
            let identity = record.runtime.identity();
            if identity.generation != runtime_generation {
                return Err(AbiError::new(
                    MC_STATUS_GENERATION_MISMATCH,
                    "stale frame runtime generation",
                ));
            }
            let session = record.session()?;
            session
                .completion_status(sim_session::SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick,
                })
                .map_err(super::super::game_session_abi::map_guard_error)?;
            let frame = session
                .backend()
                .indexed_frame()
                .map_err(|message| AbiError::new(MC_STATUS_VALIDATION_FAILED, message))?;
            let colors = session.backend().palette_rgb8();
            if frame.len() != 320 * 200 || colors.len() != 256 * 3 {
                return Err(AbiError::new(
                    MC_STATUS_VALIDATION_FAILED,
                    "authored indexed frame dimensions or palette are invalid",
                ));
            }
            write_output(out_indices, 64_000);
            write_output(out_palette, 768);
            if indices_capacity < 64_000 || palette_capacity < 768 {
                return Err(AbiError::new(
                    MC_STATUS_BUFFER_TOO_SMALL,
                    "indexed frame or palette buffer is too small",
                ));
            }
            if indices.is_null() || palette.is_null() {
                return Err(AbiError::new(
                    MC_STATUS_NULL_POINTER,
                    "indexed frame output is null",
                ));
            }
            // SAFETY: callers promise writable output extents; both capacities
            // and the exact producer lengths were validated before either copy.
            unsafe {
                std::ptr::copy_nonoverlapping(frame.as_ptr(), indices, frame.len());
                std::ptr::copy_nonoverlapping(colors.as_ptr(), palette, colors.len());
            }
            Ok(())
        })
    })
}
