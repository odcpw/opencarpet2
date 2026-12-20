"""The setup screen must be able to report installation problems before a game exists."""
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
try:
    import tkinter
except ImportError as exc:
    raise unittest.SkipTest("Launcher tests require the Tk runtime") from exc
from window import Window


class LauncherReport(unittest.TestCase):
    def test_draft_without_campaign(self):
        launcher = SimpleNamespace(app=SimpleNamespace(VERSION="Windows x64 · aabbcc1234"),
                                   invitation="private-invite")
        with patch("webbrowser.open_new_tab", return_value=True) as open_tab:
            Window.report_bug(launcher)
        open_tab.assert_called_once()
        url = urlsplit(open_tab.call_args.args[0])
        self.assertEqual((url.scheme, url.netloc, url.path),
                         ("https", "github.com", "/odcpw/opencarpet2/issues/new"))
        self.assertNotIn(launcher.invitation, url.query)
        fields = parse_qs(url.query)
        self.assertEqual(set(fields), {"title", "body"})
        self.assertIn(launcher.app.VERSION, fields["body"][0])
