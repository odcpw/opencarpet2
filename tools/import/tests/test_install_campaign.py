import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
import wave
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import install_campaign as installer
import portable_io


class CampaignInstall(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)

    def test_space_check_on_install_volume_includes_scratch(self):
        for links, mib in ((True, 1536), (False, 7168)):
            with self.subTest(links=links), patch.object(installer.shutil, "disk_usage") as usage, \
                    patch.object(os, "link", wraps=os.link, side_effect=None if links else OSError()):
                usage.return_value.free = mib * 1024**2
                installer.check_install_space(self.home)
                usage.assert_called_once_with(self.home)
                usage.return_value.free -= 1
                with self.assertRaisesRegex(ValueError, "1[.]5 GiB" if links else "7 GiB.*separate copies"):
                    installer.check_install_space(self.home)
                self.assertEqual(list(self.home.iterdir()), [])

    def test_space_failure_precedes_extraction_and_keeps_current_install(self):
        first = installer.publish(self.home, self.stage())
        with patch.object(installer.shutil, "disk_usage") as usage, patch.object(installer, "stage_source") as stage:
            usage.return_value.free = 0
            with self.assertRaisesRegex(ValueError, "free|Free"):
                installer.install(self.home / "setup.exe", self.home, lambda *_: None)
            stage.assert_not_called()
        self.assertEqual(list(self.home.glob(".install-*")), [])
        self.assertEqual(installer.current(self.home), first)
        installer.verify(first)

    def test_staged_speech_moves_only_after_validation_and_matches_a_copy(self):
        tracks = self.home / "tracks"
        tracks.mkdir()
        for i in range(1, 28):
            with wave.open(str(tracks / f"TRACK{i:02d}.wav"), "wb") as audio:
                audio.setparams((2, 2, 44100, 0, "NONE", ""))
                audio.writeframes(bytes([i]) * 4)
        build = installer.build_speech_cache.build
        original = tracks / "TRACK01.wav"
        identity = original.stat().st_ino
        copied = build(tracks, self.home / "copy")
        target = self.home / "moved"
        last = tracks / "TRACK27.wav"
        data = last.read_bytes()
        last.write_bytes(data[:-1])
        with self.assertRaisesRegex(ValueError, "truncated"):
            build(tracks, target, move_staged=True)
        self.assertFalse(target.exists())
        self.assertTrue(original.exists())
        last.write_bytes(data)
        self.assertEqual(build(tracks, target, move_staged=True), copied)
        self.assertFalse(tracks.exists())
        self.assertEqual((target / original.name).stat().st_ino, identity)
        self.assertEqual(installer.load(target / "speech.json"), copied)

    def test_windows_bank_flush_opens_only_writable_files(self):
        bank = self.home / "environment"
        (bank / "materials").mkdir(parents=True)
        member = bank / "materials" / "descriptor.json"
        member.write_bytes(b"{}")
        # Windows requires a writable file handle and cannot open directories
        # with the ordinary file API used by os.fsync.
        with patch.object(portable_io, "WINDOWS", True), patch.object(os, "open", wraps=os.open) as opened:
            installer.build_cache.fsync_tree(bank)
            installer.build_cache.fsync_parent(bank)
            opened.assert_called_once_with(member, os.O_RDWR)

    def stage(self):
        stage = Path(tempfile.mkdtemp(dir=self.home)) / "stage"
        stage.mkdir()
        (stage / installer.MANIFEST).write_text(json.dumps({"packages": [{}] * 30}))
        (stage / "one").write_text("payload")
        os.link(stage / "one", stage / "two")
        (stage / installer.RECEIPTS).write_text(json.dumps({
            "schema": "opencarpet2-install/v1", "files": installer.inventory(stage),
        }))
        return stage

    def test_switch_does_not_touch_saves_or_modified_install(self):
        first = installer.publish(self.home, self.stage())
        save = self.home / "profiles" / "my save"
        save.parent.mkdir()
        save.write_text("player data")
        second = installer.publish(self.home, self.stage())
        self.assertFalse(first.exists())
        (second / "added").write_text("user data")
        third = installer.publish(self.home, self.stage())
        self.assertEqual((second / "added").read_text(), "user data")
        self.assertEqual(save.read_text(), "player data")
        self.assertEqual(installer.current(self.home), third)
        installer.verify(third)

    def test_missing_or_damaged_bank_is_detected(self):
        root = self.stage()
        (root / "two").unlink()
        with self.assertRaisesRegex(ValueError, "changed or are missing"):
            installer.verify(root)
        (root / "two").write_text("damaged")
        with self.assertRaisesRegex(ValueError, "changed or are missing"):
            installer.verify(root)

    def test_failed_update_keeps_old_install(self):
        first = installer.publish(self.home, self.stage())
        replacement = self.stage()
        with patch.object(Path, "replace", side_effect=OSError("failure")), self.assertRaises(OSError):
            installer.publish(self.home, replacement)
        self.assertTrue(replacement.exists())
        self.assertEqual(installer.current(self.home), first)
        installer.verify(first)

    def test_refuse_unmanaged_current_target(self):
        (self.home / "current").symlink_to(self.stage())
        with self.assertRaises(ValueError):
            installer.publish(self.home, self.stage())

    def test_existing_user_directory_rejected_before_import(self):
        (self.home / "current").mkdir()
        with self.assertRaisesRegex(ValueError, "existing directory"):
            installer.install(self.home / "missing", self.home, self.fail)

    def test_install_requires_all_missions_and_player_checks(self):
        for incomplete in ("SMOKE PASSED", "All 30 campaign missions opened and advanced"):
            with self.subTest(incomplete=incomplete), patch("subprocess.run") as run:
                run.return_value.returncode = 0
                run.return_value.stdout = incomplete
                with self.assertRaisesRegex(ValueError, "startup check failed"):
                    installer.smoke(self.home, self.home)
                self.assertIn("--check-missions", run.call_args.args[0])

    def test_windows_reinstall_uses_atomic_text_pointer(self):
        with patch.object(installer, "WINDOWS", True):
            first = installer.publish(self.home, self.stage())
            pointer = self.home / "current"
            self.assertFalse(pointer.is_symlink())
            self.assertEqual(pointer.read_text(), first.name)
            with patch.object(Path, "replace", side_effect=OSError("busy")), self.assertRaises(OSError):
                installer.publish(self.home, self.stage())
            self.assertEqual(installer.current(self.home), first)
            second = installer.publish(self.home, self.stage())
            self.assertEqual(installer.current(self.home), second)
            pointer.write_text("../" + second.name)
            with self.assertRaisesRegex(ValueError, "Invalid campaign pointer"):
                installer.current(self.home)
