//! Guarded semantic audio bytes for authored one-shot events.
use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_authored_audio_available_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    event_sequence: u64,
    out_available: *mut u8,
) -> i32 {
    boundary(|| {
        require_output(out_available, "authored audio out_available")?;
        with_authored_runtime(handle, |record| {
            if record.runtime.identity().generation != runtime_generation {
                return Err(AbiError::new(
                    MC_STATUS_GENERATION_MISMATCH,
                    "stale audio runtime generation",
                ));
            }
            let session = record.session()?;
            let guard = sim_session::SessionGuard {
                session_id: handle,
                generation: session_generation,
                expected_tick,
            };
            let cursor = event_sequence.checked_sub(1).ok_or_else(|| {
                AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "event sequence must be positive",
                )
            })?;
            let page = session
                .events_after(guard, cursor, 1)
                .map_err(|error| match error {
                    sim_session::GameSessionError::Guard(error) => {
                        super::super::game_session_abi::map_guard_error(error)
                    }
                    sim_session::GameSessionError::Backend(error) => {
                        AbiError::new(MC_STATUS_VALIDATION_FAILED, error)
                    }
                })?;
            if page
                .value
                .events
                .first()
                .is_none_or(|event| event.sequence != event_sequence)
            {
                return Err(AbiError::new(
                    MC_STATUS_BOUNDS,
                    "authored audio event is not in the journal",
                ));
            }
            write_output(
                out_available,
                u8::from(session.backend().has_audio_event(event_sequence)),
            );
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_authored_audio_copy_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    event_sequence: u64,
    buffer: *mut u8,
    capacity: u32,
    out_written: *mut u32,
) -> i32 {
    boundary(|| {
        require_output(out_written, "authored audio out_written")?;
        with_authored_runtime(handle, |record| {
            if record.runtime.identity().generation != runtime_generation {
                return Err(AbiError::new(
                    MC_STATUS_GENERATION_MISMATCH,
                    "stale audio runtime generation",
                ));
            }
            let session = record.session()?;
            let guard = sim_session::SessionGuard {
                session_id: handle,
                generation: session_generation,
                expected_tick,
            };
            let audio =
                session
                    .audio_for_event(guard, event_sequence)
                    .map_err(|error| match error {
                        sim_session::GameSessionError::Guard(error) => {
                            super::super::game_session_abi::map_guard_error(error)
                        }
                        sim_session::GameSessionError::Backend(error) => {
                            AbiError::new(MC_STATUS_VALIDATION_FAILED, error)
                        }
                    })?;
            let bytes = session
                .backend()
                .audio_bytes(&audio.value.asset.id)
                .ok_or_else(|| {
                    AbiError::new(
                        MC_STATUS_VALIDATION_FAILED,
                        "authored audio event lost its bound asset",
                    )
                })?;
            let length = u32::try_from(bytes.len())
                .map_err(|_| AbiError::new(MC_STATUS_BOUNDS, "audio asset is too large"))?;
            write_output(out_written, length);
            if capacity < length {
                return Err(AbiError::new(
                    MC_STATUS_BUFFER_TOO_SMALL,
                    "authored audio buffer is too small",
                ));
            }
            if length != 0 && buffer.is_null() {
                return Err(AbiError::new(
                    MC_STATUS_NULL_POINTER,
                    "authored audio output is null",
                ));
            }
            // SAFETY: the caller supplies a writable capacity; no bytes are
            // copied until the guarded event and full extent are validated.
            if length != 0 {
                unsafe {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
                }
            }
            Ok(())
        })
    })
}
