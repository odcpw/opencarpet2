import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from application import application_files, register


class ApplicationInstall(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.data = Path(scratch.name) / "Local files 100%"
        self.download = Path(scratch.name) / "Extracted"
        self.download.mkdir()
        self.executable = self.download / "OpenCarpet2"
        self.executable.write_bytes(b"player")
        self.executable.chmod(0o755)
        self.stamp()

    def stamp(self):
        contents = dict(application_files(self.download))
        (self.download / "application.json").write_text(json.dumps(contents))

    def test_move_archive_and_upgrade_preserve_profiles(self):
        (self.download / "extra").write_text("unrelated file")
        entry = register(self.download, self.data)
        self.assertIn('MimeType=x-scheme-handler/opencarpet2;', entry.read_text())
        self.assertIn('OpenCarpet2" %u\n', entry.read_text())
        self.assertIn('100%%/opencarpet2/app/OpenCarpet2"', entry.read_text())
        app = self.data / "opencarpet2/app"
        self.assertFalse((app / "extra").exists())
        self.assertEqual((app / "OpenCarpet2").read_bytes(), b"player")
        self.assertEqual(register(self.download, self.data), entry)
        save = self.data / "opencarpet2/private/profiles/slot"
        save.parent.mkdir(parents=True)
        save.write_text("player save")
        self.executable.write_bytes(b"new")
        self.stamp()
        self.executable.write_bytes(b"corrupt")
        with self.assertRaises(ValueError):
            register(self.download, self.data)
        self.assertEqual((app / "OpenCarpet2").read_bytes(), b"player")
        self.executable.write_bytes(b"new")
        register(self.download, self.data)
        self.download.rename(self.download.with_name("Moved"))
        self.assertEqual((app / "OpenCarpet2").read_bytes(), b"new")
        self.assertEqual(save.read_text(), "player save")

    def test_upgrade_detects_legacy_pvp_sprite_tables(self):
        from launcher import needs_pvp_sprite_update

        self.assertFalse(needs_pvp_sprite_update(self.data))
        path = self.data / "multiplayer/arena/rosters/2/package/presentation.bin"
        path.parent.mkdir(parents=True)
        table = bytearray(b"MCV1" + bytes(10716))
        path.write_bytes(table)
        self.assertTrue(needs_pvp_sprite_update(self.data))
        table[24 + 18 * 14] = 21
        path.write_bytes(table)
        self.assertFalse(needs_pvp_sprite_update(self.data))

    def test_reject_unconfined_receipts(self):
        for path in ("../file", "/file", "private/file", r"\file", r"..\file", "C:file", "C:/file", "file:stream"):
            with self.subTest(path=path):
                (self.download / "application.json").write_text(json.dumps({path: "invalid"}))
                with self.assertRaisesRegex(ValueError, "Invalid application path"):
                    register(self.download, self.data)
        self.assertFalse((self.data / "opencarpet2/app").exists())
