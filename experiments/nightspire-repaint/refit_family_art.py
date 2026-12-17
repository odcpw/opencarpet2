"""Refit generated sprite-sheet cells to source masks and palette.
Only writes repainted/sprites.png and family-refit QA; terrain/manifest untouched.
"""

from pathlib import Path
import json, sys
import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
HERE = (
    Path(sys.argv[1]).resolve()
    if len(sys.argv) > 1
    else ROOT / "private/experiments/nightspire-sprite-repaint"
)
sys.path.insert(0, str(ROOT / "clients/browser"))
from original_world_assets import OriginalWorldAssets

a = OriginalWorldAssets()
rows = {r["selector"]: r for r in a.manifest["tmaps"]}
pal = np.frombuffer(a.palette, np.uint8).reshape(256, 3)
groups = json.loads((HERE / "references/groups.json").read_text())
manifest = json.loads((HERE / "repainted/manifest.json").read_text())
atlas = np.array(Image.open(HERE / "repainted/sprites.png").convert("RGBA"))
# RGB 5-bit nearest original color, excluding transparent index 0.
values = np.arange(32) * 8 + 4
lut = np.empty((32, 32, 32), np.uint8)
p = pal[1:].astype(np.int32)
for red in range(32):
    grid = np.array([[values[red], g, b] for g in values for b in values], np.int32)
    dist = ((grid[:, None, :] - p[None, :, :]) ** 2).sum(2)
    lut[red] = np.argmin(dist, axis=1).reshape(32, 32) + 1
# Known image families. Angles map to the nearest provided same-family view.
families = [
    (range(0, 8), [0, 2, 4, 6]),
    (range(8, 11), [8, 9, 10]),
    (range(11, 14), [11, 12, 13]),
    (range(121, 124), [121, 122, 123]),
    (range(138, 141), [138, 139, 140]),
    (range(141, 144), [141, 142, 143]),
    (range(152, 155), [152, 153, 154]),
    (range(155, 158), [155, 156, 157]),
    (range(180, 183), [180, 181, 182]),
    (range(183, 186), [180, 181, 182]),
    (range(199, 202), [199, 200, 201]),
    (range(30, 38), [30, 32, 34, 36]),
    (range(279, 287), [279, 281, 283, 285]),
]
source_for = {
    s: min(anchors, key=lambda anchor: abs(s - anchor))
    for seq, anchors in families
    for s in seq
}
for ids in groups.values():
    for selector in ids:
        source_for[selector] = selector
refs = {}
for group, ids in groups.items():
    path = HERE / f"references/generated-{group}.png"
    image = (
        Image.open(path).convert("RGB").resize((1024, 1024), Image.Resampling.LANCZOS)
    )
    for n, selector in enumerate(ids):
        row = rows[selector]
        scale = max(1, min(220 // row["width"], 220 // row["height"]))
        w = row["width"] * scale
        h = row["height"] * scale
        x = n % 4 * 256 + (256 - w) // 2
        y = n // 4 * 256 + (256 - h) // 2
        # Match the exact location/extent used in the input contact sheet.
        crop = image.crop((x, y, x + w, y + h))
        refs[selector] = crop
records = []
# The generated front-view goat became a donkey; keep its earlier source-based fallback.
source_for.pop(154, None)
for selector, anchor in source_for.items():
    r = rows[selector]
    ref = refs[anchor]
    rects = manifest["sprites"]["selectors"][str(selector)]
    for frame, (sp, rect) in enumerate(zip(r["frames"], rects)):
        x, y, w, h = (rect[k] for k in ("x", "y", "width", "height"))
        src = (
            np.frombuffer(a.blob[sp["offset"] : sp["offset"] + sp["length"]], np.uint8)
            .reshape(r["height"], r["width"])
            .repeat(4, 0)
            .repeat(4, 1)
        )
        mask = src != 0
        art = np.asarray(ref.resize((w, h), Image.Resampling.LANCZOS), np.float32)
        original = pal[src].astype(np.float32)
        # Protect source pixels where generated art fell away or a near-neutral backdrop appears.
        background = (
            np.max(np.abs(art - np.array([40, 40, 46], np.float32)), axis=2) < 18
        )
        mixed = np.clip(original * 0.58 + art * 0.42, 0, 255).astype(np.uint8)
        new = lut[mixed[:, :, 0] // 8, mixed[:, :, 1] // 8, mixed[:, :, 2] // 8]
        new[background] = src[background]
        new[~mask] = 0
        atlas[y : y + h, x : x + w, 0] = new
        records.append(
            {
                "selector": selector,
                "frame": frame,
                "reference_selector": anchor,
                "treatment": "direct generated reference refit"
                if selector == anchor and frame == 0
                else "generated reference transfer",
                "changed_pixels": int(((new != src) & mask).sum()),
            }
        )
Image.fromarray(atlas, "RGBA").save(HERE / "repainted/sprites.png", optimize=True)
(HERE / "family-refit.json").write_text(json.dumps({"records": records}, indent=2))
print("refitted", len(records), "frames", len(source_for), "selectors")
