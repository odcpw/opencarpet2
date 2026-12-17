"""Register painted NightSpire atlas sheets to the owner's terrain tiles and palette.

Run with a night-presentation-v6 directory, a directory of painted sheets,
and the destination art-pack directory. --references writes the source sheets
for a new painting. Artwork and the resulting game pack stay in generated/.
"""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

# Numeric source ordering also specifies the layout of each ImageGen reference.
SHEETS = (
    ("stone", 4, tuple(range(16))),
    ("buildings", 4, tuple(range(16, 32))),
    ("details", 4, (32, 33, 34, 35, 148, 149, 150, 151)),
    ("terrain-a", 8, tuple(range(36, 92))),
    ("terrain-b", 8, tuple(range(92, 148))),
)
SIDE = 128


def source(cache):
    desc = json.loads((cache / "terrain/materials.json").read_text())
    palette = np.fromfile(cache / desc["palette"]["rgb8_path"], dtype="u1").reshape(
        256, 3
    )
    tiles = np.fromfile(cache / "terrain/bl32n.indices.u8", dtype="u1").reshape(
        152, 32, 32
    )
    return tiles, palette


def references(tiles, palette, directory):
    directory.mkdir(parents=True, exist_ok=True)
    for name, cols, ids in SHEETS:
        side = 96 if cols == 8 else SIDE
        sheet = Image.new("RGB", (cols * side, len(ids) // cols * side))
        for n, tile in enumerate(ids):
            image = Image.fromarray(palette[tiles[tile]]).resize(
                (side, side), Image.Resampling.NEAREST
            )
            sheet.paste(image, (n % cols * side, n // cols * side))
        sheet.save(directory / f"{name}-ref.png")


def blurred(rgb, radius):
    return np.asarray(rgb.filter(ImageFilter.GaussianBlur(radius)), dtype=np.float32)


def registered(paint, original, transition):
    ref = original.resize(paint.size, Image.Resampling.BICUBIC)
    drawing = np.asarray(paint, dtype=np.float32)
    low_paint, low_source = blurred(paint, 10), blurred(ref, 10)
    # Preserve low-frequency occupancy of the original shoreline masks and windows.
    # Leave the painted high frequencies, shapes inside the tile and brush marks intact.
    weight = 0.75 if transition else 0.48
    color = drawing + weight * (low_source - low_paint)
    yy, xx = np.indices((SIDE, SIDE))
    interior = np.minimum.reduce((xx, yy, SIDE - 1 - xx, SIDE - 1 - yy))
    blend = np.minimum(interior / 4.0, 1.0)[..., None]
    # Bind the four outer texels back to their source. Rotated neighboring tiles
    # then share the same boundary that they shared in the original level.
    return np.clip(np.asarray(ref) * (1 - blend) + color * blend, 0, 255).astype("u1")


def palette_lut(palette):
    # The native RGB6 palette is on a four-unit grid. Perceptual weighting keeps
    # the blue stone ramps distinct from green vegetation and neutral masonry.
    values = (np.arange(64**3)[:, None] >> np.array([12, 6, 0])) % 64 * 4
    lut = np.empty(len(values), dtype="u1")
    weights = np.array([0.30, 0.52, 0.18], dtype=np.float32)
    for start in range(0, len(values), 2048):
        group = values[start : start + 2048].astype("f4")
        delta = group[:, None, :] - palette.astype("f4")
        lut[start : start + len(group)] = ((delta * delta) @ weights).argmin(axis=1)
    return lut


def index_colors(rgb, lut):
    # A small, fixed ordered perturbation breaks palette bands; it never changes
    # frame to frame and is periodic at the tile boundary.
    pattern = np.array(
        [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]], dtype="f4"
    )
    yy, xx = np.indices(rgb.shape[:2])
    samples = (rgb.astype("f4") + (pattern[yy % 4, xx % 4, None] - 7.5) * 0.30) / 4.0
    q = np.clip(np.rint(samples), 0, 63).astype("i4")
    return lut[(q[..., 0] << 12) | (q[..., 1] << 6) | q[..., 2]]


def update_manifest(directory, **entries):
    path = directory / "manifest.json"
    manifest = json.loads(path.read_text()) if path.is_file() else {"version": 1}
    manifest.update(entries)
    path.write_text(json.dumps(manifest, separators=(",", ":")) + "\n")


def record_provenance(sheets, output, has_sky):
    path = output / "provenance.json"
    report = json.loads(path.read_text()) if path.exists() else {}
    report["terrain_treatment"] = (
        "152 source-aligned ImageGen tile paintings, edge-registered and quantized to the original palette"
    )
    inputs = {
        name: hashlib.sha256((sheets / f"{name}-gen.png").read_bytes()).hexdigest()
        for name, _, _ in SHEETS
    }
    if has_sky:
        report["sky_treatment"] = (
            "Source-conditioned night sky, horizontally wrapped, 1024 pixels square"
        )
        inputs["sky"] = hashlib.sha256(
            (sheets / "sky-gen.png").read_bytes()
        ).hexdigest()
    report["generated_world_reference_sha256"] = inputs
    path.write_text(json.dumps(report, indent=2) + "\n")


def build(tiles, palette, sheets, output, sky_source, upscaled):
    output.mkdir(parents=True, exist_ok=True)
    lut = palette_lut(palette)
    result = np.zeros((10 * SIDE, 16 * SIDE), dtype="u1")
    coverage = set()
    for name, cols, ids in SHEETS:
        with Image.open(sheets / f"{name}-gen.png") as file:
            painting = file.convert("RGB")
        rows = len(ids) // cols
        if abs(painting.width / painting.height - cols / rows) > 0.02:
            raise ValueError(f"{name} painting has the wrong aspect ratio")
        # Resize the whole sheet once before slicing to avoid fractional crop drift.
        painting = painting.resize((cols * SIDE, rows * SIDE), Image.Resampling.LANCZOS)
        for n, i in enumerate(ids):
            x, y = n % cols * SIDE, n // cols * SIDE
            art = painting.crop((x, y, x + SIDE, y + SIDE))
            src = Image.fromarray(palette[tiles[i]])
            painted = index_colors(registered(art, src, 36 <= i < 148), lut)
            # Exact source indices at the boundary preserve shade-table semantics
            # even for duplicate RGBs. The rest uses the newly painted texels.
            edge = np.repeat(np.repeat(tiles[i], SIDE // 32, 0), SIDE // 32, 1)
            painted[[0, -1], :] = edge[[0, -1], :]
            painted[:, [0, -1]] = edge[:, [0, -1]]
            result[
                i // 16 * SIDE : (i // 16 + 1) * SIDE,
                i % 16 * SIDE : (i % 16 + 1) * SIDE,
            ] = painted
            coverage.add(i)
    if coverage != set(range(152)):
        raise ValueError("Incomplete source tile coverage")
    Image.fromarray(result).save(output / "terrain.png")
    update_manifest(
        output,
        terrain={
            "image": "terrain.png",
            "tileSize": SIDE,
            "tilesPerRow": 16,
            "count": 152,
        },
    )
    if sky_source:
        original = np.fromfile(sky_source, dtype="u1").reshape(256, 256)
        with Image.open(sheets / "sky-gen.png") as im:
            sky = np.asarray(
                im.convert("RGB").resize((1024, 1024), Image.Resampling.LANCZOS),
                dtype="f4",
            )
        # Wrap the art through azimuth zero without a bright vertical join.
        for x in range(16):
            alpha = (16 - x) / 16 * 0.5
            left, right = sky[:, x].copy(), sky[:, -1 - x].copy()
            sky[:, x] = left * (1 - alpha) + right * alpha
            sky[:, -1 - x] = right * (1 - alpha) + left * alpha
        Image.fromarray(index_colors(sky.clip(0, 255).astype("u1"), lut)).save(
            output / "sky.png"
        )
        update_manifest(output, sky={"image": "sky.png", "size": 1024})
        if upscaled:
            a = np.asarray(
                Image.fromarray(palette[original]).resize(
                    (512, 512), Image.Resampling.BICUBIC
                )
            )
            Image.fromarray(index_colors(a, lut)).save(upscaled / "sky.png")
            update_manifest(upscaled, sky={"image": "sky.png", "size": 512})
    record_provenance(sheets, output, sky_source is not None)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cache", "sheets", "output"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--sky-source", type=Path)
    parser.add_argument("--upscaled", type=Path)
    parser.add_argument("--references", action="store_true")
    args = parser.parse_args()
    tiles, palette = source(args.cache)
    if args.references:
        references(tiles, palette, args.sheets)
        if args.sky_source:
            sky = np.fromfile(args.sky_source, dtype="u1").reshape(256, 256)
            Image.fromarray(palette[sky]).save(args.sheets / "sky-ref.png")
    else:
        build(tiles, palette, args.sheets, args.output, args.sky_source, args.upscaled)
