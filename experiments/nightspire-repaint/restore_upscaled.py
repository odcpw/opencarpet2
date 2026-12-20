"""Replace only the faithful atlas images with two source Scale2x passes."""

from pathlib import Path
import hashlib, json, sys
import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
HERE = (
    Path(sys.argv[1]).resolve()
    if len(sys.argv) > 1
    else ROOT / "private/experiments/nightspire-sprite-repaint"
)
sys.path.insert(0, str(ROOT / "clients/browser"))
sys.path.insert(0, str(ROOT / "experiments/2x-restoration"))
from original_world_assets import OriginalWorldAssets
from build_hd_owner_pack import scale2x

a = OriginalWorldAssets()
m = json.loads((HERE / "upscaled/manifest.json").read_text())
rows = a.manifest["tmaps"]
blob = a.blob
raw = lambda s: blob[s["offset"] : s["offset"] + s["length"]]
canvas = np.zeros((4096, 4096, 4), np.uint8)
changed_frames = changed_pixels = 0
for row in rows:
    for sp, rect in zip(row["frames"], m["sprites"]["selectors"][str(row["selector"])]):
        x, y, w, h = (rect[k] for k in ("x", "y", "width", "height"))
        w0 = row["width"]
        h0 = row["height"]
        source = raw(sp)
        mid = scale2x(source, w0, h0)
        final = np.frombuffer(scale2x(mid, w0 * 2, h0 * 2), np.uint8).reshape(h, w)
        orig = np.frombuffer(source, np.uint8).reshape(h0, w0)
        nearest = orig.repeat(4, 0).repeat(4, 1)
        diff = final != nearest
        changed_frames += int(diff.any())
        changed_pixels += int(diff.sum())
        assert np.all(
            (final.reshape(h0, 4, w0, 4) == orig[:, None, :, None]).any(axis=(1, 3))
        )
        canvas[y : y + h, x : x + w, 0] = final
        canvas[y : y + h, x : x + w, 3] = (final != 0) * 255
out = HERE / "upscaled"
Image.fromarray(canvas, "RGBA").save(out / "sprites.png", optimize=True)
terrain = np.frombuffer(raw(a.manifest["terrain"]["indices"]), np.uint8).reshape(
    152, 32, 32
)
sheet = np.zeros((1280, 2048, 4), np.uint8)
sheet[:, :, 3] = 255
changed_tiles = 0
for i, tile in enumerate(terrain):
    mid = scale2x(tile.tobytes(), 32, 32)
    scaled = np.frombuffer(scale2x(mid, 64, 64), np.uint8).reshape(128, 128)
    changed_tiles += int((scaled != tile.repeat(4, 0).repeat(4, 1)).any())
    assert np.all(
        (scaled.reshape(32, 4, 32, 4) == tile[:, None, :, None]).any(axis=(1, 3))
    )
    x = i % 16 * 128
    y = i // 16 * 128
    sheet[y : y + 128, x : x + 128, 0] = scaled
Image.fromarray(sheet, "RGBA").save(out / "terrain.png", optimize=True)
provenance = json.loads((out / "provenance.json").read_text())
provenance.update(
    {
        "sprite_treatment": "Two independent Scale2x passes per indexed TMAP frame; original palette and frame extents retained.",
        "terrain_treatment": "Two independent Scale2x passes per indexed terrain tile.",
        "scale2x_source": "experiments/2x-restoration/build_hd_owner_pack.py",
        "changed_frames_vs_nearest": changed_frames,
        "changed_pixels_vs_nearest": changed_pixels,
        "changed_tiles_vs_nearest": changed_tiles,
    }
)
(out / "provenance.json").write_text(json.dumps(provenance, indent=2))
print(
    json.dumps(
        {
            "changed_frames_vs_nearest": changed_frames,
            "changed_pixels_vs_nearest": changed_pixels,
            "changed_tiles_vs_nearest": changed_tiles,
            "sprites_sha256": hashlib.sha256(
                (out / "sprites.png").read_bytes()
            ).hexdigest(),
            "terrain_sha256": hashlib.sha256(
                (out / "terrain.png").read_bytes()
            ).hexdigest(),
        },
        indent=2,
    )
)
