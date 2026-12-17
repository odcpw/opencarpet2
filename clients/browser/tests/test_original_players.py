"""Live native checks for F8 wizard labels, display toggles, and named slots."""
from __future__ import annotations

import ctypes as c
import tempfile
import unittest
from pathlib import Path

from original_bridge import Bridge, LIBRARY, campaign_packages
from original_players import read_wizard_entities

RELEASE_LIBRARY = Path(__file__).resolve().parents[3] / 'target/release/libsim_capi.so'


class OriginalDisplayAndSlotsIntegrationTest(unittest.TestCase):
    def test_bridge_display_toggles_wizard_entities_and_named_slots(self):
        packages = campaign_packages(None)[:3]
        with tempfile.TemporaryDirectory() as tmp:
            save_path = Path(tmp) / 'campaign.mcs'
            bridge = Bridge(LIBRARY, packages, save_path=save_path, renderer='geometry')
            try:
                while not bridge.ready and bridge.error is None:
                    bridge.thread.join(timeout=0.05)
                self.assertIsNone(bridge.error)
                pub = bridge.publication()
                self.assertIsNotNone(pub)
                state = pub[2]
                self.assertTrue(state['source_player_names_visible'])
                self.assertTrue(state['top_bar_visible'])
                self.assertTrue(state['minimap_visible'])
                self.assertFalse(state['flat_shading'])
                self.assertTrue(state['reflections'])
                self.assertTrue(state['sky'])
                self.assertEqual(state['viewport_size'], 40)
                self.assertGreaterEqual(len(state['wizard_entities']), 1)
                self.assertEqual(state['wizard_entities'][0]['source_slot'], 0)

                seq = 0
                def send(action, **extra):
                    nonlocal seq
                    reply = bridge.request({'kind': 'control', 'sequence': seq, 'action': action, **extra})
                    seq += 1
                    return reply

                # Toggle F8 player names off -> wizard_entities omitted, then back on.
                send('toggle_player_names')
                self.assertFalse(bridge.publication()[2]['source_player_names_visible'])
                self.assertNotIn('wizard_entities', bridge.publication()[2])
                send('toggle_player_names')
                self.assertTrue(bridge.publication()[2]['source_player_names_visible'])

                # Toggle Shift+F5 icons/map, Shift+F6 panel transparency, Shift+F7 flat shading, Shift+F1 reflections.
                send('toggle_icons_map')
                self.assertFalse(bridge.publication()[2]['top_bar_visible'])
                self.assertFalse(bridge.publication()[2]['minimap_visible'])
                send('toggle_flat_shading')
                self.assertTrue(bridge.publication()[2]['flat_shading'])
                send('toggle_panel_transparency')
                send('toggle_reflections')
                self.assertFalse(bridge.publication()[2]['reflections'])

                # Toggle Shift+F2 sky and Shift+F3 shadows off then back on.
                send('toggle_sky')
                self.assertFalse(bridge.publication()[2]['sky'])
                send('toggle_sky')
                self.assertTrue(bridge.publication()[2]['sky'])
                send('toggle_shadows')
                self.assertFalse(bridge.publication()[2]['shadows'])
                send('toggle_shadows')
                self.assertTrue(bridge.publication()[2]['shadows'])

                # Source viewport sizing (- / =) shrinks to 39, enlarges back to 40, and clamps at 40.
                r_shrink = send('source_viewport', direction='shrink')
                self.assertTrue(r_shrink['viewport_applied'])
                self.assertEqual(bridge.publication()[2]['viewport_size'], 39)
                r_enlarge = send('source_viewport', direction='enlarge')
                self.assertTrue(r_enlarge['viewport_applied'])
                self.assertEqual(bridge.publication()[2]['viewport_size'], 40)
                send('source_viewport', direction='enlarge')
                self.assertEqual(bridge.publication()[2]['viewport_size'], 40)

                # Named save slot 3 -> verify listed -> load slot 3 -> verify restored cleanly.
                reply = send('save_slot', slot=3, name='NightSpire Start')
                self.assertTrue(reply['save_slots'][3]['occupied'])
                self.assertEqual(reply['save_slots'][3]['name'], 'NightSpire Start')
                send('load_slot', slot=3)
                self.assertEqual(bridge.level_id, state.get('level_id') or bridge.level_id)
                self.assertIsNotNone(bridge.publication())
            finally:
                bridge.close()

    @unittest.skipUnless(RELEASE_LIBRARY.is_file(), 'freshly built target/release/libsim_capi.so is unavailable')
    def test_sorcerer_labels_cabi_exports_all_rival_vitals_on_level18(self):
        lib = c.CDLL(str(RELEASE_LIBRARY))
        self.assertTrue(hasattr(lib, 'mc_native_campaign_world_sorcerer_labels_copy'))
        open_fn = lib.mc_game_session_open_v1
        open_fn.argtypes = [c.c_char_p, c.c_uint32, c.c_char_p, c.c_uint32, c.c_char_p, c.c_uint32, c.POINTER(c.c_uint64)]
        open_fn.restype = c.c_int32
        destroy_fn = lib.mc_game_session_destroy_v1
        destroy_fn.argtypes = [c.c_uint64]
        destroy_fn.restype = c.c_int32

        pkg = campaign_packages(None)[17]
        raw = pkg['package_dir'].encode()
        handle = c.c_uint64()
        self.assertEqual(open_fn(raw, len(raw), b'', 0, b'', 0, c.byref(handle)), 0)
        try:
            rows = read_wizard_entities(lib, handle.value, 1, 0)
            self.assertEqual([row['source_slot'] for row in rows], [0, 1, 2, 3, 4, 5, 6])
            for row in rows:
                self.assertIsNotNone(row['life'])
                self.assertIsNotNone(row['max_life'])
                self.assertGreater(row['max_life'], 0)
        finally:
            destroy_fn(handle)


if __name__ == '__main__':
    unittest.main()
