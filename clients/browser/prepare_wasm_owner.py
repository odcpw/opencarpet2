"""Build the browser installation adapter from a private 30-mission WASI build.

The full campaign needs the actual packed level records from the selected disc.
Keep the derived installation products scoped to the matching edition. No CD
image, executable, LEVELS.DAT, packed level, or key goes into the adapter.
"""

import argparse
import gzip
import json
import os
import struct
from hashlib import sha256
from io import BytesIO
from pathlib import Path

from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from prepare_wasm_campaign import encode, record


def unpack(path):
    with gzip.open(path) as stream:
        previous = []
        while header := stream.read(6):
            length, size = struct.unpack("<HI", header)
            name = stream.read(length).decode()
            if size == 0xFFFFFFFF:
                data = previous[struct.unpack("<I", stream.read(4))[0]]
            else:
                data = stream.read(size)
                if len(data) != size:
                    raise ValueError("truncated input")
                previous.append(data)
            yield name, data


def prepare(source, levels, output):
    disc = levels.read_bytes()
    key = AESGCM(sha256(disc).digest())
    output.mkdir(parents=True, exist_ok=True)

    def write(name, content):
        nonce = os.urandom(12)
        (output / name).write_bytes(nonce + key.encrypt(nonce, content, name.encode()))

    inputs = json.loads((source / "mission.json").read_bytes())
    if len(inputs["packages"]) != 30:
        raise ValueError("prepare a 30-mission private build first")
    records = {}
    core = BytesIO()
    for name, body in unpack(source / "mission-files.gz"):
        if name.endswith("/source-record.packed"):
            offset = disc.find(body)
            if offset < 0:
                raise ValueError("incompatible disc")
            records[name] = [offset, len(body)]
        else:
            record(core, name, body)
    if len(records) != 30:
        raise ValueError("incomplete original level references")
    write("bootstrap", gzip.compress(core.getvalue(), compresslevel=6, mtime=0))
    bindings = []
    for number in range(1, 31):
        folder = source / str(number)
        atlas = folder / "world-assets/manifest"
        kind = json.loads(atlas.read_bytes())["map_type"]
        shared = {0: 2, 1: 1, 2: 4}[kind]
        bindings.append(shared)
        if number <= 5:
            continue
        # Reuse the three demo environments. Only install the differing
        # receipts, HUD bindings and any level-specific texture overrides.
        base = source / str(shared)
        files = BytesIO()
        template = {name.split("/", 1)[1]: data for name, data in unpack(base / "environment.gz")}
        for name, data in unpack(folder / "environment.gz"):
            if data != template.pop(name.split("/", 1)[1], None):
                record(files, name, data)
        if template:
            raise ValueError("incompatible environment template")
        for path in (
            "assets/manifest",
            "assets/blob",
            "world-assets/manifest",
            "world-assets/blob",
            "base/world-assets/manifest",
            "base/world-assets/blob",
        ):
            data = (folder / path).read_bytes()
            if path.startswith("assets/") or data != (base / path).read_bytes():
                record(files, "render/" + path, data)
        write(str(number), gzip.compress(files.getvalue(), compresslevel=6, mtime=0))
    write(
        "catalog",
        encode(
            {
                "inputs": inputs,
                "records": records,
                "bindings": bindings,
                "art": json.loads((source / "missions.json").read_bytes()),
            }
        ),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("levels", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not args.output.resolve().is_relative_to(Path(__file__).resolve().parents[2] / "private"):
        parser.error("output must stay under private/")
    prepare(args.source, args.levels, args.output)
