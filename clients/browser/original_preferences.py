"""Bind browser-owned preferences to the native runtime and source controls."""

import json

BROWSER_SETTINGS = frozenset((
    "player_name", "keys", "invert_mouse", "mouse_sensitivity",
    "sound_enabled", "sound_volume", "music_enabled", "music_volume",
    "speech_enabled", "show_help", "flight_assistance",
))


def browser_settings(identity):
    current = identity["player_preferences"]["preferences"]
    return {key: current[key] for key in BROWSER_SETTINGS}


def save_browser_settings(native, changes):
    if not isinstance(changes, dict) or not changes or not changes.keys() <= BROWSER_SETTINGS:
        raise ValueError("invalid browser settings")
    identity = native.identity_value
    if changes.keys() == {"invert_mouse"}:
        command = {"operation": "set_mouse_inversion", "inverted": changes["invert_mouse"]}
    else:
        preferences = {**identity["player_preferences"]["preferences"], **changes}
        command = {"operation": "apply", "preferences": preferences}
    payload = json.dumps(command).encode()
    native.check(native.lib.mc_game_runtime_preferences_command_json_v1(
        native.handle, int(identity["generation"]), payload, len(payload)), "save settings")
    native.identity_value = native.identity()


def install_profile(native, handle, profile_dir):
    """Install before bootstrap or replay load, without writing a profile."""
    identity = native.read_json(native.lib.mc_game_runtime_identity_json_v1, handle)
    payload = json.dumps({"operation": "install", "profile_dir": str(profile_dir)},
                         separators=(",", ":")).encode()
    native.check(native.lib.mc_game_runtime_preferences_command_json_v1(
        handle, int(identity["generation"]), payload, len(payload)), "install preferences")


def toggle_speech(native, available):
    if not available:
        raise ValueError("speech recordings are unavailable")
    apply_source_preference(native, {"operation": "source_audio", "action": "speech",
                                     "speech_available": True})


def apply_source_preference(native, command):
    """Let the current native session apply and persist the source control."""
    identity = native.identity_value
    session = identity.get("session")
    if session is None:
        raise ValueError("source settings require an active mission")
    payload = json.dumps({**command,
                          "session_guard": {"session_id": session["session_id"],
                                            "generation": session["generation"],
                                            "expected_tick": session["tick"]}},
                         separators=(",", ":")).encode()
    native.check(native.lib.mc_game_runtime_preferences_command_json_v1(
        native.handle, int(identity["generation"]), payload, len(payload)), command["operation"])
    native.identity_value = native.identity()
