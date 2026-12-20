"""Manifest-selected authored game host over the native runtime and MCPO."""
from __future__ import annotations

import ctypes as c
import base64
import json
import os
import secrets
import mimetypes
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import urlsplit

from original_bridge import Native, validate_command

HERE = Path(__file__).resolve().parent
U64, U32, PTR = c.c_uint64, c.c_uint32, c.c_void_p


def resolve_manifest(library: Path, path: Path):
    lib = c.CDLL(str(library.resolve()))
    fn = lib.mc_game_manifest_resolve_json_v1
    fn.argtypes = [PTR, U32, PTR, U32, PTR]
    fn.restype = c.c_int32
    raw = str(path.resolve()).encode()
    length = U32()
    # Resolution validates the installed package paths. Supply the existing
    # maximum up front so large campaigns only pay for this step once.
    data = c.create_string_buffer(2 * 1024 * 1024)
    status = fn(raw, len(raw), data, len(data), c.byref(length))
    if status or not 0 < length.value <= len(data):
        raise ValueError(f"game manifest resolution failed ({status})")
    return json.loads(c.string_at(data, length.value))  # ubs:ignore — the shared native resolver serialized this JSON after validating the manifest.


class Game:
    def __init__(self, library, manifest):
        self.manifest = manifest
        self.native = Native(library, manifest['packages'], start_at_title=True,
                             expected_game_id=manifest['game_id'],
                             authored_game_workspace_path=manifest.get('authored_game_workspace_path'))
        if self.native.identity_value.get('package_kind') != 'authored':
            self.native.close()
            raise ValueError('authored host requires authored packages')
        self.sequence = 0
        lib = self.native.lib
        for name, args in {
            'mc_game_runtime_indexed_frame_copy_v1': [U64, U64, U64, U64, PTR, U32, PTR, U32, PTR, PTR],
            'mc_game_session_events_json_v1': [U64, U64, U64, U64, U32, PTR, U32, PTR],
            'mc_game_runtime_authored_audio_available_v1': [U64, U64, U64, U64, U64, PTR],
            'mc_game_runtime_authored_audio_copy_v1': [U64, U64, U64, U64, U64, PTR, U32, PTR],
            'mc_game_runtime_authored_hud_json_v1': [U64, U64, U64, U64, PTR, U32, PTR],
            'mc_game_runtime_save_world_json_v1': [U64, U64, U64, U64, PTR, U32, PTR],
            'mc_game_runtime_load_world_json_v1': [U64, U64, PTR, U32, PTR, U32],
        }.items():
            fn = getattr(lib, name); fn.argtypes = args; fn.restype = c.c_int32
        data_home = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share'))
        self.save_path = data_home / manifest['save_namespace'] / 'web-save.json'

    def state(self):
        return {'identity': self.native.identity_value, 'title': self.manifest['window_title'],
                'has_save': self.save_path.is_file()}

    def frame(self):
        outer, generation, tick = self.native.counters()
        pixels, colors = (c.c_ubyte * 64000)(), (c.c_ubyte * 768)()
        pn, cn = U32(), U32()
        self.native.check(self.native.lib.mc_game_runtime_indexed_frame_copy_v1(
            self.native.handle, outer, generation, tick, pixels, len(pixels), colors, len(colors),
            c.byref(pn), c.byref(cn)), 'copy authored frame')
        if (pn.value, cn.value) != (64000, 768):
            raise ValueError('authored frame has invalid dimensions')
        return bytes(pixels) + bytes(colors)

    def hud(self):
        outer, generation, tick = self.native.counters()
        presentation = self.native.read_json(self.native.lib.mc_game_runtime_authored_hud_json_v1,
                                             self.native.handle, outer, generation, tick)
        return presentation

    def audio(self):
        outer, generation, tick = self.native.counters()
        result = []
        while True:
            page = self.native.read_json(self.native.lib.mc_game_session_events_json_v1,
                                         self.native.handle, generation, tick, self.sequence, 100)['value']
            for event in page['events']:
                sequence = int(event['sequence'])
                available = c.c_uint8()
                self.native.check(self.native.lib.mc_game_runtime_authored_audio_available_v1(
                    self.native.handle, outer, generation, tick, sequence, c.byref(available)), 'audio availability')
                if available.value:
                    result.append(sequence)
                self.sequence = sequence
            if not page['has_more']:
                break
            if not page['events']:
                raise ValueError('event page did not advance')
        return result

    def wave(self, sequence):
        outer, generation, tick = self.native.counters()
        fn = self.native.lib.mc_game_runtime_authored_audio_copy_v1
        length = U32()
        status = fn(self.native.handle, outer, generation, tick, sequence, None, 0, c.byref(length))
        if status == 0 or not 0 < length.value <= 16 * 1024 * 1024:
            raise ValueError('audio event is unavailable')
        data = c.create_string_buffer(length.value)
        self.native.check(fn(self.native.handle, outer, generation, tick, sequence,
                             data, len(data), c.byref(length)), 'copy authored audio')
        return data.raw[:length.value]

    def action(self, request):
        if not isinstance(request, dict): raise ValueError('action must be an object')
        action = request.get('action')
        mode = self.native.identity_value['mode']
        clips = []
        console_reply = None
        if action == 'console':
            console_reply = self.native.debug_command(request['request'])
            line = request['request'].get('line', '').strip().lower()
            if line in ('win', 'complete'):
                if mode == 'paused':
                    self.native.control('resume', None)
                if self.native.finish_if_ready():
                    self.sequence = 0
        elif action == 'debug_warp':
            if mode in ('playing', 'paused'):
                self.native.return_to_title()
                mode = 'title'
            if mode == 'title':
                self.native.open_campaign_map()
            elif self.native.identity_value['campaign_menu']['phase'] == 'results':
                self.native.campaign_menu('dismiss_results')
            self.native.debug_command({'operation':'execute', 'line':'unlock_all'})
            self.native.campaign_menu('select_mission', request['level_id'])
            self.native.campaign_menu('start_mission'); self.native.open_pending(); self.sequence = 0
        elif action == 'new_game' and mode == 'title':
            self.native.open_campaign_map()
        elif action == 'start' and mode == 'campaign':
            if self.native.identity_value['campaign_menu']['phase'] == 'results':
                self.native.campaign_menu('dismiss_results')
            if request.get('level_id'):
                self.native.campaign_menu('select_mission', request['level_id'])
            self.native.campaign_menu('start_mission'); self.native.open_pending(); self.sequence = 0
        elif action == 'step' and mode == 'playing':
            command = dict(request['command'])
            selection = {key: command.pop(key) for key in
                         ('assign_spell', 'mark_spell', 'cycle_marked_spell') if key in command}
            self.native.step(dict(validate_command(command), **selection))
            # Copy one-shots while the producing session still exists: the
            # same turn can finish a mission and retire its event journal.
            clips = [base64.b64encode(self.wave(sequence)).decode('ascii')
                     for sequence in self.audio()]
            if self.native.finish_if_ready():
                self.sequence = 0
        elif action in ('pause', 'resume'):
            self.native.control(action, None)
        elif action == 'save' and mode in ('playing', 'paused', 'campaign'):
            identity = self.native.identity_value
            session = identity.get('session') or {}
            data = self.native.read_json(self.native.lib.mc_game_runtime_save_world_json_v1,
                                         self.native.handle, int(identity['generation']),
                                         int(session.get('generation', 0)), int(session.get('tick', 0)))
            data = json.dumps(data, separators=(',', ':')).encode()
            self.save_path.parent.mkdir(parents=True, exist_ok=True)
            temp = self.save_path.with_suffix('.tmp')
            try:
                temp.write_bytes(data); os.replace(temp, self.save_path)
            finally:
                temp.unlink(missing_ok=True)
        elif action == 'load':
            if self.save_path.stat().st_size > 16_000_000: raise ValueError('save exceeds size limit')
            self.load(self.save_path.read_bytes())
        elif action == 'title' and mode in ('playing', 'paused'):
            self.native.return_to_title(); self.sequence = 0
        else:
            raise ValueError('action is not available in this mode')
        return dict(self.state(), audio_clips=clips, console=console_reply)

    def load(self, saved):
        # Keep the current game alive until the candidate save has loaded and
        # its game identity has been checked, as the desktop does.
        native = self.native
        candidate = c.c_uint64()
        native.check(native.lib.mc_game_runtime_create_v1(c.byref(candidate)), 'create load runtime')
        try:
            native.check(native.lib.mc_game_runtime_load_world_json_v1(
                candidate, 1, native.request, len(native.request), saved, len(saved)), 'load world')
            identity = native.read_json(native.lib.mc_game_runtime_identity_json_v1, candidate)
            flow = identity.get('active_runtime_flow') or {}
            if flow.get('game_id') != self.manifest['game_id']:
                raise ValueError('save game ID does not match selected manifest')
            sequence = 0
            if identity['mode'] in ('playing', 'paused'):
                session = identity['session']
                page = native.read_json(native.lib.mc_game_session_events_json_v1,
                    candidate, int(session['generation']), int(session['tick']), 0, 1)['value']
                sequence = int(page['event_head'])
        except BaseException:
            native.check(native.lib.mc_game_runtime_destroy_v1(candidate), 'destroy failed load runtime')
            raise
        previous = native.handle
        native.handle, native.identity_value, self.sequence = candidate, identity, sequence
        native.check(native.lib.mc_game_runtime_destroy_v1(previous), 'destroy previous runtime')


def serve_game(path, library, host, port, web_root, entry=None):
    if host not in ('127.0.0.1', 'localhost'):
        raise ValueError('authored game host only accepts loopback addresses')
    manifest = resolve_manifest(library, path)
    game = Game(library, manifest)
    if entry == "Quick flight":
        game.native.open_campaign_map()
        game.native.campaign_menu("start_mission")
        game.native.open_pending()
    if not web_root:
        raise ValueError("Build the browser client with ./play browser --game")
    from boot_bridge import LauncherLink
    launcher = LauncherLink(library, web_root, True)
    token = secrets.token_urlsafe(32)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_): pass
        def reply(self, data, content_type='application/json', status=200):
            if isinstance(data, dict): data = json.dumps(data, separators=(',', ':')).encode()
            self.send_response(status); self.send_header('Content-Type', content_type)
            self.send_header('Content-Length', str(len(data))); self.send_header('Cache-Control', 'no-store')
            self.send_header('X-Content-Type-Options', 'nosniff'); self.end_headers(); self.wfile.write(data)
        def do_GET(self):
            if self.headers.get('Host') not in (f'127.0.0.1:{self.server.server_port}', f'localhost:{self.server.server_port}'):
                return self.reply({'error':'invalid host'}, status=403)
            path = urlsplit(self.path).path
            try:
                if path in ('/', '/authored.html'):
                    return self.reply((web_root / 'authored.html').read_bytes(), 'text/html; charset=utf-8')
                file = (web_root / path.lstrip('/')).resolve()
                if path.startswith('/assets/') and file.parent == (web_root / 'assets').resolve() and file.suffix in ('.js', '.css'):
                    return self.reply(file.read_bytes(), mimetypes.guess_type(file.name)[0] or 'application/octet-stream')
                if path == '/api/state': return self.reply(dict(game.state(), token=token))
                if path == '/api/frame': return self.reply(game.frame(), 'application/octet-stream')
                if path == '/api/observation': return self.reply(game.native.observe(), 'application/octet-stream')
                if path == '/api/hud': return self.reply(game.hud())
                if path == '/api/spells':
                    return self.reply({'spells': game.hud().get('spells', [])})
                if path == '/api/audio': return self.reply({'events':game.audio()})
                if path.startswith('/api/audio/'):
                    return self.reply(game.wave(int(path.rsplit('/', 1)[1])), 'audio/wav')
                return self.reply({'error':'not found'}, status=404)
            except (ValueError, RuntimeError, OSError, KeyError) as exc:
                return self.reply({'error':str(exc)}, status=400)
        def do_POST(self):
            if self.headers.get('Host') not in (f'127.0.0.1:{self.server.server_port}', f'localhost:{self.server.server_port}') or self.headers.get('X-Game-Token') != token:
                return self.reply({'error':'forbidden'}, status=403)
            if self.path == '/launcher/start':
                try:
                    return self.reply({'port': launcher.open()})
                except (ValueError, OSError) as error:
                    return self.reply({'error': str(error)}, status=503)
            if self.path != '/api/action': return self.reply({'error':'not found'}, status=404)
            try:
                length = int(self.headers.get('Content-Length', '0'))
                if not 0 < length <= 8192: raise ValueError('invalid request size')
                return self.reply(game.action(json.loads(self.rfile.read(length))))
            except (ValueError, RuntimeError, OSError, KeyError, TypeError) as exc:
                return self.reply({'error':str(exc)}, status=400)

    try:
        server = HTTPServer((host, port), Handler)
    except BaseException:
        game.native.close()
        raise
    print(f'Authored native bridge: http://{host}:{server.server_port}', flush=True)
    try: server.serve_forever(poll_interval=.2)
    except KeyboardInterrupt: pass  # ubs:ignore — Ctrl-C requests normal local-server shutdown; cleanup follows.
    finally: server.server_close(); game.native.close()
