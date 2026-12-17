from __future__ import annotations

import json
import sys
import struct
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import build_cache as cache
import build_campaign_menu_cache as menu
import build_media_cache as media


class StaticMetadataTests(unittest.TestCase):
    def test_campaign_tables_and_retail_missions_without_git(self):
        with patch("subprocess.run", side_effect=AssertionError("unexpected subprocess")):
            startup = menu.source_startup()
            motion = menu.source_map_motion()
            help_rows = json.loads(menu.source_gameplay_help())["rows"]
            self.assertEqual((len(startup["buttons"]), len(startup["animations"])), (9, 4))
            self.assertEqual((len(menu.source_campaign_controls()), len(motion["decorations"])), (4, 11))
            self.assertEqual([r["text_record"] for r in help_rows if 29 <= r["row"] <= 35], list(range(317, 324)))
            owner = cache.DEFAULT_OWNER / "LANGUAGE/L1.TXT"
            if owner.is_file():
                missions = menu.source_missions(owner.read_bytes())
                self.assertEqual(len(missions), 30)
                self.assertEqual(sum(m["is_secret"] for m in missions), 5)

    def test_media_and_spell_metadata_without_git(self):
        with patch("subprocess.run", side_effect=AssertionError("unexpected subprocess")):
            credits = media.credit_records()
            self.assertEqual((len(credits), credits.count("!")), (117, 20))
            for clip in ("intro1", "intro2", *(f"cut{i}" for i in range(1, 7))):
                events = media.event_table(clip)
                self.assertTrue(events)
                self.assertEqual([r["frame"] for r in events], sorted(r["frame"] for r in events))
            spells = cache.load_asset_metadata("spell-tiers.json")
            self.assertEqual([(r["family_id"], r["tier"]) for r in spells],
                             [(family, tier) for family in range(26) for tier in range(3)])

    def test_packed_music_record_uses_declared_container_extent(self):
        def chunk(tag, payload):
            return tag + struct.pack(">I", len(payload)) + payload + (b"\0" if len(payload) & 1 else b"")
        events = chunk(b"EVNT", b"\xc0\x05\xff\x2f\x00")
        directory = chunk(b"FORM", b"XDIR" + chunk(b"INFO", b"\x01\x00"))
        source = directory + chunk(b"CAT ", b"XMID" + chunk(b"FORM", b"XMID" + events))
        expected = cache.xmi.convert(source)
        self.assertEqual(cache.transcode_xmi(Path("unused"), source + b"trailing", Path("unused"), "test"), expected)
        with self.assertRaises(cache.CacheError):
            cache.transcode_xmi(Path("unused"), source[:-2], Path("unused"), "test")

    def test_retail_bitmap_decoder_detects_bad_runs(self):
        decode = cache.load_proven_decoder()
        result = decode(b"\x02\x03\x04\x00", 0, 2, 1)
        self.assertEqual(result["encoded_length"], 4)
        self.assertEqual(result["indexed_pixels_sha256"], cache.sha256_bytes(b"\x03\x04"))
        with self.assertRaises(cache.CacheError):
            decode(b"\x03\x01\x02", 0, 2, 1)


if __name__ == "__main__":
    unittest.main()
