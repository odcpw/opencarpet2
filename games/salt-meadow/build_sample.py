#!/usr/bin/env python3
"""Build the original Salt Meadow and Cloudwell world packages from these sources."""

import hashlib
import io
import json
import math
from pathlib import Path
import struct
import sys
import wave

import landscape


GAME = "game.sample_authored_demo"
LEVELS = ("salt_meadow", "cloudwell")
PALETTE = [
    (39, 57, 89), (48, 67, 90), (66, 103, 85), (92, 134, 98),
    (117, 150, 123), (79, 125, 158), (190, 205, 176), (247, 222, 170),
    (232, 147, 83), (159, 83, 60), (86, 58, 66), (249, 242, 203),
    (153, 195, 198), (189, 214, 211), (111, 94, 111), (74, 82, 105),
]
GOAT = [
    "....6...6.......", "....76.76.......", ".....777........", ".....76b6.......",
    ".....666666666..", ".6...766666667..", "..6666666766666.", "...666667766667.",
    "...766666666665.", "....6655555555..", "....65....65....", "....a5....a5....",
    "...aa....aa.....",
]
FLAME = [
    ".......8.....", "......88.....", "...8.898..8..", "....898888...", "..888778899..",
    ".9887bb77889.", "9887bbbb77889", ".9887bb77889.", "..988777889..",
    "....988889...", "......99.....",
]
LETTERS = {
    "A":"010101111101101","B":"110101110101110","C":"011100100100011",
    "D":"110101101101110","E":"111100110100111","F":"111100110100100",
    "G":"011100101101011","H":"101101111101101","I":"111010010010111",
    "J":"001001001101010","K":"101101110101101","L":"100100100100111",
    "M":"101111111101101","N":"101111111111101","O":"010101101101010",
    "P":"110101110100100","Q":"010101101111011","R":"110101110101101",
    "S":"011100010001110","T":"111010010010010","U":"101101101101111",
    "V":"101101101101010","W":"101101111111101","X":"101101010101101",
    "Y":"101101010010010","Z":"111001010100111"," ":"000000000000000",
}

def json_bytes(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()

def indexed(rows):
    width, height = len(rows[0]), len(rows)
    assert all(len(row) == width for row in rows)
    indices = [0 if char == "." else int(char, 16) for row in rows for char in row]
    colors = [0, 0, 0, 0] + [v for color in PALETTE[1:] for v in (*color, 255)]
    return json_bytes({
        "schema": "carpet-flight-indexed-sprite/v1", "kind": "indexed_sprite",
        "runtime_format": "indexed8-rgba8/v1", "width": width, "height": height,
        "frame_count": 1, "frame_duration_ms": 0, "palette_rgba8": colors,
        "color_contract": "srgb-straight-alpha-rgba8", "origin": "center",
        "coordinates": "x_right_y_down", "dependencies": [], "indices": indices,
        "budgets": {"max_bytes": 32768, "max_palette_colors": 16, "max_frames": 1,
                    "max_pixels": width * height},
    })

def font():
    rows = []
    for y in range(5):
        row = []
        for letter in "ABCDEFGHIJKLMNOPQRSTUVWXYZ ":
            bits = LETTERS[letter][y * 3:y * 3 + 3]
            row.append("".join("b" if b == "1" else "." for b in bits) + ".")
        rows.append("".join(row))
    return indexed(rows)

def launch_sound():
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as out:
        out.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
        frames = []
        for frame in range(4320):
            t = frame / 24000
            envelope = min(1, t * 500) * math.exp(-22 * t)
            phase = 2 * math.pi * (810 * t - 1500 * t * t)
            tone = math.sin(phase) + 0.24 * math.sin(1.5 * phase)
            frames.append(struct.pack("<h", round(19000 * envelope * tone)))
        out.writeframes(b"".join(frames))
    return buffer.getvalue()

def flow(bound):
    first, second = ["level." + name for name in LEVELS]
    return {
        "game_id": GAME, "bound_level_id": bound, "entry_level_id": first,
        "entries": [
            {"level_id": first, "completion_destination": {"kind": "level", "level_id": second}},
            {"level_id": second, "completion_destination": {"kind": "title", "node_id": "flow.home"}},
        ],
        "presentation": {
            "title_cue": "presentation.salt_meadow.title",
            "entries": [{
                "level_id": "level." + name,
                **{role + "_cue": "presentation." + name + "." + role
                   for role in ("loading", "entry", "completion")},
            } for name in LEVELS],
        },
    }

def build(root, name):
    root.mkdir(parents=True, exist_ok=True)
    content = root / "content"
    rows = []
    def add(key, kind, path, data, deps=()):
        file = content / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(data)
        rows.append({"id": key, "kind": kind, "path": path, "sha256": hashlib.sha256(data).hexdigest(),
                     "bytes": len(data), "dependencies": list(deps)})

    meadow = name == LEVELS[0]
    level_id = "level." + name
    # Each height byte represents 32 world units. The center of each valley is level
    # to give players room to learn the controls before climbing the surrounding ridges.
    height = bytearray()
    material = bytearray()
    water = bytearray()
    for y in range(256):
        for x in range(256):
            near_start = 112 <= x <= 144 and 109 <= y <= 145
            ridge = abs((x + (y // 3 if meadow else -y // 2)) % 72 - 36)
            elevation = 16 if near_start else 13 + ridge // (2 if meadow else 1)
            if meadow and 123 <= y <= 126 and abs(x - 128) <= 2:
                elevation += 3
            height.append(elevation)
            wet = (x - (76 if meadow else 175)) ** 2 + (y - 113) ** 2 < 24 ** 2
            water.append(int(wet))
            material.append(4 if wet else (1 if meadow else 2) + int(ridge > 26))
    add("world.terrain.height", "world", "terrain/height.u8", bytes(height))
    add("world.terrain.material", "world", "terrain/material.u8", bytes(material))
    add("world.terrain.water", "world", "terrain/water.u8", bytes(water))
    colors = landscape.palette(PALETTE, meadow)
    add("asset.terrain.textures", "asset", "assets/terrain.idx", landscape.terrain_atlas())
    add("asset.sky.panorama", "asset", "assets/sky.idx", landscape.sky(meadow))
    add("asset.colors.landscape", "asset", "assets/palette.rgb", bytes(v for c in colors for v in c))
    add("asset.goat.meadow", "asset", "assets/goat.json", indexed(GOAT))
    add("asset.fireball.ember", "asset", "assets/ember.json", indexed(FLAME))
    add("asset.font.chalk", "asset", "assets/font.json", font())
    add("asset.sound.ember", "asset", "assets/ember.wav", launch_sound())
    add("presentation.hud.meadow", "presentation", "assets/hud.json",
        json_bytes({"health_label": "LIFE", "mana_label": "EMBER", "font_sprite": "presentation.font.chalk",
                    "objective_text": {"objective.clear_meadow": "Defeat the meadow goat",
                                       "objective.reach_cloudwell": "Fly to Cloudwell"},
                    "font_glyphs": "ABCDEFGHIJKLMNOPQRSTUVWXYZ ", "glyph_width": 4, "glyph_height": 5}), ["asset.font.chalk"])
    condition = {"no_living_creatures": "goat"} if meadow else {"reach_location": {"x": 128, "y": 121}}
    entities = []
    if meadow:
        point = {"x": 128, "y": 125}
        entities.append({"id": "entity.meadow_goat", "kind": {"creature": "goat"},
                         "default_position": point, "position": point, "position_access": "session_reset",
                         "creature_health": {"default_max_life": 140, "max_life": 140, "max_life_access": "session_reset"}})
    level = {"entities": entities, "objectives": [{
        "id": "objective." + ("clear_meadow" if meadow else "reach_cloudwell"),
        "condition": condition, "default_condition": condition,
    }], "activation_groups": []}
    manifest = {"schema": "authored-world-package/v1", "game_id": GAME, "level_id": level_id,
                "runtime_flow": flow(level_id), "level_definition": level, "environment": "day",
                "terrain": {"width": 256, "height": 256, "ground": "world.terrain.height",
                            "material": "world.terrain.material", "water": "world.terrain.water"},
                "materials": {"palette_rgb8": "asset.colors.landscape", "material_ids": [1, 2, 3, 4],
                              "terrain_atlas": "asset.terrain.textures", "sky": "asset.sky.panorama"},
                "player_start": {"x": 32768, "y": 32768, "z": 800, "yaw": 0, "pitch": 22 if meadow else 0},
                "initial_mana": 650, "initial_loadout": [{"slot": 0, "spell": "fireball", "tier": 0}],
                "presentation": {"hud": "presentation.hud.meadow",
                   "sprites": [{"slot": slot, "artifact": asset} for slot, asset in [
                       ("presentation.font.chalk", "asset.font.chalk"),
                       ("presentation.creature.goat.sprite", "asset.goat.meadow"),
                       ("presentation.spell.fireball.projectile_asset", "asset.fireball.ember")]],
                   "sounds": [{"slot": "audio.spell.fireball.launch", "artifact": "asset.sound.ember"}]}}
    if meadow:
        manifest["goat_properties"] = {
            "entity.meadow_goat": {"speed": 21, "perception_radius": 960, "decision_cadence": 9, "max_life": 140}
        }
    document = json_bytes(manifest)
    (root / "manifest.json").write_bytes(document)
    add("world.authored_manifest", "world", "world.json", document, [row["id"] for row in rows])
    package = {"schema": "carpet-flight-game-package/v1", "package": {"id": "package." + name, "version": 1},
               "provenance": {"kind": "synthetic", "distribution": "redistributable",
                              "source_sha256": hashlib.sha256(document).hexdigest()},
               "requires_capabilities": [], "artifacts": rows, "bindings": []}
    (content / "package.json").write_bytes(json_bytes(package))

if __name__ == "__main__":
    destination = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent / ".generated"
    for mission in LEVELS:
        build(destination / mission, mission)
