"""Verify complete selector mapping and source-faithful indexed art outputs."""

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
sys.path.insert(0, str(ROOT / "experiments/2x-restoration"))
from original_world_assets import OriginalWorldAssets
from build_hd_owner_pack import scale2x

a = OriginalWorldAssets()
rows = a.manifest["tmaps"]
blob = a.blob
raw = lambda s: blob[s["offset"] : s["offset"] + s["length"]]
report = {}
for mode in ("upscaled", "repainted"):
    out = HERE / mode
    m = json.loads((out / "manifest.json").read_text())
    im = np.asarray(Image.open(out / "sprites.png").convert("RGBA"))
    seen = np.zeros(im.shape[:2], bool)
    changed = opaque = changed_frames = majority_failures = 0
    assert im.shape == (4096, 4096, 4)
    assert set(map(int, m["sprites"]["selectors"])) == {r["selector"] for r in rows}
    for row in rows:
        rects = m["sprites"]["selectors"][str(row["selector"])]
        assert len(rects) == len(row["frames"])
        for rec, span in zip(rects, row["frames"]):
            x, y, w, h = (rec[k] for k in ("x", "y", "width", "height"))
            w0 = row["width"]
            h0 = row["height"]
            assert (
                (w, h) == (w0 * 4, h0 * 4)
                and x >= 0
                and y >= 0
                and x + w <= 4096
                and y + h <= 4096
            )
            assert not seen[y : y + h, x : x + w].any()
            seen[y : y + h, x : x + w] = True
            original = np.frombuffer(raw(span), np.uint8).reshape(h0, w0)
            nearest = original.repeat(4, 0).repeat(4, 1)
            got = im[y : y + h, x : x + w]
            assert np.array_equal(got[:, :, 3], (got[:, :, 0] != 0) * 255)
            if mode == "upscaled":
                first = scale2x(raw(span), w0, h0)
                expected = np.frombuffer(
                    scale2x(first, w0 * 2, h0 * 2), np.uint8
                ).reshape(h, w)
                assert np.array_equal(expected, got[:, :, 0])
                blocks = got[:, :, 0].reshape(h0, 4, w0, 4)
                assert np.all((blocks == original[:, None, :, None]).any(axis=(1, 3)))
                majority_failures += int(
                    (
                        (
                            ((blocks != 0) == (original[:, None, :, None] != 0)).sum(
                                axis=(1, 3)
                            )
                        )
                        < 9
                    ).sum()
                )
            else:
                assert np.array_equal(got[:, :, 3], (nearest != 0) * 255)
            diff = nearest != got[:, :, 0]
            changed += int(diff.sum())
            opaque += int((nearest != 0).sum())
            changed_frames += int(diff.any())
    terrain = np.asarray(Image.open(out / "terrain.png").convert("RGBA"))
    assert terrain.shape == (1280, 2048, 4)
    tiles = np.frombuffer(raw(a.manifest["terrain"]["indices"]), np.uint8).reshape(
        152, 32, 32
    )
    provenance = json.loads((out / "provenance.json").read_text())
    painted_terrain = "generated_world_reference_sha256" in provenance
    terrain_verified = 0
    for i, tile in enumerate(tiles):
        x = (i % 16) * 128
        y = (i // 16) * 128
        actual = terrain[y : y + 128, x : x + 128, 0]
        if mode == "upscaled":
            first = scale2x(tile.tobytes(), 32, 32)
            expected = np.frombuffer(scale2x(first, 64, 64), np.uint8).reshape(128, 128)
            assert np.array_equal(actual, expected), i
        elif painted_terrain:
            nearest = tile.repeat(4, axis=0).repeat(4, axis=1)
            assert np.array_equal(actual[[0, -1]], nearest[[0, -1]]), i
            assert np.array_equal(actual[:, [0, -1]], nearest[:, [0, -1]]), i
            assert np.any(actual[1:-1, 1:-1] != nearest[1:-1, 1:-1]), i
        else:
            continue
        terrain_verified += 1
    report[mode] = {
        "selectors": len(rows),
        "frames": sum(len(r["frames"]) for r in rows),
        "changed_frames_vs_nearest": changed_frames,
        "changed_pixels_vs_nearest": changed,
        "nearest_opaque_pixels": opaque,
        "source_silhouette_majority_changed_blocks": majority_failures
        if mode == "upscaled"
        else 0,
        "terrain_verified_tiles": terrain_verified,
    }
print(json.dumps(report, indent=2))
(HERE / "qa.json").write_text(json.dumps(report, indent=2))
