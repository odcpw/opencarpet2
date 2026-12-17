"""Inventory actual frame changes and source transparency after all refits."""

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
from original_world_assets import OriginalWorldAssets

a = OriginalWorldAssets()
m = json.loads((HERE / "repainted/manifest.json").read_text())
up = np.asarray(Image.open(HERE / "upscaled/sprites.png"))
paint = np.asarray(Image.open(HERE / "repainted/sprites.png"))
refit = json.loads((HERE / "family-refit.json").read_text())
treatment = {(r["selector"], r["frame"]): r for r in refit["records"]}
unchanged = []
transparent = []
single_color = []
counts = {}
selectors = []
for row in a.manifest["tmaps"]:
    frames = []
    for i, (rec, span) in enumerate(
        zip(m["sprites"]["selectors"][str(row["selector"])], row["frames"])
    ):
        x, y, w, h = (rec[k] for k in ("x", "y", "width", "height"))
        raw = a.blob[span["offset"] : span["offset"] + span["length"]]
        idx = np.frombuffer(raw, np.uint8)
        colors = set(idx.tolist()) - {0}
        nearest = idx.reshape(row["height"], row["width"]).repeat(4, 0).repeat(4, 1)
        changed = int(
            ((nearest != paint[y : y + h, x : x + w, 0]) & (nearest != 0)).sum()
        )
        key = (row["selector"], i)
        if not colors:
            transparent.append(key)
        elif len(colors) == 1:
            single_color.append(key)
        if changed == 0:
            label = "unchanged faithful fallback"
            unchanged.append(key)
        elif key in treatment:
            label = treatment[key]["treatment"]
        else:
            label = "generated-reference high-frequency detail transfer"
        counts[label] = counts.get(label, 0) + 1
        frame = {
            "frame": i,
            "source_indices_sha256": hashlib.sha256(raw).hexdigest(),
            "atlas_rect": rec,
            "treatment": label,
            "changed_opaque_pixels": changed,
        }
        if key in treatment:
            frame["family_reference_selector"] = treatment[key]["reference_selector"]
        frames.append(frame)
    selectors.append(
        {
            "selector": row["selector"],
            "source_width": row["width"],
            "source_height": row["height"],
            "animated": row["animated"],
            "frames": frames,
        }
    )
inv = {
    "schema": "nightspire-sprite-inventory/v1",
    "description": "All decoded scene-reachable source TMAP selectors in source animation order.",
    "unavailable_source_placeholders": a.manifest["unavailable_selectors"],
    "terrain_tile_count": 152,
    "selectors": selectors,
}
coverage = {
    "frames_by_treatment": counts,
    "unchanged_frames": unchanged,
    "fully_transparent_frames": transparent,
    "single_opaque_color_frames": single_color,
    "nontransparent_multicolor_frames": sum(
        len(r["frames"]) for r in a.manifest["tmaps"]
    )
    - len(transparent)
    - len(single_color),
    "notes": "Source masks and palette preserved. Generated refits blend generated cells with source colors; no frame is a verbatim generated image.",
}
(HERE / "inventory.json").write_text(json.dumps(inv, indent=2))
(HERE / "coverage.json").write_text(json.dumps(coverage, indent=2))
provenance_path = HERE / "repainted/provenance.json"
if provenance_path.exists():
    provenance = json.loads(provenance_path.read_text())
    provenance["sprite_treatment"] = (
        "Generated source-conditioned reference cells refit and blended to source masks/palette, related frame transfers, and high-frequency reference transfers; see coverage.json for exact per-frame treatment."
    )
    provenance["frames_by_treatment"] = counts
    provenance["reference_files"] = sorted(
        p.name for p in (HERE / "references").glob("generated-*.png")
    )
    provenance_path.write_text(json.dumps(provenance, indent=2))
print(json.dumps(coverage, indent=2))
