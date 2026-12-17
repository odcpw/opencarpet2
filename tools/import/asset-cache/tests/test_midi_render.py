import io
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import patch
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import midi_render


def midi(track):
    return b'MThd' + struct.pack('>IHHH', 6, 0, 1, 60) + b'MTrk' + struct.pack('>I', len(track)) + track


class MidiRenderTest(unittest.TestCase):
    def test_python_fallback_is_audible_and_deterministic(self):
        song = midi(bytes.fromhex('00903c643c803c0000ff2f00'))
        with patch.object(midi_render.shutil, 'which', return_value=None):
            first, backend = midi_render.render(song)
            second, _ = midi_render.render(song)
        self.assertEqual(backend, 'python-additive')
        self.assertEqual(first, second)
        with wave.open(io.BytesIO(first), 'rb') as wav:
            self.assertEqual((wav.getnchannels(), wav.getsampwidth(), wav.getframerate(), wav.getnframes()), (2, 2, 44100, 22050))
            self.assertTrue(any(wav.readframes(wav.getnframes())))

    def test_rejects_truncated_input(self):
        with self.assertRaises(ValueError):
            midi_render.synthesize(b'MThd')


if __name__ == '__main__':
    unittest.main()
