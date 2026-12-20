//! Shared console parsing and guarded playtest mutations.
use super::*;
use sim_core::game_session::console::{ConsoleCommand, complete, parse_command};

#[derive(serde::Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Execute { line: String },
    Complete { prefix: String },
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_session_debug_command_json_v1(
    handle: u64,
    generation: u64,
    request: *const u8,
    length: u32,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        if length > 2048 {
            return Err(AbiError::new(
                MC_STATUS_BOUNDS,
                "Console request exceeds 2048 bytes",
            ));
        }
        let request: Request =
            serde_json::from_str(&utf8_input(request, length, "console request")?)
                .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error.to_string()))?;
        let reply = match request {
            Request::Complete { prefix } => serde_json::json!({ "matches": complete(&prefix) }),
            Request::Execute { line } => {
                match parse_command(&line)
                    .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error))?
                {
                    ConsoleCommand::Debug(command) => {
                        // Validate reply storage before committing a non-idempotent operation.
                        require_output(out_length, "console reply length")?;
                        if buffer.is_null() || capacity < 1024 {
                            write_output(out_length, 1024);
                            return Err(AbiError::new(
                                MC_STATUS_BOUNDS,
                                "Console execution requires a 1024-byte reply buffer",
                            ));
                        }
                        let guard = RuntimeGuard {
                            runtime_id: handle,
                            generation,
                        };
                        let result = with_any_runtime_mut(handle, |runtime| {
                            let reply = match runtime {
                                AnyRuntimeMut::Mc2(record) => {
                                    record.runtime.debug_command(guard, command)
                                }
                                AnyRuntimeMut::Authored(record) => {
                                    record.runtime.debug_command(guard, command)
                                }
                            };
                            reply.map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error))
                        })?;
                        serde_json::json!({ "message": result })
                    }
                    ConsoleCommand::Map(query) => {
                        serde_json::json!({ "action": "map", "value": query })
                    }
                    ConsoleCommand::Visual(preset) => {
                        serde_json::json!({ "action": "visual", "value": preset })
                    }
                    ConsoleCommand::Timescale(scale) => {
                        serde_json::json!({ "action": "timescale", "value": scale })
                    }
                    ConsoleCommand::Boot => serde_json::json!({ "action": "boot" }),
                    ConsoleCommand::Clear => serde_json::json!({ "action": "clear" }),
                    ConsoleCommand::Fps => serde_json::json!({ "action": "fps" }),
                    ConsoleCommand::Help => {
                        serde_json::json!({ "message": sim_core::game_session::console::COMMANDS.join(" · ") })
                    }
                }
            }
        };
        super::super::game_session_abi::write_json(&reply, buffer, capacity, out_length)
    })
}
