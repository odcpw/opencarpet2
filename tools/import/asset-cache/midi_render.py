"""Render standard MIDI to stereo PCM without bundled synthesizer libraries."""
from __future__ import annotations

import array
import io
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import wave

RATE = 44100
TABLE = tuple(
    round(4500 * math.sin(2 * math.pi * i / 2048)
          + 1500 * math.sin(4 * math.pi * i / 2048))
    for i in range(2048)
)


def _var(data, pos):
    value = 0
    for _ in range(4):
        if pos >= len(data):
            raise ValueError('truncated MIDI variable integer')
        b = data[pos]; pos += 1
        value = value * 128 + (b & 127)
        if b < 128:
            return value, pos
    raise ValueError('invalid MIDI variable integer')


def _events(data):
    if data[:4] != b'MThd' or len(data) < 14:
        raise ValueError('invalid MIDI header')
    header_size, fmt, tracks, division = struct.unpack_from('>IHHH', data, 4)
    if header_size < 6 or fmt not in (0, 1) or division == 0 or division & 0x8000:
        raise ValueError('unsupported MIDI format or time division')
    pos = 8 + header_size
    events = []
    for track in range(tracks):
        if data[pos:pos + 4] != b'MTrk' or pos + 8 > len(data):
            raise ValueError('invalid MIDI track')
        size = int.from_bytes(data[pos + 4:pos + 8], 'big'); pos += 8
        end = pos + size
        if end > len(data):
            raise ValueError('truncated MIDI track')
        tick = 0; running = None; order = 0
        while pos < end:
            delta, pos = _var(data, pos); tick += delta
            if pos >= end:
                raise ValueError('truncated MIDI event')
            if data[pos] >= 128:
                status = data[pos]; pos += 1
                if status < 0xf0:
                    running = status
            elif running is not None:
                status = running
            else:
                raise ValueError('missing MIDI running status')
            if status == 0xff:
                if pos >= end: raise ValueError('truncated MIDI meta event')
                kind = data[pos]; pos += 1
                length, pos = _var(data, pos)
                if pos + length > end: raise ValueError('truncated MIDI meta payload')
                payload = data[pos:pos + length]; pos += length
                if kind == 0x51 and length == 3:
                    events.append((tick, track, order, status, kind, int.from_bytes(payload, 'big')))
                if kind == 0x2f:
                    events.append((tick, track, order, status, kind, 0)); break
            elif status in (0xf0, 0xf7):
                length, pos = _var(data, pos); pos += length
                if pos > end: raise ValueError('truncated MIDI system event')
                running = None
            elif 0x80 <= status < 0xf0:
                length = 1 if status & 0xf0 in (0xc0, 0xd0) else 2
                if pos + length > end or any(b >= 128 for b in data[pos:pos + length]):
                    raise ValueError('invalid MIDI channel event')
                a = data[pos]; b = data[pos + 1] if length == 2 else 0; pos += length
                events.append((tick, track, order, status, a, b))
            else:
                raise ValueError('unsupported MIDI event')
            order += 1
        pos = end
    return division, sorted(events)


def synthesize(midi: bytes) -> bytes:
    """Simple deterministic additive synthesizer honoring tempo and note events."""
    division, events = _events(midi)
    channels = [100] * 16
    voices = {}
    pcm = array.array('h')
    tempo = 500000; tick = 0; elapsed = 0; frames = 0
    for at, _, _, status, a, b in events:
        elapsed += (at - tick) * tempo * RATE
        target = elapsed // (division * 1000000)
        count = target - frames
        if count > RATE * 3600:
            raise ValueError('MIDI duration too large')
        for _ in range(count):
            sample = 0
            for voice in voices.values():
                sample += TABLE[(voice[0] >> 21) & 2047] * voice[2] // 127
                voice[0] = (voice[0] + voice[1]) & 0xffffffff
            sample = max(-32768, min(32767, sample))
            pcm.append(sample); pcm.append(sample)
        frames = target; tick = at
        if status == 0xff:
            if a == 0x51 and b: tempo = b
            continue
        channel = status & 15; kind = status & 0xf0
        if kind == 0x90 and b:
            step = round(440 * 2 ** ((a - 69) / 12) * (1 << 32) / RATE)
            voices[(channel, a)] = [0, step, b * channels[channel] // 127]
        elif kind == 0x80 or kind == 0x90:
            voices.pop((channel, a), None)
        elif kind == 0xb0:
            if a == 7: channels[channel] = b
            if a in (120, 123):
                voices = {key: value for key, value in voices.items() if key[0] != channel}
    if os.sys.byteorder != 'little': pcm.byteswap()
    output = io.BytesIO()
    with wave.open(output, 'wb') as wav:
        wav.setnchannels(2); wav.setsampwidth(2); wav.setframerate(RATE); wav.writeframes(pcm.tobytes())
    return output.getvalue()


def render(midi: bytes) -> tuple[bytes, str]:
    """Try a user-installed renderer; fall back if it is unavailable or fails."""
    timidity = shutil.which('timidity')
    fluid = shutil.which('fluidsynth')
    fonts = [Path(p) for p in ('/usr/share/sounds/sf2/default-GM.sf2', '/usr/share/soundfonts/default.sf2')]
    font = next((p for p in fonts if p.is_file()), None)
    with tempfile.TemporaryDirectory() as td:
        source, target = Path(td) / 'input.mid', Path(td) / 'output.wav'
        source.write_bytes(midi)
        commands = []
        if timidity: commands.append(('timidity', [timidity, str(source), '-Ow', '-o', str(target)]))
        if fluid and font: commands.append(('fluidsynth', [fluid, '-ni', str(font), str(source), '-F', str(target), '-r', str(RATE)]))
        for name, command in commands:
            try:
                subprocess.run(command, check=True, capture_output=True, timeout=180)
                with wave.open(str(target), 'rb') as wav:
                    if wav.getnframes() and wav.getsampwidth() == 2:
                        return target.read_bytes(), name
            except (OSError, subprocess.SubprocessError, wave.Error, EOFError):
                pass
    return synthesize(midi), 'python-additive'
