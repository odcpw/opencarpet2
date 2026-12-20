import os
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from original_bridge import LIBRARY, NEUTRAL, Native
from original_music import CampaignMusicAsset, CampaignMusicClock, byte_range
from installed_game import installed_game


class OriginalMusicTests(unittest.TestCase):
    def test_real_environment_waves_match_selected_owner_receipts(self):
        resources, _ = installed_game()
        for index, track in ((0, 1), (1, 2), (3, 3)):
            with self.subTest(track=track):
                asset = CampaignMusicAsset(resources[index])
                self.assertEqual(asset.track, track)
                source, size = asset.open()
                with source:
                    self.assertEqual(source.read(4), b'RIFF')
                    self.assertGreater(size, 40_000_000)
                # A second open reuses only a verified unchanged file identity.
                source, _ = asset.open()
                source.close()

    def test_music_ranges_are_bounded(self):
        self.assertIsNone(byte_range(None, 100))
        self.assertEqual(byte_range('bytes=0-9', 100), (0, 9))
        self.assertEqual(byte_range('bytes=90-', 100), (90, 99))
        self.assertEqual(byte_range('bytes=-10', 100), (90, 99))
        for text in ('bytes=100-', 'bytes=2-1', 'bytes=-0', 'bytes=0-1,4-5', 'bytes=x-y'):
            with self.subTest(text=text), self.assertRaises(ValueError):
                byte_range(text, 100)

    def test_real_night_music_reads_do_not_advance_native_state(self):
        resources, _ = installed_game()
        library = Path(os.environ.get('MC_MUSIC_NATIVE', LIBRARY))
        native = Native(library, resources)
        try:
            clock = CampaignMusicClock(native)
            first, again = clock.state(), clock.state()
            self.assertEqual((first.track, first.playing), (1, 1))
            self.assertEqual((first.state_hash, first.fade_callback_count), (again.state_hash, again.fade_callback_count))
            for _ in range(45):
                native.step({**NEUTRAL, 'elapsed_centiseconds': 3})
                clock.after_step()
                stepped = clock.state()
                self.assertEqual(stepped.tick, native.counters()[2])
                self.assertEqual(stepped.track, 1)
                self.assertEqual(stepped.start_count, first.start_count)
                self.assertGreaterEqual(stepped.fade_callback_count, first.fade_callback_count)
                first = stepped
            self.assertEqual(stepped.tick, 45)
            native.control('pause', None)
            paused = clock.state()
            self.assertEqual((paused.tick, paused.playing), (45, 0))
            native.control('resume', None)
            resumed = clock.state()
            self.assertEqual((resumed.tick, resumed.playing), (45, 1))
            self.assertGreater(resumed.start_count, paused.start_count)
            native.step({**NEUTRAL, 'elapsed_centiseconds': 3})
            clock.after_step()
            self.assertEqual((clock.state().tick, clock.state().playing), (46, 1))
        finally:
            native.close()


if __name__ == '__main__':
    unittest.main()
