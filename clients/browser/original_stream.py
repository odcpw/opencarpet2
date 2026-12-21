"""Persistent geometry transport. Only the native owner may apply game commands."""
import base64
import hashlib
import json
import socket
import struct
import threading
import time
import zlib

# Leave enough space for a round trip at 30 Hz. Each viewer has its own
# window, independent of game commands and the other players' snapshots.
MAX_IN_FLIGHT = 4


def _exact(reader, count):
    data = reader.read(count)
    if len(data) != count:
        raise EOFError
    return data


def _read_message(reader, send):
    """Read a bounded masked text message, including interleaved control frames."""
    message = bytearray()
    fragmented = False
    while True:
        flags, size = _exact(reader, 2)
        final, opcode = flags & 128, flags & 15
        if flags & 112 or not size & 128:
            raise ValueError("invalid WebSocket flags")
        size &= 127
        if opcode >= 8 and (not final or size > 125):
            raise ValueError("invalid control frame")
        if size == 126:
            size = struct.unpack(">H", _exact(reader, 2))[0]
        elif size == 127:
            size = struct.unpack(">Q", _exact(reader, 8))[0]
        if size + len(message) > 8192:
            raise ValueError("game command exceeds stream limit")
        mask = _exact(reader, 4)
        data = bytes(b ^ mask[i % 4] for i, b in enumerate(_exact(reader, size)))
        if opcode == 8:
            send(8, data)
            raise EOFError
        if opcode == 9:
            send(10, data)
            continue
        if opcode == 10:
            continue
        if opcode != (0 if fragmented else 1):
            raise ValueError("expected a text message")
        message.extend(data)
        if final:
            return json.loads(message.decode("utf-8"))
        fragmented = True


def _difference(data, previous):
    # XOR against the last successfully sent publication before DEFLATE. Native
    # row identities, spell tables and unchanged sprites then compress to runs.
    if len(data) != len(previous):
        return data
    return (int.from_bytes(data, "little") ^ int.from_bytes(previous, "little")).to_bytes(len(data), "little")


def stream_game(handler, slot, dispatch, stream_id, release_input, *, flow_control=False):
    key = handler.headers.get("Sec-WebSocket-Key", "")
    try:
        valid_key = len(base64.b64decode(key, validate=True)) == 16
    except ValueError:
        valid_key = False
    if (not valid_key or handler.headers.get("Upgrade", "").lower() != "websocket"
            or "upgrade" not in handler.headers.get("Connection", "").lower().replace(" ", "").split(",")
            or handler.headers.get("Sec-WebSocket-Version") != "13"):
        return handler.send_json(400, {"error": "invalid WebSocket handshake"})
    accept = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest())
    handler.wfile.write(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                        b"Sec-WebSocket-Accept: " + accept + b"\r\n\r\n")
    handler.close_connection = True
    handler.connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    bridge = handler.server.bridge
    closed = threading.Event()
    write_lock = threading.Lock()
    sent = decoded = 0

    def send(opcode, payload):
        length = len(payload)
        header = bytes([128 | opcode])
        if length < 126:
            header += bytes([length])
        elif length < 65536:
            header += struct.pack(">BH", 126, length)
        else:
            header += struct.pack(">BQ", 127, length)
        with write_lock:
            handler.wfile.write(header + payload)

    def available():
        return (not bridge.error and bridge.renderer == "geometry" and not bridge.modern
                and bridge.phase in ("playing", "paused")
                and (slot is None or bridge.coop is not None and slot < bridge.coop["human_count"]))

    def snapshots():
        nonlocal sent
        previous = {}
        previous_map = {}
        previous_frame = previous_obs = previous_terrain = b""
        audio_tail = None
        last = None
        try:
            while not closed.is_set():
                with bridge.pub_cond:
                    def changed():
                        pubs = bridge._pubs_for_slot(slot)
                        return (closed.is_set() or bridge.stop.is_set() or not available()
                                or (pubs and pubs[-1] is not last
                                    and (not flow_control or sent - decoded < MAX_IN_FLIGHT)))
                    bridge.pub_cond.wait_for(changed)
                    if closed.is_set() or bridge.stop.is_set():
                        return
                    if not available():
                        send_status = True
                    else:
                        send_status = False
                        # Skip stale, unsent states, never a delta on the wire.
                        # The baseline remains the last snapshot this seat received.
                        last = bridge._pubs_for_slot(slot)[-1]
                        sent += 1
                if send_status:
                    send(1, b'{"phase_changed":true}')
                    return
                _, frame, state, observation, _, terrain, *_ = last
                metadata = {k: v for k, v in state.items() if k not in ("minimap", "gameplay_audio")}
                delta = {k: v for k, v in metadata.items() if k not in previous or previous[k] != v}
                removed = list(previous.keys() - metadata.keys())
                minimap = state["minimap"]
                map_delta = {}
                for key, value in minimap.items():
                    if key in ("entities", "marks"):
                        value = value.packed if value else b""
                    if key not in previous_map or previous_map[key] != value:
                        map_delta[key] = base64.b64encode(value).decode() if isinstance(value, bytes) else value
                        previous_map[key] = value
                voices = state["gameplay_audio"]
                # Commands form a sliding journal. Retain the overlap even when
                # native arbitration releases previously waiting voices out of order.
                append_from = 0
                if audio_tail is not None:
                    for i in range(len(voices) - 1, -1, -1):
                        if voices[i] is audio_tail:
                            append_from = i + 1
                            break
                audio_tail = voices[-1] if voices else None
                patch = json.dumps([delta, removed, map_delta, len(voices), voices[append_from:]],
                                   separators=(",", ":")).encode()
                header = struct.pack("<4sIII", b"MCB1", len(frame), len(patch), len(observation))
                terrain_delta = b"" if terrain is previous_terrain else _difference(terrain, previous_terrain)
                # Stream envelope: optional fixed-size visual planes, then the MCB1 publication.
                send(2, zlib.compress(b"".join((struct.pack("<I", len(terrain_delta)), terrain_delta, header,
                                               _difference(frame, previous_frame), patch,
                                               _difference(observation, previous_obs))), level=1))
                # A player can coast without changing input or issuing a tmap draw.
                # A successful delivery keeps that controller active.
                bridge.last_contact = time.monotonic()
                previous_terrain = terrain
                previous = metadata
                previous_frame, previous_obs = frame, observation
        except OSError:
            pass
        finally:
            try: handler.connection.shutdown(socket.SHUT_RDWR)
            except OSError: pass

    sender = threading.Thread(target=snapshots, name="original-stream-output", daemon=True)
    hello = {"stream": stream_id}
    if flow_control:
        hello["flow"] = 1
    send(1, json.dumps(hello).encode())
    sender.start()
    try:
        while not closed.is_set():
            message = _read_message(handler.rfile, send)
            if flow_control and isinstance(message, dict) and message.keys() == {"decoded"}:
                number = message["decoded"]
                with bridge.pub_cond:
                    if type(number) is not int or number != decoded + 1 or number > sent:
                        raise ValueError("invalid snapshot acknowledgement")
                    full = sent - decoded == MAX_IN_FLIGHT
                    decoded = number
                    if full:
                        bridge.pub_cond.notify_all()
                continue
            dispatch(message, send)
    except (EOFError, OSError):
        pass
    except (ValueError, TypeError, KeyError, PermissionError, BlockingIOError) as error:
        try: send(8, struct.pack(">H", 1008) + str(error).encode()[:100])
        except OSError: pass
    finally:
        closed.set()
        with bridge.pub_cond:
            bridge.pub_cond.notify_all()
        try: handler.connection.shutdown(socket.SHUT_RDWR)
        except OSError: pass
        release_input()
        sender.join()
