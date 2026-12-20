"""Receive receipt-bound art for the browser's Original campaign screens."""
from __future__ import annotations

from dataclasses import dataclass
from functools import cache
from pathlib import Path
import re
import struct
import zlib

from original_assets import _VerifiedCache


@dataclass(frozen=True)
class FrontendArt:
    manifest: dict
    images: dict[str, bytes]


def _chunk(kind: bytes, data: bytes) -> bytes:
    body = kind + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))


def _png(width: int, height: int, pixels: bytes, palette: bytes | None = None) -> bytes:
    # Cache images are already top-down. PNG filter 0 preserves each row exactly.
    stride = width if palette is not None else width * 4
    if len(pixels) != stride * height:
        raise ValueError("invalid frontend image extent")
    header = struct.pack(">IIBBBBB", width, height, 8, 3 if palette is not None else 6, 0, 0, 0)
    scanlines = b"".join(b"\0" + pixels[offset:offset + stride]
                         for offset in range(0, len(pixels), stride))
    result = b"\x89PNG\r\n\x1a\n" + _chunk(b"IHDR", header)
    if palette is not None:
        if len(palette) != 768 or any(channel > 63 for channel in palette):
            raise ValueError("invalid frontend RGB6 palette")
        result += _chunk(b"PLTE", bytes(channel * 4 for channel in palette))
    return result + _chunk(b"IDAT", zlib.compress(scanlines)) + _chunk(b"IEND", b"")


def _missions(owner: _VerifiedCache) -> list[dict]:
    source = owner.manifest
    if (source.get("schema") != "mc2-owner-campaign-menu-cache/v3"
            or source.get("source_commit") != "6806c7204d17220ecc0430759f784aea8ee2ddb2"
            or (source.get("width"), source.get("height")) != (1280, 960)):
        raise ValueError("unexpected frontend owner cache identity")

    rows = source["missions"]
    if len(rows) != 30:
        raise ValueError("invalid frontend campaign catalog extent")
    missions, seen = [], set()
    for row in rows:
        level_id, name, briefing = row["level_id"], row["name"], row["briefing"]
        x, y, width, height = (row["portal_x"], row["portal_y"], row["portal_width"], row["portal_height"])
        if (not isinstance(level_id, str) or not re.fullmatch(r"level\.magic_carpet_2\.[a-z0-9_]+", level_id)
                or level_id in seen or not isinstance(name, str) or not name.strip()
                or not isinstance(briefing, str) or not briefing.strip()
                or any(type(value) is not int for value in (x, y, width, height))
                or x < 0 or y < 0 or width <= 0 or height <= 0 or x + width > 1280 or y + height > 960):
            raise ValueError("invalid frontend mission binding")
        seen.add(level_id)
        missions.append(dict(level_id=level_id, name=name, briefing=briefing,
                             portal_x=x, portal_y=y, portal_width=width, portal_height=height))

    return missions


def campaign_missions(root: Path) -> list[dict]:
    """Resolve a numbered launch without encoding the menu and map images."""
    return _missions(_VerifiedCache(root))


@cache
def frontend_art(root: Path) -> FrontendArt:
    owner = _VerifiedCache(root)
    source = owner.manifest
    missions = _missions(owner)
    startup, settings = source["startup"], source["settings"]
    portals = {row["kind"]: row for row in source["portals"]}
    if ((startup["width"], startup["height"]) != (640, 480)
            or (settings["width"], settings["height"]) != (640, 480)
            or len(source["portals"]) != 2 or portals.keys() != {"available", "completed"}):
        raise ValueError("incomplete frontend art binding")

    images = {
        "map": _png(1280, 960, owner.read("world-map.indices.u8"), owner.read("palette.rgb6")),
        "title": _png(640, 480, owner.read(startup["background_path"]), owner.read(startup["palette_path"])),
        "settings": _png(640, 480, owner.read(settings["background_path"])),
    }
    for kind, row in portals.items():
        if (row["width"], row["height"]) != (54, 48):
            raise ValueError("invalid frontend portal extent")
        images[kind] = _png(54, 48, owner.read(row["path"]))
    return FrontendArt({"missions": missions}, images)
