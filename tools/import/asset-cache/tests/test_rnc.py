import pathlib
import struct
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import rnc


def wrap(method, payload, output):
    return b'RNC' + bytes([method]) + struct.pack('>IIHHBB', len(output), len(payload), rnc.crc16(output), rnc.crc16(payload), 0, 1) + payload


class Writer:
    def __init__(self, method):
        self.data = bytearray()
        self.method = method
        self.used = 0

    def bits(self, value, count):
        for index in range(count):
            width = 16 if self.method == 1 else 8
            if self.used == 0:
                self.word = len(self.data)
                self.data.extend(bytes(width // 8))
            bit = (value >> (index if self.method == 1 else count - index - 1)) & 1
            if bit:
                pos = self.used if self.method == 1 else 7 - self.used
                self.data[self.word + pos // 8] |= 1 << (pos % 8)
            self.used = (self.used + 1) % width

    def literal(self, data):
        self.data.extend(data)


class RNCTest(unittest.TestCase):
    def test_crc_known_vector(self):
        self.assertEqual(rnc.crc16(b'123456789'), 0xbb3d)

    def test_method1_literals_and_overlap(self):
        w = Writer(1)
        w.bits(0, 2)
        # Raw alphabet: symbols 0 and 1, distance and length: symbol 0.
        for depths in ((1, 1), (1,), (1,)):
            w.bits(len(depths), 5)
            for depth in depths:
                w.bits(depth, 4)
        w.bits(2, 16)
        w.bits(1, 1)  # literal length 1
        w.literal(b'A')
        w.bits(0, 1)  # distance 1
        w.bits(0, 1)  # length 2
        w.bits(0, 1)  # final literal length 0
        self.assertEqual(rnc.decompress(wrap(1, w.data, b'AAA')), b'AAA')

    def test_method2_literal_and_overlap(self):
        w = Writer(2)
        w.bits(0, 2)
        w.bits(0, 1)
        w.literal(b'A')
        w.bits(0b110, 3)
        w.literal(b'\x00')
        self.assertEqual(rnc.decompress(wrap(2, w.data, b'AAA')), b'AAA')

    def test_method2_raw_run_and_backref(self):
        w = Writer(2)
        w.bits(0, 2)
        w.bits(0b10111, 5)  # 12-byte literal run
        w.bits(0, 4)
        w.literal(b'abcdefghijkl')
        w.bits(0b1000, 4)  # four bytes, near distance
        w.bits(0, 1)
        w.literal(bytes([11]))
        self.assertEqual(rnc.decompress(wrap(2, w.data, b'abcdefghijklabcd')), b'abcdefghijklabcd')

    def test_rejects_wrong_unpacked_checksum(self):
        w = Writer(2)
        w.bits(0, 2)
        w.bits(0, 1)
        w.literal(b'A')
        data = bytearray(wrap(2, w.data, b'A'))
        data[12] ^= 1
        with self.assertRaisesRegex(ValueError, 'unpacked CRC'):
            rnc.decompress(data)

    def test_corruption_is_rejected(self):
        w = Writer(2)
        w.bits(0, 2)
        w.bits(0, 1)
        w.literal(b'A')
        data = bytearray(wrap(2, w.data, b'A'))
        data[-1] ^= 1
        with self.assertRaisesRegex(ValueError, 'CRC'):
            rnc.decompress(data)
        with self.assertRaises(ValueError):
            rnc.decompress(data[:-1])

    def test_retail_texture_banks_when_available(self):
        root = pathlib.Path(__file__).resolve().parents[4] / 'private/original/mc2/CD_Files/DATA'
        if not root.is_dir():
            self.skipTest('owner retail data not available')
        count = 0
        for bank in range(3):
            data = (root / f'TMAPS{bank}-0.DAT').read_bytes()
            rows = list(struct.iter_unpack('<iiH', (root / f'TMAPS{bank}-0.TAB').read_bytes()))
            for row, next_row in zip(rows, rows[1:]):
                size, offset, _ = row
                packed = data[offset:next_row[1]]
                if not packed.startswith(b'RNC'):
                    continue
                packed = packed[:18 + int.from_bytes(packed[8:12], 'big')]
                result = rnc.decompress(packed)
                self.assertEqual(len(result), size)
                self.assertEqual(rnc.crc16(result), int.from_bytes(packed[12:14], 'big'))
                count += 1
        self.assertGreater(count, 1000)

    def test_retail_matches_existing_decoded_cache_when_available(self):
        repo = pathlib.Path(__file__).resolve().parents[4]
        root = repo / 'private/original/mc2/CD_Files/DATA'
        reference = repo / 'private/installed/mc2/campaign/level.magic_carpet_2.night_spire/presentation/terrain/tmaps1'
        if not root.is_dir() or not reference.is_dir():
            self.skipTest('owner retail data or prior decoded cache unavailable')
        data = (root / 'TMAPS1-0.DAT').read_bytes()
        rows = list(struct.iter_unpack('<iiH', (root / 'TMAPS1-0.TAB').read_bytes()))
        count = 0
        for index, (row, next_row) in enumerate(zip(rows, rows[1:])):
            expected = reference / f'{index:03d}.decoded.bin'
            packed = data[row[1]:next_row[1]]
            if expected.is_file() and packed.startswith(b'RNC'):
                self.assertEqual(rnc.decompress(packed), expected.read_bytes())
                count += 1
        self.assertGreater(count, 0)


if __name__ == '__main__':
    unittest.main()
