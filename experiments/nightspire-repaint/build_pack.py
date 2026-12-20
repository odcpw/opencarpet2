#!/usr/bin/env python3
"""Build local owner-only NightSpire indexed atlases. No generated inputs are checked in."""

from pathlib import Path
import json, sys, hashlib
from PIL import Image, ImageFilter
import numpy as np

ROOT = Path(__file__).resolve().parents[2]
HERE = (
    Path(sys.argv[1]).resolve()
    if len(sys.argv) > 1
    else ROOT / "private/experiments/nightspire-sprite-repaint"
)
sys.path.insert(0, str(ROOT / "clients/browser"))
from original_world_assets import OriginalWorldAssets

SCALE = 4
asset = OriginalWorldAssets()
manifest = asset.manifest
blob = asset.blob
palette = np.frombuffer(asset.palette, dtype=np.uint8).reshape(256, 3)
rows = manifest["tmaps"]


def raw(span):
    return blob[span["offset"] : span["offset"] + span["length"]]


# Largest-first shelf packing, selectors retain native manifest frame ordering.
items = sorted(
    [
        (r["height"] * SCALE, r["width"] * SCALE, r["selector"], i, r, sp)
        for r in rows
        for i, sp in enumerate(r["frames"])
    ],
    reverse=True,
)
placements = {}
x = y = rowh = 0
WIDTH = 4096
for h, w, selector, frame, r, sp in items:
    if x + w > WIDTH:
        x = 0
        y += rowh
        rowh = 0
    placements[(selector, frame)] = (x, y, w, h)
    x += w
    rowh = max(rowh, h)
HEIGHT = 2 ** (y + rowh - 1).bit_length()
assert HEIGHT <= 8192
print("atlas", WIDTH, HEIGHT, "actual height", y + rowh, flush=True)
# Lookup for each source index and generated-detail perturbation. This retains
# source palette and allows only nearby colors; index 0 remains transparent.
pal = palette.astype(np.float32)
lookup = np.zeros((256, 17), np.uint8)
for idx in range(1, 256):
    for j, delta in enumerate(range(-8, 9)):
        target = np.clip(pal[idx] + delta, 0, 255)
        distance = ((pal[1:] - target) ** 2).sum(axis=1)
        lookup[idx, j] = 1 + np.argmin(distance)
refids = [0, 8, 30, 38, 48, 57, 64, 75, 77, 78, 88, 96, 138, 144, 180, 279]
refs = None
refpath = HERE / "references/generated-paint-reference.png"
if refpath.exists():
    im = Image.open(refpath).convert("L").resize((1024, 1024), Image.Resampling.LANCZOS)
    refs = []
    for n in range(16):
        cell = im.crop(
            ((n % 4) * 256, (n // 4) * 256, (n % 4 + 1) * 256, (n // 4 + 1) * 256)
        )
        # Remove broad lighting and cell background, retaining local brush detail.
        arr = np.asarray(cell, dtype=np.float32)
        blur = np.asarray(cell.filter(ImageFilter.GaussianBlur(3)), dtype=np.float32)
        refs.append(np.clip(np.round((arr - blur) * 0.35), -8, 8).astype(np.int8))
# Choose closest source exemplar by palette histogram and aspect, fixed per selector.
hists = {}
for r in rows:
    a = np.frombuffer(raw(r["frames"][0]), np.uint8)
    hist = np.bincount(a[a != 0], minlength=256).astype(float)
    hist /= max(hist.sum(), 1)
    hists[r["selector"]] = hist
reference_for = {}
for r in rows:
    s = r["selector"]
    reference_for[s] = min(
        range(16), key=lambda k: np.sum((hists[s] - hists[refids[k]]) ** 2)
    )
for mode in ("upscaled", "repainted"):
    if mode == "repainted" and refs is None:
        continue
    out = HERE / mode
    out.mkdir(exist_ok=True)
    image = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
    for r in rows:
        for i, sp in enumerate(r["frames"]):
            x, y, w, h = placements[(r["selector"], i)]
            src = np.frombuffer(raw(sp), np.uint8).reshape(r["height"], r["width"])
            indices = np.repeat(np.repeat(src, SCALE, 0), SCALE, 1)
            if mode == "repainted":
                # Transfer reference high-frequency light variation, applied inside the
                # exact source silhouette and resolved to its closest original palette.
                texture = Image.fromarray(
                    (refs[reference_for[r["selector"]]] + 8).astype(np.uint8), "L"
                ).resize((w, h), Image.Resampling.BILINEAR)
                delta = np.asarray(texture, dtype=np.uint8)
                indices = lookup[indices, delta]
            rgba = np.zeros((h, w, 4), np.uint8)
            rgba[:, :, 0] = indices
            rgba[:, :, 3] = (src.repeat(SCALE, 0).repeat(SCALE, 1) != 0) * 255
            image.paste(Image.fromarray(rgba, "RGBA"), (x, y))
    image.save(out / "sprites.png", optimize=True)
    # Terrain uses native tile IDs, row-major, opaque even when index is zero.
    terrain = np.frombuffer(raw(manifest["terrain"]["indices"]), np.uint8).reshape(
        152, 32, 32
    )
    sheet = np.zeros((10 * 128, 16 * 128, 4), np.uint8)
    sheet[:, :, 3] = 255
    for tile in range(152):
        t = np.repeat(np.repeat(terrain[tile], 4, 0), 4, 1)
        x = (tile % 16) * 128
        y = (tile // 16) * 128
        sheet[y : y + 128, x : x + 128, 0] = t
    Image.fromarray(sheet, "RGBA").save(out / "terrain.png", optimize=True)
    descriptor = {
        "version": 1,
        "terrain": {
            "image": "terrain.png",
            "tileSize": 128,
            "tilesPerRow": 16,
            "count": 152,
        },
        "sprites": {
            "image": "sprites.png",
            "selectors": {
                str(r["selector"]): [
                    dict(
                        zip(
                            ("x", "y", "width", "height"),
                            placements[(r["selector"], i)],
                        )
                    )
                    for i in range(len(r["frames"]))
                ]
                for r in rows
            },
        },
    }
    (out / "manifest.json").write_text(json.dumps(descriptor, separators=(",", ":")))
    report = {
        "source": "OriginalWorldAssets Level 1 owner cache",
        "scale": 4,
        "selector_count": len(rows),
        "frame_count": sum(len(r["frames"]) for r in rows),
        "animated_selectors": sum(r["animated"] for r in rows),
        "unavailable_selectors": manifest["unavailable_selectors"],
        "terrain_tiles": 152,
        "sprite_treatment": "nearest-neighbor faithful source indices"
        if mode == "upscaled"
        else "source-conditioned generated-reference high-frequency luminance transfer, quantized to original palette; every frame transferred, none directly repainted",
        "terrain_treatment": "nearest-neighbor faithful source indices; not repainted",
        "reference_sha256": hashlib.sha256(refpath.read_bytes()).hexdigest()
        if mode == "repainted"
        else None,
        "selector_reference": {str(k): refids[v] for k, v in reference_for.items()}
        if mode == "repainted"
        else None,
    }
    (out / "provenance.json").write_text(json.dumps(report, indent=2))
    print(mode, flush=True)
