"""Loopback realm selector using the Rust launcher catalog."""
from __future__ import annotations

import ctypes as c
import http.client
import json
import mimetypes
import os
import queue
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import threading
import time
from types import SimpleNamespace
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

VISUALS = ('classic', 'indexed', 'upscaled', 'repainted', 'voxel', 'tribute', 'modern')
ENTRIES = ('Full intro', 'Title disc', 'Quick flight')
BROWSER_ART = 'nightspire-art/v1'


def data_directory():
    value = Path(os.environ.get('XDG_DATA_HOME', ''))
    return (value if value.is_absolute() else Path.home() / '.local/share') / 'flying-carpet'


def discover(library, repo, local):
    lib = c.CDLL(str(library))
    fn = lib.mc_game_catalog_discover_json_v1
    length = c.c_uint32()
    fn.argtypes = [c.c_void_p, c.c_uint32, c.c_void_p, c.c_uint32, c.c_void_p]
    fn.restype = c.c_int32
    request = json.dumps({'repo': str(repo), 'local': str(local)}).encode()
    status = fn(request, len(request), None, 0, c.byref(length))
    if status != 10 or not 0 < length.value <= 4_000_000:
        raise ValueError(f'Game catalog could not be read ({status})')
    buffer = c.create_string_buffer(length.value)
    status = fn(request, len(request), buffer, len(buffer), c.byref(length))
    if status:
        raise ValueError(f'Game catalog changed while reading ({status}). Rescan to retry.')
    return json.loads(buffer.raw[:length.value])


def game_path(catalog, value):
    match = next((row for row in catalog['games'] if row['slug'] == str(value)), None)
    return Path(match['path']) if match else value


def browser_preset(pack, catalog):
    pack = {'hd2x': 'upscaled'}.get(pack, pack)
    if pack in {'classic', 'indexed', 'voxel', 'tribute', 'modern'}:
        return pack, None
    path = next((Path(row['path']) for row in catalog['packs']
                 if row['schema'] == BROWSER_ART and row['name'] == pack), None) or Path(pack)
    if path.is_file() and path.name == 'manifest.json':
        path = path.parent
    if path.is_dir():
        metadata = json.loads((path / 'manifest.json').read_text())
        if metadata.get('version') == 1 and 'terrain' in metadata and 'sprites' in metadata:
            return (path.name if path.name in ('upscaled', 'repainted') else 'repainted'), path
    if pack in VISUALS:
        return pack, None
    raise ValueError(f'Unsupported browser visual pack {pack}')


def serve(args, repo, local, on_listen=None):
    if args.host not in ('127.0.0.1', 'localhost'):
        raise ValueError('The browser launcher requires a loopback host. Choose --game for other binding addresses.')
    token = secrets.token_urlsafe(32)
    child = None
    child_lock = threading.Lock()

    def stop_child():
        nonlocal child
        if child is not None and child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=8)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
        child = None

    def open_game(choice, row):
        nonlocal child
        with child_lock:
            stop_child()
            with socket.socket() as probing:
                probing.bind(('127.0.0.1', 0))
                port = probing.getsockname()[1]
            command = [sys.executable, str(Path(__file__).with_name('original_bridge.py')),
                       '--game', row['path'], '--entry-choice', choice['entry'],
                       '--pack', choice['pack'], '--library', str(args.library),
                       '--web-root', str(args.web_root), '--port', str(port)]
            if args.desktop_frontend:
                command.append('--desktop-frontend')
            child = subprocess.Popen(command)
            deadline = time.monotonic() + 60
            while time.monotonic() < deadline and child.poll() is None:
                connection = http.client.HTTPConnection('127.0.0.1', port, timeout=1)
                try:
                    connection.request('GET', '/')
                    response = connection.getresponse()
                    if response.status in (200, 302):
                        return port
                except OSError:
                    time.sleep(.15)
                finally:
                    connection.close()
            stop_child()
            raise ValueError('The selected game server could not start. Check the launcher terminal.')

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def allowed(self):
            return self.headers.get('Host') in (f'127.0.0.1:{self.server.server_port}', f'localhost:{self.server.server_port}')

        def reply(self, content, status=200, kind='application/json'):
            if isinstance(content, dict):
                content = json.dumps(content).encode()
            self.send_response(status)
            self.send_header('Content-Type', kind)
            self.send_header('Content-Length', str(len(content)))
            self.send_header('Cache-Control', 'no-store')
            self.send_header('X-Content-Type-Options', 'nosniff')
            self.end_headers()
            self.wfile.write(content)

        def do_GET(self):
            if not self.allowed():
                return self.reply({'error': 'Invalid host'}, 403)
            path = urlsplit(self.path).path
            try:
                if path == '/launcher/catalog':
                    catalog = discover(args.library, repo, local)
                    catalog['packs'] = [pack for pack in catalog['packs'] if pack['schema'] == BROWSER_ART]
                    for pack in catalog['packs']:
                        pack.pop('path', None)
                    # The selector needs metadata and counts, plus relative IDs.
                    for row in catalog['games']:
                        row.pop('path', None)
                        manifest = row['manifest']
                        if manifest:
                            manifest['packages'] = [None] * len(manifest['packages'])
                            manifest['frontend'] = {'hud_profile': manifest['frontend'].get('hud_profile')}
                    catalog['token'] = token
                    return self.reply(catalog)
                if path in ('/', '/boot.html'):
                    return self.reply((args.web_root / 'boot.html').read_bytes(), kind='text/html; charset=utf-8')
                resource = (args.web_root / path.lstrip('/')).resolve()
                if path.startswith('/assets/') and resource.parent == (args.web_root / 'assets').resolve() and resource.suffix in ('.js', '.css'):
                    return self.reply(resource.read_bytes(), kind=mimetypes.guess_type(resource.name)[0] or 'application/octet-stream')
            except (ValueError, OSError) as error:
                return self.reply({'error': str(error)}, 400)
            return self.reply({'error': 'Page unavailable'}, 404)

        def do_POST(self):
            if self.path != '/launcher/action' or not self.allowed() or not secrets.compare_digest(self.headers.get('X-Launcher-Token', ''), token):
                return self.reply({'error': 'Invalid launcher request'}, 403)
            try:
                length = int(self.headers.get('Content-Length', '0'))
                if not 0 < length <= 4096:
                    raise ValueError('Invalid launcher request size')
                choice = json.loads(self.rfile.read(length))
                if choice == {'quit': True}:
                    self.reply({'ok': True})
                    threading.Thread(target=self.server.shutdown, daemon=True).start()
                    return
                if (not isinstance(choice, dict) or set(choice) != {'game', 'pack', 'entry'}
                        or not all(isinstance(value, str) for value in choice.values())
                        or choice['entry'] not in ENTRIES):
                    raise ValueError('Invalid game selection')
                catalog = discover(args.library, repo, local)
                if choice['pack'] not in VISUALS and not any(
                    pack['schema'] == BROWSER_ART and pack['name'] == choice['pack'] for pack in catalog['packs']
                ):
                    raise ValueError('The selected visual pack is unavailable. Rescan to retry.')
                row = next((row for row in catalog['games'] if row['slug'] == choice['game'] and row['ready']), None)
                if row is None:
                    raise ValueError('The selected game is unavailable. Rescan to retry.')
                if choice['pack'] != 'classic' and row['manifest']['frontend'].get('hud_profile') != 'mc2-classic':
                    raise ValueError('The selected realm uses the classic renderer')
                port = open_game(choice, row)
                directory = data_directory()
                directory.mkdir(parents=True, exist_ok=True)
                staged = directory / f'.launcher-{os.getpid()}.json'
                staged.write_text(json.dumps(choice, indent=2))
                staged.replace(directory / 'launcher.json')
                return self.reply({'port': port})
            except (ValueError, OSError) as error:
                return self.reply({'error': str(error)}, 400)

    with ThreadingHTTPServer((args.host, args.port), Handler) as server:
        if on_listen:
            on_listen(server.server_port)
        print(f'Browser realm selector: http://{args.host}:{server.server_port}', flush=True)
        try:
            server.serve_forever(poll_interval=.2)
        finally:
            with child_lock:
                stop_child()


class LauncherLink:
    """Open the selector from a directly launched local game on first request."""
    def __init__(self, library, web_root, desktop_frontend):
        self.args = SimpleNamespace(library=library, web_root=web_root, desktop_frontend=desktop_frontend,
                                    host='127.0.0.1', port=0)
        self.port = None
        self.thread = None
        self.lock = threading.Lock()

    def open(self):
        with self.lock:
            if self.thread is not None and self.thread.is_alive() and self.port is not None:
                return self.port
            ready = queue.Queue(maxsize=1)
            repo = Path(__file__).resolve().parents[2]
            local = Path(os.environ.get('MC_LAUNCHER_LOCAL', Path.cwd()))

            def start():
                try:
                    serve(self.args, repo, local, ready.put)
                except (ValueError, OSError) as error:
                    ready.put(error)

            self.thread = threading.Thread(target=start, daemon=True)
            self.thread.start()
            result = ready.get(timeout=8)
            if isinstance(result, Exception):
                raise result
            self.port = result
            return result
