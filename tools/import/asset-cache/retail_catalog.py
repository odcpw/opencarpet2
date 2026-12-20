"""Index only banks consumed by the public environment, HUD and castle decoders."""
import json
import struct

import build_cache as cache


def bitmap_entries(bank, data, table):
    decode = cache.load_proven_decoder()
    for index, (offset, width, height) in enumerate(cache.bitmap_records(table)):
        row = decode(data, offset, width, height)
        row["decoder_status"] = row.pop("status")
        encoded = data[offset:offset + row["encoded_length"]]
        yield dict(row, index=index, offset=offset, pack_path=bank,
                   dimensions=dict(width=width, height=height),
                   content_address="sha256:" + cache.sha256_bytes(encoded),
                   asset_id=f"owner_data:{bank}#{index}")


def texture_entries(bank, data, table):
    records = list(struct.iter_unpack("<iiH", table))
    if len(records) != 505:
        raise ValueError(f"{bank} needs 504 textures and an end marker")
    for index, (size, start, group) in enumerate(records[:-1]):
        end = records[index + 1][1]
        if not 0 <= start < end <= len(data):
            raise ValueError(f"Invalid texture span in {bank} at {index}")
        digest = cache.sha256_bytes(data[start:end])
        yield dict(index=index, offset=start, end_offset=end, pack_path=bank,
                   animation_or_allocation_group=group, metadata_dword_0=size,
                   asset_id=f"owner_data:{bank}#{index}", packed_span_sha256=digest,
                   content_address="sha256:" + digest)


def build(owner, output):
    files, entries = [], []
    bitmaps = {"HSPRN0-0", "HFONT3", "POINTERS", "FONT1"}
    bitmaps.update(f"{kind}{letter}0-0" for kind in ("MSPR", "MWEB") for letter in "DNC")
    for folder in ("DATA", "SOUND"):
        for path in sorted((owner / folder).iterdir()):
            if path.suffix not in (".DAT", ".TAB"):
                continue
            relative = path.relative_to(owner).as_posix()
            data = cache.confined_source(owner, relative).read_bytes()
            digest = cache.sha256_bytes(data)
            files.append(dict(path=relative, size=len(data), sha256=digest,
                              category=folder.lower(), asset_id="owner_data:" + relative,
                              content_address="sha256:" + digest))
            if path.suffix == ".DAT" and (path.stem in bitmaps or path.stem.startswith("TMAPS")):
                decode = bitmap_entries if path.stem in bitmaps else texture_entries
                entries.extend(decode(relative, data, path.with_suffix(".TAB").read_bytes()))
    catalog = dict(schema_version=1, files=files, entries=entries)
    raw = json.dumps(catalog, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    catalog["catalog_sha256"] = cache.sha256_bytes(raw.encode())
    output.write_bytes(cache.canonical_json(catalog))
    return catalog
