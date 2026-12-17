#!/usr/bin/env python3
"""Extract MC2 campaign or multiplayer source records from a retail CD or DATA directory.

Use --multiplayer --runtime with an owner catalog to install DOS network resets
and matching environment caches. The default export contains source records.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from runpy import run_path
import struct
import tempfile
from typing import NamedTuple


HERE = Path(__file__).resolve().parent
CATALOG = HERE.parent.parent / "crates/sim-core/src/campaign/backend/runtime_catalog.tsv"
LEVEL_SIZE = 0x6604
PLACEMENT_OFFSET = 1091
PLACEMENT_COUNT = 1200
PLACEMENT_SIZE = 20
OBJECTIVE_OFFSET = PLACEMENT_OFFSET + PLACEMENT_COUNT * PLACEMENT_SIZE + 1 + 8 * 110
MAP_TYPES = ("Day", "Night", "Cave")
LEVEL_PATH = "GAME/NETHERW/CLEVELS/LEVELS"
ASSET_PATH = "CD_Files/DATA/"
SPRITE_ENTRY = struct.Struct("<IBB")
# The installed compatibility profiles retain different generations of source
# facts. These selections describe the output format for each external ID.
AUTHORED_COLLISION_LEVELS = {4, 5, 6, 10, 12, 13, 14, 15, 19, 21, 23, 24, 31, 32, 33, 35}
LEGACY_CONSTRUCTION_LEVELS = {4, 6, 14, 15, 19, 21, 31, 32, 33, 35}
RESET_HOUSE_CONSTRUCTION_LEVELS = {10, 24}
SETTLEMENT_BUILDINGS = {17, 19, 22, 26, 29, 30, 31, 32, 33, 34, 35, 39, 40, 42, 47, 50, 62, 74}

decompress_rnc = run_path(str(HERE / "asset-cache/rnc.py"))["decompress"]


class Mission(NamedTuple):
    internal: int
    semantic_id: str
    map_type: int

    @property
    def external(self):
        return self.internal + 1


def read_catalog(path):
    missions = {}
    for row in path.read_text(encoding="utf-8").splitlines():
        if not row or row.startswith("#"):
            continue
        index, semantic_id, map_type = row.split("\t")
        mission = Mission(int(index), semantic_id, int(map_type))
        missions[mission.internal] = mission
    return missions


def mission_catalog():
    return {mission.external: mission for mission in read_catalog(CATALOG).values()}


def multiplayer_catalog():
    return read_catalog(CATALOG.with_name("multiplayer_catalog.tsv"))


def multiplayer_level_info(mission, level):
    starts = {}
    creatures = {}
    mana = 0
    if not level[4] & 1:
        raise ValueError("selected retail level is missing its network flag")
    placements = level[PLACEMENT_OFFSET:PLACEMENT_OFFSET + PLACEMENT_COUNT * PLACEMENT_SIZE]
    for row in struct.iter_unpack("<HhHHhHhHHH", placements):
        kind, model, x, y, group = row[:5]
        if kind == 3 and group == 0 and 4 <= model <= 11:
            slot = model - 4
            if slot in starts:
                raise ValueError(f"duplicate start for wizard {slot}")
            starts[slot] = {"slot": slot, "tile_x": x, "tile_y": y}
        elif kind == 5:
            creatures[model] = creatures.get(model, 0) + 1
        elif (kind, model) == (10, 39):
            mana += 1
    if len(starts) != 8 or len({(row["tile_x"], row["tile_y"]) for row in starts.values()}) != 8:
        raise ValueError("network map requires eight distinct authored wizard starts")
    profile = OBJECTIVE_OFFSET - 8 * 110
    slug = mission.semantic_id.rsplit(".", 1)[-1]
    return {
        "source_index": mission.internal, "internal": mission.internal, "external": mission.external,
        "level_id": mission.semantic_id, "name": slug.replace("_", " ").title(),
        "map_type": {"id": mission.map_type, "name": MAP_TYPES[mission.map_type]},
        "fire_palette": bool(level[4] & 2),
        "player_starts": [starts[slot] for slot in sorted(starts)],
        "initial_castle_stages": list(level[11:19]),
        "mana_sphere_placements": mana, "creature_placements_by_model": creatures,
        "starting_spell_families": [i for i in range(26) if level[profile + 15 + i]
                                    and not level[profile + 67 + i]],
    }


def build_multiplayer_bundle(retail, mission):
    # A full retail installation supplies the same immutable spell, building,
    # collision and construction inputs used by the campaign reset decoder.
    # Flat archive extracts remain usable for inspecting network placements.
    if child(retail.data, "BUILD0-0.DAT").is_file():
        return build_source_bundle(retail, mission, network=True)
    packed, decoded, record = retail.archive.level(mission)
    members = {"authored-level.bin": decoded, "source-record.bin": decoded,
               "source-record.packed": packed, "source-record.json": json_bytes(record)}
    return seal_source_bundle(members, multiplayer_level_info(mission, decoded),
                              "mc2-owner-multiplayer-source-bundle/v1")


def seal_source_bundle(members, level, schema):
    files = {name: receipt(data) for name, data in sorted(members.items())}
    identity = b"".join(f"{name}\0{row['sha256']}\0{row['bytes']}\n".encode("ascii")
                        for name, row in files.items())
    members["manifest.json"] = json_bytes({
        "schema": schema, "byte_order": "little-endian",
        "level": level, "files": files, "package_sha256": receipt(identity)["sha256"],
    })
    return members


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")


def receipt(payload):
    return {"bytes": len(payload), "sha256": hashlib.sha256(payload).hexdigest()}


def artifact(logical_path, payload):
    return {"logical_path": logical_path, **receipt(payload)}


def child(root, name):
    exact = root / name
    if exact.exists():
        return exact
    matches = [path for path in root.iterdir() if path.name.casefold() == name.casefold()]
    if len(matches) > 1:
        raise ValueError(f"ambiguous retail filename {name} in {root}")
    return matches[0] if matches else exact


class RetailFiles:
    def __init__(self, selected):
        selected = selected.resolve(strict=True)
        if not selected.is_dir():
            raise ValueError(f"{selected} is not a retail directory")
        if selected.name.casefold() == "data":
            self.cd, self.data = selected.parent, selected
        else:
            nested_cd = child(selected, "CD_Files")
            self.cd = nested_cd if nested_cd.is_dir() else selected
            nested_data = child(self.cd, "DATA")
            self.data = nested_data if nested_data.is_dir() else self.cd

        # The CD's DATA/LEVELS.DAT is a bootstrap resource with no offset table.
        # Prefer LEVELS/ and accept a flat directory with the complete pair.
        installed_levels = selected / "GAME/NETHERW/CLEVELS"
        for directory in (installed_levels, child(self.cd, "LEVELS"), self.data):
            if not directory.is_dir():
                continue
            table = child(directory, "LEVELS.TAB")
            container = child(directory, "LEVELS.DAT")
            if table.is_file() and container.is_file():
                self.archive = LevelArchive(container.read_bytes(), table.read_bytes())
                break
        else:
            raise ValueError(f"no LEVELS.DAT and LEVELS.TAB archive pair under {self.cd}")

        self.buildings = self.fixed_table("BLDGPRM.DAT", 304)
        self.spells = self.fixed_table("SPELLS.DAT", 2080)
        self._asset_receipts = {}
        self._sprite_banks = {}

    def fixed_table(self, name, size):
        payload = child(self.data, name).read_bytes()
        if len(payload) != size:
            raise ValueError(f"{name} has {len(payload)} bytes, expected {size}")
        return payload

    def asset_receipt(self, logical_path):
        if logical_path not in self._asset_receipts:
            name = logical_path.rsplit("/", 1)[-1]
            if logical_path.startswith("CD_Files/LANGUAGE/"):
                directory = child(self.cd, "LANGUAGE")
            else:
                directory = self.data
            path = child(directory, name) if directory.is_dir() else None
            self._asset_receipts[logical_path] = (
                artifact(logical_path, path.read_bytes()) if path and path.is_file() else None
            )
        return self._asset_receipts[logical_path]

    def sprite_bank(self, name):
        if name not in self._sprite_banks:
            paths = [f"{ASSET_PATH}{name}.{ext}" for ext in ("DAT", "TAB")]
            data, table = (child(self.data, path.rsplit("/", 1)[-1]).read_bytes() for path in paths)
            if len(table) % SPRITE_ENTRY.size:
                raise ValueError(f"{name}.TAB contains a truncated entry")
            self._asset_receipts.update({
                paths[0]: artifact(paths[0], data),
                paths[1]: artifact(paths[1], table),
            })
            self._sprite_banks[name] = (data, tuple(SPRITE_ENTRY.iter_unpack(table)))
        return self._sprite_banks[name]


class LevelArchive:
    def __init__(self, container, table):
        if not container.startswith(b"BULLFROG"):
            raise ValueError("LEVELS.DAT is missing its BULLFROG archive header")
        if not table or len(table) % 4:
            raise ValueError("LEVELS.TAB does not contain little-endian 32-bit offsets")
        self.offsets = [offset for (offset,) in struct.iter_unpack("<I", table)]
        if (
            self.offsets[0] != 8
            or self.offsets[-1] > len(container)
            or any(start > end for start, end in zip(self.offsets, self.offsets[1:]))
        ):
            raise ValueError("LEVELS.TAB offsets are out of order or outside LEVELS.DAT")
        self.container = container
        self.container_receipt = artifact(f"{LEVEL_PATH}.DAT", container)
        self.table_receipt = artifact(f"{LEVEL_PATH}.TAB", table)

    def level(self, mission):
        try:
            start, end = self.offsets[mission.internal:mission.internal + 2]
            if start == end:
                raise ValueError("empty LEVELS.TAB slot")
            packed = self.container[start:end]
            if packed.startswith(b"RNC"):
                if len(packed) < 18 or struct.unpack_from(">I", packed, 4)[0] != LEVEL_SIZE:
                    raise ValueError("RNC header has the wrong decoded record size")
                decoded = decompress_rnc(packed)
                encoding = f"rnc{packed[3]}"
            else:
                decoded, encoding = packed, "raw"
            if len(decoded) != LEVEL_SIZE or decoded[6] != mission.map_type:
                raise ValueError("decoded record extent or map type differs from the catalog")
        except ValueError as error:
            raise ValueError(f"level {mission.external}: {error}") from error
        return packed, decoded, {
            "schema": "mc2-source-level-record/v1",
            "internal_level": mission.internal,
            "encoding": encoding,
            "container": self.container_receipt,
            "offset_table": self.table_receipt,
            "packed_offset": start,
            "packed_bytes": len(packed),
            "packed_sha256": receipt(packed)["sha256"],
            "decoded_bytes": len(decoded),
            "decoded_sha256": receipt(decoded)["sha256"],
        }


def authored_behavior_rows(level, wide_parameters):
    rows = []
    for index in range(PLACEMENT_COUNT):
        offset = PLACEMENT_OFFSET + index * PLACEMENT_SIZE
        row = level[offset:offset + PLACEMENT_SIZE]
        if not any(row):
            continue
        source_class, subtype = struct.unpack_from("<Hh", row)
        action = struct.unpack_from("<h", row, 8)[0]
        model = struct.unpack_from("<H", row, 14)[0]
        if (
            source_class > 255
            or not 0 <= subtype <= 255
            or not -1 <= action <= 255
            or (not wide_parameters and model > 255)
        ):
            raise ValueError(f"authored placement {index} exceeds campaign field widths")
        if source_class == 10 and subtype == 45 and model >= 76:
            raise ValueError(f"authored building {index} selects outside BLDGPRM.DAT")
        rows.append({
            "authored_record": index,
            "initial_source_slot": None,
            "class": source_class,
            "model": model,
            "subtype": subtype,
            "action": action & 255,
            "initial_dispatch_sites": [4] if action == -1 else [1, 2],
        })
    return rows


def objective_operations(level, preserve_inactive_payload):
    operations = []
    inactive = False
    for slot in range(8):
        offset = OBJECTIVE_OFFSET + 7 * slot
        stage, selector, x, y = struct.unpack_from("<bhhh", level, offset)
        if stage == -1:
            inactive = True
            if not preserve_inactive_payload and (selector or x or y):
                raise ValueError(f"inactive objective row {slot} has a payload")
            continue
        if inactive or not 0 <= stage <= 9:
            raise ValueError(f"invalid objective row {slot}")
        operations.append(dict(
            operation_kind=1, operation_version=1,
            operands=dict(objective_slot=slot, stage_index=stage, objective_selector=selector,
                          axis_x=x, axis_y=y),
        ))
    return operations


def presentation_recipe(mission, flags):
    mode = mission.map_type
    code = "DNC"[mode]
    fire_palette = bool(flags & 2)
    blocks = ("BLOCK32", "BL32F0-0" if fire_palette else "BL32N0-0", "BL32C0-0")[mode]
    banks = {
        "block_bank": blocks,
        "palette": f"PAL{'F' if fire_palette else code}-0",
        "sky_bank": f"SKY{code}0-0",
        "sprite_bank": f"MSPR{code}0-0",
        "terrain_bank": f"TMAPS{mode}-0",
        "web_bank": f"MWEB{code}0-0",
    }
    paths = {name: f"{ASSET_PATH}{bank}.DAT" for name, bank in banks.items()}
    paths.update(
        building_bank=f"{ASSET_PATH}BUILD0-0.DAT",
        font_bank=f"{ASSET_PATH}FONT1.DAT",
        language="CD_Files/LANGUAGE/L1.TXT",
        level_records=f"{LEVEL_PATH}.DAT",
        spell_table=f"{ASSET_PATH}SPELLS.DAT",
        terrain_bank=f"GAME/NETHERW/CDATA/{banks['terrain_bank']}.DAT",
    )
    recipe = dict(
        banks, map_type=MAP_TYPES[mode], cursor=9, sound_bank=1, texture_size=32,
        vga_resolution_selector=1, terrain_graphics_flags=flags,
        terrain_graphics_flag_2=fire_palette,
        resolved_files={name: f"owner:{path}" for name, path in paths.items()},
    )
    if mission.external != 1:
        recipe["schema"] = "mc2-presentation-recipe/v2"
    return recipe


def selector_provenance(rows):
    return [{
        "authored_record": row["authored_record"], "source_class": row["class"],
        "source_subtype": row["subtype"], "source_model": row["model"],
        "source_field": "par1_14", "selector_value": row["model"],
    } for row in rows]


def source_fact(fact_id, kind, version, member, payload, artifacts, selectors):
    return dict(
        fact_id=fact_id, kind=kind, version=version, member=member,
        lifetime="immutable-through-session", member_sha256=receipt(payload)["sha256"],
        source_artifacts=artifacts, selector_provenance=selectors,
    )


def construction_selectors(rows, parameters, successors):
    selectors = {row["model"] for row in rows
                 if row["authored_record"] and row["class"] == 10 and row["subtype"] == 45}
    has_builder = any(
        row["authored_record"] and row["class"] == 5 and row["subtype"] == 12 for row in rows
    )
    if selectors or has_builder:
        selectors.update(SETTLEMENT_BUILDINGS)
    if successors:
        pending = list(selectors)
        while pending:
            successor = parameters[4 * pending.pop() + 3]
            if successor >= len(parameters) // 4:
                raise ValueError(f"invalid BLDGPRM.DAT successor {successor}")
            if successor and successor not in selectors:
                selectors.add(successor)
                pending.append(successor)
    return selectors


def collision_bank(selectors, data, table):
    result = bytearray(struct.pack("<4sHHHHII", b"MCM1", 1, 20, 1, 0, len(selectors), 12))
    for selector in sorted(selectors):
        if selector >= len(table):
            raise ValueError(f"collision sprite {selector} has no table entry")
        offset, width, height = table[selector]
        size = width * height * 2
        end = offset + size
        if not size or end > len(data):
            raise ValueError(f"collision sprite {selector} has an invalid data span")
        # MCM1 retains the bank's byte window at the sprite offset.
        result += struct.pack("<HHHHI", selector, width, height, 0, size)
        result += data[offset:end]
    return bytes(result)


def construction_bank(selectors, version, parameters, data, table):
    result = bytearray(struct.pack("<4sHHHHI", b"MCI3", version, 16, len(selectors), 1, 0))
    missing_tails = {}
    for selector in sorted(selectors):
        if selector >= len(table):
            raise ValueError(f"BUILD selector {selector} has no table entry")
        offset, width, height = table[selector]
        width *= 2
        height *= 2
        size = width * height * 2
        if not size or width > 255 or height > 255 or offset >= len(data):
            raise ValueError(f"BUILD selector {selector} has an invalid data span")
        payload = data[offset:offset + size]
        if len(payload) < size:
            # Some installed snapshots include memory beyond the retail bank.
            # Keep the retail prefix and record each zero-filled tail.
            missing_tails[str(selector)] = size - len(payload)
        life, flags = struct.unpack_from("<HH", parameters, selector * 4)
        result += struct.pack("<HHHBBI", selector, life, flags, width, height, size)
        result += payload.ljust(size, b"\0")
    return bytes(result), missing_tails


def building_objective_provenance(rows, objectives):
    targets = {
        operation["operands"]["objective_selector"]
        for operation in objectives if operation["operands"]["stage_index"] == 9
    }
    selectors = selector_provenance(row for row in rows if row["authored_record"] in targets)
    if len(selectors) != len(targets):
        raise ValueError("standing-building objective has no matching authored building")
    return selectors


def build_source_bundle(retail, mission, *, network=False):
    packed, level, record = retail.archive.level(mission)
    wide_parameters = mission.external > 3
    rows = authored_behavior_rows(level, wide_parameters)
    objectives = objective_operations(level, wide_parameters)
    recipe = presentation_recipe(mission, level[4])
    buildings = artifact(f"{ASSET_PATH}BLDGPRM.DAT", retail.buildings)
    spells = artifact(f"{ASSET_PATH}SPELLS.DAT", retail.spells)

    house_rows = [row for row in rows if row["class"] == 10 and row["subtype"] == 45]
    collision_provenance = selector_provenance(row for row in house_rows if row["action"] == 255)
    closed_buildings = construction_selectors(rows, retail.buildings, successors=True)
    construction_version = 4
    construction_fact_version = 4
    if mission.external in LEGACY_CONSTRUCTION_LEVELS:
        construction_version, construction_fact_version = 2, 1
        feature_selectors = construction_selectors(rows, retail.buildings, successors=False)
    elif mission.external == 2:
        construction_version, construction_fact_version = 2, 2
        feature_selectors = closed_buildings
    elif mission.external in RESET_HOUSE_CONSTRUCTION_LEVELS:
        construction_version, construction_fact_version = 3, 3
        feature_selectors = closed_buildings
    else:
        # Initial Castle pieces in the source player slots add BUILD selectors.
        feature_selectors = closed_buildings | set(range(1, max(level[11:19]) + 1))
    if any(selector >= len(retail.buildings) // 4 for selector in feature_selectors):
        raise ValueError("feature construction selector is outside BLDGPRM.DAT")
    construction, missing_tails = construction_bank(
        feature_selectors, construction_version, retail.buildings,
        *retail.sprite_bank("BUILD0-0"),
    )
    if mission.external in AUTHORED_COLLISION_LEVELS:
        collision_version = 2
        collision_selectors = {row["selector_value"] for row in collision_provenance}
    else:
        collision_version = 3 if mission.external == 2 else 4
        collision_selectors = closed_buildings
    sprite_name = recipe["sprite_bank"]
    collision = collision_bank(collision_selectors, *retail.sprite_bank(sprite_name))
    collision_artifacts = [retail.asset_receipt(f"{ASSET_PATH}{sprite_name}.{ext}")
                           for ext in ("DAT", "TAB")]
    table_artifact = retail.asset_receipt(f"{ASSET_PATH}TABLESN.DAT")
    if table_artifact is None:
        raise ValueError("missing TABLESN.DAT construction source")
    construction_artifacts = [retail.asset_receipt(f"{ASSET_PATH}BUILD0-0.{ext}")
                              for ext in ("DAT", "TAB")] + [spells, table_artifact]
    if construction_fact_version != 1:
        construction_artifacts.insert(0, buildings)

    paths = {path.removeprefix("owner:") for path in recipe["resolved_files"].values()}
    paths.update(row["logical_path"] for row in collision_artifacts + construction_artifacts)
    paths -= {record["container"]["logical_path"], buildings["logical_path"], spells["logical_path"]}
    record["owner_artifacts"] = [
        record["container"], record["offset_table"], buildings, spells,
        *(entry for path in sorted(paths) if (entry := retail.asset_receipt(path)) is not None),
    ]
    definition = {
        "schema": "mc2-campaign-source-definition/v1",
        "identity": dict(external_level=mission.external, internal_level=mission.internal,
                         map_type_id=mission.map_type),
        "campaign_spec": {
            "authored_behavior_rows": rows,
            "authored_records": dict(schema="mc2-authored-level/v1", member="authored-level.bin",
                                     sha256=record["decoded_sha256"], count=PLACEMENT_COUNT,
                                     record_bytes=PLACEMENT_SIZE),
            "initial_activation": [],
            "objectives": objectives,
            "presentation_recipe": recipe,
        },
        "source_facts": [
            source_fact("building-parameters", 4, 1, "building-parameters.bin", retail.buildings,
                        [buildings], building_objective_provenance(house_rows, objectives)),
            source_fact("collision-mask-bank", 3, collision_version, "collision-masks.bin",
                        collision, collision_artifacts, collision_provenance),
            source_fact("feature-construction-inputs", 2, construction_fact_version,
                        "feature-construction-inputs.bin", construction, construction_artifacts,
                        collision_provenance),
            source_fact("level-records", 1, 1, "authored-level.bin", level,
                        [record["container"], record["offset_table"]], []),
        ],
        "construction_zero_fill_bytes": missing_tails,
        "spell_table": dict(member="spell-table.bin", **spells),
    }
    members = {
        "authored-level.bin": level,
        "building-parameters.bin": retail.buildings,
        "collision-masks.bin": collision,
        "feature-construction-inputs.bin": construction,
        "spell-table.bin": retail.spells,
        "source-record.bin": level,
        "source-record.packed": packed,
        "source-record.json": json_bytes(record),
    }
    if network:
        # Network play supplies its own banishment objective. Preserve the
        # source-authored stage rows alongside the untouched record.
        definition["schema"] = "mc2-network-source-definition/v1"
        spec = definition.pop("campaign_spec")
        spec["authored_objectives"] = spec.pop("objectives")
        definition["network_spec"] = spec
        members["network-definition.json"] = json_bytes(definition)
        return seal_source_bundle(members, multiplayer_level_info(mission, level),
                                  "mc2-owner-multiplayer-source-bundle/v1")
    members["campaign-definition.json"] = json_bytes(definition)
    identity = dict(external=mission.external, internal=mission.internal,
                    map_type=dict(id=mission.map_type, name=MAP_TYPES[mission.map_type]))
    return seal_source_bundle(members, identity, "mc2-owner-campaign-source-bundle/v1")


def write_bundle(destination, members):
    if destination.exists():
        if destination.is_dir():
            contents = {path.name for path in destination.iterdir()}
            if json.loads(members["manifest.json"])["schema"] == "mc2-owner-multiplayer-source-bundle/v1":
                contents -= {name for name in ("package", "environment", "presentation", "rosters")
                             if (destination / name).is_dir()}
            if contents == members.keys() and all(
                (destination / name).is_file() and (destination / name).read_bytes() == payload
                for name, payload in members.items()
            ):
                return
        raise ValueError(f"output already exists with different contents: {destination}")
    with tempfile.TemporaryDirectory(dir=destination.parent) as staging:
        package = Path(staging) / "bundle"
        package.mkdir()
        for name, payload in members.items():
            (package / name).write_bytes(payload)
        package.rename(destination)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--retail", type=Path, required=True, help="retail CD_Files or DATA directory")
    parser.add_argument("--output", type=Path, required=True, help="destination for source bundles")
    parser.add_argument("--level", default="all", metavar="ID|all", help="campaign ID or multiplayer source index (50–59)")
    parser.add_argument("--multiplayer", dest="mode", action="store_const", const="multiplayer",
                        help="export the ten named retail network maps")
    parser.add_argument("--mode", choices=("campaign", "multiplayer"), default="campaign")
    parser.add_argument("--runtime", action="store_true",
                        help="capture retail network resets for 2, 3 and 4 wizards (requires release retail-guest)")
    parser.add_argument("--catalog", type=Path, help="owner asset catalog for --runtime environment caches")
    args = parser.parse_args(argv)
    try:
        network_catalog = multiplayer_catalog()
        network = args.mode == "multiplayer" or args.level in {str(index) for index in network_catalog}
        catalog = network_catalog if network else mission_catalog()
        if args.level == "all":
            missions = list(catalog.values())
        else:
            if args.level not in {str(external) for external in catalog}:
                raise ValueError("--level must be all, an external mission ID (1–25 or 31–35), or a network index (50–59)")
            missions = [catalog[int(args.level)]]
        if args.runtime and (not network or args.catalog is None):
            raise ValueError("--runtime requires network levels and --catalog")
        if args.runtime and not any(
            args.output.resolve().is_relative_to(root / "private")
            for root in HERE.parents if (root / "games/mc2/game-manifest.json").is_file()
        ):
            raise ValueError("retail runtime output must be under the project private/ directory")
        retail = RetailFiles(args.retail)
        if args.runtime:
            from retail_multiplayer_reset import install_rosters, retail_image
            image = retail_image(child(retail.cd, "NETHERW.EXE").read_bytes())
        build = build_multiplayer_bundle if network else build_source_bundle
        bundles = [(mission, build(retail, mission)) for mission in missions]
        args.output.mkdir(parents=True, exist_ok=True)
        for mission, members in bundles:
            destination = args.output / mission.semantic_id
            write_bundle(destination, members)
            if args.runtime:
                install_rosters(retail, mission, members, image, args.catalog, destination)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
    print(f"Exported {len(missions)} retail source bundle(s) to {args.output}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
