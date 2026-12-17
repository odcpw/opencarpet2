from pathlib import Path
import hashlib
import lzma
import os
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import retail_disc
from retail_disc import FOLDERS, stage_source, track_starts


class RetailDiscTests(unittest.TestCase):
    def test_only_the_temporary_setup_image_is_retired(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            work = root / "scratch"
            work.mkdir()
            exe = root / "setup.exe"
            exe.write_bytes(b"setup")
            image = root / "MC2.dat"
            image.write_bytes(b"owner")

            def extract(_exe, out):
                out.mkdir()
                (out / "MC2.dat").write_bytes(b"temporary")

            with patch.object(retail_disc, "extract_setup", extract), patch.object(retail_disc, "read_image") as read:
                cd, speech = stage_source(exe, work)
                read.assert_called_once_with(work / "gog/MC2.dat", cd, speech)
                self.assertFalse((work / "gog").exists())
                stage_source(root, work)
                read.assert_called_with(image, cd, speech)
            self.assertEqual(image.read_bytes(), b"owner")
            self.assertEqual(exe.read_bytes(), b"setup")

    def test_read_only_the_declared_gog_stream(self):
        # Produce more than one output buffer from a single compressed chunk.
        data = b"owner" * 250_000
        compressed = lzma.compress(data, format=lzma.FORMAT_RAW,
                                   filters=[dict(id=lzma.FILTER_LZMA2, dict_size=1024**2)])
        setup = b"head" + compressed + b"tail"
        end = len(setup) - 4
        checksum = hashlib.sha256(data).hexdigest()
        with tempfile.TemporaryDirectory() as directory, patch.object(
                retail_disc, "SETUP_SHA256", hashlib.sha256(setup).hexdigest()):
            exe = Path(directory) / "setup.exe"
            exe.write_bytes(setup)
            for index, (limit, size, digest, error) in enumerate((
                (end, len(data), checksum, None),
                (end - 1, len(data), checksum, "Incomplete"),
                (end + 1, len(data), checksum, "Invalid stream"),
                (end, len(data) - 1, checksum, "Invalid size"),
                (end, len(data), "unknown", "Unsupported"),
            )):
                dest = Path(directory) / str(index)
                member = ("disc", 4, limit, size, digest)
                with self.subTest(error=error), patch.object(retail_disc, "SETUP_MEMBERS", [member]):
                    if error:
                        with self.assertRaisesRegex(ValueError, error):
                            retail_disc.extract_setup(exe, dest)
                    else:
                        retail_disc.extract_setup(exe, dest)
                        self.assertEqual((dest / "disc").read_bytes(), data)

    def test_audio_track_boundaries(self):
        cue = "\r\n".join(f"    INDEX 01 00:{n:02d}:00" for n in range(28))
        self.assertEqual(track_starts(cue, 2100), list(range(0, 2101, 75)))
        for invalid in ("", cue.replace("00:10:", "00:11:"), cue.replace("00:27:", "00:28:")):
            with self.assertRaises(ValueError):
                track_starts(invalid, 2100)

    def test_reject_unknown_setup_before_extraction(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            exe = root / "setup.exe"
            exe.write_bytes(b"unsupported")
            with self.assertRaisesRegex(ValueError, "Unsupported"):
                stage_source(exe, root)
            self.assertEqual(list(root.iterdir()), [exe])

    def test_partial_speech_is_reported_before_copying_tracks(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cd = root / "CD"
            for name in (*FOLDERS, "Speech"):
                (cd / name).mkdir(parents=True)
            (cd / "netherw.exe").write_bytes(b"owner")
            (cd / "Speech/track01.WAV").write_bytes(b"track")
            with self.assertRaisesRegex(ValueError, "TRACK02.wav"):
                stage_source(cd, root)
            self.assertFalse((root / "tracks").exists())

    def test_cd_staging_is_case_insensitive_and_does_not_follow_links(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cd = root / "My CD"
            cd.mkdir()
            for name in FOLDERS:
                (cd / name.lower()).mkdir()
            (cd / "netherw.exe").write_bytes(b"owner")
            (cd / "data/test.dat").write_bytes(b"source")
            (cd / "data/Screens").mkdir()
            (cd / "data/Screens/Hscreen0.dat").write_bytes(b"menu")
            os.symlink(cd / "netherw.exe", cd / "data/link.dat")
            staged, speech = stage_source(cd / "data", root)
            self.assertIsNone(speech)
            self.assertEqual((staged / "DATA/SCREENS/HSCREEN0.DAT").read_bytes(), b"menu")
            self.assertFalse((staged / "DATA/LINK.DAT").exists())
            self.assertEqual((staged / "DATA/TEST.DAT").read_bytes(), b"source")
