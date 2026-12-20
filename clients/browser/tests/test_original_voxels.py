"""Real campaign input through the native optional voxel projection."""
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from original_bridge import LIBRARY, Native, campaign_packages
from original_voxels import OriginalVoxels
from original_world import OriginalWorld


class OriginalVoxelTest(unittest.TestCase):
    def test_live_nightspire_fireball_changes_published_cells(self):
        self.check_house_impact(retained=False)

    def test_retained_nightspire_seed_reproduces_the_captured_impact(self):
        self.check_house_impact(retained=True)

    def check_house_impact(self, *, retained):
        root = Path(__file__).resolve().parents[3]
        replay = root / 'private/generated/mc-voxel-perf-20261108/installed-house-save.json'
        if not replay.is_file() or not LIBRARY.is_file():
            self.skipTest('owner-local native library or flight receipt unavailable')
        recorded = json.loads(replay.read_text())
        seed = recorded['voxel_mode_changes'][0]['seed']
        packages = campaign_packages(None)
        native = Native(LIBRARY, packages)
        try:
            _, generation, tick = native.counters()
            world, voxels = OriginalWorld(native), OriginalVoxels(native)
            _, terrain, _, _ = world.read(generation, tick, 0, 1)
            self.assertFalse(voxels.state(generation, tick).enabled)
            damaged_terrain = bytearray(terrain[65536:131072])
            damaged_terrain[190 * 256 + 50] ^= 1
            with self.assertRaisesRegex(ValueError, 'does not match live terrain'):
                voxels.enable_seed(seed, damaged_terrain, generation, tick)
            if retained:
                voxels.enable_seed(seed, terrain[65536:131072], generation, tick)
            # With no retained seed, the first read installs the live building
            # census. Terrain chunks materialize on demand.
            initial, projection = voxels.read(generation, tick)
            self.assertEqual(initial['removed_count'], 0)
            self.assertEqual({row['kind'] for row in projection['volumes']}, {0, 1} if retained else {1})
            houses = {row['slot'] for row in projection['volumes'] if row['kind'] == 1}
            self.assertIn(38, houses)
            if not retained:
                self.assertIn(36, houses)
            self.assertIs(voxels.read(generation, tick)[1], projection)
            # Reproduce the captured player flight and cast. Pause-only frames
            # do not advance gameplay and are omitted from this live run.
            for operation in recorded['operations']:
                if operation['operation'] == 'step': native.step(operation['command'])
            _, generation, tick = native.counters()
            after, changed = voxels.read(generation, tick)
            self.assertGreater(int(after['revision']), int(initial['revision']))
            self.assertGreater(after['removed_count'], 0)
            self.assertEqual(changed['base_hash'], projection['base_hash'])
            # The single-house capture omits the intervening building at 36.
            hit = 38 if retained else 36
            self.assertTrue(any(row['kind'] == 1 and row['slot'] == hit for row in changed['removed']))
            self.assertEqual(len(changed['removed']), after['removed_count'])
        finally:
            native.close()


if __name__ == '__main__': unittest.main()
