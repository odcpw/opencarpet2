import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from original_feedback import save_report


class LocalFeedback(unittest.TestCase):
    def test_reports_are_append_only_and_identified_by_server(self):
        with tempfile.TemporaryDirectory() as directory:
            data = dict(title="Test", description="line 1\nline 2", id="untrusted", source="other",
                        context={"level": 2}, screenshot_data_url="data:image/png;base64,YQ==")
            ids = [save_report(directory, data) for _ in range(2)]
            reports = [json.loads(line) for line in (Path(directory) / "feedback.jsonl").read_text().splitlines()]
            self.assertEqual([report["id"] for report in reports], ids)
            self.assertEqual(len(set(ids)), 2)
            self.assertNotIn(data["id"], ids)
            self.assertEqual(reports[0]["source"], "browser")
            self.assertEqual(reports[0]["context"], data["context"])
            self.assertEqual(reports[0]["screenshot_data_url"], data["screenshot_data_url"])

    def test_reject_invalid_reports(self):
        with tempfile.TemporaryDirectory() as directory:
            report = dict(title="Test", description="test")
            for data in [None, {}, dict(report, title=" "), dict(report, screenshot_data_url="file:///test"),
                         dict(report, context="x" * 30000), dict(report, context=float("nan")),
                         dict(report, description="x" * 16001)]:
                with self.subTest(data=type(data)), self.assertRaises(ValueError):
                    save_report(directory, data)
            self.assertFalse(list(Path(directory).iterdir()))

    def test_failed_append_preserves_previous_and_next_reports(self):
        with tempfile.TemporaryDirectory() as directory:
            report = dict(title="Test", description="description")
            first = save_report(directory, report)
            with patch("os.fsync", side_effect=OSError("disk full")), self.assertRaises(OSError):
                save_report(directory, report)
            last = save_report(directory, report)
            path = Path(directory) / "feedback.jsonl"
            self.assertEqual([json.loads(line)["id"] for line in path.read_text().splitlines()], [first, last])
            self.assertEqual(path.stat().st_mode & 0o077, 0)
