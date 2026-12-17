"""Capture campaign and network-map entry from the owner's DOS edition in an offline x86 guest.

Only the pinned retail executable is accepted. Its original level constructors
read the selected archive record and resource banks. The importer supplies DOS
file services and the local inputs for the negotiated network slots.
"""
from __future__ import annotations

from functools import lru_cache
import hashlib
import struct
from io import BytesIO
from pathlib import Path

from clean_level_exporter import child, decompress_rnc
from retail_guest import Guest

RETAIL_EXE_SHA256 = "bd4bc0dbcb98d5bfa0dd749f6b6b21b84045b8e1991ecda7a2b0424c9176add8"
WORLD = 0x400000
SETTINGS = 0x440000
ENTITIES = WORLD + 0x6e8e
PLAYERS = WORLD + 0x2bde
LEVEL = WORLD + 0x2fece
STACK = 0x4ff000
RETURN = 0x4fff00


def retail_image(executable):
    if hashlib.sha256(executable).hexdigest() != RETAIL_EXE_SHA256:
        raise ValueError("unsupported NETHERW.EXE revision")
    header, = struct.unpack_from("<I", executable, 60)

    def field(offset):
        return struct.unpack_from("<I", executable, header + offset)[0]

    objects = list(struct.iter_unpack("<6I", executable[header + field(0x40):
                        header + field(0x40) + 24 * field(0x44)]))
    image = bytearray(0x1c0000)
    for size, base, _, first, count, _ in objects:
        data = field(0x80) + (first - 1) * 4096
        content = executable[data:data + min(count * 4096, size)]
        image[base:base + len(content)] = content
    for _, base, _, first, count, _ in objects:
        for index in range(count):
            page = first - 1 + index
            start, end = struct.unpack_from("<II", executable, header + field(0x68) + page * 4)
            records = header + field(0x6c)
            while start < end:
                kind, flags, offset, target = struct.unpack_from("<BBhB", executable, records + start)
                width = 4 if flags == 16 else 2
                value = int.from_bytes(executable[records + start + 5:records + start + 5 + width], "little")
                relocated = objects[target - 1][1] + value
                at = base + index * 4096 + offset
                if kind == 7:
                    struct.pack_into("<I", image, at, relocated)
                elif kind == 6:
                    struct.pack_into("<IH", image, at, relocated, 0)
                elif kind == 5:
                    struct.pack_into("<H", image, at, relocated & 0xffff)
                else:
                    raise ValueError("unknown retail relocation")
                start += 5 + width
    return image


# Every level reads the same 504 texture records during graphics setup.
# Cache only immutable RNC payloads, never a guest address or map state.
_decode_texture = lru_cache(maxsize=504)(decompress_rnc)


class RetailReset:
    def __init__(self, image, retail, mission, participants):
        self.vm = Guest(image)
        try:
            self.setup(retail, mission, participants)
        except BaseException:
            self.vm.close()
            raise

    def setup(self, retail, mission, participants):
        self.retail = retail
        self.participants = participants
        self.mode = mission.map_type
        self.heap = 0x900000
        self.streams = {}
        for mode in range(3):
            self.streams[3 + mode] = BytesIO(self.asset(f"TMAPS{mode}-0.DAT", decode=False))
            self.word(0xdb740 + 4 * mode, 3 + mode)

        # DOS conventional-memory allocator, file services, mouse and host clock.
        self.service(0x83cd0, self.allocate, 1)
        self.service(0x70a60, lambda: 0, 0)  # the three texture streams are already open
        self.service(0x8e3d5, self.format_archive_path, 5)
        self.service(0x98817, self.open_archive, 2)
        self.service(0x98882, self.close_archive, 1)
        self.service(0x70910, lambda message: 0, 1)  # DOS loading progress
        self.service(0x9891e, self.seek_texture, 3)
        self.service(0x988a7, self.read_texture, 3)
        self.service(0x9894c, self.unpack_texture, 2)
        self.service(0x53e60, self.load_asset, 2)
        self.service(0x98786, lambda: 0, 0)
        self.service(0x8cd27, lambda cursor: 0, 1)
        self.service(0x5bdc0, lambda x, y: 0, 2)
        # All negotiated slots and entry inputs are already in this one guest.
        self.service(0x74374, lambda: 0, 0)
        self.service(0x7438a, lambda buffer, size: 0, 2)
        self.word(0xd41a0, WORLD)
        self.word(0xe9c2c, 0x610000)  # environment block atlas
        self.word(0xd41a8, 0x630000)  # sky
        self.word(0xd41a4, SETTINGS)
        self.word(0x180628, 0x450000)  # terrain lookup scratch
        self.word(0xe9c38, 0x680000)  # indexed framebuffer
        self.word(0xe9c30, 0x690000)  # SEARCH.DAT traversal groups
        self.word(SETTINGS + 0xe2, 0x700000)
        self.word(SETTINGS + 0xe6, 0x100000)
        self.word(0x180660, 1, 2)
        self.word(0xd41b5, 32, 1)
        self.word(0xe3798, 0, 1)  # host audio disabled
        for slot in range(1001):
            self.word(0xea3e4 + slot * 4, ENTITIES + slot * 168)
        self.load_bitmap_bank("BUILD0-0", 0x500000, 0x520000, 0xea3a8, 0xea3bc)
        code = "DNC"[self.mode]
        self.load_bitmap_bank(f"MSPR{code}0-0", 0x540000, 0x560000, 0xeb38c, 0xea3dc,
                              relative=True)
        self.write(0xd93c0, retail.buildings)
        self.write(0xda818, retail.spells)
        self.word(0xf6ed0, 0x600000)
        # The graphics boot pass reads the shared sprite dimensions and
        # render modes before either a campaign or a network map is selected.
        self.service(0x70bf0, lambda: 0, 0)  # keep the texture streams open
        self.write(0x600000, self.asset("TMAPS0-0.TAB"))
        self.word(0xdb73c, 3)
        self.call(0x71410)
        self.word(SETTINGS + 0x22, 1, 1)  # high-detail VGA display defaults
        self.run_block(0x5c22e, 0x5c2a3)
        self.call(0x5c0a0)  # normalize the installed SPELLS.DAT for the game
        self.word(SETTINGS + 0xb6, ord("D"), 1)
        self.word(SETTINGS + 0x2b, mission.internal, 2)
        self.word(SETTINGS + 0x16, 16 if participants > 1 else 0, 1)
        self.word(WORLD + 14, participants, 2)
        self.write(0xe131c, bytes(range(8)))

    def asset(self, name, decode=True):
        data = child(self.retail.data, name).read_bytes()
        return decompress_rnc(data) if decode and data.startswith(b"RNC") else data

    def read(self, addr, size):
        return self.vm.read(addr, size)

    def write(self, addr, data):
        self.vm.write(addr, data)

    def word(self, addr, value, size=4):
        self.write(addr, value.to_bytes(size, "little"))

    def integer(self, addr, size=4, signed=False):
        return int.from_bytes(self.read(addr, size), "little", signed=signed)

    def load_bitmap_bank(self, name, data, table, data_ref, table_ref, relative=False):
        bank, rows = self.retail.sprite_bank(name)
        self.write(data, bank)
        self.word(data_ref, data)
        self.word(table_ref, table)
        # BUILD uses half-size dimensions on disk. The constructor consumes
        # the expanded footprint, as does the campaign construction bank.
        scale = 2 if name == "BUILD0-0" and self.participants == 1 else 1
        self.write(table, b"".join(struct.pack("<IBB", offset if relative else data + offset, w * scale, h * scale)
                                   for offset, w, h in rows))

    def service(self, address, function, count):
        self.vm.service(address, function, count)

    def allocate(self, size):
        addr = self.heap
        self.heap += (size + 15) & ~15
        if self.heap >= 0x1000000:
            raise ValueError("retail map exhausted guest memory")
        return addr

    def load_asset(self, path, dest):
        logical = self.read(path, 64).split(b"\0")[0].decode("ascii").upper()
        if not logical.startswith("DATA/") or not logical[5:].replace("-", "").replace(".", "").isalnum():
            raise ValueError(f"unexpected retail resource request: {logical}")
        data = self.asset(logical[5:])
        self.write(dest, data)
        return len(data)

    def format_archive_path(self, dest, template, drive, base, levels):
        def string(addr):
            return self.read(addr, 64).split(b"\0")[0]
        fmt = string(template)
        if fmt not in (b"%c:%s/%s/levels.dat", b"%c:%s/%s/levels.tab"):
            raise ValueError("unexpected DOS archive path format")
        path = fmt % (drive, string(base), string(levels))
        self.write(dest, path + b"\0")
        return len(path)

    def open_archive(self, path, flags):
        logical = self.read(path, 128).split(b"\0")[0].decode("ascii").lower()
        if logical == "levels/levels.dat":
            self.streams[6] = BytesIO(self.retail.archive.container)
            return 6
        if logical == "levels/levels.tab":
            offsets = self.retail.archive.offsets
            self.streams[7] = BytesIO(struct.pack(f"<{len(offsets)}I", *offsets))
            return 7
        return -1  # the retail loader retries the CD-relative path

    def close_archive(self, fd):
        self.streams.pop(fd).close()
        return 0

    def seek_texture(self, fd, offset, whence):
        return self.streams[fd].seek(offset if offset < 2**31 else offset - 2**32, whence)

    def read_texture(self, fd, dest, size):
        data = self.streams[fd].read(size)
        self.write(dest, data)
        return len(data)

    def unpack_texture(self, source, dest):
        header = self.read(source, 18)
        if not header.startswith(b"RNC"):
            return 0
        data = _decode_texture(self.read(source, 18 + int.from_bytes(header[8:12], "big")))
        self.write(dest, data)
        return len(data)

    def call(self, routine, *args):
        self.write(STACK, struct.pack("<" + "I" * (len(args) + 1), RETURN, *args))
        self.vm.stack(STACK)
        self.run_block(routine, RETURN)

    def run_block(self, start, end):
        self.vm.run(start, end)

    def terrain(self):
        floor = self.read(0x10b4e0, 4 * 65536)
        roof = self.read(0x14b4e0, 65536) if self.mode == 2 else bytes(65536)
        return floor + roof + self.read(0x15b4e0, 2 * 65536)

    def boundary(self, magic):
        return struct.pack("<4sHHHHI", magic, 1, 16, self.integer(0x17b4e0, 2), 0, self.integer(WORLD + 8))

    def capture(self):
        try:
            return self._capture()
        finally:
            self.vm.close()

    def _capture(self):
        self.call(0x101c0)  # radial search tables
        out = {}

        def before_features(*_):
            out["terrain-pre-features.bin"] = self.terrain()
            out["feature-start.bin"] = self.boundary(b"MFS3")

        def after_features(*_):
            out.update({"terrain-post-features.bin": self.terrain(), "feature-end.bin": self.boundary(b"MFE3"),
                        "entities-post-features.bin": self.entities(feature=True),
                        "feature-allocator.bin": self.allocator()})

        self.vm.hook(0x56afd, before_features)
        self.vm.hook(0x56b2f, after_features)
        self.call(0x56a30)  # DOS reads the selected LEVELS.TAB span and constructs its world
        self.vm.result(WORLD)
        self.run_block(0x46904, 0x4693e)  # enabled music bank selection before gameplay
        self.call(0x51bb0)  # apply each negotiated participant's entry action
        out.update({"terrain.bin": self.terrain(), "entities.bin": self.entities(),
                    "players.bin": self.players(), "runtime.bin": self.runtime(),
                    "presentation.bin": self.presentation()})
        return out

    @staticmethod
    def relation(pointer, base, width, count):
        if pointer == 0:
            return 0
        index, remainder = divmod(pointer - base, width)
        if remainder or not 0 <= index < count:
            raise ValueError(f"unrecognized retail relation in {width}-byte arena")
        return index + 1

    def entities(self, feature=False):
        records = bytearray(struct.pack("<4sHHI", b"MCE3" if feature else b"MCE1", 1, 176, 1000))
        for slot in range(1000):
            row = self.read(ENTITIES + 168 * slot, 168)
            active = bool(row[63])
            records += struct.pack("<HBB", slot, active, 0)
            if feature and not active:
                records += bytes(172)
                continue
            next_actor, = struct.unpack_from("<I", row)
            parameters, special = struct.unpack_from("<II", row, 160)
            domain = 2 if special == 0xf42b0 else int(bool(special))
            state = 1 if domain == 2 else self.relation(special, PLAYERS + 0x3e6, 2124, 8)
            records += struct.pack("<I", self.relation(next_actor, ENTITIES, 168, 1000))
            records += row[4:160]
            records += struct.pack("<IB3xI", self.relation(parameters, 0xd7bd6, 34, 157), domain, state)
        return bytes(records)

    def allocator(self):
        top = self.integer(WORLD + 0x35, signed=True)
        spare = self.integer(WORLD + 0x11e6, signed=True)
        if not -1 <= top < 1000 or spare != -1:
            raise ValueError("unexpected retail feature allocation state")
        header = struct.pack("<4sHHiiIIIHH", b"MCA3", 1, 32, top, spare, top + 1, 0, 0, 2, 8)
        slots = [self.relation(self.integer(WORLD + 0x246 + i * 4), ENTITIES, 168, 1000) - 1
                 for i in range(top + 1)]
        return header + struct.pack("<1000H", *slots, *([0] * (1000 - len(slots)))) + bytes(2000)

    def players(self):
        out = bytearray(struct.pack("<4sHHI", b"MCP1", 5, 669, 8))
        for slot in range(8):
            row = self.read(PLAYERS + 2124 * slot, 2124)
            state = row[0x3e6:]
            out += struct.pack("<HBB", slot, row[9], 0) + row[10:12] + row[14:16] + row[18:22]
            for a, b in [(0, 8), (12, 14), (16, 18), (20, 28), (30, 38), (56, 60),
                         (332, 334), (341, 345)]:
                out += state[a:b]
            out += bytes(4) + state[422:428] + state[611:1116] + state[410:418]
            out += state[38:54] + state[340:341] + state[365:369] + state[418:420]
            out += state[508:572] + state[578:580] + row[6:7] + state[572:578]
        if len(out) != 5364:
            raise ValueError("invalid retail player projection extent")
        return bytes(out)

    def runtime(self):
        state = self.read(WORLD, 0x36e10)
        result = bytearray(struct.pack("<4sHH", b"MCR1", 2, 0))
        result += state[4:16] + state[0x2d:0x39] + state[0x235:0x246]
        result += state[0x218a:0x219a]
        result += state[0x36e01:0x36e02] + state[0x36e00:0x36e01] + state[0x36e02:0x36e05]
        result += state[0x364d2:0x3654c]
        for i in range(8):
            row = state[0x3654c + 10*i:0x36556 + 10*i]
            kind, flags = row[:2]
            domain = 0
            value = int.from_bytes(row[6:], "little")
            if kind in (1, 2, 4):
                domain = 2 if flags & 1 else 1
            elif kind == 3 and flags & 1:
                domain = 2
            elif kind == 6:
                domain = 3 if flags & 1 else 1
            if domain == 1:
                value = self.relation(value, LEVEL + 1091, 20, 1200)
            elif domain == 2:
                value = self.relation(value, ENTITIES, 168, 1000)
            result += row[:6] + struct.pack("<B3xI", domain, value)
        result += state[0x3659c:0x365f4]
        for i in range(11):
            row = state[0x365f4 + 8*i:0x365fc + 8*i]
            pointer = row[0] in (3, 4, 5, 8, 9) and not row[1] & 2
            value = int.from_bytes(row[4:], "little")
            result += row[:4] + struct.pack("<B3xI", pointer, self.relation(value, ENTITIES, 168, 1000) if pointer else value)
        for i in range(50):
            row = state[0x3664c + 39*i:0x36673 + 39*i]
            relation = self.relation(int.from_bytes(row[10:14], "little"), ENTITIES, 168, 1000) if row[0] else 0
            result += row[:10] + struct.pack("<B3xI", bool(row[0]), relation) + row[14:]
        result += state[0x6e3e:0x6e8e] + state[0x10:0x2d]
        if len(result) != 2783:
            raise ValueError("invalid retail runtime projection extent")
        return bytes(result)

    def presentation(self):
        return (struct.pack("<4sHHI", b"MCV1", 1, 0, 347) + self.read(0xd951c, 347*14)
                + struct.pack("<I", 504) + self.read(0xf5340, 504)
                + struct.pack("<I", 157) + self.read(0xd7bd6, 157*34))


def runtime_package(retail, mission, members, image, participants):
    """Bind the original entry state, its decoded record and the environment recipe."""
    import json
    from clean_level_exporter import json_bytes, receipt, seal_source_bundle

    if participants not in (1, 2, 3, 4):
        raise ValueError("a retail session requires one to four wizards")
    network = participants > 1
    version = 4 if network else 7
    definition = "network-definition.json" if network else "campaign-definition.json"
    source = json.loads(members[definition])
    info = json.loads(members["manifest.json"])["level"]
    out = {k: v for k, v in members.items() if k not in (definition, "manifest.json", "spell-table.bin")}
    guest = RetailReset(image, retail, mission, participants)
    out.update(guest.capture())
    record = members["authored-level.bin"]
    if (int.from_bytes(out["runtime.bin"][8:12], "little") != int.from_bytes(record[2:4], "little")
            or int.from_bytes(out["runtime.bin"][32:36], "little") != (2, 1, 3)[mission.map_type]):
        raise ValueError(f"{mission.semantic_id}: retail archive or music selection differs")

    def ref(name, schema, **extra):
        return dict(member=name, schema=schema, sha256=receipt(out[name])["sha256"], **extra)

    spec = source["network_spec" if network else "campaign_spec"]
    if network:
        spec["objectives"] = spec.pop("authored_objectives")
    rows = spec["authored_behavior_rows"]
    entities = out["entities.bin"]
    for slot in range(1000):
        row = entities[12 + 176*slot:12 + 176*(slot+1)]
        if row[2]:
            rows.append({"authored_record": int.from_bytes(row[30:32], "little"), "initial_source_slot": slot,
                         "class": row[67], "model": row[68], "subtype": row[70], "action": row[73],
                         "initial_dispatch_sites": [1, 2, 3]})
    rows.sort(key=lambda row: (row["authored_record"], -1 if row["initial_source_slot"] is None else row["initial_source_slot"]))
    behaviors = {}
    for row in rows:
        if row["initial_source_slot"] is None:
            continue
        key = row["class"], row["action"]
        behaviors.setdefault(key, dict(dispatch_site=2, provenance=[{k: row[k] for k in ("authored_record", "initial_source_slot")}],
                                       selector={"kind": "ClassAction", "class": key[0], "action": key[1]}))

    construction_version = int.from_bytes(out["feature-construction-inputs.bin"][4:6], "little")
    feature_members = [
        ("feature-start.bin", "feature-boundary/v1"), ("terrain-pre-features.bin", "feature-terrain/v1"),
        ("feature-allocator.bin", "feature-allocator/v1"), ("feature-construction-inputs.bin", f"feature-construction-inputs/v{construction_version}"),
        ("entities-post-features.bin", "feature-entity-arena/v1"),
        ("terrain-post-features.bin", "feature-terrain/v1"), ("feature-end.bin", "feature-boundary/v1"),
    ]
    spec["reset_sources"] = {
        "entities": ref("entities.bin", "mc2-entity-arena/v1", count=1000, record_bytes=176),
        "players": ref("players.bin", "mc2-player-arena/v5", count=8, record_bytes=669),
        "runtime": ref("runtime.bin", "mc2-runtime-state/v2"), "terrain": ref("terrain.bin", "mc2-terrain/v1"),
        "feature_boundary": [ref(name, "mc2-" + schema) for name, schema in feature_members],
    }
    spec["initial_rng"] = {key: dict(member="feature-end.bin", sha256=receipt(out["feature-end.bin"])["sha256"],
                                     offset=offset, encoding=encoding)
                           for key, offset, encoding in (("terrain", 8, "u16_le"), ("global", 12, "u32_le"))}
    spec["presentation_recipe"]["member"] = ref("presentation.bin", "mc2-presentation-snapshot/v1")
    for slot in range(participants if network else 0):
        player = 12 + slot * 669
        body = 12 + 176 * struct.unpack_from("<H", out["players.bin"], player + 4)[0]
        start = info["player_starts"][slot]
        xy = struct.unpack_from("<HH", entities, body + 80)
        if entities[body+67:body+69] != bytes((3, 0)) or xy != (start["tile_x"]*256+128, start["tile_y"]*256+128):
            raise ValueError(f"{mission.semantic_id}: retail wizard {slot} differs from the authored start")
        holders = struct.unpack_from("<26H", out["players.bin"], player + 268)
        if [i for i, holder in enumerate(holders) if holder] != info["starting_spell_families"]:
            raise ValueError(f"{mission.semantic_id}: retail wizard {slot} starting spells differ")
    out["campaign-definition.json"] = json_bytes({
        "schema": f"mc2-campaign-definition/v{version}", "identity": source["identity"], "campaign_spec": spec,
        "source": {"retail_executable_sha256": RETAIL_EXE_SHA256},
        "source_facts": source["source_facts"], "required_behaviors": [behaviors[k] for k in sorted(behaviors)],
    })
    return seal_source_bundle(out, {k: info[k] for k in ("external", "internal", "map_type")},
                              f"mc2-owner-campaign-package/v{version}")

def install_rosters(retail, mission, members, image, catalog, destination):
    """Publish complete, verified roster/cache pairs with one directory rename."""
    import fcntl
    import json
    import os
    import subprocess
    import sys
    import tempfile
    from clean_level_exporter import HERE, write_bundle

    builder = HERE / "asset-cache/build_cache.py"
    rosters = destination / "rosters"
    directory_fd = os.open(destination, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(directory_fd, fcntl.LOCK_EX)
        with tempfile.TemporaryDirectory(prefix=".capture-", dir=destination.parent) as stage:
            for count in (2, 3, 4):
                target = (rosters if rosters.exists() else Path(stage)) / str(count)
                package, environment = target / "package", target / "environment"
                capture = runtime_package(retail, mission, members, image, count)
                if rosters.exists():
                    if not package.is_dir() or not environment.is_dir():
                        raise ValueError(f"incomplete installed roster: {target}")
                    write_bundle(package, capture)
                    profile = json.loads((environment / "materials/descriptor.json").read_bytes())["profile"]
                    if profile["campaign_package_sha256"] != json.loads(capture["manifest.json"])["package_sha256"]:
                        raise ValueError(f"environment belongs to a different package: {target}")
                    command = ["validate-environment", "--cache", environment]
                else:
                    target.mkdir()
                    write_bundle(package, capture)
                    command = ["build-environment", "--owner-root", retail.cd, "--catalog", catalog,
                               "--campaign-package", package, "--output", environment]
                subprocess.run([sys.executable, builder, *command], check=True, stdout=subprocess.DEVNULL,
                               env={**os.environ, "TMPDIR": stage})
                print(f"{mission.semantic_id}: verified {count}-wizard reset and environment", flush=True)
            if not rosters.exists():
                Path(stage).rename(rosters)
    finally:
        os.close(directory_fd)
