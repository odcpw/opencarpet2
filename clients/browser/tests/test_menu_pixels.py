from pathlib import Path
import struct
import sys
import unittest
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from original_desktop_ui import WIDTH, HEIGHT, changed_rect, rgba_png, scroll_pixels


class MenuPixels(unittest.TestCase):
    def test_rgb_and_alpha_changes_round_trip(self):
        original = bytes(WIDTH * HEIGHT * 4)
        pixels = bytearray(original)
        self.assertIsNone(changed_rect(original, pixels))
        pixels[4 * (WIDTH * 3 + 7)] = 73
        pixels[4 * (WIDTH * 4 + 9) + 3] = 255
        rect = changed_rect(original, pixels)
        self.assertEqual(rect, (7, 3, 10, 5))
        png = rgba_png(pixels, rect)
        self.assertEqual(struct.unpack_from(">II", png, 16), (3, 2))
        self.assertEqual(zlib.decompress(png[41:]), b"\0I" + bytes(23) + b"\xff")

    def test_map_wrap_in_both_directions(self):
        pixels = bytearray(WIDTH * HEIGHT * 4)
        pixels[:4] = b"rgba"
        moved = scroll_pixels(pixels, 1, 1)
        self.assertEqual(moved[-4:], b"rgba")
        self.assertEqual(scroll_pixels(moved, -1, -1), pixels)
