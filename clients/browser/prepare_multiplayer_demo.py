"""Stage a separate, private multiplayer demo from an installed English campaign."""

import argparse
import json
import os
import shutil
from pathlib import Path


MISSIONS = ("night_spire", "payahandra_ruins", "revealed_way", "spider_cave", "t_klom")
ARENAS = ("thrull", "keevur", "braak", "trapox", "hibren_zhor")


def directory(name):
    return "level.magic_carpet_2." + name


def validate_demo(manifest, packages):
    """Check actual resolved package paths and the separate PvP discovery root."""
    root = manifest.resolve().parent
    expected = [root / "campaign" / directory(name) / "package" for name in MISSIONS]
    if [Path(p["package_dir"]).resolve() for p in packages] != expected:
        raise ValueError("Expected only the first five campaign packages")
    for folder, names in (("campaign", MISSIONS), ("multiplayer", ARENAS)):
        paths = {root / folder / directory(name) for name in names}
        if {path.resolve() for path in (root / folder).iterdir()} != paths:
            raise ValueError(f"Unexpected {folder} directories in multiplayer demo")
    for index, package in enumerate(expected, 1):
        if json.loads((package / "manifest.json").read_bytes())["level"]["external"] != index:
            raise ValueError("Incorrect co-op mission order")
    for index, name in enumerate(ARENAS, 50):
        record = root / "multiplayer" / directory(name) / "manifest.json"
        if json.loads(record.read_bytes())["level"]["source_index"] != index:
            raise ValueError("Incorrect PvP arena order")


def stage(source, dest):
    private = Path(__file__).resolve().parents[2] / "private"
    source, dest = source.resolve(), dest.resolve()
    if not source.is_relative_to(private) or not dest.is_relative_to(private) or dest.is_relative_to(source):
        raise ValueError("Use separate source and destination directories under private/")
    data = json.loads((source / "game-manifest.json").read_bytes())
    data["packages"] = data["packages"][:len(MISSIONS)]
    data["save_namespace"] = "opencarpet2-multiplayer-demo"
    data["description"] = "Multiplayer demo"
    dest.mkdir(mode=0o700)
    # Link immutable shared assets. No installer inventory, profiles, or other maps.
    for folder in ["frontend", "gameplay", *("campaign/" + directory(n) for n in MISSIONS),
                   *("multiplayer/" + directory(n) for n in ARENAS)]:
        shutil.copytree(source / folder, dest / folder, copy_function=os.link)
    manifest = dest / "game-manifest.json"
    manifest.write_text(json.dumps(data, separators=(",", ":")))
    validate_demo(manifest, [{"package_dir": dest / p["package_dir"]} for p in data["packages"]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installation", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    stage(args.installation, args.destination)
