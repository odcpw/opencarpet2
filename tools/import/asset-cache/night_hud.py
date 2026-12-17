"""Source-mapped Night HUD bitmap and spell-tier assets used by Unity and SDL."""

import argparse
import json
from pathlib import Path

import build_cache as cache


def build_desktop_cache(owner_root, catalog_path, output):
    return build_staged_cache(owner_root, catalog_path, cache.validate_output_path(output))


def build_staged_cache(owner_root, catalog_path, output):
    """Build into a fresh directory inside the installer's private transaction."""
    owner_root = owner_root.resolve(strict=True)
    catalog = cache.load_json(catalog_path)
    expected = catalog.pop("catalog_sha256")
    payload = json.dumps(catalog, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    if cache.sha256_bytes(payload.encode()) != expected:
        raise cache.CacheError(f"owner catalog self-hash mismatch: {catalog_path}")
    file_rows = {row["path"]: row for row in catalog["files"]}
    entry_rows = {row["asset_id"]: row for row in catalog["entries"]}
    source_bytes = {}
    source_files = []
    for relative in ("DATA/HSPRN0-0.DAT", "DATA/HSPRN0-0.TAB", "DATA/HFONT3.DAT",
                     "DATA/HFONT3.TAB", "DATA/CLRN-0.DAT", "DATA/PALN-0.DAT"):
        content = cache.confined_source(owner_root, relative).read_bytes()
        row = file_rows[relative]
        if row["size"] != len(content) or row["sha256"] != cache.sha256_bytes(content):
            raise cache.CacheError(f"owner source hash differs from catalog: {relative}")
        source_bytes[relative] = content
        source_files.append(dict(path=relative, bytes=len(content), sha256=row["sha256"]))

    palette_rgb8 = cache.night_palette_rgb8(source_bytes["DATA/PALN-0.DAT"])
    _, background = cache.night_objective_colors(source_bytes["DATA/CLRN-0.DAT"], palette_rgb8)
    proven_decode = cache.load_proven_decoder()
    output.mkdir()
    outputs = []
    sprites, _ = cache.build_night_hud_sprites(output, outputs, source_bytes, entry_rows, proven_decode)
    _, glyphs, font_blob = cache.build_night_hud_font(output, outputs, source_bytes, entry_rows, proven_decode)
    bitmaps, tiers = cache.build_night_hud_descriptor(output, outputs, sprites, glyphs, font_blob,
                                      palette_rgb8, background)
    cache.write_output(
        output, outputs, "hud/level1.json",
        cache.canonical_json({"bitmap_assets": bitmaps, "spells": {"tier_rows": tiers}}),
        kind="canonical_json_MC2_desktop_hud", source_asset_ids=[],
    )
    # The browser takes terrain orientation from this shared HUD cache.
    cache.write_output(
        output, outputs, "terrain/materials.json",
        cache.canonical_json({"terrain_uv": {"persistent_unity_groups": cache.UNITY_TERRAIN_UV_GROUPS}}),
        kind="terrain_orientation", source_asset_ids=[],
    )
    (output / "manifest.json").write_bytes(cache.canonical_json({
        "schema": "mc2-desktop-hud-cache/v1", "catalog_sha256": expected,
        "source_files": source_files, "outputs": outputs,
    }))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--owner-root", required=True, type=Path)
    parser.add_argument("--catalog", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    try:
        build_desktop_cache(args.owner_root, args.catalog, args.output)
    except (OSError, ValueError, KeyError, IndexError, cache.CacheError) as error:
        parser.exit(1, f"Cannot build the MC2 HUD from {args.owner_root}: {error}\n")
