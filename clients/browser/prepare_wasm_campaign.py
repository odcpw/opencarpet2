"""Pack a private installation for the static WASM player. Never writes to the web source tree."""

import argparse
import gzip
import json
import struct
from hashlib import sha256
from pathlib import Path

from original_assets import (
    Hud,
    MinimapEntity,
    MinimapMark,
    MinimapState,
    Objective,
    OriginalAssets,
)
from original_gameplay_audio import AudioCommand
from original_music import MusicSnapshot
from original_world_assets import OriginalWorldAssets
from prepare_wasm_playtest import add_tree, layout


def encode(value):
    return json.dumps(value, separators=(",", ":")).encode()


def record(stream, path, data):
    name = path.encode()
    stream.write(struct.pack("<HI", len(name), len(data)))
    stream.write(name)
    stream.write(data)


def sound_bank(env):
    sound = (env / "audio/SOUND.DAT").read_bytes()
    kind = json.loads((env / "audio/descriptor.json").read_bytes())["profile"][
        "map_type"
    ]["id"]
    (trailer,) = struct.unpack_from("<I", sound, len(sound) - 4)
    table, start, size, length = struct.unpack_from(
        "<4I", sound, trailer + 12 + kind * 96 + 3 * 16
    )
    return sound[table : table + size] + sound[start : start + length]


def canonical(value):
    return (
        json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
        + "\n"
    ).encode()


def environment(output, env, name):
    manifest = json.loads((env / "manifest.json").read_bytes())
    rows = manifest.pop("outputs")
    manifest.pop("manifest_payload_sha256")
    source = next(row for row in rows if row["path"] == "audio/SOUND.DAT")
    manifest["portable_sound_source"] = source
    manifest["portable_sound_samples"] = {
        r["path"]: r for r in rows if r["path"].startswith("audio/sfx/")
    }
    bank = sound_bank(env)
    outputs = manifest["outputs"] = []
    with gzip.GzipFile(
        filename=str(output), mode="wb", mtime=0, compresslevel=6
    ) as stream:
        for row in rows:
            relative = row["path"]
            if (
                relative.startswith("audio/")
                and relative != "audio/descriptor.json"
                and not relative.endswith(".xmi")
            ):
                continue
            path = env / relative
            if not path.resolve().is_relative_to(env):
                raise ValueError("environment path escapes installation")
            data = path.read_bytes()
            if sha256(data).hexdigest() != row["sha256"]:
                raise ValueError("environment receipt mismatch")
            record(stream, f"{name}/{relative}", data)
            outputs.append(row)
        record(stream, f"{name}/audio/selected.bank", bank)
        outputs.append(
            dict(
                source,
                path="audio/selected.bank",
                bytes=len(bank),
                sha256=sha256(bank).hexdigest(),
            )
        )
        identity = "".join(
            f"{row['path']}\0{row['sha256']}\0{row['bytes']}\n"
            for row in sorted(outputs, key=lambda item: item["path"])
        )
        manifest["cache_content_sha256"] = sha256(identity.encode()).hexdigest()
        manifest["manifest_payload_sha256"] = sha256(canonical(manifest)).hexdigest()
        record(stream, f"{name}/manifest.json", canonical(manifest))
    return canonical(manifest)


def menu_files(menu, output, ids):
    manifest = json.loads((menu / "manifest.json").read_bytes())
    # The desktop presenter reads the same menu cache from the WASI mount.
    # Only package presentation resources. No source catalogs or host paths.
    fields = (
        "schema",
        "startup",
        "language_screen",
        "settings",
        "portal_animation",
        "campaign",
        "pause",
        "click_sound",
    )
    data = {key: manifest[key] for key in fields}
    data["missions"] = [m for m in manifest["missions"] if m["level_id"] in ids]
    if len(data["missions"]) != len(ids):
        raise ValueError("incomplete map")
    with gzip.GzipFile(filename=str(output / "menu.gz"), mode="wb", mtime=0) as stream:
        record(stream, "manifest.json", encode(data))
        for item in manifest["outputs"]:
            name = item["path"]
            if not name.endswith((".u8", ".rgba8", ".wav", ".rgb6")):
                continue
            path = menu / name
            if Path(name).name != name or path.is_symlink():
                raise ValueError("invalid menu filename")
            payload = path.read_bytes()
            if sha256(payload).hexdigest() != item["sha256"]:
                raise ValueError("invalid menu resource")
            record(stream, name, payload)
    if len(ids) > 5:
        (output / "missions.json").write_bytes(encode({"missions": data["missions"]}))


def prepare(root, output, count):
    output.mkdir(parents=True, exist_ok=True)
    menu = root / "frontend/menu"
    hud = root / "frontend/hud"
    packages = json.loads((root / "game-manifest.json").read_bytes())["packages"][
        :count
    ]
    if len(packages) != count:
        raise ValueError("incomplete campaign")
    # Keep the same media state machine for the static edition. Video frames
    # and the score are presented from the separately encoded clips.
    catalog = json.loads((root / "frontend/media/media.json").read_bytes())
    media = {
        key: catalog[key]
        for key in ("schema", "audio", "subtitles", "subtitles_enabled")
    }
    media["clips"] = [
        row
        for row in catalog["clips"]
        if row["id"] in ("welcome", "intro1", "intro2", "cut1")
    ]
    descriptor = {
        "media": media,
        "packages": [],
        "levels": [],
        "layouts": {
            record.__name__: layout(record)
            for record in (
                Hud,
                MinimapEntity,
                MinimapMark,
                MinimapState,
                Objective,
                MusicSnapshot,
                AudioCommand,
            )
        },
    }
    with gzip.GzipFile(
        filename=str(output / "mission-files.gz"), mode="wb", mtime=0, compresslevel=6
    ) as stream:
        members = {}
        for index, item in enumerate(packages, 1):
            package = (root / item["package_dir"]).resolve(strict=True)
            env = (root / item["owner_cache_path"]).resolve(strict=True)
            if not package.is_relative_to(root) or not env.is_relative_to(root):
                raise ValueError("unexpected external resource")
            add_tree(stream, package, f"level{index}", members)
            folder = output / str(index)
            folder.mkdir(exist_ok=True)
            manifest = environment(folder / "environment.gz", env, f"env{index}")
            record(stream, f"env{index}/manifest.json", manifest)
            descriptor["packages"].append(
                {
                    "package_dir": f"/level{index}",
                    "owner_cache_path": f"/env{index}",
                    "presentation_cache_path": f"/env{index}",
                }
            )
            descriptor["levels"].append(package.parent.name)
        add_tree(stream, menu / "language", "language", members)
    menu_files(menu, output, descriptor["levels"])
    for index, item in enumerate(packages, 1):
        resource = {key: str((root / path).resolve()) for key, path in item.items()}
        folder = output / str(index)
        folder.mkdir(exist_ok=True)
        assets = OriginalAssets.from_package(resource, help_cache=menu, hud_cache=hud)
        world = OriginalWorldAssets.from_package(resource, hud_cache=hud)
        for key, (manifest, data) in (
            ("assets", (assets.manifest, assets.blob)),
            ("world-assets", (world.manifest, world.blob)),
            ("base/world-assets", world.base_frames),
        ):
            dest = folder / key
            dest.mkdir(parents=True, exist_ok=True)
            (dest / "manifest").write_bytes(encode(manifest))
            (dest / "blob").write_bytes(data)
    (output / "mission.json").write_bytes(encode(descriptor))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installation", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, choices=[5, 30], default=5)
    args = parser.parse_args()
    private = Path(__file__).resolve().parents[2] / "private"
    if not args.output.resolve().is_relative_to(private.resolve()):
        parser.error("output must stay under private/")
    prepare(args.installation.resolve(strict=True), args.output, args.count)
