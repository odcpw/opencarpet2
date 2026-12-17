from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import build_cache as cache

spec = importlib.util.spec_from_file_location("campaign_menu_cache_catalog_test", ROOT / "build_campaign_menu_cache.py")
assert spec and spec.loader
menu = importlib.util.module_from_spec(spec)
spec.loader.exec_module(menu)


class MissionCatalogCompatibilityTests(unittest.TestCase):
    def test_saved_opening_ids_and_source_titles_remain_distinct(self):
        # Save identities are a compatibility contract independent of display text.
        expected = [
            ("level.magic_carpet_2.night_spire", "1. Jahwl", "night"),
            ("level.magic_carpet_2.payahandra_ruins", "2. Kopahk", "day"),
            ("level.magic_carpet_2.revealed_way", "3. Myrnan Gor", "day"),
            ("level.magic_carpet_2.spider_cave", "4. Arachnium", "cave"),
        ]
        language = (cache.DEFAULT_OWNER / "LANGUAGE/L1.TXT").read_bytes()
        missions = menu.source_missions(language)
        self.assertEqual([(m["level_id"], m["name"], m["pause_profile"]) for m in missions[:4]], expected)
        self.assertEqual([(m["source_ordinary_index"], m["source_internal_index"]) for m in missions if m["is_secret"]],
                         [(4, 30), (7, 31), (11, 32), (17, 33), (19, 34)])
        self.assertEqual(len(missions), 30)

    def test_catalog_still_rejects_duplicate_or_invalid_ids(self):
        payload, _ = menu.source_catalog()
        rows = payload.decode("ascii").splitlines()
        first = rows[1].split("\t")
        second = rows[2].split("\t")
        second[1] = first[1]
        rows[2] = "\t".join(second)
        with patch.object(Path, "read_bytes", return_value="\n".join(rows).encode("ascii")):
            with self.assertRaises(cache.CacheError):
                menu.source_catalog()
        rows = payload.decode("ascii").splitlines()
        first[1] = "Invalid ID"
        rows[1] = "\t".join(first)
        with patch.object(Path, "read_bytes", return_value="\n".join(rows).encode("ascii")):
            with self.assertRaises(cache.CacheError):
                menu.source_catalog()


if __name__ == "__main__":
    unittest.main()
