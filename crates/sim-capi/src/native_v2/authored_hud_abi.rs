//! Guarded publication of the active authored HUD and its bound font asset.
use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_runtime_authored_hud_json_v1(
    handle: u64,
    runtime_generation: u64,
    session_generation: u64,
    expected_tick: u64,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        with_authored_runtime(handle, |record| {
            if record.runtime.identity().generation != runtime_generation {
                return Err(AbiError::new(
                    MC_STATUS_GENERATION_MISMATCH,
                    "stale HUD runtime generation",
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
            let (hud, font) = session.backend().hud_presentation();
            let spell_icon = session
                .backend()
                .spell_icon_presentation()
                .map(|(spell, image)| serde_json::json!({"spell": spell, "image": image}));
            let observation = session.backend().render_observation();
            let objective_id = observation.objective_progress.current_objective.as_ref();
            let objective_text =
                objective_id.and_then(|id| hud.and_then(|hud| hud.objective_text.get(id.as_str())));
            super::super::game_session_abi::write_json(
                &serde_json::json!({
                    "contract": "authored-hud-presentation/v1", "hud": hud, "font": font,
                    "spell_icon": spell_icon, "spells": observation.player_spells,
                    "vitals": observation.player_vitals,
                    "objective_id": objective_id, "objective_text": objective_text,
                }),
                buffer,
                capacity,
                out_length,
            )
        })
    })
}
