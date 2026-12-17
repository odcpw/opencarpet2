"""The browser and Original launcher share the installed campaign resources."""

import base64
import hashlib
import http.cookiejar
import importlib.util
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock
import urllib.request

WEB = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(WEB))
spec = importlib.util.spec_from_file_location('original_bridge', WEB / 'original_bridge.py')
bridge_module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge_module)


class OriginalCampaignResourcesTest(unittest.TestCase):
    def test_default_matches_installed_manifest_and_explicit_override(self):
        from authored_bridge import resolve_manifest
        m = bridge_module
        expected = resolve_manifest(m.LIBRARY, m.DEFAULT_GAME)['packages']
        self.assertEqual(m.campaign_packages(None), expected)
        self.assertEqual(len(expected), 30)
        self.assertTrue(all(Path(row['package_dir']).is_dir() for row in expected))
        identities = [json.loads((Path(row['package_dir']) / 'manifest.json').read_text())['level']['internal']
                      for row in expected]
        self.assertEqual(identities, list(range(25)) + list(range(30, 35)))
        with tempfile.TemporaryDirectory() as directory:
            explicit = Path(directory) / 'resources.json'
            explicit.write_text(json.dumps({'packages': expected[:2]}))
            self.assertEqual(m.campaign_packages(explicit), expected[:2])

    def test_fresh_browser_opens_nightspire_with_no_completed_levels(self):
        m = bridge_module
        with tempfile.TemporaryDirectory() as directory:
            save = Path(directory) / 'save.json'
            bridge = m.Bridge(m.LIBRARY, m.campaign_packages(None), save, 'geometry', start_at_title=True)
            server = m.Server(('127.0.0.1', 0), bridge, None)
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            base = f'http://127.0.0.1:{server.server_port}'
            client = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
            def get(path):
                with client.open(base + path, timeout=30) as response:
                    return response.read()
            def post(sequence, action):
                request = urllib.request.Request(base + '/original-api/control',
                    json.dumps({'sequence': sequence, 'action': action}).encode(),
                    headers={'Origin': base, 'Content-Type': 'application/json'}, method='POST')
                with client.open(request, timeout=30) as response:
                    return json.loads(response.read())
            try:
                deadline = time.monotonic() + 180
                while True:
                    status = json.loads(get('/original-api/status'))
                    if status['error']:
                        self.fail(status['error'])
                    if status['ready']:
                        break
                    if time.monotonic() > deadline:
                        self.fail('native campaign startup timed out')
                    time.sleep(.1)
                self.assertFalse(status['has_save'])
                campaign = post(0, 'open_campaign')
                self.assertEqual(campaign['campaign_menu']['completed_levels'], [])
                opened = post(1, 'start_mission')
                self.assertEqual(opened['level_id'], 'level.magic_carpet_2.night_spire')
                self.assertGreater(len(get('/original-api/world-frame')), 64 + 768)
                post(2, 'start')
                post(3, 'pause')
                post(4, 'save')
                saved = json.loads(save.read_text())
                self.assertEqual(saved['save_contract'], 'magic-carpet-2-world-save/v1')
                self.assertTrue(saved['paused'])
                self.assertEqual(hashlib.sha256(base64.b64decode(saved['world'], validate=True)).hexdigest(),
                                 saved['sha256'])
                restored = post(5, 'load')
                self.assertTrue(restored['paused'])
                self.assertEqual(restored['level_id'], 'level.magic_carpet_2.night_spire')
            finally:
                server.shutdown()
                server.server_close()
                bridge.close()
                thread.join(timeout=5)


if __name__ == '__main__':
    unittest.main()
