#!/usr/bin/env python3
"""Exercise manifest-selected browser HTTP actions against the native runtime."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import unittest
import urllib.error
import urllib.request

REPO = Path(__file__).resolve().parents[3]
RS = REPO / 'private/remc2-sim-rs'
CLI = REPO / 'target/release/sim-cli'


class AuthoredPublicationTest(unittest.TestCase):
    def test_browser_reopens_retained_publication_after_republish(self):
        with tempfile.TemporaryDirectory(prefix='browser-publication-', dir=REPO / 'private/generated') as tmp:
            root = Path(tmp)
            subprocess.run(['python3', str(RS / 'examples/salt-meadow/build_sample.py'), str(root / 'packages')], check=True, stdout=subprocess.DEVNULL)
            level = json.loads((root / 'packages/salt_meadow/manifest.json').read_text())
            flow = level['runtime_flow']
            workspace = root / 'mission-workspace'
            def cli(*args):
                result = subprocess.run([str(CLI), *map(str, args)], text=True, capture_output=True, check=True)
                return json.loads(result.stdout)
            cli('game', 'workspace-create', '--package', root / 'packages/salt_meadow',
                '--workspace', workspace, '--workspace-id', 'published_flow')
            manifest = {'schema': 'flying-carpet-game-manifest/v1', 'game_id': level['game_id'],
                'window_title': 'Browser publication', 'authored_game_workspace_path': 'game-workspace',
                'packages': [{'package_dir': 'packages/salt_meadow', 'authored_workspace_path': 'mission-workspace'},
                             {'package_dir': 'packages/cloudwell'}],
                'save_namespace': 'browser-publication'}
            game, flow_path = root / 'game.json', root / 'flow.json'
            game.write_text(json.dumps(manifest))

            def publish(previous=None):
                flow_path.write_text(json.dumps(flow))
                source = ['--flow-from-workspace', str(workspace)] if previous else ['--flow', str(flow_path)]
                args = [str(CLI), 'authored-game-publish', '--game', str(game), *source]
                if previous: args += ['--expect', previous]
                return json.loads(subprocess.check_output(args, text=True))['publication_hash']

            first = publish()
            with socket.socket() as sock:
                sock.bind(('127.0.0.1', 0))
                port = sock.getsockname()[1]
            env = dict(os.environ, XDG_DATA_HOME=str(root / 'data'))
            process = subprocess.Popen(['python3', str(RS / 'web/original_bridge.py'),
                '--game', str(game), '--port', str(port)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            base = f'http://127.0.0.1:{port}'
            try:
                for _ in range(100):
                    try:
                        with urllib.request.urlopen(base + '/api/state', timeout=1) as response:
                            state = json.load(response)
                        break
                    except (urllib.error.URLError, ConnectionError):
                        if process.poll() is not None: self.fail(process.stderr.read().decode())
                        time.sleep(.05)
                else: self.fail('browser bridge did not start')
                token = state['token']

                def action(name, **fields):
                    request = urllib.request.Request(base + '/api/action',
                        data=json.dumps(dict(action=name, **fields)).encode(),
                        headers={'Content-Type': 'application/json', 'X-Game-Token': token})
                    with urllib.request.urlopen(request, timeout=10) as response: return json.load(response)

                with urllib.request.urlopen(base + '/') as response:
                    self.assertIn(b'authored.js', response.read())
                action('new_game')
                action('start')
                with urllib.request.urlopen(base + '/api/observation') as response:
                    observation = response.read()
                self.assertEqual(observation[:8], b'MCPO\x05\0\0\0')
                action('step', command={'longitudinal': 'accelerate', 'lateral': 'neutral',
                    'roll_axis': 0, 'pitch_axis': 0, 'cast_selected': False,
                    'cast_left': False, 'cast_right': False})
                action('save')
                save = root / 'data/browser-publication/web-save.json'
                old = json.loads(save.read_text())['payload']
                old_bytes = save.read_bytes()
                self.assertEqual(old['save_contract'], 'authored-runtime-world/v1')
                self.assertEqual(old['authored_game_revision'], first)

                capabilities = cli('game', 'capabilities')['data']['authoring']['operation_schema']['variants']
                self.assertTrue(any(row['operation'] == 'set_runtime_flow' for row in capabilities))
                self.assertEqual(cli('game', 'get', '--workspace', workspace, '--id', 'world.flow')
                                 ['data']['value']['value'], flow)
                flow['presentation']['entries'][0]['completion_cue'] = 'presentation.changed.completion'
                operations = root / 'operations.json'
                operations.write_text(json.dumps([{'operation': 'set_runtime_flow', 'flow': flow}]))
                staged = cli('game', 'set', '--workspace', workspace, '--idempotency-key', 'flow_edit',
                             '--timing', 'session_reset', '--changes', operations)
                change = root / 'change.json'
                change.write_text(json.dumps(staged['data']['change_set']))
                validation = cli('game', 'validate', '--workspace', workspace, '--change-set', change)['data']['validation']
                self.assertTrue(validation['accepted'], validation)
                cli('game', 'apply', '--workspace', workspace, '--change-set', change,
                    '--validation-receipt', validation['receipt_hash'])
                second = publish(first)
                self.assertNotEqual(first, second)
                with urllib.request.urlopen(base + '/api/state') as response:
                    active = json.load(response)['identity']['active_runtime_flow']
                self.assertNotEqual(active['presentation']['entries'][0]['completion_cue'],
                                    'presentation.changed.completion')
                action('load')
                action('save')
                self.assertEqual(json.loads(save.read_text())['payload']['authored_game_revision'], first)
                fire = {'longitudinal': 'coast', 'lateral': 'neutral', 'roll_axis': 0,
                    'pitch_axis': 0, 'cast_selected': False, 'cast_left': True, 'cast_right': False}
                for _ in range(3):
                    completed = action('step', command=fire)
                self.assertEqual(completed['identity']['mode'], 'campaign')
                self.assertEqual(completed['identity']['campaign_menu']['phase'], 'results')
                successor = action('start')
                self.assertEqual(successor['identity']['mode'], 'playing')
                self.assertEqual(successor['identity']['active_runtime_flow']['bound_level_id'], 'level.cloudwell')
                action('title')
                action('new_game')
                started = action('start')
                self.assertEqual(started['identity']['active_runtime_flow']['presentation']['entries'][0]['completion_cue'],
                                 'presentation.changed.completion')
                action('save')
                self.assertEqual(json.loads(save.read_text())['payload']['authored_game_revision'], second)

                # A fresh host starts on B, but the saved A still restores A.
                process.terminate()
                process.wait(timeout=10)
                process.stdout.close()
                process.stderr.close()
                process = subprocess.Popen(['python3', str(RS / 'web/original_bridge.py'),
                    '--game', str(game), '--port', str(port)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                for _ in range(100):
                    try:
                        with urllib.request.urlopen(base + '/api/state', timeout=1) as response:
                            fresh = json.load(response)
                        break
                    except (urllib.error.URLError, ConnectionError):
                        if process.poll() is not None: self.fail(process.stderr.read().decode())
                        time.sleep(.05)
                else: self.fail('browser bridge did not restart')
                token = fresh['token']
                save.write_bytes(old_bytes[:-10])
                with self.assertRaises(urllib.error.HTTPError) as rejected:
                    action('load')
                rejected.exception.close()
                with urllib.request.urlopen(base + '/api/state') as response:
                    self.assertEqual(json.load(response)['identity'], fresh['identity'])
                save.write_bytes(old_bytes)
                action('load')
                action('save')
                self.assertEqual(json.loads(save.read_text())['payload']['authored_game_revision'], first)
            finally:
                process.terminate()
                process.wait(timeout=10)
                process.stdout.close()
                process.stderr.close()


if __name__ == '__main__': unittest.main()
