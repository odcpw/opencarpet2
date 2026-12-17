from __future__ import annotations

import importlib.util
from pathlib import Path
import struct
import unittest

TOOL = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("clean_xmi", TOOL / "xmi.py")
xmi = importlib.util.module_from_spec(spec)
spec.loader.exec_module(xmi)


def chunk(tag, body):
    return tag + struct.pack(">I", len(body)) + body + (b"\0" if len(body) & 1 else b"")


def xmidi(events):
    return chunk(b"FORM", b"XMID" + chunk(b"TIMB", b"\0\0") + chunk(b"EVNT", events))


def read_track(midi):
    if midi[:14] != b"MThd\0\0\0\x06\0\0\0\x01\0\x3c" or midi[14:18] != b"MTrk":
        raise ValueError("invalid MIDI header")
    end = 22 + int.from_bytes(midi[18:22], "big")
    if end != len(midi):
        raise ValueError("invalid MIDI track length")
    pos = 22
    tick = 0
    found = []
    def vlq():
        nonlocal pos
        value = 0
        for _ in range(4):
            if pos >= end:
                raise ValueError("truncated MIDI")
            byte = midi[pos]
            pos += 1
            value = value * 128 + (byte & 127)
            if byte < 128:
                return value
        raise ValueError("invalid MIDI VLQ")
    while pos < end:
        tick += vlq()
        status = midi[pos]
        pos += 1
        if status == 0xff:
            meta = midi[pos]
            pos += 1
            size = vlq()
            pos += size
            if meta == 0x2f:
                if size or pos != end:
                    raise ValueError("invalid end marker")
                return found
        elif status in (0xf0, 0xf7):
            size = vlq()
            pos += size
        elif 0x80 <= status < 0xf0:
            size = 1 if status & 0xf0 in (0xc0, 0xd0) else 2
            params = midi[pos:pos + size]
            if len(params) != size or any(byte >= 128 for byte in params):
                raise ValueError("invalid MIDI event")
            pos += size
            found.append((tick, status, params))
        else:
            raise ValueError("invalid MIDI status")
        if pos > end:
            raise ValueError("truncated MIDI event")
    raise ValueError("missing end marker")


class XmiTests(unittest.TestCase):
    def test_note_durations_and_summed_delays(self):
        source = xmidi(b"\x90\x3c\x64\x81\x00\x7f\x01\xb0\x77\x00\xff\x2f\x00")
        self.assertEqual(read_track(xmi.convert(source)), [
            (0, 0x90, b"\x3c\x64"), (128, 0x80, b"\x3c\0"),
            (128, 0xb0, b"\x77\0")])

    def test_sysex_and_tempo_meta(self):
        source = xmidi(b"\xff\x51\x03\x07\xa1\x20\xf0\x02\x01\xf7\xc0\x05\xff\x2f\x00")
        self.assertEqual(read_track(xmi.convert(source)), [(0, 0xc0, b"\x05")])

    def test_bad_extents_and_missing_end(self):
        for source in (b"FORM\0", xmidi(b"\x90\x3c\x64\x80"), xmidi(b"\xb0\x01\x02")):
            with self.subTest(source=source), self.assertRaises(ValueError):
                xmi.convert(source)

    def test_retail_music_sequences(self):
        source = TOOL.parents[2] / "private/original/mc2/CD_Files/SOUND/MUSIC.DAT"
        if not source.is_file():
            self.skipTest("retail MUSIC.DAT unavailable")
        data = source.read_bytes()
        offset = count = 0
        while True:
            offset = data.find(b"FORM\0\0\0\x0eXDIR", offset)
            if offset < 0:
                break
            form_end = offset + 8 + int.from_bytes(data[offset + 4:offset + 8], "big")
            self.assertEqual(data[form_end:form_end + 4], b"CAT ")
            end = form_end + 8 + int.from_bytes(data[form_end + 4:form_end + 8], "big")
            events = read_track(xmi.convert(data[offset:end]))
            self.assertTrue(events)
            count += 1
            offset = end
        self.assertEqual(count, 48)


if __name__ == "__main__":
    unittest.main()
