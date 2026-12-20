"""Exercise the release library against a private offline installation."""
from contextlib import closing, ExitStack
import os
from pathlib import Path
import shutil
import socket
import sys
import tempfile
from threading import Lock
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from original_bridge import NEUTRAL, Native, RoomArtwork, Server, active_package, discover_multiplayer_maps, display_assets
from original_music import CampaignMusicClock
from authored_bridge import resolve_manifest


class HostedLaunch(unittest.TestCase):
    def test_room_biome_hint_does_not_wait_for_a_world_download(self):
        with tempfile.TemporaryDirectory() as root, patch("original_bridge.flight_artwork"):
            resource = {"package_dir": root}
            self.assertIsNone(RoomArtwork(resource, None, None).map_type)
            (Path(root) / "manifest.json").write_text('{"level":{"map_type":{"id":0}}}')
            self.assertEqual(RoomArtwork(resource, None, None).map_type, 0)

    def test_only_the_bound_hud_and_world_survive_launch(self):
        resource, hud, world = object(), object(), object()
        with patch("original_bridge.flight_artwork", return_value=(resource, hud, world)) as read:
            preview = RoomArtwork(resource, None, None)
            bridge = SimpleNamespace(lock=Lock(), preview=preview, world_token=None,
                                     assets=None, world_assets=None, asset_revision=0)
            for scenery, expected in [(True, world), (False, hud)]:
                self.assertEqual(display_assets(bridge, preview.token, landscape=scenery), (expected, preview.token))
                self.assertIsNone(display_assets(bridge, None, landscape=scenery)[0])
            read.assert_called_once_with(resource, None, None)
            self.assertTrue(preview.matches(resource, hud, world))
            self.assertFalse(preview.matches({}, hud, world))
            self.assertFalse(preview.matches(resource, object(), world))
            self.assertFalse(preview.matches(resource, hud, object()))

            # A download already in progress can finish against this same binding.
            bridge.preview, bridge.world_token, bridge.asset_revision = None, preview.token, 1
            bridge.assets, bridge.world_assets = hud, world
            for scenery, expected in [(True, world), (False, hud)]:
                self.assertEqual(display_assets(bridge, preview.token, landscape=scenery), (expected, 1))
                self.assertIsNone(display_assets(bridge, "stale", landscape=scenery)[0])

    def test_four_browsers_can_queue_their_first_asset_requests(self):
        # Hold the accept loop still to make a simultaneous connection burst
        # deterministic. Use the same connect deadline as the Rust proxy.
        with Server(("127.0.0.1", 0), SimpleNamespace(), None) as server, ExitStack() as peers:
            for _ in range(4 * 6):
                peers.enter_context(socket.create_connection(server.server_address, timeout=.5))


@unittest.skipUnless(os.getenv("MC2_TEST_GAME") and os.getenv("MC2_TEST_LIBRARY"),
                     "set MC2_TEST_GAME and MC2_TEST_LIBRARY to a private install and release library")
class InstalledMenu(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.library = Path(os.environ["MC2_TEST_LIBRARY"])
        cls.manifest = Path(os.environ["MC2_TEST_GAME"]).resolve()
        cls.game = resolve_manifest(cls.library, cls.manifest)
        cls.packages = cls.game["packages"]

    def menu(self, packages, deferred):
        with ExitStack() as stack:
            stack.enter_context(patch.dict(os.environ, MC2_STANDALONE="1" if deferred else ""))
            if not deferred:
                # Complete installs also defer outside the packaged launcher.
                # Force the eager bootstrap to obtain an independent baseline.
                stack.enter_context(patch("original_bridge.installed_environment", return_value=False))
            return closing(Native(self.library, packages, start_at_title=True,
                                  expected_game_id=self.game["game_id"]))

    @staticmethod
    def select(native, level):
        native.open_campaign_map()
        native.debug_command({"operation": "execute", "line": "unlock_all"})
        native.campaign_menu("select_mission", level)
        native.campaign_menu("start_mission")
        return native.identity_value["pending_definition"]

    def test_same_mission_identity_and_rosters(self):
        level = Path(self.packages[0]["package_dir"]).parent.name
        with self.menu(self.packages, False) as eager:
            self.assertFalse(eager.installed_environment)
            expected = self.select(eager, level)
            maps = discover_multiplayer_maps(self.packages, eager.multiplayer_level_info)
        self.assertEqual(len(maps), 10)
        with self.menu(self.packages, True) as menu:
            self.assertTrue(menu.installed_environment)
            self.assertEqual(self.select(menu, level), expected)
            self.assertEqual(discover_multiplayer_maps(
                self.packages, menu.multiplayer_level_info, installed=True), maps)
            menu.open_pending()
            self.assertEqual(menu.identity_value["active_runtime_flow"]["bound_level_id"], level)
            self.assertEqual(len(set(menu.configure_coop(2, 0))), 2)

    def test_incomplete_destination_cannot_enter_play(self):
        # Use a fresh directory next to the test installation. Never edit or
        # remove files from the player's campaign.
        with tempfile.TemporaryDirectory(dir=self.manifest.parent.parent) as tmp:
            packages = [dict(item) for item in self.packages]
            target = packages[0]
            level = Path(target["package_dir"]).parent.name
            header = Path(target["owner_cache_path"], "manifest.json")
            Path(tmp, "manifest.json").write_bytes(header.read_bytes())
            target.update(owner_cache_path=tmp, presentation_cache_path=tmp)
            with self.menu(packages, True) as menu:
                self.select(menu, level)
                before = menu.identity()
                with self.assertRaisesRegex(RuntimeError, "open selected mission"):
                    menu.open_pending()
                self.assertEqual(menu.identity(), before)

    def test_competitive_outcomes_use_the_admitted_wizard_on_each_demo_map(self):
        with self.menu(self.packages, True) as menu:
            maps = discover_multiplayer_maps(self.packages, menu.multiplayer_level_info, installed=True)
        by_index = {level["source_index"]: rosters for level, rosters in maps.values()}
        for index, winner in [(50, 0), (51, 1), (52, 2), (53, 3), (54, 3), (50, None)]:
            with self.subTest(map=index, winner=winner), closing(Native(self.library, [by_index[index][4]])) as game:
                seats = game.configure_coop(4, 3)
                survivor = seats[winner] if winner is not None else None
                for turn in range(351):
                    batch = {slot: dict(NEUTRAL, elapsed_centiseconds=3,
                                        surrender_player=turn == 16 and slot != survivor,
                                        recover_player=turn == 350 and slot != survivor)
                             for slot in seats}
                    game.step_batch(batch)
                    if turn < 350:
                        self.assertNotIn("arena_result", game.identity_value)
                self.assertEqual(game.identity_value.get("arena_result"), {"winner_slot": survivor})

    def test_prepared_entry_tracks_selection_and_revalidates_on_return(self):
        # Keep the source installation untouched, even on a failed assertion.
        with tempfile.TemporaryDirectory(dir=self.manifest.parent.parent) as tmp:
            packages = [dict(item) for item in self.packages]
            first = packages[0]
            root = shutil.copytree(first["owner_cache_path"], Path(tmp, "environment"))
            first.update(owner_cache_path=str(root), presentation_cache_path=str(root))
            with self.menu(packages, True) as menu:
                for package in (first, packages[1], packages[3]):
                    self.select(menu, Path(package["package_dir"]).parent.name)
                    menu.open_pending()
                    self.assertEqual(active_package(packages, menu), package)
                    self.assertTrue(menu.identity()["source_audio_capabilities"]["music_available"])
                    self.assertIsNotNone(CampaignMusicClock(menu).state())
                    menu.return_to_title()
                (root / "audio" / "descriptor.json").write_bytes(b"{}")
                self.select(menu, Path(first["package_dir"]).parent.name)
                before = menu.identity()
                with self.assertRaisesRegex(RuntimeError, "open selected mission"):
                    menu.open_pending()
                self.assertEqual(menu.identity(), before)


if __name__ == "__main__":
    unittest.main()
