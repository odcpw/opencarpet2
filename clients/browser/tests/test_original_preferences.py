import ctypes as c
import json
from pathlib import Path
import tempfile
import unittest

from original_bridge import LIBRARY, Native
from original_preferences import browser_settings, install_profile, save_browser_settings


@unittest.skipUnless(LIBRARY.is_file(), "installed browser native library is unavailable")
class NativeProfileTest(unittest.TestCase):
    def native(self):
        native = Native.__new__(Native)
        native.json_buffer = c.create_string_buffer(32768)
        native.lib = c.CDLL(str(LIBRARY))
        native.handle = c.c_uint64()
        ptr, u64, u32 = c.c_void_p, c.c_uint64, c.c_uint32
        for name, args in {
            "mc_game_runtime_create_v1": [ptr],
            "mc_game_runtime_destroy_v1": [u64],
            "mc_game_runtime_identity_json_v1": [u64, ptr, u32, ptr],
            "mc_game_runtime_preferences_command_json_v1": [u64, u64, ptr, u32],
            "mc_native_last_error_length": [ptr],
            "mc_native_last_error_copy": [ptr, u32, ptr],
        }.items():
            fn = getattr(native.lib, name)
            fn.argtypes, fn.restype = args, c.c_int32
        native.check(native.lib.mc_game_runtime_create_v1(c.byref(native.handle)), "create")
        self.addCleanup(native.lib.mc_game_runtime_destroy_v1, native.handle)
        return native

    def test_profile_reload_and_invalid_fallback_do_not_modify_saves(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            profile = root / "profile"
            save = root / "campaign-save.json"
            save.write_bytes(b"existing campaign save")
            first = self.native()
            install_profile(first, first.handle, profile)
            prefs = first.identity()["player_preferences"]
            self.assertTrue(prefs["preferences"]["speech_enabled"])
            self.assertFalse(profile.exists())

            profile.mkdir()
            path = profile / "player-preferences.json"
            stored = prefs["preferences"]
            stored["speech_enabled"] = False
            path.write_text(json.dumps(stored))
            second = self.native()
            install_profile(second, second.handle, profile)
            self.assertFalse(second.identity()["player_preferences"]["preferences"]["speech_enabled"])
            self.assertEqual(save.read_bytes(), b"existing campaign save")

            invalid = b"not valid preferences"
            path.write_bytes(invalid)
            third = self.native()
            install_profile(third, third.handle, profile)
            fallback = third.identity()["player_preferences"]
            self.assertTrue(fallback["preferences"]["speech_enabled"])
            self.assertTrue(fallback["load_status"].startswith("defaults:"))
            self.assertEqual(path.read_bytes(), invalid)
            self.assertEqual(save.read_bytes(), b"existing campaign save")

    def test_browser_settings_persist_only_valid_patches(self):
        with tempfile.TemporaryDirectory() as directory:
            profile = Path(directory) / "profile"
            native = self.native()
            install_profile(native, native.handle, profile)
            native.identity_value = native.identity()
            complete = native.identity_value["player_preferences"]["preferences"]

            save_browser_settings(native, {"player_name": "Pilot", "music_volume": 73, "show_help": False})
            settings = browser_settings(native.identity_value)
            self.assertEqual(settings["player_name"], "PILOT")
            self.assertEqual(settings["music_volume"], 73)
            self.assertFalse(settings["show_help"])
            self.assertEqual(native.identity_value["player_preferences"]["preferences"]["keys"], complete["keys"])

            with self.assertRaisesRegex(ValueError, "invalid browser settings"):
                save_browser_settings(native, {"selected_locale": None})
            with self.assertRaisesRegex(RuntimeError, "supported range"):
                save_browser_settings(native, {"music_volume": 128})

            reopened = self.native()
            install_profile(reopened, reopened.handle, profile)
            self.assertEqual(browser_settings(reopened.identity()), settings)

    def test_key_rebinding_and_mouse_preferences_validate_and_persist(self):
        with tempfile.TemporaryDirectory() as directory:
            profile = Path(directory) / "profile"
            native = self.native()
            install_profile(native, native.handle, profile)
            native.identity_value = native.identity()
            default_keys = list(native.identity_value["player_preferences"]["preferences"]["keys"])

            rebound = ["W", "S", "A", "D", "M", "LeftControl", "LeftAlt", "RightShift", "RightShift", "LeftAlt"]
            save_browser_settings(native, {
                "keys": rebound,
                "invert_mouse": True,
                "mouse_sensitivity": 225,
            })
            settings = browser_settings(native.identity_value)
            self.assertEqual(settings["keys"], rebound)
            self.assertTrue(settings["invert_mouse"])
            self.assertEqual(settings["mouse_sensitivity"], 225)

            # Reject O in any slot (conflicts with fixed objective key).
            bad_objective = list(rebound)
            bad_objective[4] = "O"
            with self.assertRaisesRegex(RuntimeError, "objective"):
                save_browser_settings(native, {"keys": bad_objective})

            # Reject Space, C, or L in flight slots 0..4.
            for forbidden in ("Space", "C", "L"):
                bad_flight = list(rebound)
                bad_flight[0] = forbidden
                with self.assertRaisesRegex(RuntimeError, "flight key"):
                    save_browser_settings(native, {"keys": bad_flight})

            # Reject duplicate flight keys.
            dup_flight = list(rebound)
            dup_flight[1] = dup_flight[0]
            with self.assertRaisesRegex(RuntimeError, "distinct"):
                save_browser_settings(native, {"keys": dup_flight})

            # Reject out-of-range mouse sensitivity.
            for bad_sens in (9, 401):
                with self.assertRaisesRegex(RuntimeError, "supported range"):
                    save_browser_settings(native, {"mouse_sensitivity": bad_sens})

            # Rejected saves leave persisted valid settings untouched.
            reopened = self.native()
            install_profile(reopened, reopened.handle, profile)
            persisted = browser_settings(reopened.identity())
            self.assertEqual(persisted["keys"], rebound)
            self.assertTrue(persisted["invert_mouse"])
            self.assertEqual(persisted["mouse_sensitivity"], 225)

            save_browser_settings(native, {"invert_mouse": False})
            changed = self.native()
            install_profile(changed, changed.handle, profile)
            self.assertEqual(browser_settings(changed.identity()), {**persisted, "invert_mouse": False})

            # Resetting back to defaults succeeds and persists.
            save_browser_settings(native, {"keys": default_keys, "invert_mouse": False, "mouse_sensitivity": 100})
            self.assertEqual(browser_settings(native.identity_value)["keys"], default_keys)


if __name__ == "__main__":
    unittest.main()
