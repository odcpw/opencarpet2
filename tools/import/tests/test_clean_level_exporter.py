import hashlib
import importlib.util
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest


IMPORT_DIR = Path(__file__).resolve().parents[1]
ROOT = IMPORT_DIR.parents[1]
SCRIPT = IMPORT_DIR / "clean_level_exporter.py"
RETAIL = ROOT / "private/original/mc2/CD_Files"
REFERENCE = ROOT / "private/installed/mc2/campaign"
PINNED_RECORDS = ROOT / "crates/sim-core/src/campaign/mc2_ordinary_source_records.tsv"
MISSION_IDS = set(range(1, 26)) | set(range(31, 36))
RUNTIME_SNAPSHOTS = {
    "entities-post-features.bin", "entities.bin", "feature-allocator.bin",
    "feature-end.bin", "feature-start.bin", "players.bin", "presentation.bin",
    "runtime.bin", "terrain-post-features.bin", "terrain-pre-features.bin", "terrain.bin",
}
NIGHT_SPIRE_ASSETS = {
    "owner-manifest.json", "fireball-projectile-base.indexed-sprite.json",
    "fireball-projectile-fade.indexed-sprite.json",
}

spec = importlib.util.spec_from_file_location("clean_level_exporter", SCRIPT)
exporter = importlib.util.module_from_spec(spec)
spec.loader.exec_module(exporter)


def cli(retail, output, level):
    return subprocess.run(
        [sys.executable, "-B", str(SCRIPT), "--retail", str(retail), "--output", str(output),
         "--level", str(level)],
        capture_output=True, text=True, check=False,
    )


def read_json(path):
    return json.loads(path.read_bytes())


def sha256(payload):
    return hashlib.sha256(payload).hexdigest()


def synthetic_night_record():
    level = bytearray(0x6604)
    level[:2] = b"\x02\x00"
    level[6] = 1
    for slot in range(8):
        level[25972 + 7 * slot] = 255
    return bytes(level)


class CleanLevelExporterTests(unittest.TestCase):
    def test_all_multiplayer_source_indices(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            retail = root / "data"
            retail.mkdir()
            data = bytearray(b"BULLFROG")
            offsets = [8] * 51
            for mission in exporter.multiplayer_catalog().values():
                level = bytearray(synthetic_night_record())
                level[4] = 1
                level[6] = mission.map_type
                for slot in range(8):
                    struct.pack_into("<HhHHh", level, exporter.PLACEMENT_OFFSET + slot * 20,
                                     3, 4 + slot, slot + 1, slot + 7, 0)
                data.extend(level)
                offsets.append(len(data))
            (retail / "LEVELS.DAT").write_bytes(data)
            (retail / "LEVELS.TAB").write_bytes(struct.pack(f"<{len(offsets)}I", *offsets))
            (retail / "BLDGPRM.DAT").write_bytes(bytes(304))
            (retail / "SPELLS.DAT").write_bytes(bytes(2080))
            output = root / "output"
            result = subprocess.run([sys.executable, "-B", str(SCRIPT), "--retail", str(retail),
                                     "--output", str(output), "--mode", "multiplayer"],
                                    capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(len(list(output.iterdir())), 10)
            for index, mission in exporter.multiplayer_catalog().items():
                bundle = output / mission.semantic_id
                level = read_json(bundle / "manifest.json")["level"]
                self.assertEqual(level["source_index"], index)
                self.assertEqual(level["player_starts"], [
                    {"slot": slot, "tile_x": slot + 1, "tile_y": slot + 7} for slot in range(8)
                ])
                self.assertFalse(level["fire_palette"])
                self.assertEqual(len((bundle / "authored-level.bin").read_bytes()), exporter.LEVEL_SIZE)
                self.assertEqual(cli(retail, root / f"single-{index}", index).returncode, 0)

    @unittest.skipUnless(RETAIL.is_dir(), "retail archive required")
    def test_multiplayer_retail_records(self):
        retail = exporter.RetailFiles(RETAIL)
        for index, mission in exporter.multiplayer_catalog().items():
            with self.subTest(index=index):
                packed, decoded, record = retail.archive.level(mission)
                self.assertEqual(len(decoded), exporter.LEVEL_SIZE)
                self.assertEqual(decoded[6], mission.map_type)
                self.assertEqual(record["internal_level"], index)
                self.assertEqual(record["packed_sha256"], sha256(packed))
                self.assertEqual(record["decoded_sha256"], sha256(decoded))
                bundle = exporter.build_multiplayer_bundle(retail, mission)
                self.assertEqual(bundle["authored-level.bin"], decoded)
                info = json.loads(bundle["manifest.json"])["level"]
                self.assertEqual(info["source_index"], index)
                self.assertEqual(len(info["player_starts"]), 8)
                self.assertEqual(info["mana_sphere_placements"],
                                 (38, 0, 14, 70, 34, 114, 0, 66, 0, 21)[index - 50])
                self.assertEqual(sum(info["creature_placements_by_model"].values()),
                                 (171, 520, 359, 355, 214, 292, 233, 298, 530, 344)[index - 50])
                self.assertFalse(info["fire_palette"])
                self.assertEqual(bundle["spell-table.bin"], retail.spells)
                self.assertEqual(bundle["building-parameters.bin"], retail.buildings)
                definition = json.loads(bundle["network-definition.json"])
                spec = definition["network_spec"]
                self.assertEqual(spec["presentation_recipe"]["map_type"], info["map_type"]["name"])
                self.assertEqual(spec["authored_records"]["sha256"], sha256(decoded))
                for fact in definition["source_facts"]:
                    self.assertEqual(sha256(bundle[fact["member"]]), fact["member_sha256"])
                self.assertEqual(info["initial_castle_stages"][1], {55: 2, 57: 3}.get(index, 0))

    @unittest.skipUnless((RETAIL / "NETHERW.EXE").is_file() and (ROOT / "target/release/retail-guest").is_file(),
                         "requires owner DOS executable and release retail-guest interpreter")
    def test_retail_network_reset_uses_original_archive_and_all_eight_starts(self):
        sys.path.insert(0, str(IMPORT_DIR))
        try:
            from retail_multiplayer_reset import RetailReset, retail_image
        finally:
            sys.path.pop(0)
        retail = exporter.RetailFiles(RETAIL)
        image = retail_image((retail.cd / "NETHERW.EXE").read_bytes())
        terrains = set()
        for index, mission in exporter.multiplayer_catalog().items():
            with self.subTest(index=index):
                _, record, _ = retail.archive.level(mission)
                reset = RetailReset(image, retail, mission, 8).capture()
                # Network starts need the same flight anchor and directional
                # selectors as the solo renderer, even in alternate banks.
                modes = reset["presentation.bin"][24:4870:14]
                self.assertEqual((modes[18], modes[195]), (21, 19))
                terrain = reset["terrain.bin"]
                terrains.add(sha256(terrain[65536:2 * 65536]))
                self.assertEqual(any(terrain[4 * 65536:5 * 65536]), mission.map_type == 2)
                self.assertEqual(struct.unpack_from("<I", reset["runtime.bin"], 8)[0],
                                 struct.unpack_from("<H", record, 2)[0])
                self.assertEqual(struct.unpack_from("<I", reset["runtime.bin"], 32)[0],
                                 (2, 1, 3)[mission.map_type])
                info = exporter.multiplayer_level_info(mission, record)
                for slot, start in enumerate(info["player_starts"]):
                    player = 12 + slot * 669
                    entity = struct.unpack_from("<H", reset["players.bin"], player + 4)[0]
                    pos = 12 + 176 * entity
                    self.assertEqual(reset["entities.bin"][pos + 67:pos + 69], bytes((3, 0)))
                    self.assertEqual(struct.unpack_from("<HH", reset["entities.bin"], pos + 80),
                                     (start["tile_x"] * 256 + 128, start["tile_y"] * 256 + 128))
        self.assertEqual(len(terrains), 10)

    @unittest.skipUnless((RETAIL / "NETHERW.EXE").is_file() and
                         (ROOT / "target/release/retail-guest").is_file(),
                         "requires owner DOS executable and release retail-guest")
    def test_campaign_constructor_binds_owner_data(self):
        sys.path.insert(0, str(IMPORT_DIR))
        try:
            from retail_multiplayer_reset import retail_image, runtime_package
            retail = exporter.RetailFiles(RETAIL)
            mission = exporter.mission_catalog()[1]
            image = retail_image((retail.cd / "NETHERW.EXE").read_bytes())
            bundle = runtime_package(retail, mission, exporter.build_source_bundle(retail, mission), image, 1)
        finally:
            sys.path.pop(0)
        manifest = json.loads(bundle["manifest.json"])
        self.assertEqual(manifest["schema"], "mc2-owner-campaign-package/v7")
        self.assertEqual(manifest["level"]["internal"], 0)
        for name, row in manifest["files"].items():
            self.assertEqual(exporter.receipt(bundle[name]), row)
        self.assertEqual(bundle["source-record.bin"], bundle["authored-level.bin"])
        self.assertEqual(struct.unpack_from("<H", bundle["runtime.bin"], 18)[0], 1)
        self.assertTrue(any(bundle["presentation.bin"][24:4870:14]))

    def test_flat_raw_archive_cli_and_idempotent_write(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            retail = root / "data"
            retail.mkdir()
            output = root / "output"
            level = synthetic_night_record()
            (retail / "levels.dat").write_bytes(b"BULLFROG" + level)
            (retail / "levels.tab").write_bytes(struct.pack("<II", 8, 8 + len(level)))
            (retail / "bldgprm.dat").write_bytes(bytes(304))
            (retail / "spells.dat").write_bytes(bytes(2080))
            for name in ("build0-0", "msprn0-0"):
                (retail / f"{name}.dat").write_bytes(b"")
                (retail / f"{name}.tab").write_bytes(bytes(6))
            (retail / "tablesn.dat").write_bytes(b"tables")

            result = cli(retail, output, 1)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual([p.name for p in output.iterdir()], ["level.magic_carpet_2.night_spire"])
            bundle = output / "level.magic_carpet_2.night_spire"
            self.assertEqual((bundle / "authored-level.bin").read_bytes(), level)
            self.assertEqual((bundle / "source-record.packed").read_bytes(), level)
            self.assertEqual(read_json(bundle / "source-record.json")["encoding"], "raw")
            self.assertEqual(cli(retail, output, 1).returncode, 0)

            (bundle / "authored-level.bin").write_bytes(b"existing")
            result = cli(retail, output, 1)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("already exists with different contents", result.stderr)
            self.assertEqual((bundle / "authored-level.bin").read_bytes(), b"existing")

    def test_reserved_external_id_is_rejected_before_reading_retail(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            result = cli(root / "missing", root / "output", 30)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("external mission ID", result.stderr)
            self.assertFalse((root / "output").exists())

    def test_archive_rejects_invalid_table_and_empty_or_truncated_slots(self):
        data = b"BULLFROG" + synthetic_night_record()
        mission = exporter.Mission(0, "test", 1)
        for table in (b"", b"\x08", struct.pack("<II", 8, 7),
                      struct.pack("<II", 8, len(data) + 1)):
            with self.subTest(table=table):
                with self.assertRaisesRegex(ValueError, "LEVELS.TAB"):
                    exporter.LevelArchive(data, table)
        for end, message in ((8, "empty"), (12, "extent")):
            with self.subTest(end=end):
                archive = exporter.LevelArchive(data, struct.pack("<II", 8, end))
                with self.assertRaisesRegex(ValueError, message):
                    archive.level(mission)

    def test_archive_rejects_wrong_map_type_and_bad_rnc_crc(self):
        level = synthetic_night_record()
        data = b"BULLFROG" + level
        archive = exporter.LevelArchive(data, struct.pack("<II", 8, len(data)))
        with self.assertRaisesRegex(ValueError, "map type"):
            archive.level(exporter.Mission(0, "test", 2))
        bad_rnc = struct.pack(">4sIIHHBB", b"RNC\x01", 0x6604, 1, 0, 0, 0, 1) + b"x"
        data = b"BULLFROG" + bad_rnc
        archive = exporter.LevelArchive(data, struct.pack("<II", 8, len(data)))
        with self.assertRaisesRegex(ValueError, "RNC packed CRC mismatch"):
            archive.level(exporter.Mission(0, "test", 1))


@unittest.skipUnless(RETAIL.is_dir() and REFERENCE.is_dir(), "retail CD and installed campaign required")
class RetailParityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        work = tempfile.TemporaryDirectory(prefix="mc2-export-parity-")
        cls.addClassCleanup(work.cleanup)
        cls.output = Path(work.name) / "results"
        # The DATA directory also contains a different LEVELS.DAT. The CLI must
        # locate the campaign archive in the sibling LEVELS directory.
        result = cli(RETAIL / "DATA", cls.output, "all")
        if result.returncode:
            raise AssertionError(result.stderr)
        cls.pinned = {}
        for line in PINNED_RECORDS.read_text(encoding="utf-8").splitlines():
            if line and not line.startswith("#"):
                level, *receipt = line.split("\t")
                cls.pinned[int(level)] = receipt

    def test_all_missions_against_installed_members_and_definitions(self):
        expected_ids = {p.name for p in REFERENCE.iterdir() if (p / "package/manifest.json").is_file()}
        self.assertEqual({p.name for p in self.output.iterdir()}, expected_ids)
        self.assertEqual(len(expected_ids), 30)
        levels = set()
        exact_construction = set()
        retail_spells = (RETAIL / "DATA/SPELLS.DAT").read_bytes()
        for semantic_id in sorted(expected_ids):
            with self.subTest(mission=semantic_id):
                source = self.output / semantic_id
                installed = REFERENCE / semantic_id / "package"
                manifest = read_json(source / "manifest.json")
                reference = read_json(installed / "manifest.json")
                self.assertEqual(manifest["schema"], "mc2-owner-campaign-source-bundle/v1")
                self.assertEqual(manifest["level"], reference["level"])
                self.assertEqual(manifest["byte_order"], reference["byte_order"])
                external = manifest["level"]["external"]
                levels.add(external)
                self.check_manifest(source, manifest)
                self.check_source_record(source, installed, external)
                definition = read_json(source / "campaign-definition.json")
                self.check_definition(definition, read_json(installed / "campaign-definition.json"))
                self.assertEqual((source / "spell-table.bin").read_bytes(), retail_spells)
                self.assertEqual(definition["spell_table"], {
                    "member": "spell-table.bin", "logical_path": "CD_Files/DATA/SPELLS.DAT",
                    "bytes": len(retail_spells), "sha256": sha256(retail_spells),
                })

                common = {"authored-level.bin", "building-parameters.bin", "collision-masks.bin"}
                if external > 3:
                    common.update(("source-record.bin", "source-record.packed"))
                for name in common:
                    self.assertEqual((source / name).read_bytes(), (installed / name).read_bytes(), name)
                    self.assertEqual(manifest["files"][name], reference["files"][name], name)
                actual_construction = (source / "feature-construction-inputs.bin").read_bytes()
                reference_construction = (installed / "feature-construction-inputs.bin").read_bytes()
                self.check_construction(
                    actual_construction, reference_construction, definition["construction_zero_fill_bytes"]
                )
                if actual_construction == reference_construction:
                    exact_construction.add(external)
                missing = reference["files"].keys() - manifest["files"].keys()
                self.assertEqual(missing, RUNTIME_SNAPSHOTS | (NIGHT_SPIRE_ASSETS if external == 1 else set()))
        self.assertEqual(levels, MISSION_IDS)
        self.assertEqual(exact_construction, {12, 19, 33})

    def check_manifest(self, source, manifest):
        files = manifest["files"]
        self.assertEqual(set(files), {p.name for p in source.iterdir()} - {"manifest.json"})
        identity = bytearray()
        for name, row in sorted(files.items()):
            payload = (source / name).read_bytes()
            self.assertEqual(row, {"bytes": len(payload), "sha256": sha256(payload)})
            identity.extend(f"{name}\0{row['sha256']}\0{row['bytes']}\n".encode("ascii"))
        self.assertEqual(manifest["package_sha256"], sha256(identity))

    def check_source_record(self, source, installed, external):
        record = read_json(source / "source-record.json")
        self.assertEqual(record["internal_level"], external - 1)
        self.assertEqual(record["encoding"], "rnc1")
        packed = (source / "source-record.packed").read_bytes()
        decoded = (source / "source-record.bin").read_bytes()
        offset, size, packed_hash, decoded_hash = self.pinned[external]
        self.assertEqual((record["packed_offset"], record["packed_bytes"]), (int(offset), int(size)))
        self.assertEqual((len(packed), sha256(packed), sha256(decoded)), (int(size), packed_hash, decoded_hash))
        self.assertEqual((record["packed_sha256"], record["decoded_sha256"]), (packed_hash, decoded_hash))
        self.assertEqual(record["decoded_bytes"], len(decoded))
        self.assertEqual(decoded, (installed / "authored-level.bin").read_bytes())
        if external > 3:
            reference = read_json(installed / "source-record.json")
            expected_artifacts = reference.pop("owner_artifacts")
            actual_artifacts = record.pop("owner_artifacts")
            self.assertEqual(record, reference)
            for artifact in actual_artifacts:
                self.assertIn(artifact, expected_artifacts)
            self.assertLess(len(actual_artifacts), len(expected_artifacts))

    def check_definition(self, definition, reference):
        self.assertEqual(definition["schema"], "mc2-campaign-source-definition/v1")
        self.assertEqual(definition["identity"], reference["identity"])
        actual = definition["campaign_spec"]
        expected = reference["campaign_spec"].copy()
        self.assertEqual(expected.keys() - actual.keys(), {"initial_rng", "reset_sources"})
        del expected["initial_rng"], expected["reset_sources"]
        expected["authored_behavior_rows"] = [
            row for row in expected["authored_behavior_rows"] if row["initial_source_slot"] is None
        ]
        expected["presentation_recipe"] = expected["presentation_recipe"].copy()
        del expected["presentation_recipe"]["member"]
        self.assertEqual(actual, expected)
        facts = reference["source_facts"]
        if definition["construction_zero_fill_bytes"]:
            facts = [
                {**fact, "member_sha256": definition["source_facts"][index]["member_sha256"]}
                if fact["kind"] == 2 else fact
                for index, fact in enumerate(facts)
            ]
        self.assertEqual(definition["source_facts"], facts)
        self.assertEqual(reference.keys() - definition.keys(),
                         {"required_behaviors", "source"} | ({"presentation_assets"}
                         if reference["identity"]["external_level"] == 1 else set()))

    def check_construction(self, actual, expected, zero_filled):
        self.assertEqual(len(actual), len(expected))
        self.assertEqual(actual[:16], expected[:16])
        remaining = dict(zero_filled)
        cursor = 16
        while cursor < len(actual):
            selector, = struct.unpack_from("<H", actual, cursor)
            size, = struct.unpack_from("<I", actual, cursor + 8)
            end = cursor + 12 + size
            missing = remaining.pop(str(selector), 0)
            self.assertEqual(actual[cursor:end - missing], expected[cursor:end - missing])
            if missing:
                self.assertEqual(actual[end - missing:end], bytes(missing))
                self.assertNotEqual(actual[end - missing:end], expected[end - missing:end])
            cursor = end
        self.assertEqual(remaining, {})
        self.assertEqual(cursor, len(actual))


if __name__ == "__main__":
    unittest.main()
