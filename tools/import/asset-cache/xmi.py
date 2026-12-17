"""Miles XMIDI to format-0 SMF conversion.

IFF and event format: Miles AIL 2.0 Extended MIDI File Format specification.
XMIDI intervals are 1/120 second. Tempo metadata is deliberately ignored;
SMF uses 60 ticks per quarter at its default 500,000 microseconds per quarter.
Dynamic XMIDI controllers are preserved as MIDI controller events, but their
interactive loop/branch behavior requires an XMIDI-aware player.
"""
from __future__ import annotations

import struct


def _vlq(value: int) -> bytes:
    if not 0 <= value <= 0x0fffffff:
        raise ValueError("MIDI delta exceeds four-byte VLQ")
    out = [value & 127]
    value >>= 7
    while value:
        out.append(128 | (value & 127))
        value >>= 7
    return bytes(reversed(out))


def _read_vlq(data: bytes, pos: int) -> tuple[int, int]:
    value = 0
    for _ in range(4):
        if pos >= len(data):
            raise ValueError("truncated XMIDI VLQ")
        byte = data[pos]
        pos += 1
        value = (value << 7) | (byte & 127)
        if byte < 128:
            return value, pos
    raise ValueError("XMIDI VLQ exceeds four bytes")


def _chunks(data: bytes):
    pos = 0
    while pos < len(data):
        if pos + 8 > len(data):
            raise ValueError("truncated IFF chunk header")
        name = data[pos:pos + 4]
        size = int.from_bytes(data[pos + 4:pos + 8], "big")
        end = pos + 8 + size
        if end > len(data):
            raise ValueError("truncated IFF chunk")
        yield name, data[pos + 8:end]
        pos = end + (size & 1)
        if pos > len(data):
            raise ValueError("missing IFF padding")


def _sequences(data: bytes):
    for name, contents in _chunks(data):
        if name in (b"FORM", b"CAT "):
            if len(contents) < 4:
                raise ValueError("truncated IFF container type")
            kind = contents[:4]
            if name == b"FORM" and kind == b"XMID":
                events = [body for tag, body in _chunks(contents[4:]) if tag == b"EVNT"]
                if len(events) != 1:
                    raise ValueError("XMID must contain exactly one EVNT chunk")
                yield events[0]
            elif kind in (b"XDIR", b"XMID"):
                yield from _sequences(contents[4:])


def convert(data: bytes, sequence: int = 0) -> bytes:
    """Convert one sequence, preserving event order and note durations."""
    if sequence < 0:
        raise ValueError("negative sequence index")
    sequences = list(_sequences(data))
    if sequence >= len(sequences):
        raise ValueError("XMIDI sequence not found")
    data = sequences[sequence]
    pos = tick = order = 0
    events = []
    end_tick = None
    while pos < len(data):
        while pos < len(data) and data[pos] < 128:
            tick += data[pos]
            pos += 1
        if pos == len(data):
            raise ValueError("XMIDI delay without event")
        status = data[pos]
        pos += 1
        if status == 0xff:
            if pos >= len(data):
                raise ValueError("truncated XMIDI meta event")
            meta = data[pos]
            pos += 1
            size, pos = _read_vlq(data, pos)
            if pos + size > len(data):
                raise ValueError("truncated XMIDI meta payload")
            payload = data[pos:pos + size]
            pos += size
            if meta == 0x2f:
                if size:
                    raise ValueError("invalid end-of-track event")
                end_tick = tick
                break
            if meta == 0x51:
                continue
            event = bytes([status, meta]) + _vlq(size) + payload
        elif status in (0xf0, 0xf7):
            size, pos = _read_vlq(data, pos)
            if pos + size > len(data):
                raise ValueError("truncated XMIDI SysEx")
            event = bytes([status]) + _vlq(size) + data[pos:pos + size]
            pos += size
        elif 0x80 <= status < 0xf0:
            count = 1 if status & 0xf0 in (0xc0, 0xd0) else 2
            if pos + count > len(data) or any(x >= 128 for x in data[pos:pos + count]):
                raise ValueError("invalid XMIDI channel event")
            params = data[pos:pos + count]
            pos += count
            event = bytes([status]) + params
            if status & 0xf0 == 0x90:
                duration, pos = _read_vlq(data, pos)
                # Later source events at the same tick follow this generated off.
                events.append((tick + duration, order + 1, bytes([0x80 | (status & 15), params[0], 0])))
        else:
            raise ValueError(f"unsupported XMIDI status {status:#x}")
        events.append((tick, order, event))
        order += 2
    if end_tick is None:
        raise ValueError("XMIDI sequence has no end marker")
    events.sort(key=lambda event: (event[0], event[1]))
    track = bytearray()
    previous = 0
    for at, _, event in events:
        track += _vlq(at - previous) + event
        previous = at
    track += _vlq(max(end_tick, previous) - previous) + b"\xff\x2f\x00"
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 60) + b"MTrk" + struct.pack(">I", len(track)) + track
