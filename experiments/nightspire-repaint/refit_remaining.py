"""Register the second set of generated sheets; changes sprite atlas only."""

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
manifest = json.loads((HERE / "repainted/manifest.json").read_text())
atlas = np.array(Image.open(HERE / "repainted/sprites.png").convert("RGBA"))
values = np.arange(32) * 8 + 4
lut = np.empty((32, 32, 32), np.uint8)
p = pal[1:].astype(np.int32)
for red in range(32):
    grid = np.array([[values[red], g, b] for g in values for b in values], np.int32)
    lut[red] = (
        np.argmin(((grid[:, None, :] - p[None, :, :]) ** 2).sum(2), axis=1).reshape(
            32, 32
        )
        + 1
    )
sets = {
    "remaining_orbs": [
        56,
        59,
        60,
        61,
        62,
        67,
        68,
        69,
        71,
        72,
        74,
        97,
        98,
        100,
        101,
        102,
    ],
    "remaining_effects": [
        103,
        145,
        146,
        148,
        149,
        186,
        190,
        191,
        192,
        193,
        194,
        195,
        196,
    ],
    "goat_front": [154],
}
records = []
for group, ids in sets.items():
    image = (
        Image.open(HERE / f"references/generated-{group}.png")
        .convert("RGB")
        .resize((1024, 1024), Image.Resampling.LANCZOS)
    )
    for n, selector in enumerate(ids):
        r = rows[selector]
        scale = max(1, min(220 // r["width"], 220 // r["height"]))
        rw = r["width"] * scale
        rh = r["height"] * scale
        for frame, (sp, rect) in enumerate(
            zip(r["frames"], manifest["sprites"]["selectors"][str(selector)])
        ):
            cell = frame if group == "goat_front" else n
            cx = cell % 4 * 256 + (256 - rw) // 2
            cy = cell // 4 * 256 + (256 - rh) // 2
            ref = image.crop((cx, cy, cx + rw, cy + rh))
            x, y, w, h = (rect[k] for k in ("x", "y", "width", "height"))
            src = (
                np.frombuffer(
                    a.blob[sp["offset"] : sp["offset"] + sp["length"]], np.uint8
                )
                .reshape(r["height"], r["width"])
                .repeat(4, 0)
                .repeat(4, 1)
            )
            mask = src != 0
            art = np.asarray(ref.resize((w, h), Image.Resampling.LANCZOS), np.float32)
            original = pal[src].astype(np.float32)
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
                    "reference_selector": selector,
                    "treatment": "direct generated reference refit"
                    if group == "goat_front" or frame == 0
                    else "generated reference transfer",
                    "changed_pixels": int(((new != src) & mask).sum()),
                }
            )
Image.fromarray(atlas, "RGBA").save(HERE / "repainted/sprites.png", optimize=True)
existing = json.loads((HERE / "family-refit.json").read_text())
existing["records"] += records
(HERE / "family-refit.json").write_text(json.dumps(existing, indent=2))
print("additional refits", len(records))
