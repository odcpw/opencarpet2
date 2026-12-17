//! The JSONL wire contract is shared by both package adapters.
use super::*;
use sim_core::authored_world::PackageSetKind;
use sim_core::game_definition::RuntimeFlowDefinition;
use sim_core::game_runtime::RuntimeIdentity;

pub(super) fn describe(
    identity: RuntimeIdentity,
    flow: Option<&RuntimeFlowDefinition>,
    kind: Option<PackageSetKind>,
) -> Value {
    let mut description = json!({
        "transport": capabilities(), "runtime_contract": GAME_RUNTIME_CONTRACT,
        "session_contract": GAME_SESSION_CONTRACT,
        "flow": flow,
        "identity": identity,
        "package_kind": kind.map(|kind| match kind { PackageSetKind::Authored => "authored", PackageSetKind::Mc2 => "mc2" }),
        "wire": {"request": {"contract": CONTRACT, "id": "client request ID (1..128 bytes)",
            "command": {"operation": "identity"}},
            "runtime_guard": {"runtime_id": "identity.runtime_id", "generation": "identity.generation"},
            "session_guard": {"session_id": "identity.session.session_id", "generation": "identity.session.generation", "expected_tick": "identity.session.tick"},
            "integer_identity_encoding": "unsigned decimal strings"},
        "operations": {
            "discover": {}, "identity": {},
            "open": {"guard": "runtime_guard", "packages": [{"package": "installed package path", "authored_workspace": "optional publication workspace"}],
                "result": "Loading. Omit packages with a game manifest or a previously bound resolver"},
            "open_pending": {"guard": "runtime_guard", "result": "Playing; resolver selects the pending semantic level"},
            "snapshot": {"session_guard": "session_guard", "limit": "1..100, default 100", "cursor": "optional returned next_cursor",
                "result": "authoritative player pose/motion/vitals, objectives, acquired spell IDs/tiers/costs/readiness and paged presentation entities"},
            "actors": {"session_guard": "session_guard", "limit": "1..100, default 100",
                "offset": "start at 0; continue with value.next_offset and the same session guard",
                "kind_source": "actor kind IDs are returned in each guarded page",
                "result": "guarded page of current semantic actor lifetimes"},
            "presentation_asset": {"session_guard":"session_guard","semantic_id":"sprite slot or observed asset ID"},
            "objectives": {"session_guard": "session_guard", "maximum_stages": MAX_OBJECTIVE_STAGES,
                "result": "guarded campaign objective progress and definition-bound conditions and statuses"},
            "economy": {"session_guard": "session_guard", "limit": "1..100, default 100",
                "offset": "start at 0; continue with value.next_offset and the same session guard",
                "result": "guarded page of current economy lifetimes"},
            "terrain_window": {"session_guard": "session_guard",
                "x": "origin tile column", "y": "origin tile row",
                "width": "tile count", "height": "tile count",
                "grid_side": TERRAIN_GRID_SIDE, "maximum_window_side": MAX_TERRAIN_WINDOW_SIDE,
                "wraps": false, "result": "guarded row-major terrain samples"},
            "describe": {"limit": "1..100, default 100", "cursor": "optional returned next_cursor", "result": "semantic catalog descriptors; effective values when a session is bound"},
            "events": {"session_guard": "session_guard", "cursor": "decimal string, initially 0",
                "limit": "1..100"},
            "step": {"guard": "runtime_guard", "session_guard": "session_guard", "input": GameCommand::default(), "ticks": 1},
            "pause": {"guard": "runtime_guard"}, "resume": {"guard": "runtime_guard"},
            "paused_frame": {"guard": "runtime_guard", "session_guard": "session_guard"},
            "completion": {"session_guard": "session_guard"},
            "accept_transition": {"guard": "runtime_guard", "session_guard": "session_guard"},
            "campaign_menu": {"guard": "runtime_guard", "input": {"action": "dismiss_results | select_mission | start_mission | reset_campaign | return_title | unlock_all_missions", "level_id": "select_mission only: semantic ID from campaign_menu.available_levels"}},
            "save": {"guard": "runtime_guard",
                "session_guard": "required in Playing or Paused; omit for a campaign map, results or retained Title",
                "path": "new world or campaign map save; existing files refused"},
            "save_replay": {"guard": "runtime_guard", "session_guard": "same as save", "path": "new development replay; existing files refused"},
            "load": {"guard": "runtime_guard", "path": "existing save file", "packages": "same schema and binding rules as open"},
            "close": {"guard": "runtime_guard", "session_guard": "session_guard", "result": "releases the active mission and reports the resulting runtime identity"},
            "shutdown": {"guard": "runtime_guard", "result": "drops runtime/resolver and exits; EOF also releases ownership"}
        },
        "game_command": {
            "longitudinal": ["coast", "accelerate", "decelerate"],
            "lateral": ["neutral", "negative", "positive"],
            "roll_axis": "i8", "pitch_axis": "i8", "look_yaw": "i16", "look_pitch": "i16",
            "cast_left": "bool", "cast_right": "bool", "cast_selected": "bool",
            "recenter": "bool", "full_stop": "bool",
            "select_spell": "optional acquired ID from snapshot.observation.value.player_spells; validated by the authoritative backend",
            "assign_spell": {"spell_id":"acquired ID","tier":"unlocked tier (u8)","hand":"left | right","holder_actor":"optional decimal ID"},
            "mark_spell": {"spell_id":"acquired ID","hand":"none | left | right","holder_actor":"optional decimal ID"},
            "cycle_marked_spell": {"hand":"left | right","direction":"next | previous"},
            "omitted_fields": "GameCommand defaults", "unknown_fields": "rejected"
        }
    });
    if kind != Some(PackageSetKind::Authored) {
        let package = &mut description["operations"]["open"]["packages"][0];
        package["owner_cache"] = json!("optional MC2 owner cache path");
        package["gameplay_cache_path"] = json!("optional MC2 shared gameplay cache path");
    }
    match kind {
        Some(PackageSetKind::Mc2) => {
            let operations = &mut description["operations"];
            operations["actors"]["kinds"] =
                json!(Mc2CampaignBackend::actor_page_kinds().collect::<Vec<_>>());
            operations["events"]["economy_event_payloads"] = json!(ECONOMY_EVENT_IDS);
            operations["economy"]["kinds"] = json!(["castle", "collector", "mana_sphere"]);
            let command = &mut description["game_command"];
            command["cast_left_held"] = json!("bool, physical left button remains held");
            command["cast_right_held"] = json!("bool, physical right button remains held");
            command["abandon_action"] = json!([
                "toggle_gameplay_map",
                "open_abandon_confirmation",
                "confirm_abandon",
                "cancel_abandon_confirmation",
                "open_spell_menu",
                "close_spell_menu",
                "show_player_information",
                "hide_player_information",
                "close_gameplay_menus"
            ]);
            command["steering_observation"] = json!(
                "optional pair of IEEE-754 f32 bit patterns (u32) for pre-quantization roll and pitch"
            );
            command["recover_player"] = json!("bool, request player recovery");
            command["surrender_player"] = json!("bool, request player surrender");
            command["remove_castle_stage"] = json!("bool, remove one linked Castle stage");
            command["show_objective"] = json!("bool, keep the current objective visible");
            command["elapsed_centiseconds"] = json!("u32, elapsed source clock input");
        }
        Some(PackageSetKind::Authored) => {
            description["operations"]["economy"]["kinds"] = json!(["mana_sphere"]);
            description["operations"]["snapshot"]["additional_result"] = json!("authored_state");
        }
        None => {}
    }
    description
}
