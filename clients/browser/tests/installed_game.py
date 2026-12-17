"""Paths selected by the local MC2 game manifest for owner-data tests."""
import json
from pathlib import Path


MANIFEST = Path(__file__).resolve().parents[3] / 'games/mc2/game-manifest.json'


def installed_game():
    game = json.loads(MANIFEST.read_text())
    base = MANIFEST.parent
    packages = [
        {key: str((base / value).resolve()) if value is not None else None
         for key, value in package.items()}
        for package in game['packages']
    ]
    frontend = {key: (base / value).resolve()
                for key, value in game['frontend'].items()
                if key.endswith(('_dir', '_path')) and value is not None}
    return packages, frontend
