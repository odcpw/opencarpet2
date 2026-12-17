#!/usr/bin/env python3
"""Package Sky Citadel's Glasswake Archipelago mission for the authored players."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess


GAME_ROOT = Path(__file__).resolve().parent
REPO_ROOT = GAME_ROOT.parents[1]
MISSION = "archipelago_01"
LEVEL = "level." + MISSION
OBJECTIVE = "objective.reopen_relay"


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def json_bytes(data):
    return (json.dumps(data, sort_keys=True, separators=(",", ":")) + "\n").encode()


def world_data(cli):
    command = ([str(cli.resolve())] if cli else
               ["cargo", "run", "--quiet", "--locked", "-p", "sim-cli", "--"])
    return json.loads(subprocess.check_output(
        [*command, "sky-citadel-demo", "--world-data"], cwd=REPO_ROOT,
    ))


def color_ramp(dark, light, size):
    return bytes((a * (size - 1 - i) + b * i) // (size - 1)
                 for i in range(size) for a, b in zip(dark, light))


def scenery():
    palette = b"".join(color_ramp(dark, light, size) for dark, light, size in [
        ((5, 18, 37), (28, 96, 117), 32),
        ((34, 57, 65), (162, 192, 157), 32),
        ((57, 50, 76), (174, 143, 121), 32),
        ((20, 65, 117), (241, 180, 124), 96),
        ((153, 164, 187), (255, 232, 194), 64),
    ])
    atlas = bytearray()
    for y in range(608):
        for x in range(256):
            tile = x // 32 + 8 * (y // 32)
            u, v = x % 32, y % 32
            tone = (u * 11 + v * 7 + u * v + tile * 3) % 23
            band = (u // 5 + v // 3 + tile) % 7
            atlas.append(32 * (tile % 3) + tone + band)
    sky = bytearray()
    for y in range(256):
        row = (y + 128) % 256
        for x in range(256):
            drift = abs((x * 3) % 128 - 64) // 8
            cloud = (row + drift) % 49
            sky.append(192 + cloud * 5 if 5 <= cloud <= 11 else 96 + row * 95 // 255)
    return palette, atlas, sky


def relay_sprite():
    pixels = (
        ".....oo.....", "....oyyo....", "...oywwyo...", "...oywwyo...",
        "....oyyo....", ".....oo.....", "....slls....", "....slls....",
        "....slls....", "....slls....", "....slls....", "....slls....",
        "...slllls...", "...slllls...", "..ssssssss..", ".ssssssssss.",
    )
    palette = {".": (0, 0, 0, 0), "s": (45, 52, 71, 255), "l": (148, 168, 173, 255),
               "o": (237, 122, 74, 255), "y": (255, 194, 100, 255), "w": (255, 246, 198, 255)}
    indices = {symbol: index for index, symbol in enumerate(palette)}
    width, height = len(pixels[0]), len(pixels)
    return json_bytes({
        "schema": "carpet-flight-indexed-sprite/v1", "kind": "indexed_sprite",
        "runtime_format": "indexed8-rgba8/v1", "width": width, "height": height,
        "frame_count": 1, "frame_duration_ms": 0, "color_contract": "srgb-straight-alpha-rgba8",
        "origin": "center", "coordinates": "x_right_y_down", "dependencies": [],
        "palette_rgba8": [channel for color in palette.values() for channel in color],
        "indices": [indices[symbol] for row in pixels for symbol in row],
        "budgets": {"max_bytes": 4096, "max_palette_colors": len(palette), "max_frames": 1,
                    "max_pixels": width * height},
    })


def build(package, world, spec):
    package.mkdir(parents=True, exist_ok=True)
    content = package / "content"
    artifacts = []

    def add(key, kind, path, data, dependencies=()):
        output = content / path
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(data)
        artifacts.append({"id": key, "kind": kind, "path": path,
                          "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data),
                          "dependencies": list(dependencies)})

    game = read_json(GAME_ROOT / "game-manifest.json")
    game_id = game["game_id"]
    game["packages"] = [{"package_dir": "."}]
    (package / "game-manifest.json").write_bytes(json_bytes(game))
    (package / "run_spec.json").write_bytes(json_bytes(spec))
    (package / "smoke-input.json").write_bytes((GAME_ROOT / "smoke-input.json").read_bytes())

    ground = bytes(world["heightmap"])
    water = bytes(world["water"])
    material = bytes(4 if wet else 1 + (height >= 88) for height, wet in zip(ground, water))
    palette, atlas, sky = scenery()
    add("world.terrain.ground", "world", "terrain/ground.u8", ground)
    add("world.terrain.material", "world", "terrain/material.u8", material)
    add("world.terrain.water", "world", "terrain/water.u8", water)
    add("asset.glasswake.palette", "asset", "scenery/palette.rgb", palette)
    add("asset.glasswake.atlas", "asset", "scenery/terrain.idx", atlas)
    add("asset.glasswake.sky", "asset", "scenery/sky.idx", sky)
    add("asset.glasswake.relay", "asset", "scenery/relay.json", relay_sprite())
    add("presentation.glasswake.hud", "presentation", "scenery/hud.json", json_bytes({
        "health_label": "HULL", "mana_label": "MANA",
        "objective_text": {OBJECTIVE: "Fly straight to the Glasswake signal relay"},
    }))

    goal = {"reach_location": world["relay"]}
    manifest = {
        "schema": "authored-world-package/v1", "game_id": game_id, "level_id": LEVEL,
        "runtime_flow": {
            "game_id": game_id, "bound_level_id": LEVEL, "entry_level_id": LEVEL,
            "entries": [{"level_id": LEVEL,
                         "completion_destination": {"kind": "title", "node_id": "flow.citadel"}}],
            "presentation": {
                "title_cue": "presentation.glasswake.title",
                "entries": [{"level_id": LEVEL, "loading_cue": "presentation.glasswake.loading",
                             "entry_cue": "presentation.glasswake.entry",
                             "completion_cue": "presentation.glasswake.completion"}],
            },
        },
        "level_definition": {
            "entities": [{"id": "entity.glasswake_relay", "kind": {"scenery": "stone"},
                          "default_position": world["relay"], "position": world["relay"],
                          "position_access": "session_reset"}],
            "activation_groups": [],
            "objectives": [{"id": OBJECTIVE, "condition": goal, "default_condition": goal}],
        },
        "environment": "day",
        "terrain": {"width": 256, "height": 256, "ground": "world.terrain.ground",
                    "material": "world.terrain.material", "water": "world.terrain.water"},
        "materials": {"material_ids": [1, 2, 4], "palette_rgb8": "asset.glasswake.palette",
                      "terrain_atlas": "asset.glasswake.atlas", "sky": "asset.glasswake.sky"},
        "player_start": world["player_start"],
        "initial_mana": 600,
        "initial_loadout": [{"slot": 0, "spell": "fireball", "tier": 0}],
        "presentation": {
            "hud": "presentation.glasswake.hud", "sounds": [],
            "sprites": [{"slot": "presentation.scenery.stone.sprite", "artifact": "asset.glasswake.relay"}],
        },
        "visual_profile": spec["visual_profile"],
    }
    document = json_bytes(manifest)
    (package / "manifest.json").write_bytes(document)
    add("world.authored_manifest", "world", "world.json", document,
        [artifact["id"] for artifact in artifacts])
    (content / "package.json").write_bytes(json_bytes({
        "schema": "carpet-flight-game-package/v1",
        "package": {"id": "package.glasswake_archipelago", "version": 1},
        "provenance": {"kind": "synthetic", "distribution": "redistributable",
                       "source_sha256": hashlib.sha256(document).hexdigest()},
        "requires_capabilities": [], "artifacts": artifacts, "bindings": [],
    }))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=GAME_ROOT / ".generated",
                        help="directory in which to write the archipelago package")
    parser.add_argument("--sim-cli", type=Path, help="use an already built sim-cli binary")
    args = parser.parse_args()
    world = world_data(args.sim_cli)
    package = args.output / MISSION
    build(package, world, world["run_spec"])
    print(package / "game-manifest.json")


if __name__ == "__main__":
    main()
