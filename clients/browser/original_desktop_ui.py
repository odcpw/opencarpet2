"""Render the native menu on its runtime owner thread, sending changed pixels only."""
import base64
import ctypes as c
import struct
import json
import zlib

WIDTH, HEIGHT = 640, 480


def changed_rect(previous, current):
    """Find the changed RGBA columns using one integer mask per changed row."""
    stride = WIDTH * 4
    top, bottom, columns = HEIGHT, 0, 0
    for y in range(HEIGHT):
        row = slice(y * stride, (y + 1) * stride)
        before, after = previous[row], current[row]
        if before != after:
            top, bottom = min(top, y), y + 1
            columns |= int.from_bytes(before, "little") ^ int.from_bytes(after, "little")
    if not columns:
        return None
    left = ((columns & -columns).bit_length() - 1) // 32
    return left, top, (columns.bit_length() + 31) // 32, bottom


def rgba_png(pixels, rect):
    """Encode one unfiltered RGBA8 rectangle with the standard PNG chunks."""
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    x, y, right, bottom = rect
    header = struct.pack(">IIBBBBB", right - x, bottom - y, 8, 6, 0, 0, 0)
    rows = b"".join(b"\0" + pixels[(row * WIDTH + x) * 4:(row * WIDTH + right) * 4]
                    for row in range(y, bottom))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
            chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


def scroll_pixels(pixels, dx, dy):
    stride = WIDTH * 4
    shift = (dy % HEIGHT) * stride
    pixels = pixels[shift:] + pixels[:shift]
    offset = (dx % WIDTH) * 4
    if not offset:
        return pixels
    return b"".join(pixels[row + offset:row + stride] + pixels[row:row + offset]
                    for row in range(0, len(pixels), stride))


class DesktopFrontend:
    def __init__(self, native, generated, profile, menu, packages, music, speech, media, hud):
        self.lib = native.lib
        self.previous = None
        self.map_pixels = self.map_viewport = None
        self.screen = (c.c_uint32 * (WIDTH * HEIGHT))()
        self.pcm = (c.c_int16 * (44100 // 4 * 2))()
        self.lib.mc_browser_frontend_open.argtypes = [c.c_char_p]
        self.lib.mc_browser_frontend_frame.argtypes = [c.POINTER(c.c_uint64), c.c_char_p, c.c_uint64,
                                                     c.POINTER(c.c_uint32), c.c_size_t]
        self.lib.mc_browser_frontend_audio.argtypes = [c.POINTER(c.c_int16), c.c_size_t]
        self.map_position = getattr(self.lib, 'mc_browser_frontend_map_viewport', None)
        if self.map_position is not None:
            self.map_position.argtypes = []
            self.map_position.restype = c.c_int
        config = dict(generated=str(generated), profile=str(profile), menu=str(menu), packages=packages,
                      music=str(music), speech=str(speech), media=str(media), hud=str(hud))
        if self.lib.mc_browser_frontend_open(json.dumps(config).encode()) != 0:
            raise ValueError("original desktop menu cache could not be loaded")

    def frame(self, native, request):
        events = request.get('events', [])
        elapsed = request.get('elapsed_us', 0)
        if type(elapsed) is not int or not 0 <= elapsed <= 250000 or not isinstance(events, list) or len(events) > 96:
            raise ValueError('invalid menu frame')
        for event in events:
            if not isinstance(event, dict) or event.get('type') not in ('move', 'down', 'up', 'key', 'text', 'wheel', 'navigate', 'click_cursor', 'joystick'):
                raise ValueError('invalid menu event')
            if event['type'] in ('move', 'down', 'up') and not all(type(event.get(k)) is int and 0 <= event[k] < limit for k, limit in [('x', WIDTH), ('y', HEIGHT)]):
                raise ValueError('menu pointer outside view')
            if event['type'] == 'joystick' and (
                    not all(type(event.get(k)) is int and -32768 <= event[k] <= 32767 for k in ('roll', 'pitch'))
                    or not all(type(event.get(k)) is bool for k in ('down', 'connected'))):
                raise ValueError('invalid joystick sample')
            if event['type'] == 'navigate' and (event.get('dx'), event.get('dy')) not in ((-1, 0), (1, 0), (0, -1), (0, 1)):
                raise ValueError('invalid menu direction')
            if event['type'] == 'click_cursor' and event.get('button') not in (1, 3):
                raise ValueError('invalid menu button')
            if event['type'] == 'text'  and (not isinstance(event.get('text'), str) or len(event['text']) > 80):
                raise ValueError('invalid menu text')
        outcome = self.lib.mc_browser_frontend_frame(c.byref(native.handle), json.dumps(events).encode(),
                                                    elapsed, self.screen, len(self.screen))
        if outcome < 0:
            raise ValueError('desktop menu frame failed')
        pixels = bytes(self.screen)
        viewport = self.map_position() if request.get('map_delta') and self.map_position is not None else -1
        reply = self.map_frame(pixels, viewport, request.get('full')) if viewport >= 0 else self.png_frame(
            pixels, request.get('full'))
        samples = elapsed * 44100 // 1000000 * 2
        if samples and self.lib.mc_browser_frontend_audio(self.pcm, samples):
            reply['pcm'] = base64.b64encode(c.string_at(self.pcm, samples * 2)).decode()
        if outcome == 5 and "pcm" not in reply:
            reply["idle"] = True
        return outcome, reply

    def png_frame(self, pixels, full):
        self.map_pixels = self.map_viewport = None
        rect = ((0, 0, WIDTH, HEIGHT) if full or self.previous is None else
                changed_rect(self.previous, pixels))
        self.previous = pixels
        reply = {'x': 0, 'y': 0}
        if rect:
            reply.update(x=rect[0], y=rect[1], png=base64.b64encode(rgba_png(pixels, rect)).decode())
        return reply

    def map_frame(self, pixels, viewport, full):
        self.previous = None
        x, y = viewport & 1023, viewport >> 10
        previous = None if full else self.map_pixels
        patch = {'dx': 0, 'dy': 0, 'keyframe': previous is None}
        if previous is not None:
            old_x, old_y = self.map_viewport
            dx, dy = x - old_x, y - old_y
            patch.update(dx=dx, dy=dy)
            # Compare against the scrolled map. Matching terrain becomes
            # zeroes while the border, portals and cursor retain exact colors.
            if dx or dy:
                previous = scroll_pixels(previous, dx, dy)
            residual = int.from_bytes(pixels, 'little') ^ int.from_bytes(previous, 'little')
            delta = residual.to_bytes(len(pixels), 'little') if residual else None
        else:
            delta = pixels
        if delta is not None:
            patch['rgba'] = base64.b64encode(zlib.compress(delta, level=1)).decode()
        self.map_pixels, self.map_viewport = pixels, (x, y)
        return {'x': 0, 'y': 0, 'map': patch}

    def close(self):
        self.lib.mc_browser_frontend_close()
