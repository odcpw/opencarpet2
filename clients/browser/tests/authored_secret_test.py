#!/usr/bin/env python3
"""Real authored browser host: portal entry, return, and discovered replay."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[3]
RS = REPO / 'private/remc2-sim-rs'
sys.path.insert(0, str(RS / 'web'))
from authored_bridge import Game, resolve_manifest


class AuthoredSecretTest(unittest.TestCase):
    def test_secret_entry_close_and_map_reentry(self):
        with tempfile.TemporaryDirectory(prefix='browser-secret-', dir=REPO / 'private/generated') as tmp:
            root = Path(tmp)
            packages = root / 'packages'
            subprocess.run(['python3', str(RS / 'examples/salt-meadow/build_sample.py'), str(packages)], check=True, stdout=subprocess.DEVNULL)
            for index, name in enumerate(('salt_meadow', 'cloudwell')):
                path = packages / name
                manifest = json.loads((path / 'manifest.json').read_text())
                flow = manifest['runtime_flow']
                flow['entries'] = [{'level_id': 'level.salt_meadow', 'completion_destination': {'kind': 'title', 'node_id': 'flow.home'}}]
                flow['secret_entries'] = [{'origin_level_id': 'level.salt_meadow', 'secret_level_id': 'level.cloudwell'}]
                if index == 0:
                    point = {'x': 128, 'y': 128}
                    manifest['level_definition']['entities'].extend([
                        {'id': 'entity.portal_gate', 'kind': {'switch': 'area_entry_trigger'}, 'default_position': point,
                         'position': point, 'switch_overlap': {'default_overlap_extent_tiles': 1, 'overlap_extent_tiles': 1}},
                        {'id': 'entity.secret_portal', 'kind': {'scenery': 'secret_portal'}, 'default_position': point, 'position': point},
                    ])
                    manifest['activation_groups'] = [{'id': 'group.portal', 'trigger': 'entity.portal_gate', 'members': ['entity.secret_portal']}]
                    manifest['secret_portals'] = {'entity.secret_portal': 'level.cloudwell'}  # ubs:ignore — game content identifiers, not credentials.
                    manifest['presentation']['sprites'].append({'slot': 'presentation.scenery.secret_portal.sprite', 'artifact': 'asset.fireball.ember'})
                else:
                    for key in ('condition', 'default_condition'):
                        manifest['level_definition']['objectives'][0][key] = {'reach_location': {'x': 128, 'y': 128}}
                data = json.dumps(manifest, separators=(',', ':')).encode()
                digest = hashlib.sha256(data).hexdigest()
                content_path = path / 'content/package.json'
                content = json.loads(content_path.read_text())
                artifact = next(row for row in content['artifacts'] if row['path'] == 'world.json')
                artifact['bytes'], artifact['sha256'] = len(data), digest
                content['provenance']['source_sha256'] = digest
                (path / 'manifest.json').write_bytes(data)
                (path / 'content/world.json').write_bytes(data)
                content_path.write_text(json.dumps(content, separators=(',', ':')))
            game_manifest = root / 'game.json'
            game_manifest.write_text(json.dumps({'schema': 'flying-carpet-game-manifest/v1',
                'game_id': 'game.sample_authored_demo', 'window_title': 'Portal',
                'packages': [{'package_dir': str(packages / 'salt_meadow')}, {'package_dir': str(packages / 'cloudwell')}],
                'save_namespace': 'browser-secret'}))
            library = REPO / 'target/release/libsim_capi.so'
            game = Game(library, resolve_manifest(library, game_manifest))
            game.save_path = root / 'save.json'
            command = {'longitudinal': 'coast', 'lateral': 'neutral', 'roll_axis': 0, 'pitch_axis': 0,
                       'cast_selected': False, 'cast_left': False, 'cast_right': False}
            try:
                game.action({'action': 'new_game'})
                game.action({'action': 'start'})
                for _ in range(160):
                    state = game.action({'action': 'step', 'command': command})
                    if state['identity']['active_runtime_flow']['bound_level_id'] == 'level.cloudwell': break
                else: self.fail('portal did not enter the secret mission')
                self.assertEqual(game.native.observe()[:8], b'MCPO\x05\0\0\0')
                game.action({'action': 'save'})
                game.action({'action': 'load'})
                state = game.action({'action': 'title'})
                self.assertEqual(state['identity']['mode'], 'campaign')
                self.assertIn('level.cloudwell', state['identity']['campaign_menu']['available_levels'])
                state = game.action({'action': 'start', 'level_id': 'level.cloudwell'})
                self.assertEqual(state['identity']['active_runtime_flow']['bound_level_id'], 'level.cloudwell')
                state = game.action({'action': 'step', 'command': command})
                self.assertEqual(state['identity']['mode'], 'campaign')
                self.assertIn('level.cloudwell', state['identity']['secret_campaign']['completed_levels'])
            finally:
                game.native.close()


if __name__ == '__main__': unittest.main()
