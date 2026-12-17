"""Optional black-box test of the unpacked player with a private test campaign."""
import base64
import http.client
import json
import os
from pathlib import Path
import queue
import signal
import subprocess
import sys
import threading
import unittest
from urllib.parse import urlsplit

PLAYER = os.environ.get("OPENCARPET2_TEST_PLAYER")
DATA = os.environ.get("OPENCARPET2_TEST_DATA")


@unittest.skipUnless(PLAYER and DATA, "set OPENCARPET2_TEST_PLAYER and OPENCARPET2_TEST_DATA")
class LocalServer(unittest.TestCase):
    def setUp(self):
        self.player = Path(PLAYER).resolve(strict=True)
        data = Path(DATA).resolve(strict=True)
        self.env = dict(os.environ)
        if sys.platform == "darwin":
            self.assertEqual(data.parts[-2:], ("Library", "Application Support"))
            self.env["HOME"] = str(data.parents[1])
        else:
            self.env["LOCALAPPDATA" if os.name == "nt" else "XDG_DATA_HOME"] = str(data)
        self.port = 0

    def request(self, path, method="GET", expected=200, body=None, **headers):
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=135 if body else 10)
        try:
            connection.request(method, path, body=body, headers=headers)
            response = connection.getresponse()
            self.assertEqual(response.status, expected, path)
            return response.getheader("Location") if path == "/" else response.read()
        finally:
            connection.close()

    def exercise(self, look, shutdown=None):
        args = [self.player, "--serve", "--look", look, "--port", str(self.port)]
        if shutdown is None:
            args.append("--supervised")
        flight = shutdown is None and look == "living"
        if flight:
            args.extend(("--entry", "Quick flight"))
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              env=self.env, text=True, start_new_session=True) as process:
            try:
                # Windows does not support selectors on anonymous pipes.
                lines = queue.Queue()
                threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
                line = lines.get(timeout=630).strip()
                url = urlsplit(line)
                self.assertEqual(url.hostname, "127.0.0.1", line)
                self.assertIsNotNone(url.port)
                if self.port:
                    self.assertEqual(url.port, self.port)
                self.port = url.port
                status = json.loads(self.request("/original-api/status"))
                self.assertTrue(status["ready"])
                if flight:
                    music = "gameplay-music?revision=" + str(status["asset_revision"])
                else:
                    music = "title-music"
                header = self.request("/original-api/assets/" + music, expected=206, Range="bytes=0-11")
                self.assertEqual((header[:4], header[8:]), (b"RIFF", b"WAVE"))
                page = self.request("/", expected=302)
                self.assertEqual(page, "/original.html?visual=" + ("tribute" if look == "living" else look))
                self.assertEqual(status["renderer"], "indexed" if look == "original" else "geometry")
                self.assertFalse(status["visual_pack"])
                self.assertIn(b"data-standalone", self.request(page))
                self.request("/original-api/status", expected=403, Host="invalid.test")
                self.request("/api/feedback", "POST", expected=403, Origin="https://invalid.test")
                second = subprocess.run([self.player, "--serve"], env=self.env, timeout=20,
                                        capture_output=True, text=True)
                self.assertNotEqual(second.returncode, 0)
                self.assertIn("already running", second.stderr)
                if shutdown is None:
                    process.stdin.close()
                else:
                    process.send_signal(shutdown)
                self.assertEqual(process.wait(timeout=20), 0)
            finally:
                if process.poll() is None:
                    process.stdin.close()
                    try:
                        process.wait(timeout=20)
                    except subprocess.TimeoutExpired:
                        process.kill()

    def test_stop_and_reuse_same_port_from_window(self):
        for look in ("living", "repainted", "original"):
            with self.subTest(look=look):
                self.exercise(look)

    def test_private_host(self):
        # No invitation should grant access after the host stops and reopens.
        previous = {}
        for _ in range(2):
            args = [self.player, "--host", "127.0.0.1", "--port", str(self.port), "--supervised"]
            with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  env=self.env, text=True, start_new_session=True) as process:
                try:
                    lines = queue.Queue()
                    threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
                    address, password = lines.get(timeout=30).strip().split()
                    url = urlsplit(address)
                    self.assertEqual(url.hostname, "127.0.0.1")
                    self.assertIsNotNone(url.port)
                    self.port = url.port
                    self.request("/api/health", expected=401, **previous)
                    credentials = base64.b64encode(("pilot:" + password).encode()).decode()
                    previous = {"Authorization": "Basic " + credentials}
                    health = json.loads(self.request("/api/health", **previous))
                    self.assertTrue(health["mc2_pool"]["enabled"])
                    self.assertFalse(health["campaign_only"])
                    body = json.dumps({"kind": "solo", "player": "Test"})
                    result = json.loads(self.request("/api/mc2/session", "POST", body=body,
                                                     Origin=address.rstrip("/"), **previous))
                    self.assertRegex(result["sid"], r"^[0-9a-f]{32}$")
                    state = self.request("/original-api/status?sid=" + result["sid"], **previous)
                    state = json.loads(state)
                    self.assertTrue(state["ready"])
                    self.assertEqual([m["source_index"] for m in state["multiplayer_maps"] if m["playable"]],
                                     list(range(50, 60)))
                finally:
                    process.stdin.close()
                    try:
                        self.assertEqual(process.wait(timeout=20), 0)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        raise

    def test_close_while_server_is_starting(self):
        # The window can disappear before the native library has even loaded.
        for _ in range(2):
            stopped = subprocess.run([self.player, "--serve", "--supervised"], env=self.env,
                                     input="", text=True, capture_output=True, timeout=20)
            self.assertEqual(stopped.returncode, 0, stopped.stderr)
            self.assertNotIn("http://", stopped.stdout)

    @unittest.skipIf(os.name == "nt", "Unix shell signals")
    def test_stop_and_reuse_same_port_from_background(self):
        # Background shells can hand the launcher an ignored SIGINT.
        old = signal.signal(signal.SIGINT, signal.SIG_IGN)
        try:
            for shutdown in (signal.SIGINT, signal.SIGTERM):
                with self.subTest(shutdown=shutdown):
                    self.exercise("living", shutdown)
        finally:
            signal.signal(signal.SIGINT, old)


if __name__ == "__main__":
    unittest.main()
