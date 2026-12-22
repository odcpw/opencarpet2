#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Local Rust-backed Original Level 1 indexed scene bridge."""
from __future__ import annotations

import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import ctypes as c
import gzip
import hashlib
import hmac
import json
import math
import mimetypes
import os
import queue
import re
import secrets
import stat
import struct
import subprocess
import sys
import tempfile
import threading
import time
from collections import deque
from http import cookies
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, parse_qsl, urlencode, urlsplit
from original_assets import (MinimapRows, OriginalAssets, FrameQuery, FrameInfo as GenericFrameInfo, open_asset_file,
                             read_hud, read_minimap, read_objective, read_world_map, read_missing_hint_entities)
from original_stream import stream_game
from original_world import CampaignEntity, EntityPresentation, ModernWorld, OriginalWorld, compressed_terrain, presented_selectors
from original_voxels import OriginalVoxels
from original_media import OriginalMedia
from original_frontend import campaign_missions, frontend_art
from original_gameplay_audio import GameplayJournal, GameplaySamples
from original_music import CampaignMusicAsset, CampaignMusicClock, byte_range
from original_campaign_effects import CampaignEffects
from original_speech import SpeechCache, SpeechJournal
from original_preferences import (
    apply_source_preference, browser_settings, install_profile, save_browser_settings, toggle_speech,
)
from original_players import read_wizard_entities
from original_slots import NamedSaveSlots
from coop_wingman import (
    CLASS_CREATURE,
    CLASS_WIZARD_OR_CASTLE,
    CLASS_WORLD_OBJECT,
    CoopWingmanPilot,
    GOAT_BASE_TMAP,
    GOAT_RENDER_PARAMETER_INDEX,
    MANA_SPHERE_MODELS,
    MODEL_BALLOON,
    MODEL_CASTLE,
    MODEL_HOUSE,
    PASSIVE_CREATURE_MODELS,
    extract_world_intel,
    wrap_delta,
)

ROOT = Path(__file__).resolve().parents[2]
PRIVATE = ROOT / "private"
LIBRARY = ROOT / "target/release/libsim_capi.so"
PACKAGES = PRIVATE / "generated/mc-voxel-combat-20261107/native-mana-scenario-01.json"
PIXELS = 320 * 200
HEADER = struct.Struct("<4sHHHHIQQQQQ")
WORLD_HEADER = struct.Struct("<4sHHQQQQQIIII")
WORLD_PUBLICATION_HEADER = struct.Struct("<4sIII")
MODERN_ASSETS = PRIVATE / "generated/browser-level1-assets"
INSTALLED_FRONTEND = ROOT / "private/installed/mc2/frontend"
MEDIA_CACHE = INSTALLED_FRONTEND / "media"
DEFAULT_GAME = ROOT / "games/mc2/game-manifest.json"
AI_TIERS = ("classic", "apprentice", "sorcerer", "archmage")
AI_MOD_SCHEMA = "carpet-ai-mod/v1"
PING_ORDERS = ("escort", "gather_mana", "attack_target", "defend_castle")


def discover_ai_mods(repo, local):
    """List verified local manifests without exposing absolute paths or weights."""
    mods = {}
    for base in dict.fromkeys((repo.resolve(), local.resolve())):
        for path in sorted((base / "mods").glob("*/ai-mod.json")):
            try:
                mod = json.loads(path.read_text(encoding="utf-8"))
                if (mod["schema"] != AI_MOD_SCHEMA
                        or not all(isinstance(mod[key], str) and mod[key] for key in ("id", "name", "version", "author"))
                        or not isinstance(mod["policies"], list) or not mod["policies"]):
                    continue
                root = path.parent.resolve()
                policies = []
                for policy in mod["policies"]:
                    relative = Path(policy["path"])
                    checkpoint = (root / relative).resolve()
                    role = policy.get("role", "both")
                    if (not relative.parts or relative.is_absolute() or ".." in relative.parts
                            or not checkpoint.is_relative_to(root)
                            or role not in ("rival_wizard", "coop_wingman", "both")
                            or policy["personality"] not in ("aggressive_duelist", "castle_rusher", "coop_wingman")):
                        raise ValueError("invalid AI policy entry")
                    blob = checkpoint.read_bytes()
                    if not blob.startswith(b"CPAI\x01") or hashlib.sha256(blob).hexdigest() != policy["sha256"].lower():
                        raise ValueError("invalid AI checkpoint")
                    policies.append({"path": policy["path"], "sha256": policy["sha256"],
                                     "personality": policy["personality"], "role": role})
                mods.setdefault(mod["id"], {"schema": AI_MOD_SCHEMA, "id": mod["id"], "name": mod["name"],
                                            "version": mod["version"], "author": mod["author"], "policies": policies})
            except (OSError, ValueError, KeyError, TypeError, AttributeError, RuntimeError):
                continue
    return list(mods.values())


def ai_catalog():
    return {"ai_mods": discover_ai_mods(ROOT, Path(os.environ.get("MC_LAUNCHER_LOCAL", Path.cwd())))}


def ai_selection(mod_id, tier, wingmen):
    if (not isinstance(mod_id, str) or tier not in AI_TIERS
            or type(wingmen) is not int or not 0 <= wingmen <= 3):
        raise ValueError("invalid AI mod selection")
    if tier == "classic" and not mod_id and not wingmen:
        return {"mod": None, "tier": tier, "wingmen": wingmen}
    mod = next((row for row in ai_catalog()["ai_mods"] if row["id"] == (mod_id or "neural-wizards")), None)
    if mod is None:
        raise ValueError("selected AI mod is unavailable")
    roles = {policy["role"] for policy in mod["policies"]}
    if tier != "classic" and not roles.intersection(("rival_wizard", "both")):
        raise ValueError("selected AI mod has no rival wizard policy")
    if wingmen and not roles.intersection(("coop_wingman", "both")):
        raise ValueError("selected AI mod has no co-op wingman policy")
    return {"mod": mod, "tier": tier, "wingmen": wingmen}


class BootCatalogServer(ThreadingHTTPServer):
    """Extend the existing loopback selector with the AI catalog route."""
    def __init__(self, address, handler):
        class CatalogHandler(handler):
            def do_GET(self):
                if urlsplit(self.path).path != "/api/boot/catalog":
                    return super().do_GET()
                if not self.allowed():
                    return self.reply({"error": "Invalid host"}, 403)
                return self.reply(ai_catalog())

        super().__init__(address, CatalogHandler)


def boot_launcher():
    import boot_bridge
    boot_bridge.ThreadingHTTPServer = BootCatalogServer
    return boot_bridge


def decode_tmap_pixels(packet, manifest):
    """Decode a full guarded source snapshot for the current browser atlas."""
    extents = {row['selector']: row['width'] * row['height'] for row in manifest['tmaps']}
    if len(packet) < 2:
        raise ValueError('truncated native TMAP snapshot')
    count, = struct.unpack_from('<H', packet)
    if count > 504:
        raise ValueError('too many native TMAP images')
    offset, previous, result = 2, -1, []
    for _ in range(count):
        if offset + 6 > len(packet): raise ValueError('truncated native TMAP image header')
        selector, length = struct.unpack_from('<HI', packet, offset)
        offset += 6
        if selector >= 504 or selector <= previous or length == 0 or offset + length > len(packet):
            raise ValueError('invalid native TMAP image')
        previous = selector
        if selector in extents:
            if length != extents[selector]: raise ValueError('native TMAP image extent mismatch')
            result.append({'selector': selector, 'pixels': base64.b64encode(packet[offset:offset + length]).decode('ascii')})
        offset += length
    if offset != len(packet): raise ValueError('trailing native TMAP bytes')
    return result


def submit_tmap_draw(native, value, enabled, publications=()):
    """Carry late draw demand forward only for selectors present at both ticks."""
    def identity_token(key):
        token = value.get(key)
        if (not isinstance(token, str) or not token.isascii() or not token.isdecimal()
                or len(token) > 20 or int(token) > 2**64 - 1):
            raise ValueError('invalid TMAP draw identity')
        return int(token)
    guards = [identity_token(key) for key in ('runtime_generation', 'session_generation', 'tick')]
    sequence = identity_token('draw_sequence') if 'draw_sequence' in value else None
    yaw, selectors = value.get('yaw'), value.get('selectors')
    if (type(yaw) is not int or not -32768 <= yaw <= 32767 or not isinstance(selectors, list)
            or len(selectors) > 504 or any(type(row) is not int or not 0 <= row < 504 for row in selectors)
            or any(a >= b for a, b in zip(selectors, selectors[1:]))):
        raise ValueError('invalid TMAP draw selectors or yaw')
    identity = native.identity_value
    session = identity.get('session')
    if not enabled or identity.get('mode') not in ('playing', 'paused') or session is None:
        return False
    current = [int(identity['generation']), int(session['generation']), int(session['tick'])]
    if guards[:2] != current[:2] or not 0 <= current[2] - guards[2] <= 4:
        return False

    def find(boundary, number=None):
        return next((pub for pub in reversed(publications)
                     if (number is None or pub[0] == number) and
                     [pub[2]['runtime_generation'], pub[2]['session_generation'], pub[2]['tick']] == boundary), None)

    # The exit camera and actor roster can move for several seconds while
    # the source tick is frozen. A command sequence orders client requests,
    # whereas draw_sequence identifies the image that generated the receipt.
    if sequence is not None or guards != current:
        latest = find(current)
        drawn = find(guards, sequence)
        if not drawn or not latest or camera_from_observation(drawn[3])['yaw'] != yaw:
            return False
        if drawn[0] != latest[0]:
            selectors = sorted(presented_selectors(latest[1], presented_selectors(drawn[1], set(selectors))))
            if not selectors:
                return False
            yaw = camera_from_observation(latest[3])['yaw']
            guards = current
    values = (c.c_uint16 * len(selectors))(*selectors)
    native.check(native.lib.mc_game_runtime_tmap_draw_v1(native.handle, *guards, yaw, values, len(selectors)),
                 'TMAP draw')
    return True


class ObjectiveStage(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('generation', c.c_uint64),
                ('objective_slot', c.c_uint8), ('stage_slot', c.c_uint8), ('is_level_end', c.c_uint8),
                ('done', c.c_uint8), ('text_selector', c.c_uint8), ('stage_state', c.c_uint8),
                ('stage_kind', c.c_int8), ('stage_flags', c.c_int8), ('axis_x', c.c_int16),
                ('axis_y', c.c_int16), ('relation_domain', c.c_uint8), ('reserved0', c.c_uint8),
                ('relation_value', c.c_uint16), ('reserved', c.c_uint32 * 4)]


def castle_goal_hint_eligible(native, generation, player_slot):
    """Read the two source stage lookups on the publication's owner thread."""
    if c.sizeof(ObjectiveStage) != 48 or not 0 <= player_slot < 8:
        raise ValueError('invalid source Castle help stage request')
    fn = native.lib.mc_native_campaign_objective_stage_state
    fn.argtypes = [c.c_uint64, c.c_uint64, c.c_uint8, c.c_uint8, c.POINTER(ObjectiveStage), c.c_uint32]
    fn.restype = c.c_int32

    def stage(slot):
        row = ObjectiveStage()
        native.check(fn(native.handle, generation, player_slot, slot, c.byref(row), c.sizeof(row)), 'Castle help stage')
        if ((row.abi, row.size, row.generation, row.objective_slot, row.stage_slot) !=
                (2, 48, generation, player_slot, slot) or row.relation_domain > 3 or row.reserved0 or any(row.reserved)):
            raise ValueError('invalid source Castle help stage snapshot')
        return row

    first = stage(player_slot)
    if first.is_level_end:
        return False
    # Outside a Castle status poll Unity does not access the second stage.
    # Preserve unknown as null so a Castle-bearing consumer can reject it.
    if not 0 <= first.stage_flags < 8:
        return None
    return stage(first.stage_flags).stage_kind == 0


def campaign_packages(path: Path | None):
    """Resolve the installed game manifest or read an explicit resource list."""
    if path is None:
        from authored_bridge import resolve_manifest
        return resolve_manifest(LIBRARY, DEFAULT_GAME)["packages"]
    resources = json.loads(path.read_text())
    return resources["packages"] if isinstance(resources, dict) else resources



class FrameInfo(c.Structure):
    _fields_ = [("abi", c.c_uint32), ("size", c.c_uint32),
                ("generation", c.c_uint64), ("tick", c.c_uint64),
                ("width", c.c_uint16), ("height", c.c_uint16),
                ("stride", c.c_uint16), ("reserved0", c.c_uint16),
                ("index_bytes", c.c_uint32), ("palette_bytes", c.c_uint32),
                ("index_hash", c.c_uint64), ("palette_hash", c.c_uint64),
                ("terrain_input_hash", c.c_uint64), ("terrain_command_hash", c.c_uint64),
                ("package_sha", c.c_ubyte * 32), ("cache_sha", c.c_ubyte * 32),
                ("reserved", c.c_uint32 * 4)]


def installed_environment(packages, workspace=None):
    """Use Rust's per-mission preflight for complete installed environments."""
    if workspace is not None or not packages:
        return False
    for package in packages:
        root = package.get("owner_cache_path")
        if (not root or root != package.get("presentation_cache_path")
                or package.get("authored_workspace_path") is not None):
            return False
        # Older development caches can have separate or missing sound banks.
        # Only the installer combines all these components in one directory.
        if not os.environ.get("MC2_STANDALONE") and not (Path(root) / "audio/descriptor.json").is_file():
            return False
    return True


class Native:
    """All methods, including construction and destruction, run on one owner thread."""
    def __init__(self, library: Path, packages: list[dict], profile_path=None, start_at_title=False, expected_game_id=None, authored_game_workspace_path=None):
        self.lib = c.CDLL(str(library.resolve()))
        self.handle = c.c_uint64()
        self.expected_game_id = expected_game_id
        self.profile_path = profile_path
        self.language_cache = None
        self.media_installed = False
        self.return_media = None
        self.json_buffer = (c.c_ubyte * 32768)()
        self.observation_buffer = (c.c_ubyte * (2 * 1024 * 1024))()
        request = {"request_contract": "carpet-flight-installed-package-set-bootstrap/v1",
                   "packages": packages}
        self.installed_environment = installed_environment(packages, authored_game_workspace_path)
        if self.installed_environment:
            request["defer_environment"] = True
        if authored_game_workspace_path is not None:
            request["authored_game_workspace_path"] = authored_game_workspace_path
        self.request = json.dumps(request, separators=(",", ":")).encode()
        u64, u32, ptr = c.c_uint64, c.c_uint32, c.c_void_p
        for name, args in {
            "mc_game_session_debug_command_json_v1": [u64, u64, ptr, u32, ptr, u32, ptr],
            "mc_game_runtime_create_v1": [ptr],
            "mc_game_runtime_destroy_v1": [u64],
            "mc_game_runtime_identity_json_v1": [u64, ptr, u32, ptr],
            "mc_game_runtime_bootstrap_package_set_json_v1": [u64, u64, ptr, u32],
            "mc_game_runtime_open_level_v1": [u64, u64],
            "mc_game_runtime_cancel_loading_v1": [u64, u64],
            "mc_game_runtime_restart_new_game_v1": [u64, u64],
            "mc_game_runtime_show_new_game_map_v1": [u64, u64],
            "mc_game_runtime_close_v1": [u64, u64, u64, u64],
            "mc_game_runtime_player_menu_state_v1": [u64, u64, u64, u64, ptr],
            "mc_game_runtime_campaign_menu_command_json_v1": [u64, u64, ptr, u32],
            "mc_game_runtime_media_command_json_v1": [u64, u64, ptr, u32],
            "mc_game_runtime_finish_mission_if_ready_result_v1": [u64, u64, u64, u64, ptr],
            "mc_native_campaign_day_indexed_frame_render": [u64, u64, u64, ptr, u32],
            "mc_native_campaign_presentation_frame_copy": [u64, ptr, ptr, u32, ptr, u32, ptr, u32],
            "mc_native_campaign_day_indexed_frame_copy": [u64, u64, u64, ptr, u32, ptr, u32, ptr, ptr],
            "mc_native_campaign_scene_frame_copy": [u64, u64, u64, ptr, u32, ptr, ptr, ptr, ptr, ptr],
            "mc_game_session_step_json_v1": [u64, u64, u64, ptr, u32],
            "mc_game_session_reset_v1": [u64, u64, u64],
            "mc_game_runtime_pause_v1": [u64, u64],
            "mc_game_runtime_resume_v1": [u64, u64],
            "mc_game_runtime_preferences_command_json_v1": [u64, u64, ptr, u32],
            "mc_game_runtime_toggle_icons_map_v1": [u64, u64, u64, u64],
            "mc_game_runtime_toggle_panel_transparency_v1": [u64, u64, u64, u64],
            "mc_game_runtime_toggle_flat_shading_v1": [u64, u64, u64, u64],
            "mc_game_runtime_toggle_player_names_v1": [u64, u64, u64, u64],
            "mc_game_runtime_save_world_json_v1": [u64, u64, u64, u64, ptr, u32, ptr],
            "mc_game_runtime_load_world_with_retained_packages_json_v1": [u64, u64, u64, u64, c.c_uint8, ptr, u32, ptr, u32],
            "mc_game_runtime_load_replay_with_retained_packages_json_v1": [u64, u64, u64, u64, c.c_uint8, ptr, u32, ptr, u32],
            "mc_game_runtime_loading_presentation_json_v1": [u64, u64, ptr, u32, ptr],
            "mc_game_runtime_active_entry_presentation_json_v1": [u64, u64, ptr, u32, ptr],
            "mc_game_runtime_render_observation_copy_v1": [u64, u64, u64, u64, ptr, u32, ptr],
            "mc_game_runtime_tmap_pixels_copy_v1": [u64, u64, u64, u64, ptr, u32, ptr],
            "mc_game_runtime_tmap_draw_v1": [u64, u64, u64, u64, c.c_int16, ptr, u32],
            "mc_game_runtime_source_speed_v1": [u64, u64, u64, u64, c.c_uint8],
            "mc_game_runtime_source_viewport_v1": [u64, u64, u64, u64, c.c_uint8],
            "mc_game_runtime_presentation_frame_v1": [u64, u64, u64, u64, c.c_uint8],
            "mc_game_runtime_configure_coop_v1": [u64, u64, c.c_uint8, c.c_uint8, ptr, u32, ptr],
            "mc_game_runtime_set_presentation_slot_v1": [u64, u64, c.c_uint8],
            "mc_game_session_step_batch_json_v1": [u64, u64, u64, ptr, u32],
            "mc_native_last_error_length": [ptr], "mc_native_last_error_copy": [ptr, u32, ptr],
        }.items():
            fn = getattr(self.lib, name); fn.argtypes = args; fn.restype = c.c_int32
        self.multiplayer_info_fn = getattr(self.lib, "mc_game_multiplayer_level_info_json_v1", None)
        if self.multiplayer_info_fn is not None:
            self.multiplayer_info_fn.argtypes = [ptr, u32, ptr, u32, ptr]
            self.multiplayer_info_fn.restype = c.c_int32
        if c.sizeof(FrameInfo) != 152:
            raise RuntimeError("native FrameInfo ABI layout mismatch")
        self.check(self.lib.mc_game_runtime_create_v1(c.byref(self.handle)), "create")
        try:
            if self.profile_path is not None:
                install_profile(self, self.handle, self.profile_path)
            self.check(self.lib.mc_game_runtime_bootstrap_package_set_json_v1(
                self.handle, 1, self.request, len(self.request)), "bootstrap")
            identity = self.identity()
            if expected_game_id is not None:
                flow = (identity.get("pending_definition") or {}).get("runtime_flow") or {}
                if flow.get("game_id") != expected_game_id:
                    raise ValueError("game manifest does not match the resolved package flow")
            entry = (self.lib.mc_game_runtime_cancel_loading_v1 if start_at_title
                     else self.lib.mc_game_runtime_open_level_v1)
            self.check(entry(self.handle, int(identity["generation"])), "enter title" if start_at_title else "open level")
            self.identity_value = self.identity()
        except BaseException:
            self.close(); raise

    def check(self, status: int, action: str):
        if status == 0: return
        length = c.c_uint32()
        self.lib.mc_native_last_error_length(c.byref(length))
        buf = c.create_string_buffer(length.value + 1)
        self.lib.mc_native_last_error_copy(buf, len(buf), c.byref(length))
        raise RuntimeError(f"{action}: native status {status}: {buf.value.decode(errors='replace')}")

    def read_json(self, fn, *args):
        length = c.c_uint32()
        data = self.json_buffer
        status = fn(*args, data, len(data), c.byref(length))
        if status == 0 and 0 < length.value <= len(data):
            return json.loads(c.string_at(data, length.value))
        if status != 10 or not 0 < length.value <= 16_000_000:
            self.check(status, "JSON size")
            raise RuntimeError("invalid native JSON length")
        data = (c.c_ubyte * length.value)()
        self.check(fn(*args, data, len(data), c.byref(length)), "JSON copy")
        return json.loads(c.string_at(data, length.value))

    def multiplayer_level_info(self, directory):
        if self.multiplayer_info_fn is None:
            raise RuntimeError("native library does not support retail network map inspection")
        path = os.fsencode(directory)
        return self.read_json(self.multiplayer_info_fn, path, len(path))

    def identity(self):
        return self.read_json(self.lib.mc_game_runtime_identity_json_v1, self.handle)

    def bind_language(self, handle):
        if self.language_cache is None:
            return
        def identity():
            return self.read_json(self.lib.mc_game_runtime_identity_json_v1, handle)
        state = identity()
        if state["mode"] not in ("playing", "paused"):
            return
        resume = state["mode"] != "paused"
        if resume:
            self.check(self.lib.mc_game_runtime_pause_v1(handle, int(state["generation"])), "pause for language")
        try:
            command = json.dumps({"operation": "install_languages", "cache_dir": str(self.language_cache)}).encode()
            self.check(self.lib.mc_game_runtime_preferences_command_json_v1(
                handle, int(identity()["generation"]), command, len(command)), "install selected language")
        finally:
            if resume:
                self.check(self.lib.mc_game_runtime_resume_v1(handle, int(identity()["generation"])), "resume after language")

    def counters(self):
        ident = self.identity_value
        return int(ident["generation"]), int(ident["session"]["generation"]), int(ident["session"]["tick"])

    def step(self, command):
        _, generation, tick = self.counters()
        payload = json.dumps(command, separators=(",", ":")).encode()
        self.check(self.lib.mc_game_session_step_json_v1(self.handle, generation, tick, payload, len(payload)), "step")
        # The source exit cinematic advances state while its gameplay tick is
        # frozen; source speed can also advance by more than one turn.
        self.identity_value = self.identity()

    def configure_coop(self, player_count: int, friendly_fire_mode: int) -> list[int]:
        outer = int(self.identity_value["generation"])
        out_slots = (c.c_uint8 * 8)()
        written = c.c_uint32()
        self.check(
            self.lib.mc_game_runtime_configure_coop_v1(
                self.handle, outer, int(player_count), int(friendly_fire_mode),
                out_slots, 8, c.byref(written),
            ),
            "configure co-op",
        )
        self.identity_value = self.identity()
        return [int(out_slots[i]) for i in range(written.value)]

    def set_presentation_slot(self, sim_slot: int) -> None:
        outer = int(self.identity_value["generation"])
        self.check(
            self.lib.mc_game_runtime_set_presentation_slot_v1(self.handle, outer, int(sim_slot)),
            "set presentation slot",
        )

    def step_batch(self, commands_by_sim_slot: dict[int, dict]) -> None:
        _, generation, tick = self.counters()
        slots = [commands_by_sim_slot.get(i) for i in range(8)]
        payload = json.dumps({"commands": slots}, separators=(",", ":")).encode()
        self.check(
            self.lib.mc_game_session_step_batch_json_v1(self.handle, generation, tick, payload, len(payload)),
            "step co-op batch",
        )
        self.identity_value = self.identity()

    def finish_if_ready(self):
        outer, generation, tick = self.counters()
        changed = c.c_uint8()
        self.check(self.lib.mc_game_runtime_finish_mission_if_ready_result_v1(
            self.handle, outer, generation, tick, c.byref(changed)), "finish mission")
        if changed.value not in (0, 1): raise RuntimeError("invalid mission transition flag")
        if changed.value: self.identity_value = self.identity()
        return bool(changed.value)

    def player_menu_state(self):
        outer, generation, tick = self.counters()
        state = c.c_uint8()
        self.check(self.lib.mc_game_runtime_player_menu_state_v1(
            self.handle, outer, generation, tick, c.byref(state)), "player menu state")
        return state.value

    def return_to_title(self):
        outer, generation, tick = self.counters()
        self.check(self.lib.mc_game_runtime_close_v1(self.handle, outer, generation, tick), "return to title")
        self.identity_value = self.identity()

    def open_campaign_map(self):
        self.check(self.lib.mc_game_runtime_restart_new_game_v1(
            self.handle, int(self.identity_value["generation"])), "open campaign")
        self.identity_value = self.identity()
        self.check(self.lib.mc_game_runtime_show_new_game_map_v1(
            self.handle, int(self.identity_value["generation"])), "open campaign map")
        self.identity_value = self.identity()

    def campaign_menu(self, action, level_id=None):
        command = {"action": action}
        if level_id is not None: command["level_id"] = level_id
        payload = json.dumps(command, separators=(",", ":")).encode()
        self.check(self.lib.mc_game_runtime_campaign_menu_command_json_v1(
            self.handle, int(self.identity_value["generation"]), payload, len(payload)), "campaign menu")
        self.identity_value = self.identity()

    def debug_command(self, request):
        payload = json.dumps(request, separators=(",", ":")).encode()
        output = c.create_string_buffer(4096)
        written = c.c_uint32()
        self.check(self.lib.mc_game_session_debug_command_json_v1(
            self.handle, int(self.identity_value["generation"]), payload, len(payload),
            output, len(output), c.byref(written)), "playtest command")
        self.identity_value = self.identity()
        return json.loads(output.raw[:written.value])

    def open_pending(self):
        self.check(self.lib.mc_game_runtime_open_level_v1(
            self.handle, int(self.identity_value["generation"])), "open selected mission")
        self.identity_value = self.identity()

    def install_return_media(self, handle):
        """Bind cinematics on the fresh title owner before restoring a map or a mission."""
        def send(command):
            identity = self.read_json(self.lib.mc_game_runtime_identity_json_v1, handle)
            data = json.dumps(command, separators=(",", ":")).encode()
            self.check(self.lib.mc_game_runtime_media_command_json_v1(
                handle, int(identity["generation"]), data, len(data)), "restore media catalog")
        send({"operation": "install", "catalog": self.return_media, "startup": False, "audio_available": True})
        for _ in range(32):
            view = self.read_json(self.lib.mc_game_runtime_identity_json_v1, handle).get("frontend_media") or {}
            if not (view.get("active") or view.get("clear_input")):
                return
            pressed = bool(view.get("active") and not view.get("clear_input"))
            send({"operation": "frame", "elapsed_us": 200000, "input": pressed, "escape": pressed})
        raise ValueError("original media did not release restored title input")

    def media_command(self, command):
        payload = json.dumps(command, separators=(",", ":"), ensure_ascii=False).encode()
        self.check(self.lib.mc_game_runtime_media_command_json_v1(
            self.handle, int(self.identity_value["generation"]), payload, len(payload)), "frontend media")
        self.identity_value = self.identity()

    def observe(self):
        outer, generation, tick = self.counters()
        data, written = self.observation_buffer, c.c_uint32()
        self.check(self.lib.mc_game_runtime_render_observation_copy_v1(
            self.handle, outer, generation, tick, data, len(data), c.byref(written)), "copy render observation")
        if not 12 <= written.value <= len(data): raise RuntimeError("invalid render observation length")
        packet = c.string_at(data, written.value)
        if packet[:4] != b"MCPO" or struct.unpack_from("<I", packet, 8)[0] != len(packet):
            raise RuntimeError("invalid render observation packet")
        return packet

    def presentation_frame(self):
        outer, generation, tick = self.counters()
        self.check(self.lib.mc_game_runtime_presentation_frame_v1(
            self.handle, outer, generation, tick, 1), "presentation frame")

    def source_speed(self):
        outer, generation, tick = self.counters()
        status = self.lib.mc_game_runtime_source_speed_v1(self.handle, outer, generation, tick, 0)
        if status == 16: return False  # Source action blocked; retain the live session.
        self.check(status, 'source game speed')
        self.identity_value = self.identity()
        return True

    def source_viewport(self, direction: str):
        if direction not in ('enlarge', 'shrink'):
            raise ValueError('invalid source viewport direction')
        identity = self.identity_value
        session = identity.get('session')
        if session is None or identity.get('mode') != 'playing': return False
        outer, generation, tick = self.counters()
        action = 2 if direction == 'enlarge' else 3
        status = self.lib.mc_game_runtime_source_viewport_v1(self.handle, outer, generation, tick, action)
        if status == 16: return False
        self.check(status, 'source viewport')
        self.identity_value = self.identity()
        return True

    def toggle_display(self, symbol: str):
        identity = self.identity_value
        session = identity.get('session')
        if session is None: return False
        outer, generation, tick = self.counters()
        status = getattr(self.lib, symbol)(self.handle, outer, generation, tick)
        if status == 16: return False
        self.check(status, symbol)
        self.identity_value = self.identity()
        return True

    def source_brightness(self):
        identity = self.identity_value
        session = identity.get('session')
        if session is None: return False
        payload = json.dumps({'operation': 'source_brightness', 'action': 'cycle',
                              'session_guard': {'session_id': session['session_id'],
                                                'generation': session['generation'],
                                                'expected_tick': session['tick']}},
                             separators=(',', ':')).encode()
        status = self.lib.mc_game_runtime_preferences_command_json_v1(
            self.handle, int(identity['generation']), payload, len(payload))
        if status == 16: return False  # Source palette is not ready for a change.
        self.check(status, 'source brightness')
        self.identity_value = self.identity()
        return True

    def tmap_pixels(self, outer, generation, tick, manifest):
        written = c.c_uint32()
        fn = self.lib.mc_game_runtime_tmap_pixels_copy_v1
        status = fn(self.handle, outer, generation, tick, None, 0, c.byref(written))
        if status != 10:
            self.check(status, 'size TMAP snapshot')
            raise RuntimeError('native TMAP size query did not return buffer-too-small')
        if not 2 <= written.value <= 16_000_000:
            raise RuntimeError('invalid native TMAP snapshot length')
        size = written.value
        packet = (c.c_uint8 * size)()
        self.check(fn(self.handle, outer, generation, tick, packet, size, c.byref(written)), 'copy TMAP snapshot')
        if written.value != size: raise RuntimeError('native TMAP snapshot length changed')
        return decode_tmap_pixels(bytes(packet), manifest)

    def control(self, action, saved):
        outer = int(self.identity_value["generation"])
        session = self.identity_value.get("session")
        generation = int(session["generation"]) if session else 0
        tick = int(session["tick"]) if session else 0
        if action in ("pause", "resume"):
            fn = self.lib.mc_game_runtime_pause_v1 if action == "pause" else self.lib.mc_game_runtime_resume_v1
            self.check(fn(self.handle, outer), action)
        elif action == "reset":
            self.check(self.lib.mc_game_session_reset_v1(self.handle, generation, tick), "reset")
        elif action == "map":
            self.check(self.lib.mc_game_runtime_toggle_icons_map_v1(self.handle, outer, generation, tick), "map")
        elif action == "save":
            length = c.c_uint32()
            fn = self.lib.mc_game_runtime_save_world_json_v1
            status = fn(self.handle, outer, generation, tick, None, 0, c.byref(length))
            if status != 10 or not 0 < length.value <= 64 * 1024 * 1024:
                self.check(status, "save size"); raise RuntimeError("invalid native save size")
            data = (c.c_ubyte * length.value)()
            self.check(fn(self.handle, outer, generation, tick, data, len(data), c.byref(length)), "save")
            saved = bytes(data[:length.value])
        elif action == "load":
            if not saved: raise ValueError("no game has been saved")
            if len(saved) > 64 * 1024 * 1024: raise ValueError("save exceeds size limit")
            header = json.loads(saved)
            if not isinstance(header, dict): raise ValueError("invalid saved game")
            new_handle = c.c_uint64()
            self.check(self.lib.mc_game_runtime_create_v1(c.byref(new_handle)), "create load runtime")
            try:
                if self.profile_path is not None:
                    install_profile(self, new_handle, self.profile_path)
                if self.return_media is not None:
                    self.install_return_media(new_handle)
                contract = header.get('save_contract')
                fn = (self.lib.mc_game_runtime_load_world_with_retained_packages_json_v1
                      if contract == 'magic-carpet-2-world-save/v1'
                      else self.lib.mc_game_runtime_load_replay_with_retained_packages_json_v1)
                self.check(fn(
                    new_handle, 1, self.handle, outer, 1, self.request, len(self.request), saved, len(saved)), "load")
                if self.expected_game_id is not None:
                    candidate = self.read_json(self.lib.mc_game_runtime_identity_json_v1, new_handle)
                    flow = candidate.get("active_runtime_flow") or {}
                    if flow.get("game_id") != self.expected_game_id:
                        raise ValueError("save game ID does not match selected manifest")
                self.bind_language(new_handle)
            except BaseException:
                self.check(self.lib.mc_game_runtime_destroy_v1(new_handle), "destroy failed load runtime")
                raise
            old = self.handle; self.handle = new_handle
            self.media_installed = self.return_media is not None
            self.check(self.lib.mc_game_runtime_destroy_v1(old), "destroy previous runtime")
        self.identity_value = self.identity()
        return saved

    def frame(self, sequence: int):
        ident = self.identity_value
        generation, tick = int(ident["session"]["generation"]), int(ident["session"]["tick"])
        # The generic campaign endpoint renders the current generation/tick,
        # including a first presentation after pause or a loaded replay. The
        # retained Day adapter alone enforces a sequential initial tick.
        query = FrameQuery(abi_version=2, struct_size=64, generation=generation, tick=tick,
                           presentation_revision=tick, viewport_width=320, viewport_height=200,
                           screen_stride=320, vga_resolution=1)
        generic = (c.c_ubyte * PIXELS)(); generic_info = GenericFrameInfo()
        self.check(self.lib.mc_native_campaign_presentation_frame_copy(
            self.handle, c.byref(query), generic, len(generic), None, 0, c.byref(generic_info), c.sizeof(generic_info)), "render campaign presentation")
        if (generic_info.abi_version, generic_info.struct_size, generic_info.generation, generic_info.tick,
                generic_info.width, generic_info.height, generic_info.stride, generic_info.index_bytes) != (
                2, 128, generation, tick, 320, 200, 320, PIXELS):
            raise RuntimeError("native generic presentation metadata mismatch")
        self.minimap_terrain = b"".join(bytes(generic[y * 320:y * 320 + 64]) for y in range(64))
        info = FrameInfo()
        self.check(self.lib.mc_native_campaign_day_indexed_frame_render(
            self.handle, generation, tick, c.byref(info), c.sizeof(info)), "render indexed world")
        if (info.abi, info.size, info.generation, info.tick, info.width, info.height, info.stride,
                info.index_bytes, info.palette_bytes) != (2, 152, generation, tick, 320, 200, 320, PIXELS, 768):
            raise RuntimeError("native indexed world metadata mismatch")
        indices, palette = (c.c_ubyte * PIXELS)(), (c.c_ubyte * 768)()
        index_count, palette_count = c.c_uint32(), c.c_uint32()
        self.check(self.lib.mc_native_campaign_day_indexed_frame_copy(
            self.handle, generation, tick, indices, len(indices), palette, len(palette),
            c.byref(index_count), c.byref(palette_count)), "copy indexed world")
        if bytes(generic) != bytes(indices) or generic_info.index_hash != info.index_hash:
            raise RuntimeError("generic and Day indexed frame disagree")
        scene, written, revision = (c.c_ubyte * PIXELS)(), c.c_uint32(), c.c_uint64()
        blur, exit_tables, sprites = c.c_ubyte(), c.c_ubyte(), c.c_ubyte()
        self.check(self.lib.mc_native_campaign_scene_frame_copy(
            self.handle, generation, tick, scene, len(scene), c.byref(written), c.byref(revision),
            c.byref(blur), c.byref(exit_tables), c.byref(sprites)), "copy source scene")
        if index_count.value != PIXELS or palette_count.value != 768 or written.value != PIXELS or sprites.value != 1 or blur.value > 2 or exit_tables.value > 1:
            raise RuntimeError("native scene is incomplete or lacks source sprites")
        flags = sprites.value | (blur.value << 1) | (exit_tables.value << 3)
        return HEADER.pack(b"MCF1", 1, HEADER.size, 320, 200, flags,
                           int(ident["generation"]), generation, tick, sequence, revision.value) + bytes(scene) + bytes(palette)

    def close(self):
        if self.handle.value:
            self.check(self.lib.mc_game_runtime_destroy_v1(self.handle), "destroy")
            self.handle.value = 0


NEUTRAL = {"longitudinal": "coast", "lateral": "neutral", "roll_axis": 0,
           "pitch_axis": 0, "cast_selected": False, "cast_left": False, "cast_right": False}


def validate_command(value):
    if not isinstance(value, dict) or not set(NEUTRAL) <= set(value) or set(value) - set(NEUTRAL) - {"steering_observation", "show_objective", "remove_castle_stage", "recover_player", "full_stop", "surrender_player", "cast_left_held", "cast_right_held"}:
        raise ValueError("invalid command fields")
    if value["longitudinal"] not in ("coast", "accelerate", "decelerate") or value["lateral"] not in ("neutral", "negative", "positive"):
        raise ValueError("invalid flight control")
    if any(type(value[k]) is not int or not -127 <= value[k] <= 127 for k in ("roll_axis", "pitch_axis")):
        raise ValueError("invalid flight axis")
    if "steering_observation" in value:
        axes = value["steering_observation"]
        if (not isinstance(axes, list) or len(axes) != 2 or
                any(type(bits) is not int or not 0 <= bits < 2**32 or
                    not -128 <= struct.unpack("<f", struct.pack("<I", bits))[0] <= 127 for bits in axes)):
            raise ValueError("invalid steering observation")
    if any(type(value.get(k, False)) is not bool for k in ("cast_selected", "cast_left", "cast_right", "cast_left_held", "cast_right_held")):
        raise ValueError("invalid casting control")
    if "show_objective" in value and type(value["show_objective"]) is not bool: raise ValueError("invalid objective control")
    if "remove_castle_stage" in value and type(value["remove_castle_stage"]) is not bool:
        raise ValueError("invalid Castle stage control")
    if "recover_player" in value and type(value["recover_player"]) is not bool:
        raise ValueError("invalid recovery control")
    if "full_stop" in value and type(value["full_stop"]) is not bool:
        raise ValueError("invalid full stop control")
    if "surrender_player" in value and type(value["surrender_player"]) is not bool:
        raise ValueError("invalid surrender control")
    return dict(value)


def menu_turn(command, extra, elapsed):
    """Hold steering through the menu without forwarding or consuming clicks."""
    steering = {key: command[key] for key in ("roll_axis", "pitch_axis", "steering_observation") if key in command}
    return {**NEUTRAL, **steering, **extra, "elapsed_centiseconds": elapsed}


def recenter(command):
    command.update(roll_axis=0, pitch_axis=0)
    command.pop("steering_observation", None)


def selected_cast_or_recovery(native, command):
    """Resolve explicit recovery and legacy selected-cast input at the live player."""
    # PlayerInput's Backspace action 39 overwrites an earlier action in the
    # same source input pass, including recovery and Castle-stage removal.
    if command.get('full_stop'):
        return dict({key: value for key, value in command.items() if key not in ("cast_left_held", "cast_right_held")},
                    cast_selected=False, recover_player=False, remove_castle_stage=False)
    if not command['cast_selected'] and not command.get('recover_player'):
        return command
    _, generation, tick = native.counters()
    hud = read_hud(native.lib, native.handle.value, generation, tick)
    if hud['local_player_life'] >= 0:
        return dict(command, recover_player=False) if command.get('recover_player') else command
    # Native applies the source action-3 admission at the command boundary.
    return dict(command, cast_selected=False, recover_player=True)


def pose_from_observation(packet):
    # MCPO v5: skip the three length-prefixed identity strings to reach the
    # fixed source player pose. Reject unknown versions instead of guessing.
    if struct.unpack_from("<I", packet, 4)[0] != 5: raise RuntimeError("unsupported native MCPO version")
    offset = 12 + 8 + 8 + 1
    for _ in range(3):
        size = struct.unpack_from("<I", packet, offset)[0]
        offset += 4 + size
        if offset > len(packet): raise RuntimeError("truncated MCPO identity")
    offset += 4 * 8 + 3 * 8
    x, y, z, yaw, display_pitch, effective_pitch, roll = struct.unpack_from("<HHhhhhh", packet, offset)
    return {"x": x, "y": y, "z": z, "yaw": yaw, "display_pitch": display_pitch,
            "effective_pitch": effective_pitch, "roll": roll}


def menu_from_observation(packet):
    offset = 12 + 8 + 8 + 1
    for _ in range(3):
        size = struct.unpack_from("<I", packet, offset)[0]
        offset += 4 + size
        if offset > len(packet): raise RuntimeError("truncated MCPO identity")
    offset += 4 * 8 + 3 * 8 + 14 + 6 + 16
    present = packet[offset]
    if present == 0: return None
    if present != 1: raise RuntimeError("invalid MCPO menu option")
    action, admitted, map_open, spells_open, info_open = struct.unpack_from("<5B", packet, offset + 1)
    return {"action": action, "admitted": bool(admitted), "map_open": bool(map_open),
            "spells_open": bool(spells_open), "player_information_open": bool(info_open)}


def return_to_title_from_observation(packet):
    if struct.unpack_from("<I", packet, 4)[0] != 5: raise RuntimeError("unsupported native MCPO version")
    offset = 12 + 8 + 8 + 1
    for _ in range(3):
        size = struct.unpack_from("<I", packet, offset)[0]
        offset += 4 + size
        if offset > len(packet): raise RuntimeError("truncated MCPO identity")
    offset += 4 * 8 + 3 * 8 + 14 + 6 + 16
    present = packet[offset]
    if present not in (0, 1): raise RuntimeError("invalid MCPO menu option")
    value = packet[offset + 1 + 13 * present]
    if value not in (0, 1): raise RuntimeError("invalid MCPO return flag")
    return bool(value)


def camera_from_observation(packet):
    """Walk MCPO v5's variable scoreboard and notifications to its source camera."""
    if struct.unpack_from('<I', packet, 4)[0] != 5: raise RuntimeError('unsupported native MCPO version')
    offset = 29
    def string_end(position):
        length = struct.unpack_from('<I', packet, position)[0]
        end = position + 4 + length
        if end > len(packet): raise RuntimeError('truncated MCPO string')
        return end
    for _ in range(3): offset = string_end(offset)
    offset += 7 * 8 + 14 + 6 + 16
    present = packet[offset]; offset += 1
    if present == 1: offset += 13
    elif present != 0: raise RuntimeError('invalid MCPO menu option')
    offset += 1  # return-to-title
    count = struct.unpack_from('<I', packet, offset)[0]; offset += 4
    if count > len(packet) // 27: raise RuntimeError('invalid MCPO scoreboard count')
    for _ in range(count):
        offset = string_end(offset + 1) + 2 + 4 + 16
    present = packet[offset]; offset += 1
    if present == 1: offset = string_end(offset)
    elif present != 0: raise RuntimeError('invalid MCPO scoreboard option')
    count = struct.unpack_from('<I', packet, offset)[0]; offset += 4
    if count > len(packet) // 19: raise RuntimeError('invalid MCPO notification count')
    for _ in range(count):
        offset = string_end(offset + 9)
        offset = string_end(offset) + 2
    offset += 3  # wall contact and immobilization
    x, y, z, yaw, pitch, roll, fov = struct.unpack_from('<HHhhhhh', packet, offset)
    return {'x': x, 'y': y, 'z': z, 'yaw': yaw, 'pitch': pitch, 'roll': roll, 'fov': fov}


class EntityClassReader:
    """Read active {entity_index: (class_id, model)} from the authoritative entity table."""
    LIMIT = 65536

    def __init__(self, native):
        self.native = native
        lib = native.lib
        self.count_fn = getattr(lib, "mc_native_campaign_entity_count", None)
        self.copy_fn = getattr(lib, "mc_native_campaign_entities_copy", None)
        if self.count_fn is not None and self.copy_fn is not None:
            self.count_fn.argtypes = [c.c_uint64, c.c_void_p]
            self.copy_fn.argtypes = [c.c_uint64, c.c_uint32, c.c_void_p, c.c_uint32, c.c_uint32, c.c_void_p]
            self.count_fn.restype = self.copy_fn.restype = c.c_int32
        self.buffer = (CampaignEntity * 4096)()

    def read(self) -> dict[int, tuple[int, int]] | None:
        if self.count_fn is None or self.copy_fn is None:
            return None
        try:
            count = c.c_uint32()
            self.native.check(self.count_fn(self.native.handle, c.byref(count)), "entity class count")
            total = int(count.value)
            if total == 0 or total > self.LIMIT:
                return {}
            if total > len(self.buffer):
                self.buffer = (CampaignEntity * total)()
            written = c.c_uint32()
            self.native.check(
                self.copy_fn(self.native.handle, 0, self.buffer, total, c.sizeof(CampaignEntity), c.byref(written)),
                "entity class copy",
            )
            result = {}
            for i in range(int(written.value)):
                row = self.buffer[i]
                if row.active:
                    result[int(row.entity_index)] = (int(row.class_id), int(row.model))
            return result
        except (AttributeError, RuntimeError, ValueError):
            return None


class PingAim:
    """Pick a presentation target along the center of the source viewport."""
    def __init__(self, native):
        self.native = native
        self.rows = (EntityPresentation * 65536)()
        self.heights = (c.c_uint8 * 65536)()
        self.copy_rows = native.lib.mc_native_campaign_world_entity_presentations_copy
        self.copy_rows.argtypes = [c.c_uint64, c.c_uint64, c.c_uint64, c.c_int16, c.c_void_p,
                                   c.c_uint32, c.c_uint32, c.c_void_p]
        self.copy_rows.restype = c.c_int32
        self.copy_heights = native.lib.mc_native_campaign_terrain_plane_copy_u8
        self.copy_heights.argtypes = [c.c_uint64, c.c_uint64, c.c_uint32, c.c_void_p, c.c_uint32, c.c_void_p]
        self.copy_heights.restype = c.c_int32

    def read(
        self,
        generation,
        tick,
        camera,
        viewport,
        state,
        geometry_rows,
        terrain,
        entity_classes=None,
        wizard_entities=None,
        allied_sim_slots=None,
    ):
        pose = state["player_pose"]
        player = {"targetX": pose["x"], "targetY": pose["y"]}
        if state["hud"]["local_player_life"] < 0:
            return dict(player, kind="downed")
        if terrain is None:
            count = c.c_uint32()
            self.native.check(self.copy_rows(self.native.handle, generation, tick, camera["yaw"], self.rows,
                                           len(self.rows), c.sizeof(EntityPresentation), c.byref(count)), "ping sprites")
            if count.value > len(self.rows):
                raise ValueError("invalid ping sprite count")
            rows = self.rows[:count.value]
            self.native.check(self.copy_heights(self.native.handle, generation, 1, self.heights,
                                              len(self.heights), c.byref(count)), "ping terrain")
            if count.value != len(self.heights):
                raise ValueError("invalid ping terrain extent")
            heights = self.heights
        else:
            rows = (EntityPresentation * (len(geometry_rows) // c.sizeof(EntityPresentation))).from_buffer_copy(geometry_rows)
            heights = memoryview(terrain)[65536:131072]

        # Undo the source projection's pitch offset at screen center. Roll
        # rotates both the projected view and this offset, so it cancels here.
        width, height = 320 * viewport // 40, 200 * viewport // 40
        scale = max(1, (7 * int(math.hypot(width, height)) * camera["fov"]) >> 11)
        slope = -((camera["pitch"] * width) >> 8) / scale
        yaw = camera["yaw"] * math.pi / 1024
        sin_yaw, cos_yaw = math.sin(yaw), math.cos(yaw)
        origin_x, origin_y, origin_z = camera["x"], camera["y"], camera["z"]

        def along_ray(depth):
            return (int(origin_x + depth * sin_yaw) & 65535,
                    int(origin_y - depth * cos_yaw) & 65535)

        best = 5120
        target = dict(player, kind="sky")
        for depth in range(64, best + 1, 64):
            x, y = along_ray(depth)
            altitude = heights[(y >> 8) * 256 + (x >> 8)] * 32
            if origin_z + depth * slope <= altitude:
                best = depth
                target = {"kind": "ground", "targetX": x, "targetY": y}
                break
        entities = state["minimap"]["entities"]
        help_selectors = (entities.help_selectors() if isinstance(entities, MinimapRows) else
                          {row["subject_entity_index"]: row["help_selector"] for row in entities})
        local_entity = state["hud"]["local_player_entity_index"]
        allied_slots = set(allied_sim_slots) if allied_sim_slots is not None else {0}
        wizard_by_entity = {}
        if wizard_entities:
            for wiz in wizard_entities:
                ent = wiz.get("entity")
                if ent:
                    wizard_by_entity[int(ent)] = wiz

        # Allow a modest depth margin past the ground intersection so ground-standing
        # units (e.g. archers) are not occluded by the terrain tile beneath them.
        sprite_best = best + 256
        sprite_hit = None
        neutral_best = best + 256
        neutral_hit = None
        for row in rows:
            ent_idx = int(row.entity_index)
            if ent_idx == local_entity or row.draw_order == 0xffffffff:
                continue
            help_sel = help_selectors.get(ent_idx)
            cls_model = entity_classes.get(ent_idx) if entity_classes else None
            kind = None
            wiz = wizard_by_entity.get(ent_idx)
            if wiz is not None:
                if wiz.get("source_slot") in allied_slots:
                    continue
                life = wiz.get("life")
                if life is None or life >= 0:
                    kind = "enemy"
            elif cls_model is not None:
                class_id, model = cls_model
                if class_id == CLASS_WORLD_OBJECT and model in MANA_SPHERE_MODELS:
                    if help_sel == 18 or ent_idx not in help_selectors:
                        kind = "ground"
                elif class_id == CLASS_WORLD_OBJECT and model == MODEL_HOUSE:
                    kind = "sky"
                elif class_id == CLASS_WIZARD_OR_CASTLE and model in (MODEL_CASTLE, MODEL_BALLOON):
                    kind = "castle" if (model == MODEL_CASTLE and help_sel == 24) else "sky"
                elif class_id == CLASS_CREATURE:
                    if model in PASSIVE_CREATURE_MODELS:
                        kind = "sky"
                    elif help_sel == 19:
                        kind = "enemy"
            else:
                if row.render_mode == 21 and row.base_tmap in (58, 67):
                    if help_sel == 18 or ent_idx not in help_selectors:
                        kind = "ground"
                elif help_sel == 18:
                    kind = "ground"
                elif help_sel == 24:
                    kind = "castle"
                elif help_sel in (21, 25):
                    kind = "sky"
                elif help_sel == 19:
                    if (
                        row.render_parameter_index == GOAT_RENDER_PARAMETER_INDEX
                        or row.base_tmap == GOAT_BASE_TMAP
                    ):
                        kind = "sky"
                    else:
                        kind = "enemy"
            if kind is None:
                continue
            dx = (row.x - origin_x + 32768) % 65536 - 32768
            dy = (row.y - origin_y + 32768) % 65536 - 32768
            depth = dx * sin_yaw - dy * cos_yaw
            side = dx * cos_yaw + dy * sin_yaw
            ray_z = origin_z + depth * slope
            if kind == "sky":
                half_width = max(48.0, row.logical_height * 0.35)
                if (
                    64 < depth <= neutral_best
                    and abs(side) <= half_width
                    and row.z - 32 <= ray_z <= row.z + row.logical_height + 48
                ):
                    neutral_best = depth
                    neutral_hit = dict(player, kind="sky")
            else:
                half_width = max(96.0, row.logical_height * 0.75, depth * 0.06)
                if (
                    64 < depth <= sprite_best
                    and abs(side) <= half_width
                    and row.z - 64 <= ray_z <= row.z + row.logical_height + 96
                ):
                    sprite_best = depth
                    sprite_hit = {"kind": kind, "targetX": row.x, "targetY": row.y}
        if sprite_hit is not None:
            return sprite_hit
        if neutral_hit is not None:
            return neutral_hit
        return target


def room_resource(hint, packages, arenas, demo):
    """Best guess for static artwork. Never select a simulation or a seat here."""
    if not hint or not re.fullmatch(r"[0-9]{1,3}/[1-4]", hint):
        return None
    number, seats = map(int, hint.split("/"))
    if 1 <= number <= min(len(packages), 5 if demo else 25):
        return packages[number - 1]
    for info, resources in arenas.values():
        if number == info["source_index"]:
            return resources.get(seats)
    return None


def flight_artwork(resource, help_cache, hud_cache):
    from original_world_assets import OriginalWorldAssets
    hud = OriginalAssets.from_package(resource, help_cache=help_cache, hud_cache=hud_cache)
    world = OriginalWorldAssets.from_package(resource, hud_cache=hud_cache)
    return resource, hud, world


class RoomArtwork:
    """One speculative, immutable HUD and landscape per room."""
    def __init__(self, resource, help_cache, hud_cache):
        self.resource = resource
        self.token = secrets.token_hex(12)
        reader = ThreadPoolExecutor(max_workers=1)
        self.art = reader.submit(flight_artwork, resource, help_cache, hud_cache)
        reader.shutdown(wait=False)
        # A small package header is enough to start the procedural texture
        # workers while the larger terrain and HUD are still being read.
        try:
            header = json.loads((Path(resource["package_dir"]) / "manifest.json").read_bytes())
            self.map_type = header["level"]["map_type"]["id"]
        except (KeyError, OSError, TypeError, ValueError):
            self.map_type = None

    def matches(self, resource, hud, world):
        if self.resource is not resource or not self.art.done() or self.art.exception():
            return False
        _, loaded_hud, loaded_world = self.art.result()
        return loaded_hud is hud and loaded_world is world


def display_assets(bridge, token, *, landscape):
    # Keep the pair together across the lobby-to-flight handoff. Never wait
    # for file I/O with the simulation lock held or serve another revision.
    with bridge.lock:
        preview = bridge.preview
        if not token or token == bridge.world_token:
            assets = getattr(bridge, "world_assets", None) if landscape else bridge.assets
            return assets, bridge.asset_revision
    if preview and token == preview.token:
        try:
            _, hud, world = preview.art.result(timeout=10)
            return (world if landscape else hud), token
        except Exception:
            pass  # The active session can still retry the normal read.
    return None, None


def active_package(packages, native, *, pending=False):
    """Resolve the guarded native destination, never a client-supplied path."""
    presentation = (native.lib.mc_game_runtime_loading_presentation_json_v1 if pending
                    else native.lib.mc_game_runtime_active_entry_presentation_json_v1)
    binding = native.read_json(presentation, native.handle, int(native.identity_value['generation']))['value']
    source_hash = binding['source_package_sha256']
    matches = []
    for package in packages:
        manifest = json.loads((Path(package["package_dir"]) / "manifest.json").read_bytes())
        if manifest["package_sha256"] == source_hash:
            matches.append(package)
    if len(matches) != 1:
        raise ValueError("active session must match one supplied campaign package")
    return matches[0]


def multiplayer_resource(directory, level, gameplay, inspect, count=None, *, installed=False):
    package, environment = directory / "package", directory / "environment"
    try:
        manifest = json.loads((package / "manifest.json").read_bytes())
        profile = json.loads((environment / "materials/descriptor.json").read_bytes())["profile"]
        if (manifest["schema"] != "mc2-owner-campaign-package/v4"
                or manifest["level"] != {k: level[k] for k in ("external", "internal", "map_type")}
                or profile["campaign_package_sha256"] != manifest["package_sha256"]
                or profile["map_type"] != level["map_type"]
                or not (environment / "manifest.json").is_file()):
            return None
        if count is not None:
            with (package / "runtime.bin").open("rb") as reset:
                header = reset.read(20)
            if header[:4] != b"MCR1" or len(header) != 20 or int.from_bytes(header[18:20], "little") != count:
                return None
        if installed:
            # Install and Verify check every roster. Opening a match bootstraps
            # the chosen package in Rust again before any player is admitted.
            if not (package / "campaign-definition.json").is_file():
                return None
        elif not ((native := inspect(package)).get("runtime_preflight") is True
                  and native["level_id"] == level["level_id"]):
            return None
        presentation = directory / "presentation"
        resource = {"package_dir": str(package), "owner_cache_path": str(environment),
                    "presentation_cache_path": str(presentation if presentation.is_dir() else environment)}
        if gameplay:
            resource["gameplay_cache_path"] = gameplay
        return resource
    except (OSError, ValueError, RuntimeError, KeyError, TypeError):
        return None


def discover_multiplayer_maps(packages, inspect, *, installed=False):
    """Verify installed network records separately from the campaign menu."""
    roots = {Path(row["package_dir"]).resolve().parent.parent for row in packages}
    gameplay = {Path(row["package_dir"]).resolve().parent.parent: row["gameplay_cache_path"]
                for row in packages if row.get("gameplay_cache_path")}
    found = {}
    for campaign in sorted(roots):
        if campaign.name != "campaign":
            continue
        for directory in sorted((campaign.parent / "multiplayer").glob("level.*")):
            package = directory / "package"
            source = directory if (directory / "authored-level.bin").is_file() else package
            try:
                level = inspect(source)
            except (OSError, RuntimeError, ValueError):
                continue
            level.pop("runtime_preflight", None)
            level_id = level["level_id"]
            if level_id != directory.name or level_id in found:
                continue
            rosters = directory / "rosters"
            if rosters.is_dir():
                resources = {n: multiplayer_resource(rosters / str(n), level, gameplay.get(campaign), inspect, n,
                                                     installed=installed)
                             for n in (2, 3, 4)}
            else:
                legacy = multiplayer_resource(directory, level, gameplay.get(campaign), inspect)
                resources = dict.fromkeys((2, 3, 4), legacy)
            name = level_id.rsplit(".", 1)[-1].replace("_", " ").title()
            found[level_id] = dict(level, name=name, min_players=2, max_players=4,
                                   playable=all(resources.values())), resources
    return dict(sorted(found.items(), key=lambda item: item[1][0]["source_index"]))


def rival_pilot_commands(pilot, tick, poses, humans, lives, intel):
    commands = {}
    all_poses = {**humans, **poses}
    for slot, pose in poses.items():
        rivals = [
            {"kind": "rival", "x": row[0], "y": row[1], "z": row[2]}
            for opponent, row in all_poses.items() if slot != opponent and lives.get(opponent, 0) >= 0
        ]
        enemies = rivals + list(intel.get("enemies", []))
        if enemies:
            target = min(enemies, key=lambda row: wrap_delta(row["x"], pose[0]) ** 2
                                                   + wrap_delta(row["y"], pose[1]) ** 2)
            order = {"order": "attack", "targetX": target["x"], "targetY": target["y"]}
        else:
            order = None
        commands[slot] = pilot.compute_command(
            slot, tick, pose, pose, enemies, order, life=lives.get(slot),
            terrain_heights=intel.get("terrain_heights"),
        )
    return commands


class Bridge:
    # Offline renderers can require a publication after every turn.
    geometry_turn_limit = 3

    def __init__(self, library, packages, save_path=None, renderer="indexed", modern=False,
                 replay_path=None, help_cache=None, speech_cache=None, profile_path=None,
                 start_at_title=False, start_at_intro=False, expected_game_id=None, media_cache=None,
                 voxel_seed=None, voxels=False, desktop_frontend=False, title_music_path=None, hud_cache=None,
                 mc2_demo=False):
        self.library, self.packages = library, packages
        self.mc2_demo = mc2_demo
        self.multiplayer_maps = {}
        if renderer not in ("indexed", "geometry"): raise ValueError("invalid renderer")
        self.renderer = renderer
        if modern and renderer != 'geometry': raise ValueError('modern observations require geometry renderer')
        self.modern = modern
        if (voxels or voxel_seed is not None) and renderer != 'geometry': raise ValueError('voxels require geometry renderer')
        self.desktop_frontend = desktop_frontend
        self.voxel_seed = voxel_seed
        self.voxels = voxels or voxel_seed is not None
        self.replay_path = replay_path
        self.start_at_title = start_at_title
        self.start_at_intro = start_at_intro
        self.profile_path = profile_path
        self.help_cache = help_cache
        self.hud_cache = hud_cache
        self.speech_cache = speech_cache or INSTALLED_FRONTEND / 'speech'
        self.media_cache = media_cache or MEDIA_CACHE
        self.title_music_path = title_music_path or self.media_cache / "audio/music-4.wav"
        self.expected_game_id = expected_game_id
        self.ai = ai_selection("", "classic", 0)
        self.ping = None
        self.level_id = None
        self.save_path = save_path
        self.slots = NamedSaveSlots(save_path.parent / f"{save_path.stem}-slots") if save_path else None
        self.has_save = bool(save_path and save_path.is_file())
        self.items = queue.Queue(maxsize=128)
        self.lock = threading.Lock()
        self.pub_cond = threading.Condition(self.lock)
        self.publications = deque(maxlen=32 if renderer == "geometry" else 8)
        self.coop = None
        self.slot_publications = {}
        self.slot_sequences = {}
        self.slot_last = {}
        self.ready = False; self.error = None; self.running = False; self.paused = False
        self.preview = None
        self.world_token = None
        self.next_sequence = 0; self.last_reply = None; self.last_request = None
        self.last_contact = time.monotonic(); self.stop = threading.Event()
        self.assets = None
        self.gameplay_samples = None
        self.music_asset = None
        self.music_error = None
        self.speech_segments = {}
        self.speech_error = None
        self.speech_enabled = None
        self.preference_keys = []
        self.media = None; self.media_view = None
        self.can_play_intro = False
        self.settings = None
        self.phase = "loading"; self.campaign_menu = None; self.asset_revision = 0
        self.can_refresh_assets = False
        self.modern_error = None
        self.thread = threading.Thread(target=self.run, name="original-native-owner", daemon=True)
        self.thread.start()

    def status(self, slot=None):
        with self.lock:
            seq = self.next_sequence
            if self.coop is not None and slot is not None and slot in self.slot_sequences:
                seq = self.slot_sequences[slot]
            return {"native_frontend": self.desktop_frontend, "ready": self.ready, "error": self.error, "running": self.running,
                    "paused": self.paused, "has_save": self.has_save, "next_sequence": seq,
                    "tmap_receipt_sequence": True,
                    "renderer": self.renderer, "modern_error": self.modern_error, "level_id": self.level_id,
                    "phase": self.phase, "campaign_menu": self.campaign_menu, "asset_revision": self.asset_revision,
                    "can_refresh_assets": self.can_refresh_assets, "media": self.media_view,
                    "speech_available": self.speech_error is None, "speech_error": self.speech_error,
                    "speech_enabled": self.speech_enabled, "preference_keys": self.preference_keys,
                    "music_error": self.music_error, "settings": self.settings,
                    "can_play_intro": self.can_play_intro,
                    "coop": dict(self.coop) if self.coop else None,
                    "room_preview": self.preview.token if self.preview else None,
                    "room_map_type": self.preview.map_type if self.preview else None,
                    "world_token": self.world_token,
                    "multiplayer_maps": [row for row, _ in self.multiplayer_maps.values()],
                    "ai": dict(self.ai, ping=self.ping),
                    "save_slots": self.slots.list_slots() if self.slots else []}

    def _pubs_for_slot(self, slot=None):
        if self.coop is not None and slot is not None and slot in self.slot_publications:
            return self.slot_publications[slot]
        return self.publications

    def wait_publication(self, after, generation, timeout=0.055, slot=None):
        """Block briefly until a publication newer than (after, generation) arrives."""
        deadline = time.monotonic() + timeout
        with self.pub_cond:
            while True:
                pubs = self._pubs_for_slot(slot)
                pub = pubs[-1] if pubs else None
                if pub is None:
                    return None
                seq, _, state, *_ = pub
                if seq != after or state["runtime_generation"] != generation or not self.running or self.paused:
                    return pub
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    return pub
                self.pub_cond.wait(remaining)

    def publication(self, sequence=None, slot=None):
        with self.lock:
            pubs = self._pubs_for_slot(slot)
            if sequence is None: return pubs[-1] if pubs else None
            return next((p for p in pubs if p[0] == sequence), None)

    def owner_media(self):
        with self.lock:
            if self.media is None:
                self.media = OriginalMedia(self.media_cache)
            return self.media

    def request(self, value):
        done = queue.Queue(maxsize=1)
        self.last_contact = time.monotonic()
        self.items.put((value, done), timeout=1)
        loads_package = value.get('kind') == 'coop_start' or (
            value.get('kind') == 'control' and value.get('action') in (
                'load', 'load_slot', 'start_mission', 'refresh_assets', 'debug_warp',
            )
        )
        deadline = time.monotonic() + (180 if loads_package else 30)
        while True:
            try:
                ok, result = done.get(timeout=.1); break
            except queue.Empty:
                if self.error and not self.thread.is_alive(): raise ValueError(self.error)
                if time.monotonic() >= deadline: raise ValueError("request timeout")
        if not ok: raise ValueError(result)
        return result

    def run(self):
        native = frontend = campaign_native = None
        try:
            native = Native(self.library, self.packages, self.profile_path, self.start_at_title, self.expected_game_id)
            campaign_native = native
            self.multiplayer_maps = discover_multiplayer_maps(
                self.packages, native.multiplayer_level_info, installed=native.installed_environment)
            resource = room_resource(os.getenv("MC2_ROOM_PREVIEW"), self.packages, self.multiplayer_maps, self.mc2_demo)
            if resource is not None:
                self.preview = RoomArtwork(resource, self.help_cache, self.hud_cache)
            active_resources = self.packages
            music_clock = CampaignMusicClock(native)
            gameplay_audio = GameplayJournal(native)
            effects = CampaignEffects(native)
            try:
                speech = SpeechJournal(SpeechCache(self.speech_cache))
            except (OSError, ValueError, KeyError, TypeError) as exc:
                speech = SpeechJournal(None)
                speech.error = f'{type(exc).__name__}: {exc}'
            self.speech_error = speech.error
            menu_cache = self.help_cache or INSTALLED_FRONTEND / "menu"
            if self.desktop_frontend:
                native.return_media = self.owner_media().catalog
                from original_desktop_ui import DesktopFrontend
                frontend = DesktopFrontend(native, PRIVATE / "generated", self.profile_path, menu_cache, self.packages,
                                           self.title_music_path, self.speech_cache, self.media_cache,
                                           self.hud_cache or INSTALLED_FRONTEND / "hud")
            language_root = menu_cache / "language"
            if self.help_cache is not None or language_root.is_dir():
                native.language_cache = language_root.resolve(strict=True)
            if self.replay_path is not None:
                native.control("load", self.replay_path.read_bytes())
                self.paused = native.identity_value["mode"] == "paused"
            else:
                native.bind_language(native.handle)
                native.identity_value = native.identity()
            package = None
            world = None
            modern = None
            voxels = None
            command, saved, sequence = dict(NEUTRAL), None, 0
            coop_commands = {}
            coop_pending = {}
            coop_menu_states = {}
            wingman_pilot = None
            wingman_intel = None
            wingman_poses = {}
            wingman_lives = {}
            wingman_obs_tick = -1
            solo_launch_grace_until = 0.0
            def clear_coop_state():
                nonlocal wingman_pilot, wingman_intel, wingman_obs_tick
                wingman_pilot = None
                wingman_intel = None
                wingman_poses.clear()
                wingman_lives.clear()
                wingman_obs_tick = -1
                coop_commands.clear()
                coop_pending.clear()
                coop_menu_states.clear()
                with self.lock:
                    self.coop = None
                    self.slot_publications.clear()
                    self.slot_sequences.clear()
                    self.slot_last.clear()
            # A geometry frame must actually be drawn before its source turn
            # can be serviced. Controls that consume a turn wait in order at
            # this boundary; their HTTP replies do not block the draw receipt.
            pending_steps = deque()
            draw_boundary, draw_ready, draw_wait_started = None, False, None
            epoch = 0
            deadline = time.monotonic()
            timescale = 1.0
            menu_state = None
            ping_generation = None
            ping_aim = None
            entity_class_reader = EntityClassReader(native)
            frame_remainder = 0
            def elapsed_centiseconds():
                nonlocal frame_remainder
                # Source time advances per submitted 30 Hz frame, including
                # exit cinematics whose gameplay tick deliberately freezes.
                elapsed, frame_remainder = divmod(frame_remainder + 100, 30)
                return elapsed
            def step(turn):
                before = (native.identity_value.get('player_preferences') or {}).get('assistance_sequence')
                native.step(turn)
                after = (native.identity_value.get('player_preferences') or {}).get('assistance_sequence')
                if turn.get("full_stop") or before != after:
                    recenter(command)
                if self.music_asset is not None and native.identity_value.get('session') is not None:
                    music_clock.after_step()
            def use_runtime(selected, resources):
                nonlocal native, active_resources, music_clock, gameplay_audio, effects, entity_class_reader, ping_aim
                native, active_resources = selected, resources
                music_clock = CampaignMusicClock(native)
                gameplay_audio = GameplayJournal(native)
                effects = CampaignEffects(native)
                entity_class_reader = EntityClassReader(native)
                ping_aim = None

            def update_phase():
                nonlocal ping_generation
                if native is not campaign_native and native.identity_value["mode"] == "title":
                    native.close()
                    use_runtime(campaign_native, self.packages)
                identity = native.identity_value
                if (identity["mode"] == "title" and self.phase not in ("title", "media")
                        and native.media_installed):
                    # Dispatch the source's pending Title entry after leaving the map or gameplay.
                    native.media_command({'operation': 'frame', 'elapsed_us': 0, 'input': False, 'escape': False})
                    identity = native.identity_value
                menu = identity.get("campaign_menu")
                media = identity.get("frontend_media")
                pending_media = media and ((media.get("campaign_return") or {}).get("blocking") or
                                           (identity["mode"] == "title" and not media.get("error") and
                                            (media["active"] or media["clear_input"])))
                phase = "media" if pending_media else (menu.get("phase") if menu else identity["mode"])
                if media and self.media:
                    media = dict(media)
                    media['actions'] = [dict(action, audio_index=self.media.audio_index(action.get('asset_path')))
                                        for action in media.get('actions', [])]
                with self.lock:
                    session = identity.get("session")
                    generation = (identity["generation"], session["generation"]) if session else None
                    if generation != ping_generation:
                        self.ping = None
                        ping_generation = generation
                    self.phase = phase
                    self.campaign_menu = menu
                    self.media_view = media if pending_media else None
                    self.can_play_intro = phase == "title" and not native.media_installed
                    self.settings = browser_settings(identity)
                    self.preference_keys = list((identity.get("player_preferences") or {}).get("preferences", {}).get("keys") or [])
                    if identity.get("session") is not None:
                        self.level_id = identity["active_runtime_flow"]["bound_level_id"]
                    if identity.get("session") is None:
                        self.publications.clear()
                    self.pub_cond.notify_all()

            def read_flight_assets(resource):
                preview = self.preview
                if preview and preview.resource is resource:
                    try:
                        return preview.art.result()
                    except Exception:
                        pass  # Retry the normal guarded read at launch.
                return flight_artwork(resource, self.help_cache, self.hud_cache)

            def open_campaign_flight():
                # Only file reads and presentation decoding can leave the owner
                # thread. Rust validates the same destination while they run.
                target = active_package(active_resources, native, pending=True)
                with ThreadPoolExecutor(max_workers=1) as reader:
                    assets = reader.submit(read_flight_assets, target)
                    native.open_pending()
                    native.bind_language(native.handle)
                    native.identity_value = native.identity()
                    return assets.result()

            def open_arena(resource, level_id, total_slots, ff_mode):
                # The roster determines the exact package. Decode its presentation
                # while Rust opens and validates it on the simulation owner thread.
                with ThreadPoolExecutor(max_workers=1) as reader:
                    assets = reader.submit(read_flight_assets, resource) if self.renderer == "geometry" else None
                    selected = Native(self.library, [resource], self.profile_path)
                    try:
                        if selected.identity_value["active_runtime_flow"]["bound_level_id"] != level_id:
                            raise ValueError("network package has a different native level identity")
                        selected.language_cache = campaign_native.language_cache
                        selected.bind_language(selected.handle)
                        selected.identity_value = selected.identity()
                        slots = selected.configure_coop(total_slots, ff_mode) if total_slots > 1 else None
                        return selected, slots, assets.result() if assets else None
                    except BaseException:
                        selected.close()
                        raise

            def bind_package(prepared=None):
                nonlocal package, world, modern, voxels, menu_state, epoch, draw_boundary, draw_ready, draw_wait_started, deadline
                # Resolve from the guarded native session binding, never a client path.
                current = active_package(active_resources, native)
                if prepared is not None:
                    target, assets, new_world_assets = prepared
                    if current is not target or self.renderer != "geometry":
                        raise ValueError("prepared assets do not match the active campaign")
                elif self.renderer == "geometry":
                    _, assets, new_world_assets = read_flight_assets(current)
                else:
                    assets = OriginalAssets.from_package(current, help_cache=self.help_cache, hud_cache=self.hud_cache)
                    new_world_assets = None
                samples = GameplaySamples(current)
                music_clock.reset()
                music_asset, music_error = None, None
                if not self.modern:
                    try:
                        candidate = CampaignMusicAsset(current)
                        music_state = music_clock.state()
                        if music_state is None or music_state.track != candidate.track:
                            raise ValueError('native campaign music is not bound to this source track')
                        music_asset = candidate
                    except (OSError, ValueError, KeyError, RuntimeError) as exc:
                        music_error = str(exc)
                new_world = OriginalWorld(native) if self.renderer == "geometry" else None
                if new_world and world:
                    new_world.revision = world.revision
                if new_world and len(new_world_assets.palette) != 768:
                    raise RuntimeError("invalid source palette")
                new_modern = None
                if new_world and self.modern:
                    try: new_modern = ModernWorld(native)
                    except (AttributeError, RuntimeError) as exc: self.modern_error = str(exc)
                new_voxels = OriginalVoxels(native) if self.voxels else None
                if new_voxels:
                    _, gen, tick = native.counters()
                    voxel_state = new_voxels.state(gen, tick)
                    level = native.identity_value['active_runtime_flow']['bound_level_id']
                    if not voxel_state.enabled and level == 'level.magic_carpet_2.night_spire' and native.identity_value['mode'] == 'playing':
                        _, planes, _, _ = new_world.read(gen, tick, 0, epoch + 1)
                        if self.voxel_seed is None:
                            new_voxels.enable_current(current, planes[65536:131072], gen, tick)
                        else:
                            new_voxels.enable_seed(self.voxel_seed, planes[65536:131072], gen, tick)
                        native.identity_value = native.identity()
                package, world, modern = current, new_world, new_modern
                voxels = new_voxels
                epoch += 1; menu_state = None
                draw_boundary, draw_ready, draw_wait_started = None, False, None
                deadline = time.monotonic()
                gameplay_audio.reset()
                effects.reset(); speech.reset()
                with self.lock:
                    self.publications.clear()
                    self.assets = assets
                    self.gameplay_samples = samples
                    self.music_asset = music_asset
                    self.music_error = music_error
                    self.speech_segments = {}
                    self.world_assets = new_world_assets
                    preview = self.preview
                    self.world_token = preview.token if preview and preview.matches(current, assets, new_world_assets) else None
                    self.preview = None
                    self.level_id = native.identity_value["active_runtime_flow"]["bound_level_id"]
                    self.asset_revision += 1
                    self.ping = None

            def finish_if_ready(observation=None):
                nonlocal command, frame_remainder
                # The source can request the ordinary Title boundary after an
                # input other than the visible abandon confirmation.
                if return_to_title_from_observation(observation if observation is not None else native.observe()):
                    native.return_to_title()
                    pending_steps.clear()
                    clear_coop_state()
                    command = dict(NEUTRAL)
                    frame_remainder = 0
                    self.running = False; self.paused = False
                    gameplay_audio.reset(); effects.reset(); speech.reset()
                    with self.lock: self.speech_segments = {}
                    update_phase()
                    return True
                arena_result = native.identity_value.get("arena_result")
                if arena_result is None and not native.finish_if_ready(): return False
                pending_steps.clear()
                command = dict(NEUTRAL)
                frame_remainder = 0
                if self.coop is not None and (arena_result is not None or native.identity_value.get("session") is None):
                    # A room owns a single match. Retain the seat assignments
                    # until everyone leaves so late reads see the same result
                    # and cannot become solo controllers of the next mission.
                    with self.pub_cond:
                        self.running = self.paused = False
                        self.phase = "room_results"
                        self.campaign_menu = native.identity_value.get("campaign_menu")
                        if arena_result is not None:
                            self.coop["winner_slot"] = arena_result["winner_slot"]
                        self.publications.clear()
                        self.slot_publications.clear()
                        self.pub_cond.notify_all()
                    return True
                if native.identity_value.get("session") is None:
                    clear_coop_state()
                    self.running = False; self.paused = False
                    gameplay_audio.reset()
                    effects.reset(); speech.reset()
                    with self.lock: self.speech_segments = {}
                    update_phase()
                    return True
                # Secret entry constructs its destination session directly,
                # with no intervening campaign menu. Drop the old publication
                # before binding the native destination's package.
                binding_start = time.monotonic()
                with self.lock:
                    self.phase = "loading"
                    self.publications.clear()
                    self.assets = None; self.world_assets = None
                try:
                    native.bind_language(native.handle)
                    native.identity_value = native.identity()
                    bind_package(); update_phase(); publish()
                    now = time.monotonic()
                    self.last_contact = min(now, self.last_contact + (now - binding_start))
                except Exception as exc:
                    self.running = False; self.paused = native.identity_value["mode"] == "paused"
                    update_phase()
                    with self.lock:
                        self.assets = None; self.world_assets = None
                        self.ready = False; self.can_refresh_assets = True
                        self.error = f"{type(exc).__name__}: {exc}"
                return True

            pending_inputs = {}
            applied_inputs = {}
            held_cast_until = {}

            def reset_input(slot, in_coop, event=None):
                nonlocal command
                if in_coop:
                    coop_commands[slot] = dict(NEUTRAL)
                else:
                    command = dict(NEUTRAL)
                pending_inputs[slot] = event
                applied_inputs.pop(slot, None)
                held_cast_until.pop(slot, None)

            def publish():
                nonlocal ping_aim, wingman_intel
                nonlocal sequence, menu_state, modern, draw_boundary, draw_ready, draw_wait_started
                native.presentation_frame()
                sequence += 1
                outer, gen, tick = native.counters()
                if self.coop is not None and world and not self.modern and not self.paused and native.identity_value.get("mode") == "playing":
                    human_count = self.coop["human_count"]
                    wingmen_count = self.coop["wingmen"]
                    sim_slots = self.coop["sim_slots"]
                    native.set_presentation_slot(0)
                    base_obs = native.observe()
                    boundary = (outer, gen, tick)
                    if boundary != draw_boundary:
                        draw_boundary, draw_ready, draw_wait_started = boundary, True, None
                    revision, terrain = world.read_terrain(gen, tick, epoch)
                    palette = world.read_palette(gen, tick)
                    objective = read_objective(native.lib, native.handle.value, gen, tick)
                    preference_state = native.identity_value.get('player_preferences') or {}
                    preferences = preference_state.get('preferences') or {}
                    preference_keys = preferences.get('keys') or []
                    display_settings = native.identity_value.get('display_settings') or {}
                    show_names = native.identity_value.get('source_player_names_visible', True) is True
                    wizard_entities_raw = read_wizard_entities(native.lib, native.handle.value, gen, tick)
                    wizard_entities = wizard_entities_raw if show_names else None
                    entity_classes = entity_class_reader.read()
                    tmap_pixels = native.tmap_pixels(outer, gen, tick, self.world_assets.manifest)
                    campaign_music = CampaignMusicClock.publication(music_clock.state()) if self.music_asset else None
                    gameplay_voices = gameplay_audio.poll(base_obs, self.gameplay_samples, self.running and not self.paused)
                    obj_speech = speech.consume(effects.poll(base_obs))
                    campaign_effects = list(effects.notices)
                    spell_visuals = world.spell_visuals(gen, tick)
                    per_slot_pubs = {}
                    human_poses = {}
                    for bslot in range(human_count):
                        sim_slot = sim_slots[bslot]
                        native.set_presentation_slot(sim_slot)
                        obs = base_obs if sim_slot == 0 else native.observe()
                        pose = pose_from_observation(obs)
                        human_poses[bslot] = (pose["x"], pose["y"], pose["z"], pose["yaw"])
                        camera = camera_from_observation(obs)
                        rows, row_count = world.read_entities(gen, tick, camera["yaw"])
                        pkt = WORLD_HEADER.pack(b"MCW1", 1, WORLD_HEADER.size, outer, gen, tick,
                                                sequence, revision, row_count, 64, 0, 0) + palette + rows
                        slot_menu = menu_from_observation(obs)
                        if slot_menu is not None:
                            coop_menu_states[bslot] = slot_menu
                        cur_menu = coop_menu_states.get(bslot)
                        minimap = read_minimap(native.lib, native.handle.value, gen, tick, packed=True)
                        minimap["terrain"] = None
                        hud_state = read_hud(native.lib, native.handle.value, gen, tick)
                        if wingmen_count and self.coop["mode"] == "pvp":
                            wingman_lives[bslot] = hud_state["local_player_life"]
                        if bslot == 0 and wingmen_count > 0:
                            wingman_intel = extract_world_intel(
                                world.rows,
                                row_count,
                                dict(minimap, entities=list(minimap["entities"])),
                                wizard_entities_raw,
                                set(sim_slots),
                                human_poses,
                                memoryview(terrain)[65536:131072],
                                entity_classes=entity_classes,
                            )
                        st = {
                            "sequence": sequence, "runtime_generation": outer, "session_generation": gen,
                            "tick": tick, "asset_revision": self.asset_revision, "player_pose": pose,
                            "source_menu_admission": cur_menu, "source_menu_state": native.player_menu_state(),
                            "input_ack": applied_inputs.get(bslot), "hud": hud_state, "minimap": minimap, "objective": objective, "paused": self.paused,
                            "flight_assistance_sequence": preference_state.get('assistance_sequence', 0),
                            "preference_keys": preference_keys,
                            "map_key": preference_keys[4] if len(preference_keys) > 4 else None,
                            "invert_mouse": preferences.get('invert_mouse') is True,
                            "mouse_sensitivity": preferences.get('mouse_sensitivity', 100),
                            "show_help": preferences.get('show_help') is True,
                            "sound_enabled": preferences.get('sound_enabled') is True,
                            "sound_volume": preferences.get('sound_volume', 0),
                            "music_enabled": preferences.get('music_enabled') is True,
                            "music_volume": preferences.get('music_volume', 0),
                            "source_speed_index": native.identity_value.get('source_speed_index', 0),
                            "source_player_names_visible": show_names,
                            "top_bar_visible": display_settings.get('top_bar', True) is True,
                            "minimap_visible": display_settings.get('minimap', True) is True,
                            "flat_shading": display_settings.get('flat_shading', False) is True,
                            "resolution_mode": display_settings.get("resolution_mode", 0),
                            "viewport_size": int(display_settings.get('viewport_size', 40)),
                            "sky": display_settings.get('sky', True) is True,
                            "shadows": display_settings.get('shadows', True) is True,
                            "reflections": display_settings.get('reflections', True) is True,
                            "campaign_music": campaign_music,
                            "gameplay_audio": gameplay_voices,
                            "speech_enabled": preferences.get('speech_enabled') is True,
                            "objective_speech": obj_speech,
                            "speech_available": speech.cache is not None,
                            "campaign_effects": campaign_effects,
                            "spell_visuals": spell_visuals,
                            "spell_viewer": next((w["entity"] for w in wizard_entities_raw if w["source_slot"] == sim_slot), 0),
                            "terrain_revision": revision,
                            "palette_source": "native-campaign-rgb8",
                            "source_camera": camera,
                            "tmap_pixels": tmap_pixels,
                            "coop": {"code": self.coop["code"], "slot": bslot, "sim_slot": sim_slot,
                                     "player_count": self.coop["player_count"],
                                     "human_count": human_count, "wingmen": wingmen_count,
                                     "mode": self.coop["mode"], "team_ids": self.coop["team_ids"]},
                        }
                        if not (cur_menu and (cur_menu["map_open"] or cur_menu["spells_open"])):
                            try:
                                if ping_aim is None:
                                    ping_aim = PingAim(native)
                                st["ping_context"] = ping_aim.read(
                                    gen, tick, camera, max(16, min(40, st["viewport_size"])),
                                    st, rows, terrain,
                                    entity_classes=entity_classes,
                                    wizard_entities=wizard_entities_raw,
                                    allied_sim_slots={sim_slot} if self.coop["mode"] == "pvp" else set(sim_slots),
                                )
                            except (AttributeError, RuntimeError, ValueError):
                                st["ping_context"] = dict(
                                    kind="downed" if hud_state["local_player_life"] < 0 else "sky",
                                    targetX=pose["x"], targetY=pose["y"])
                        if wizard_entities is not None:
                            st["wizard_entities"] = wizard_entities
                        if cur_menu and cur_menu.get("map_open"):
                            _, _, map_rows = read_world_map(native.lib, native.handle.value, gen, tick)
                            st["world_map"] = map_rows
                        per_slot_pubs[bslot] = (sequence, pkt, st, obs, None, terrain, None, None)
                    native.set_presentation_slot(0)
                    if wingman_intel is not None and wingmen_count > 0:
                        wingman_intel["human_poses"] = dict(human_poses)
                    with self.lock:
                        self.speech_error = speech.error
                        self.speech_enabled = preferences.get('speech_enabled') is True
                        self.settings = browser_settings(native.identity_value)
                        self.preference_keys = preference_keys
                        self.speech_segments = {key: row['wave'] for key, row in speech.events.items()}
                        for bslot, pub_row in per_slot_pubs.items():
                            if bslot not in self.slot_publications:
                                self.slot_publications[bslot] = deque(maxlen=32)
                            self.slot_publications[bslot].append(pub_row)
                        if 0 in per_slot_pubs:
                            self.publications.append(per_slot_pubs[0])
                        self.pub_cond.notify_all()
                    return
                packet = None if world else native.frame(sequence)
                observation = native.observe()
                new_draw_boundary = False
                if world and not self.modern:
                    boundary = (outer, gen, tick)
                    if boundary != draw_boundary:
                        draw_boundary, draw_ready = boundary, True
                        draw_wait_started = None
                        new_draw_boundary = False
                else:
                    draw_boundary, draw_ready, draw_wait_started = None, True, None
                pose = pose_from_observation(observation)
                terrain = None
                modern_packet = None
                voxel_projection = None
                if world:
                    camera = camera_from_observation(observation)
                    revision, terrain, rows, row_count = world.read(gen, tick, camera["yaw"], epoch)
                    palette = world.read_palette(gen, tick)
                    packet = WORLD_HEADER.pack(b"MCW1", 1, WORLD_HEADER.size, outer, gen, tick,
                                               sequence, revision, row_count, 64, 0, 0) + palette + rows
                    if modern:
                        try: modern_packet = modern.read(outer, gen, tick, sequence, epoch)
                        except (AttributeError, RuntimeError) as exc:
                            self.modern_error = str(exc)
                            modern = None
                menu = menu_from_observation(observation)
                if menu is not None: menu_state = menu
                minimap = read_minimap(native.lib, native.handle.value, gen, tick, packed=True)
                minimap["terrain"] = None if world else list(native.minimap_terrain)
                state = {"sequence": sequence, "runtime_generation": outer, "session_generation": gen,
                         "tick": tick, "asset_revision": self.asset_revision, "player_pose": pose,
                         "source_menu_admission": menu_state, "source_menu_state": native.player_menu_state(),
                         "input_ack": applied_inputs.get(0), "hud": read_hud(native.lib, native.handle.value, gen, tick),
                         "minimap": minimap, "objective": read_objective(native.lib, native.handle.value, gen, tick),
                         "paused": self.paused}
                if voxels:
                    state['voxel'], voxel_projection = voxels.read(gen, tick)
                preference_state = native.identity_value.get('player_preferences') or {}
                preferences = preference_state.get('preferences') or {}
                if world:
                    state['spell_visuals'] = world.spell_visuals(gen, tick)
                state['flight_assistance_sequence'] = preference_state.get('assistance_sequence', 0)
                preference_keys = preferences.get('keys') or []
                state['preference_keys'] = preference_keys
                state['map_key'] = preference_keys[4] if len(preference_keys) > 4 else None
                state['invert_mouse'] = preferences.get('invert_mouse') is True
                state['mouse_sensitivity'] = preferences.get('mouse_sensitivity', 100)
                state['show_help'] = preferences.get('show_help') is True
                state['sound_enabled'] = preferences.get('sound_enabled') is True
                state['sound_volume'] = preferences.get('sound_volume', 0)
                state['music_enabled'] = preferences.get('music_enabled') is True
                state['music_volume'] = preferences.get('music_volume', 0)
                state['source_speed_index'] = native.identity_value.get('source_speed_index', 0)
                state['source_player_names_visible'] = native.identity_value.get('source_player_names_visible', True) is True
                display_settings = native.identity_value.get('display_settings') or {}
                state['top_bar_visible'] = display_settings.get('top_bar', True) is True
                state['minimap_visible'] = display_settings.get('minimap', True) is True
                state['flat_shading'] = display_settings.get('flat_shading', False) is True
                state['resolution_mode'] = display_settings.get('resolution_mode', 0)
                state['viewport_size'] = int(display_settings.get('viewport_size', 40))
                solo_wizards = None
                if not (menu_state and (menu_state["map_open"] or menu_state["spells_open"])):
                    try:
                        if ping_aim is None:
                            ping_aim = PingAim(native)
                        solo_wizards = read_wizard_entities(native.lib, native.handle.value, gen, tick)
                        state["ping_context"] = ping_aim.read(
                            gen, tick, camera if world else camera_from_observation(observation),
                            max(16, min(40, state["viewport_size"])), state, rows if world else None, terrain,
                            entity_classes=entity_class_reader.read(),
                            wizard_entities=solo_wizards,
                            allied_sim_slots={0},
                        )
                    except (AttributeError, RuntimeError, ValueError):
                        # Keep the game playable when the presentation data is unavailable.
                        state["ping_context"] = dict(kind="downed" if state["hud"]["local_player_life"] < 0 else "sky",
                                                     targetX=pose["x"], targetY=pose["y"])
                state['sky'] = display_settings.get('sky', True) is True
                state['shadows'] = display_settings.get('shadows', True) is True
                if world and not self.modern:
                    state['reflections'] = display_settings.get('reflections', True) is True
                    if solo_wizards is None:
                        solo_wizards = read_wizard_entities(native.lib, native.handle.value, gen, tick)
                    state['spell_viewer'] = next((w['entity'] for w in solo_wizards if w['source_slot'] == 0), 0)
                    if state['source_player_names_visible']:
                        state['wizard_entities'] = solo_wizards
                state['campaign_music'] = CampaignMusicClock.publication(music_clock.state()) if self.music_asset else None
                state['gameplay_audio'] = gameplay_audio.poll(observation, self.gameplay_samples,
                                                               self.running and not self.paused)
                state['speech_enabled'] = preferences.get('speech_enabled') is True
                state['objective_speech'] = speech.consume(effects.poll(observation))
                state['speech_available'] = speech.cache is not None
                state['campaign_effects'] = list(effects.notices)
                if world:
                    state["terrain_revision"] = revision
                    state["palette_source"] = "native-campaign-rgb8"
                    state["source_camera"] = camera
                    if not self.modern:
                        state['tmap_pixels'] = native.tmap_pixels(outer, gen, tick, self.world_assets.manifest)
                world_map = None
                if menu_state and menu_state["map_open"] and not modern:
                    indices, map_palette, map_rows = read_world_map(native.lib, native.handle.value, gen, tick)
                    if not world:
                        world_map = HEADER.pack(b"MCM1", 1, HEADER.size, 320, 200, 0,
                                                outer, gen, tick, sequence, sequence) + indices + map_palette
                    state["world_map"] = map_rows
                hint_map = state.get('world_map') or minimap
                if state['show_help'] and self.assets.manifest.get('help'):
                    if '35' in self.assets.manifest['help'] and not (menu_state and menu_state['map_open']):
                        state['castle_goal_hint_eligible'] = castle_goal_hint_eligible(native, gen, state['hud']['local_player_slot'])
                    entities = hint_map['entities']
                    subjects = entities.hint_subjects() if isinstance(entities, MinimapRows) else {row['subject_entity_index'] for row in entities
                                if (row['visible'] == 1 or (row['visible'] == 0 and row['help_selector'] == 27 and row['kind'] == 1))
                                and row['help_selector'] in (18, 19, 20, 22, 25, 26, 27) and row['subject_entity_index']}
                    geometry_subjects = {struct.unpack_from('<H', rows, offset + 24)[0]
                                         for offset in range(0, len(rows), 64)} if world else set()
                    state['hint_entities'] = read_missing_hint_entities(native, subjects - geometry_subjects)
                with self.lock:
                    self.speech_error = speech.error
                    self.speech_enabled = state['speech_enabled']
                    self.settings = browser_settings(native.identity_value)
                    self.preference_keys = preference_keys
                    self.speech_segments = {key: row['wave'] for key, row in speech.events.items()}
                    pub_row = (sequence, packet, state, observation, world_map, terrain,
                               modern_packet, voxel_projection)
                    self.publications.append(pub_row)
                    if self.coop is not None:
                        for bslot in range(self.coop["human_count"]):
                            if bslot not in self.slot_publications:
                                self.slot_publications[bslot] = deque(maxlen=32)
                            self.slot_publications[bslot].append(pub_row)
                    self.pub_cond.notify_all()
                    if new_draw_boundary: draw_wait_started = time.monotonic()
            update_phase()
            if self.phase == "title" and (self.desktop_frontend or self.start_at_intro) and not native.media_installed:
                media = self.owner_media()
                native.media_command({'operation': 'install', 'catalog': media.catalog,
                                      'startup': self.start_at_title and self.start_at_intro, 'audio_available': True})
                native.media_installed = True
                update_phase()
                for i in range(0 if self.desktop_frontend else 12):
                    fm = native.identity_value.get('frontend_media') or {}
                    if self.phase != 'media' or fm.get('clip_id') != 'welcome':
                        break
                    native.media_command({'operation': 'frame', 'elapsed_us': 100_000, 'input': (i == 2), 'escape': False})
                    update_phase()
            if native.identity_value.get("session") is not None:
                bind_package()
                publish()
            with self.lock: self.ready = True
            while not self.stop.is_set():
                wait = max(0, deadline-time.monotonic()) if self.running and draw_ready else 0.25
                try:
                    item = self.items.get(timeout=wait if self.running else None)
                    if item is None: break
                except queue.Empty: item = None
                if item:
                    value, done = item
                    load_started = time.monotonic() if value.get('kind') == 'control' and value.get('action') in ('load', 'load_slot') else None
                    try:
                        kind = value.get("kind")
                        if self.phase == "room_results" and kind != "coop_start":
                            # A final input or draw receipt may have crossed
                            # the server's last publication in transit.
                            done.put((True, {"ok": True, "running": False, "phase": self.phase}))
                            continue
                        if kind == "coop_start":
                            match_mode = value.get("mode", "coop")
                            if match_mode not in ("coop", "pvp"):
                                raise ValueError("mode must be coop or pvp")
                            code = str(value.get("code") or "COOP").strip().upper()[:16]
                            if value.get("human_count") is not None:
                                human_count = max(1, min(4, int(value["human_count"])))
                            elif value.get("player_count") is not None:
                                human_count = max(1, min(4, int(value["player_count"])))
                            else:
                                human_count = 1
                            wingmen = max(0, min(3, int(value.get("wingmen") or 0)))
                            total_slots = min(4, human_count + wingmen)
                            actual_wingmen = total_slots - human_count
                            ff_str = str(value.get("friendly_fire") or "Off")
                            ff_raw = ff_str.strip().lower()
                            ff_map = {"off": 0, "0": 0, "25%": 1, "reduced25": 1, "1": 1, "full": 2, "2": 2}
                            if ff_raw not in ff_map:
                                raise ValueError("invalid friendly_fire mode")
                            ff_mode = ff_map[ff_raw]
                            if match_mode == "pvp":
                                if total_slots < 2:
                                    raise ValueError("PvP needs at least two wizards")
                                ff_str, ff_mode = "Full", 3
                            raw_map = str(value.get("level_id") or value.get("map") or "1").strip()
                            network_map = next((item for key, item in self.multiplayer_maps.items()
                                                if raw_map in (key, str(item[0]["source_index"]))), None)
                            if self.mc2_demo:
                                if match_mode == "pvp" and network_map is None:
                                    raise ValueError("Choose an installed demo arena")
                                if match_mode == "coop" and raw_map not in ("1", "2", "3", "4", "5"):
                                    raise ValueError("Choose an installed demo mission")
                            if network_map is not None:
                                info, resources = network_map
                                resource = resources.get(total_slots)
                                if total_slots < info["min_players"]:
                                    raise ValueError("a retail network match needs at least two wizards")
                                if resource is None:
                                    raise ValueError(f'{info["name"]} source record is installed. Its runtime package and environment must pass preflight for this roster.')
                                level_id = info["level_id"]
                            elif raw_map.isdigit() and int(raw_map) >= 50:
                                raise ValueError(f"network map {raw_map} is not installed")
                            elif raw_map.isdigit():
                                missions = campaign_missions(self.help_cache or INSTALLED_FRONTEND / "menu")
                                idx = max(0, min(len(missions) - 1, int(raw_map) - 1))
                                level_id = missions[idx]["level_id"]
                            else:
                                level_id = raw_map
                            selected = None
                            selected_slots = None
                            if network_map is not None:
                                selected, selected_slots, prepared = open_arena(resource, level_id, total_slots, ff_mode)
                            try:
                                if native is not campaign_native:
                                    native.close()
                                    use_runtime(campaign_native, self.packages)
                                mode = native.identity_value["mode"]
                                if mode in ("playing", "paused"):
                                    native.return_to_title()
                                elif mode == "loading":
                                    native.check(native.lib.mc_game_runtime_cancel_loading_v1(
                                        native.handle, int(native.identity_value["generation"])), "cancel loading")
                                    native.identity_value = native.identity()
                                elif mode == "campaign":
                                    native.campaign_menu("return_title")
                                for _ in range(64):
                                    fm = native.identity_value.get("frontend_media") or {}
                                    blocking = bool((fm.get("campaign_return") or {}).get("blocking"))
                                    if not (fm.get("active") or fm.get("clear_input") or (native.media_installed and blocking)):
                                        break
                                    pressed = bool((fm.get("active") or blocking) and not fm.get("clear_input"))
                                    native.media_command({"operation": "frame", "elapsed_us": 200000, "input": pressed, "escape": pressed})
                            except BaseException:
                                if selected is not None:
                                    selected.close()
                                raise
                            if selected is not None:
                                use_runtime(selected, [resource])
                            else:
                                native.open_campaign_map()
                                native.debug_command({"operation": "execute", "line": "unlock_all"})
                                native.campaign_menu("select_mission", level_id)
                                native.campaign_menu("start_mission")
                                prepared = open_campaign_flight()
                            self.renderer = "geometry"
                            self.modern = False
                            self.voxels = False
                            command = dict(NEUTRAL)
                            frame_remainder = 0
                            pending_steps.clear()
                            epoch += 1
                            if total_slots == 1:
                                clear_coop_state()
                                self.last_request = self.last_reply = None
                                with self.lock:
                                    self.publications.clear()
                                bind_package(prepared)
                                prepared = None
                                self.running = True
                                self.paused = False
                                deadline = time.monotonic()
                                self.last_contact = deadline
                                solo_launch_grace_until = deadline + 30.0
                                update_phase()
                                publish()
                                done.put((True, {"ok": True, "solo": True, "level_id": self.level_id,
                                                 "asset_revision": self.asset_revision}))
                                continue
                            sim_slots = selected_slots or native.configure_coop(total_slots, ff_mode)
                            coop_commands = {i: dict(NEUTRAL) for i in range(total_slots)}
                            coop_pending = {i: deque() for i in range(human_count)}
                            coop_menu_states = {}
                            wingman_pilot = (
                                CoopWingmanPilot(list(range(human_count, total_slots)), sim_slots)
                                if actual_wingmen > 0 else None
                            )
                            wingman_intel = None
                            wingman_poses.clear()
                            wingman_lives.clear()
                            wingman_obs_tick = -1
                            with self.lock:
                                self.coop = {
                                    "code": code,
                                    "player_count": total_slots,
                                    "human_count": human_count,
                                    "wingmen": actual_wingmen,
                                    "sim_slots": sim_slots,
                                    "mode": match_mode,
                                    "team_ids": list(sim_slots) if match_mode == "pvp" else [0] * total_slots,
                                    "friendly_fire": ff_str,
                                    "level_id": level_id,
                                }
                                self.slot_sequences = {i: 0 for i in range(human_count)}
                                self.slot_last = {}
                                self.slot_publications = {i: deque(maxlen=32) for i in range(human_count)}
                                self.publications.clear()
                            bind_package(prepared)
                            prepared = None
                            self.running = True
                            self.paused = False
                            deadline = time.monotonic()
                            self.last_contact = deadline
                            update_phase()
                            publish()
                            done.put((True, {"ok": True, "coop": dict(self.coop), "level_id": self.level_id,
                                             "asset_revision": self.asset_revision}))
                            continue
                        coop_slot = value.get("_coop_slot")
                        in_coop_slot = (
                            self.coop is not None and isinstance(coop_slot, int)
                            and 0 <= coop_slot < self.coop["human_count"]
                        )
                        input_slot = coop_slot if in_coop_slot else 0
                        if kind == "stream_closed":
                            owner = pending_inputs.get(input_slot)
                            if owner and owner[0] == value["_stream_id"]:
                                reset_input(input_slot, in_coop_slot)
                                # The first flight has already loaded. Return an
                                # abandoned solo session to normal idle handling.
                                if self.coop is None:
                                    solo_launch_grace_until = 0.0
                            done.put((True, {}))
                            continue
                        seq = value.get("sequence")
                        stream_event = value.get("_stream_event")
                        if stream_event is None:
                            if type(seq) is not int or seq < 0: raise ValueError("invalid sequence")
                            elif in_coop_slot:
                                cur_seq = self.slot_sequences.get(coop_slot, 0)
                                last_pair = self.slot_last.get(coop_slot)
                                if seq == cur_seq - 1 and last_pair is not None and value == last_pair[0]:
                                    done.put((True, last_pair[1])); continue
                                if seq != cur_seq: raise ValueError(f"expected sequence {cur_seq}")
                            else:
                                if seq == self.next_sequence - 1 and value == self.last_request:
                                    done.put((True, self.last_reply)); continue
                                if seq != self.next_sequence: raise ValueError(f"expected sequence {self.next_sequence}")
                        frontend_reply = None
                        console_reply = None
                        tmap_applied = None
                        speed_applied = None
                        brightness_applied = None
                        viewport_applied = None
                        ping_applied = None
                        if kind == "input":
                            next_command = validate_command(value.get("command"))
                            if native.identity_value.get("session") is not None:
                                target_cmd = coop_commands[coop_slot] if in_coop_slot else command
                                prior = pending_inputs.get(input_slot)
                                if stream_event is not None and (prior is None or prior[0] != stream_event[0]):
                                    # A new page/socket starts with its own physical controls.
                                    target_cmd = NEUTRAL
                                pending_inputs[input_slot] = stream_event
                                if next_command.get("cast_left_held") or next_command.get("cast_right_held"):
                                    held_cast_until[input_slot] = time.monotonic() + .4
                                else:
                                    held_cast_until.pop(input_slot, None)
                                for key in ("cast_selected", "cast_left", "cast_right"):
                                    next_command[key] |= target_cmd[key]
                                for key in ("recover_player", "remove_castle_stage", "full_stop", "surrender_player"):
                                    if target_cmd.get(key):
                                        next_command[key] = True
                                if in_coop_slot:
                                    coop_commands[coop_slot] = next_command
                                else:
                                    command = next_command
                        elif kind == "control":
                            action = value.get("action")
                            if (self.coop and self.coop["code"] != "SOLO" and action in
                                    ("debug_command", "debug_warp", "timescale", "unlock_all_missions")):
                                raise ValueError("Debug controls are unavailable in multiplayer")
                            if action not in ("ai_setup", "squad_ping", "debug_command", "debug_warp", "visual_preset", "timescale", "frontend_frame", "start", "pause", "resume", "reset", "reset_input", "save", "load", "save_slot", "load_slot", "map", "menu", "select_spell", "assign_spell", "mark_spell", "cycle_marked_spell", "audio_complete", "speech_complete", "tmap_draw", "source_speed", "source_viewport", "source_brightness", "toggle_speech", "toggle_sound", "toggle_music", "toggle_help", "toggle_flight_assistance", "toggle_player_names", "toggle_icons_map", "toggle_panel_transparency", "toggle_flat_shading", "toggle_reflections", "toggle_sky", "toggle_shadows", "toggle_dynamic_lighting", "dismiss_results", "select_mission", "start_mission", "return_title", "unlock_all_missions", "refresh_assets", "media_frame", "open_campaign", "play_intro", "save_settings"):
                                raise ValueError("invalid control action")
                            if action == "ai_setup":
                                selection = ai_selection(value["mod"], value["tier"], value["wingmen"])
                                with self.lock:
                                    self.ai = selection
                            elif action == "squad_ping":
                                if native.identity_value.get("session") is None:
                                    raise ValueError("enter a campaign mission to issue a wingman order")
                                ping = value["ping"]
                                if (not isinstance(ping, dict) or set(ping) != {"order", "targetX", "targetY"}
                                        or ping["order"] not in PING_ORDERS
                                        or not all(type(ping[key]) is int and 0 <= ping[key] <= 65535
                                                   for key in ("targetX", "targetY"))):
                                    raise ValueError("invalid squad order")
                                outer, generation, _ = native.counters()
                                if value["session"] != f"{outer}:{generation}:{self.asset_revision}":
                                    raise ValueError("wingman order belongs to a previous mission")
                                with self.lock:
                                    self.ping = ping
                                ping_applied = ping
                            elif action == "debug_command":
                                console_reply = native.debug_command(value["request"])
                                if value["request"].get("operation") == "execute": update_phase()
                                if value["request"].get("operation") == "execute" and native.identity_value.get("session") is not None:
                                    if self.paused and value["request"].get("line", "").strip().lower() in ("win", "complete"):
                                        native.control("resume", saved)
                                        self.paused = False
                                        update_phase()
                                    if not self.paused and finish_if_ready():
                                        update_phase()
                                    else:
                                        publish()
                            elif action == "debug_warp":
                                level = value["level_id"]
                                if not isinstance(level, str) or not 1 <= len(level) <= 160:
                                    raise ValueError("invalid level id")
                                if self.phase in ("playing", "paused"):
                                    native.return_to_title()
                                elif self.phase != "title":
                                    native.campaign_menu("return_title")
                                native.open_campaign_map()
                                native.debug_command({"operation": "execute", "line": "unlock_all"})
                                native.campaign_menu("select_mission", level)
                                native.campaign_menu("start_mission")
                                native.open_pending()
                                native.bind_language(native.handle)
                                native.identity_value = native.identity()
                                self.running = False; self.paused = False; command = dict(NEUTRAL)
                                clear_coop_state()
                                frame_remainder = 0
                                pending_steps.clear()
                                bind_package(); update_phase(); publish()
                            elif action == "visual_preset":
                                aliases = {"hd2x": "upscaled", "1080p": "repainted", "vga": "classic", "original": "classic", "retro": "classic"}
                                preset = aliases.get(str(value["preset"]).strip().lower(), str(value["preset"]).strip().lower())
                                if preset not in ("classic", "indexed", "upscaled", "repainted", "voxel", "tribute", "modern"):
                                    raise ValueError("unknown visual preset")
                                override = getattr(self, "art_override", None)
                                art = override[1] if override and (override[0] == preset or (override[1] / "pack.json").is_file()) else self.web_root / "assets/review/nightspire-art" / preset
                                if preset == "upscaled" and not (art / "manifest.json").is_file() and not (art / "pack.json").is_file():
                                    raise ValueError(f"{preset} artwork is unavailable")
                                old = (self.renderer, self.modern, self.voxels)
                                next_mode = ("indexed" if preset == "classic" else "geometry", preset == "modern", preset == "voxel")
                                if preset == "modern" and not MODERN_ASSETS.is_dir():
                                    raise ValueError("Modern presentation assets are unavailable")
                                if old[0] == "geometry":
                                    reset_input(input_slot, in_coop_slot)
                                if old != next_mode:
                                    self.renderer, self.modern, self.voxels = next_mode
                                    if native.identity_value.get("session") is not None:
                                        try:
                                            bind_package(); publish()
                                        except Exception:
                                            self.renderer, self.modern, self.voxels = old
                                            bind_package(); publish()
                                            raise
                            elif action == "timescale":
                                timescale = float(value["scale"])
                                if not .1 <= timescale <= 8:
                                    timescale = 1.
                                    raise ValueError("timescale must be 0.1 through 8")
                            elif action == 'frontend_frame':
                                if frontend is None:
                                    raise ValueError('original desktop presenter is unavailable')
                                if self.phase == 'media':
                                    frontend_reply = {'x': 0, 'y': 0}
                                elif self.phase == 'playing' and not self.paused and native.player_menu_state() not in (13, 14):
                                    frontend_reply = {'x': 0, 'y': 0}
                                else:
                                    old_handle = native.handle.value
                                    had_session = native.identity_value.get('session') is not None
                                    old_phase = self.phase
                                    outcome, frontend_reply = frontend.frame(native, value)
                                    native.identity_value = native.identity()
                                    if outcome == 1:
                                        frontend_reply['quit'] = True
                                    elif outcome in (2, 3):
                                        step({**NEUTRAL, 'abandon_action': 'confirm_abandon' if outcome == 2 else 'cancel_abandon_confirmation',
                                              'elapsed_centiseconds': elapsed_centiseconds()})
                                        finish_if_ready()
                                    elif outcome == 4:
                                        for _ in range(13):
                                            native.media_command({'operation': 'frame', 'elapsed_us': 5000000, 'input': False, 'escape': False})
                                            if (native.identity_value.get('frontend_media') or {}).get('active'): break
                                    update_phase()
                                    has_session = native.identity_value.get('session') is not None
                                    if has_session and (not had_session or old_handle != native.handle.value):
                                        command = dict(NEUTRAL)
                                        frame_remainder = 0
                                        native.bind_language(native.handle)
                                        native.identity_value = native.identity()
                                        bind_package()
                                        update_phase()
                                        self.running = False
                                        self.paused = self.phase == 'paused'
                                        publish()
                                    elif not has_session:
                                        self.running = self.paused = False
                                        command = dict(NEUTRAL)
                                    elif old_phase == 'paused' and self.phase == 'playing':
                                        self.paused = False
                                        self.running = True
                                        deadline = time.monotonic()
                                        publish()
                            elif action == 'reset_input':
                                if world and not self.modern:
                                    reset_input(input_slot, in_coop_slot, stream_event)
                            elif action == 'tmap_draw':
                                tmap_applied = submit_tmap_draw(native, value, bool(world) and not self.modern,
                                                               self._pubs_for_slot(coop_slot))
                                if tmap_applied and tuple(int(value[key]) for key in ('runtime_generation', 'session_generation', 'tick')) == draw_boundary:
                                    draw_ready, draw_wait_started = True, None
                            elif action == 'source_speed':
                                speed_applied = bool(self.running and not self.paused and native.source_speed())
                                if speed_applied: publish()
                            elif action == 'source_viewport':
                                direction = value.get('direction')
                                if direction not in ('enlarge', 'shrink'):
                                    raise ValueError('invalid source viewport direction')
                                viewport_applied = bool(not self.modern and native.source_viewport(direction))
                                if viewport_applied: publish()
                            elif action == 'source_brightness':
                                brightness_applied = bool(not self.modern and native.source_brightness())
                                if brightness_applied: publish()
                            elif action == 'audio_complete':
                                generation, voice, event = value.get('generation'), value.get('voice'), value.get('event_sequence')
                                if (not isinstance(generation, str) or not generation.isascii() or not generation.isdecimal() or len(generation) > 20 or
                                        not isinstance(event, str) or not event.isascii() or not event.isdecimal() or len(event) > 20 or
                                        int(generation) > 2**64 - 1 or int(event) > 2**64 - 1 or type(voice) is not int or not 0 <= voice < 10):
                                    raise ValueError('invalid gameplay voice completion')
                                gameplay_audio.complete(int(generation), voice, int(event))
                            elif action == 'speech_complete':
                                generation, event = value.get('generation'), value.get('event_sequence')
                                if (not isinstance(generation, str) or not generation.isascii() or not generation.isdecimal() or len(generation) > 20 or
                                        not isinstance(event, str) or not event.isascii() or not event.isdecimal() or len(event) > 20 or
                                        int(generation) > 2**64 - 1 or int(event) > 2**64 - 1):
                                    raise ValueError('invalid speech completion')
                                key = (int(generation), int(event))
                                speech.complete(*key)
                                with self.lock: self.speech_segments.pop(key, None)
                            elif action == "play_intro":
                                if not self.can_play_intro: raise ValueError("the startup intro is unavailable")
                                media = self.owner_media()
                                native.media_command({'operation': 'install', 'catalog': media.catalog,
                                                      'startup': True, 'audio_available': True})
                                native.media_installed = True
                                update_phase()
                            elif action == "media_frame":
                                elapsed, media_input, escape = value.get('elapsed_us'), value.get('input'), value.get('escape')
                                if type(elapsed) is not int or not 0 <= elapsed <= 5_000_000 or type(media_input) is not bool or type(escape) is not bool:
                                    raise ValueError('invalid frontend media frame')
                                if self.phase != 'media': raise ValueError('no campaign media is active')
                                media = self.owner_media()
                                if not native.media_installed:
                                    native.media_command({'operation': 'install', 'catalog': media.catalog,
                                                          'startup': False, 'audio_available': True})
                                    native.media_installed = True
                                native.media_command({'operation': 'frame', 'elapsed_us': elapsed,
                                                      'input': media_input, 'escape': escape})
                                update_phase()
                            elif action == "open_campaign":
                                for i in range(64):
                                    if self.phase != "media": break
                                    native.media_command({'operation': 'frame', 'elapsed_us': 100000, 'input': False, 'escape': (i % 2 == 1)})
                                    update_phase()
                                native.open_campaign_map(); update_phase()
                            elif action == "save_settings":
                                if self.phase == "media": raise ValueError("close the intermission to change settings")
                                save_browser_settings(native, value["preferences"])
                                update_phase()
                                if native.identity_value.get("session") is not None:
                                    publish()
                            elif action == "refresh_assets":
                                if native.identity_value.get("session") is None: raise ValueError("no active mission")
                                with self.lock: self.phase = "loading"
                                try:
                                    native.bind_language(native.handle)
                                    native.identity_value = native.identity()
                                    bind_package(); update_phase(); publish()
                                except Exception as exc:
                                    update_phase()
                                    with self.lock:
                                        self.assets = None; self.world_assets = None
                                        self.ready = False; self.can_refresh_assets = True
                                        self.error = f"{type(exc).__name__}: {exc}"
                                    raise
                                with self.lock:
                                    self.ready = True; self.error = None; self.can_refresh_assets = False
                            elif action == "return_title":
                                mode = native.identity_value["mode"]
                                if mode in ("playing", "paused"):
                                    native.return_to_title()
                                elif mode == "loading":
                                    native.check(native.lib.mc_game_runtime_cancel_loading_v1(
                                        native.handle, int(native.identity_value["generation"])), "cancel loading")
                                    native.identity_value = native.identity()
                                elif mode == "campaign":
                                    native.campaign_menu("return_title")
                                pending_steps.clear()
                                clear_coop_state()
                                command = dict(NEUTRAL)
                                frame_remainder = 0
                                self.running = False
                                self.paused = False
                                gameplay_audio.reset()
                                effects.reset()
                                speech.reset()
                                with self.lock:
                                    self.speech_segments = {}
                                update_phase()
                            elif action in ("dismiss_results", "select_mission", "start_mission", "unlock_all_missions"):
                                level_id = value.get("level_id")
                                if action == "select_mission" and (not isinstance(level_id, str) or not 1 <= len(level_id) <= 160):
                                    raise ValueError("invalid level id")
                                if action != "start_mission" or native.identity_value["mode"] != "loading":
                                    native.campaign_menu(action, level_id if action == "select_mission" else None)
                                    update_phase()
                                if action == "start_mission":
                                    clear_coop_state()
                                    native.open_pending()
                                    self.running = False; self.paused = False; command = dict(NEUTRAL)
                                    frame_remainder = 0
                                    try:
                                        native.bind_language(native.handle)
                                        native.identity_value = native.identity()
                                        bind_package(); update_phase(); publish()
                                    except Exception as exc:
                                        update_phase()
                                        with self.lock:
                                            self.assets = None; self.world_assets = None
                                            self.ready = False; self.can_refresh_assets = True
                                            self.error = f"{type(exc).__name__}: {exc}"
                                        raise
                            elif action == "start":
                                if native.identity_value.get("session") is None: raise ValueError("no active mission")
                                if not self.ready: raise ValueError("mission assets are unavailable; retry refresh_assets")
                                if self.paused:
                                    native.control("resume", saved); self.paused = False
                                    update_phase()
                                self.running = True; deadline = time.monotonic()
                                publish()
                                if not draw_ready: draw_wait_started = time.monotonic()
                            elif action == "pause":
                                if not self.paused:
                                    native.control("pause", saved); self.paused = True
                                    update_phase()
                                self.running = False; command = dict(NEUTRAL)
                                for bslot in list(coop_commands):
                                    coop_commands[bslot] = dict(NEUTRAL)
                                publish()
                            elif action == "resume":
                                if not self.ready: raise ValueError("mission assets are unavailable; retry refresh_assets")
                                if self.paused:
                                    native.control("resume", saved); self.paused = False
                                    update_phase()
                                self.running = True; deadline = time.monotonic()
                                publish()
                                if not draw_ready: draw_wait_started = time.monotonic()
                            elif action == "toggle_speech":
                                toggle_speech(native, speech.cache is not None)
                                publish()
                            elif action in ("toggle_sound", "toggle_music"):
                                apply_source_preference(native, {"operation": "source_audio", "action": action[7:]})
                                publish()
                            elif action == "toggle_help":
                                apply_source_preference(native, {"operation": "source_help_mode"})
                                publish()
                            elif action == "toggle_flight_assistance":
                                apply_source_preference(native, {"operation": "source_flight_assistance"})
                                publish()
                            elif action in ("toggle_player_names", "toggle_icons_map", "toggle_panel_transparency", "toggle_flat_shading"):
                                symbols = {
                                    "toggle_player_names": "mc_game_runtime_toggle_player_names_v1",
                                    "toggle_icons_map": "mc_game_runtime_toggle_icons_map_v1",
                                    "toggle_panel_transparency": "mc_game_runtime_toggle_panel_transparency_v1",
                                    "toggle_flat_shading": "mc_game_runtime_toggle_flat_shading_v1",
                                }
                                if native.toggle_display(symbols[action]):
                                    publish()
                            elif action in ("toggle_reflections", "toggle_sky", "toggle_shadows", "toggle_dynamic_lighting"):
                                apply_source_preference(native, {"operation": "source_graphics", "action": action[7:]})
                                publish()
                            elif action in ("map", "menu", "select_spell", "assign_spell", "mark_spell", "cycle_marked_spell"):
                                if not self.running or self.paused: raise ValueError("game must be playing")
                                if action == "map": extra = {"abandon_action": "toggle_gameplay_map"}
                                elif action == "menu":
                                    menu_action = value.get("menu_action")
                                    if menu_action not in ("open_spell_menu", "close_spell_menu", "toggle_gameplay_map", "show_player_information", "hide_player_information", "close_gameplay_menus", "open_abandon_confirmation", "confirm_abandon", "cancel_abandon_confirmation"):
                                        raise ValueError("invalid menu action")
                                    extra = {"abandon_action": menu_action}
                                elif action == "cycle_marked_spell":
                                    hand, direction = value.get('hand'), value.get('direction')
                                    if hand not in ('left', 'right') or direction not in ('next', 'previous'):
                                        raise ValueError('invalid marked spell cycle')
                                    if native.player_menu_state() not in (0, 4, 6, 7):
                                        raise ValueError('marked spell cycle requires flight or map')
                                    extra = {'cycle_marked_spell': {'hand': hand, 'direction': direction}}
                                else:
                                    spell = value.get("spell_id")
                                    if not isinstance(spell, str) or not 1 <= len(spell) <= 160:
                                        raise ValueError("invalid spell id")
                                    if action == "select_spell": extra = {"select_spell": spell}
                                    elif action == 'mark_spell':
                                        hand, holder = value.get('hand'), value.get('holder_actor')
                                        if (hand not in ('none', 'left', 'right') or not isinstance(holder, str) or
                                                not holder.isascii() or not holder.isdecimal() or len(holder) > 20 or int(holder) > 2**64 - 1):
                                            raise ValueError('invalid spell mark')
                                        if native.player_menu_state() not in (5, 8):
                                            raise ValueError('spell marking requires the spell menu')
                                        extra = {'mark_spell': {'spell_id': spell, 'hand': hand, 'holder_actor': holder}}
                                    else:
                                        tier, hand = value.get("tier"), value.get("hand")
                                        if type(tier) is not int or not 0 <= tier <= 2 or hand not in ("left", "right"):
                                            raise ValueError("invalid spell assignment")
                                        extra = {"assign_spell": {"spell_id": spell, "tier": tier, "hand": hand}}
                                if action == "menu" and menu_action in ("open_abandon_confirmation", "confirm_abandon", "cancel_abandon_confirmation"):
                                    if in_coop_slot: coop_commands[coop_slot] = dict(NEUTRAL)
                                    else: command = dict(NEUTRAL)
                                if world and not self.modern:
                                    target_q = coop_pending[coop_slot] if in_coop_slot else pending_steps
                                    if len(target_q) >= 128: raise ValueError('too many pending game controls')
                                    target_q.append((action, extra))
                                else:
                                    map_states = (6, 7, 8, 11, 12, 14)
                                    map_before = native.player_menu_state() in map_states if action == "map" else None
                                    step(menu_turn(command, extra, elapsed_centiseconds()))
                                    if action == "map" and (native.player_menu_state() in map_states) != map_before:
                                        command.update(cast_selected=False, cast_left=False, cast_right=False)
                                    if not finish_if_ready(): publish()
                            else:
                                is_save = action in ("save", "save_slot")
                                is_load = action in ("load", "load_slot")
                                if action == "load_slot":
                                    if self.slots is None:
                                        raise ValueError("named save slots are unavailable")
                                    saved = self.slots.load(value.get("slot"))
                                elif action == "load" and saved is None and self.save_path and self.save_path.is_file():
                                    saved = self.save_path.read_bytes()
                                if action == "reset" and self.paused:
                                    native.control("resume", saved)
                                    saved = native.control("reset", saved)
                                    native.control("pause", saved)
                                else:
                                    native_action = "save" if is_save else "load" if is_load else action
                                    saved = native.control(native_action, saved)
                                if action == "save_slot":
                                    if self.slots is None:
                                        raise ValueError("named save slots are unavailable")
                                    self.slots.save(value.get("slot"), value.get("name", ""), saved,
                                                    level_id=self.level_id, phase=self.phase)
                                if is_save and self.save_path:
                                    self.save_path.parent.mkdir(parents=True, exist_ok=True)
                                    with tempfile.NamedTemporaryFile(dir=self.save_path.parent, prefix=".original-save-", delete=False) as output:
                                        temporary = Path(output.name)
                                        output.write(saved); output.flush(); os.fsync(output.fileno())
                                    os.replace(temporary, self.save_path)
                                if is_save: self.has_save = True
                                if action == "reset" or is_load:
                                    pending_steps.clear()
                                    if self.coop is not None:
                                        for q in coop_pending.values():
                                            q.clear()
                                        for bslot in list(coop_commands):
                                            coop_commands[bslot] = dict(NEUTRAL)
                                        coop_menu_states.clear()
                                        if wingman_pilot is not None:
                                            wingman_pilot.reset()
                                        wingman_intel = None
                                        wingman_poses.clear()
                                        wingman_lives.clear()
                                        wingman_obs_tick = -1
                                        with self.lock:
                                            for pubs in self.slot_publications.values():
                                                pubs.clear()
                                    epoch += 1
                                    self.paused = native.identity_value["mode"] == "paused"
                                    self.running = self.running and not self.paused and native.identity_value.get("session") is not None
                                    command = dict(NEUTRAL)
                                    frame_remainder = 0
                                    menu_state = None
                                    if native.identity_value.get("session") is not None:
                                        with self.lock:
                                            self.phase = "loading"
                                            self.publications.clear()
                                        try: bind_package()
                                        except Exception as exc:
                                            update_phase()
                                            with self.lock:
                                                self.assets = None; self.world_assets = None
                                                self.ready = False; self.can_refresh_assets = True
                                                self.error = f"{type(exc).__name__}: {exc}"
                                            raise
                                    update_phase()
                                if native.identity_value.get("session") is not None: publish()
                        else: raise ValueError("invalid request kind")
                        if stream_event is not None:
                            done.put((True, {}))
                        else:
                            if in_coop_slot and self.coop is not None:
                                next_seq = self.slot_sequences.get(coop_slot, 0) + 1
                                with self.lock:
                                    self.slot_sequences[coop_slot] = next_seq
                            elif not in_coop_slot:
                                self.next_sequence += 1
                                next_seq = self.next_sequence
                            else:
                                next_seq = self.next_sequence
                            result = {"ok": True, "next_sequence": next_seq,
                                      "running": self.running, "paused": self.paused,
                                      "phase": self.phase, "campaign_menu": self.campaign_menu,
                                      "level_id": self.level_id, "asset_revision": self.asset_revision,
                                      "speech_enabled": self.speech_enabled,
                                      "speech_available": speech.cache is not None,
                                      "media": self.media_view,
                                      "save_slots": self.slots.list_slots() if self.slots else []}
                            if console_reply is not None: result['console'] = console_reply
                            if ping_applied is not None: result['ping'] = ping_applied
                            if frontend_reply is not None:
                                result['frontend'] = frontend_reply
                                prefs = native.identity_value['player_preferences']['preferences']
                                result['joystick'] = {k: prefs[k] for k in (
                                    'input_device', 'joystick_response', 'joystick_dead_zone', 'joystick_calibration') if k in prefs}
                                result['joystick']['setup'] = native.lib.mc_browser_frontend_joystick_setup()
                                result['abandon_open'] = self.phase == 'playing' and native.player_menu_state() in (13, 14)
                            if tmap_applied is not None: result['tmap_applied'] = tmap_applied
                            if speed_applied is not None: result['speed_applied'] = speed_applied
                            if brightness_applied is not None: result['brightness_applied'] = brightness_applied
                            if viewport_applied is not None: result['viewport_applied'] = viewport_applied
                            if in_coop_slot and self.coop is not None:
                                self.slot_last[coop_slot] = (value, result)
                            elif not in_coop_slot:
                                self.last_request, self.last_reply = value, result
                            done.put((True, result))
                    except Exception as exc: done.put((False, str(exc)))
                    finally:
                        if load_started is not None:
                            # The client is waiting for this synchronous restore,
                            # not absent while the owner resolves its package.
                            now = time.monotonic()
                            self.last_contact = min(now, self.last_contact + (now - load_started))
                now = time.monotonic()
                # A half-open connection can keep receiving snapshots while its
                # release is lost. Held casts require fresh input from that hand.
                for slot, expires in list(held_cast_until.items()):
                    if now >= expires:
                        current = coop_commands.get(slot) if self.coop is not None else command if slot == 0 else None
                        if current is not None:
                            current.pop("cast_left_held", None)
                            current.pop("cast_right_held", None)
                        del held_cast_until[slot]
                idle_timeout = 60.0 if (self.coop is not None or now < solo_launch_grace_until) else 1.5
                if self.running and (now - self.last_contact > idle_timeout or
                                     (not draw_ready and draw_wait_started is not None and now - draw_wait_started > idle_timeout)):
                    native.control("pause", saved); self.paused = True; self.running = False
                    update_phase()
                    command = dict(NEUTRAL)
                    for bslot in list(coop_commands): coop_commands[bslot] = dict(NEUTRAL)
                    publish()
                if self.running and now >= deadline and draw_ready:
                    # An accepted draw services its source demand on the first
                    # turn. Discard debt beyond three turns or 100 ms.
                    geometry = bool(world) and not self.modern
                    limit = self.geometry_turn_limit if geometry else 1
                    deadline = max(deadline, now - min(.1, (limit - 1) / (30 * timescale)))
                    turns, finished = 0, False
                    batch_started = time.monotonic()
                    while self.running and turns < limit and time.monotonic() >= deadline:
                        action = None
                        if self.coop is not None:
                            cs = elapsed_centiseconds()
                            human_count = self.coop["human_count"]
                            sim_slots = self.coop["sim_slots"]
                            wingman_cmds = {}
                            if wingman_pilot is not None and self.coop["wingmen"] > 0:
                                _, cur_gen, cur_tick = native.counters()
                                if not wingman_poses or cur_tick < wingman_obs_tick or (cur_tick - wingman_obs_tick) >= 3:
                                    for bslot in range(human_count, len(sim_slots)):
                                        native.set_presentation_slot(sim_slots[bslot])
                                        w_obs = native.observe()
                                        w_pose = pose_from_observation(w_obs)
                                        wingman_poses[bslot] = (w_pose["x"], w_pose["y"], w_pose["z"], w_pose["yaw"])
                                        try:
                                            wingman_lives[bslot] = read_hud(
                                                native.lib, native.handle.value, cur_gen, cur_tick
                                            )["local_player_life"]
                                        except RuntimeError:
                                            pass
                                    native.set_presentation_slot(0)
                                    wingman_obs_tick = cur_tick
                                intel = wingman_intel or {}
                                human_poses = intel.get("human_poses") or {}
                                leader_pose = human_poses.get(0)
                                if leader_pose is None:
                                    lp = pose_from_observation(native.observe())
                                    leader_pose = (lp["x"], lp["y"], lp["z"], lp["yaw"])
                                if self.coop["mode"] == "pvp":
                                    wingman_cmds = rival_pilot_commands(
                                        wingman_pilot, cur_tick, wingman_poses, human_poses, wingman_lives, intel,
                                    )
                                else:
                                    wingman_cmds = wingman_pilot.step_all(
                                        cur_tick,
                                        wingman_poses,
                                        leader_pose,
                                        intel,
                                        self.ping,
                                        human_poses=human_poses,
                                        wingman_lives=wingman_lives,
                                        terrain_heights=intel.get("terrain_heights"),
                                    )
                            batch_cmds = {}
                            for bslot, sim_slot in enumerate(sim_slots):
                                if bslot < human_count:
                                    q = coop_pending.get(bslot)
                                    if q:
                                        slot_action, extra = q.popleft()
                                        action = slot_action
                                        batch_cmds[sim_slot] = menu_turn(coop_commands[bslot], extra, cs)
                                        if slot_action == 'map':
                                            coop_commands[bslot].update(cast_selected=False, cast_left=False, cast_right=False,
                                                                        cast_left_held=False, cast_right_held=False)
                                    else:
                                        applied_inputs[bslot] = pending_inputs.get(bslot)
                                        cur = coop_commands.get(bslot, dict(NEUTRAL))
                                        batch_cmds[sim_slot] = {**cur, "elapsed_centiseconds": cs}
                                        next_c = {**cur, "cast_selected": False, "cast_left": False, "cast_right": False}
                                        for k in ("remove_castle_stage", "recover_player", "full_stop", "surrender_player"):
                                            next_c.pop(k, None)
                                        if cur.get("full_stop"): recenter(next_c)
                                        coop_commands[bslot] = next_c
                                else:
                                    w_cmd = wingman_cmds.get(bslot, NEUTRAL)
                                    batch_cmds[sim_slot] = {**w_cmd, "elapsed_centiseconds": cs}
                            native.step_batch(batch_cmds)
                            if self.music_asset is not None and native.identity_value.get('session') is not None:
                                music_clock.after_step()
                            native.set_presentation_slot(0)
                        elif pending_steps:
                            action, extra = pending_steps.popleft()
                            map_states = (6, 7, 8, 11, 12, 14)
                            map_before = native.player_menu_state() in map_states if action == 'map' else None
                            step(menu_turn(command, extra, elapsed_centiseconds()))
                            if action == 'map' and (native.player_menu_state() in map_states) != map_before:
                                command.update(cast_selected=False, cast_left=False, cast_right=False,
                                               cast_left_held=False, cast_right_held=False)
                        else:
                            applied_inputs[0] = pending_inputs.get(0)
                            step(selected_cast_or_recovery(native,
                                {**command, "elapsed_centiseconds": elapsed_centiseconds()}))
                            command = {**command, "cast_selected": False, "cast_left": False, "cast_right": False}
                            command.pop("remove_castle_stage", None)
                            command.pop("recover_player", None)
                            command.pop("full_stop", None)
                            command.pop("surrender_player", None)
                        turns += 1
                        deadline += 1/(30 * timescale)
                        observation = native.observe()
                        # Drain real events on every simulated turn, including
                        # those between browser presentations, so source audio
                        # voice arbitration and objective notices do not lag.
                        if geometry:
                            gameplay_audio.poll(observation, self.gameplay_samples, True)
                            speech.consume(effects.poll(observation))
                        finished = finish_if_ready(observation)
                        # Every explicit control gets its own observable frame.
                        if finished or action is not None or time.monotonic() - batch_started >= .1: break
                    if not finished: publish()
                    now = time.monotonic()
                    if (turns == limit or now - batch_started >= .1) and deadline <= now:
                        deadline = now + 1 / (30 * timescale)
        except Exception as exc:
            with self.pub_cond:
                self.error = f"{type(exc).__name__}: {exc}"; self.ready = False; self.running = False
                self.pub_cond.notify_all()
        finally:
            if frontend is not None: frontend.close()
            if native is not None: native.close()
            if campaign_native is not None and campaign_native is not native: campaign_native.close()

    def close(self):
        self.stop.set()
        with self.pub_cond: self.pub_cond.notify_all()
        try: self.items.put_nowait(None)
        except queue.Full: pass
        self.thread.join(timeout=30)


def host_alias(value):
    """Accept one explicit DNS/IPv4 host and port, never a pattern or URL."""
    match = re.fullmatch(r"([A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?):([0-9]{1,5})", value)
    if not match or not 1 <= int(match.group(2)) <= 65535:
        raise argparse.ArgumentTypeError("host alias must be an explicit hostname:port")
    hostname = match.group(1)
    if any(not label or len(label) > 63 or label.startswith("-") or label.endswith("-")
           for label in hostname.split(".")) or len(hostname) > 253:
        raise argparse.ArgumentTypeError("host alias has an invalid hostname")
    return hostname.lower() + ":" + str(int(match.group(2)))


class Server(ThreadingHTTPServer):
    daemon_threads = True
    # Four browsers can open six HTTP connections each at the same instant,
    # plus streams and audio. Leave room for that burst while the accept
    # thread is busy. This queues sockets, without preallocating workers.
    request_queue_size = 64

    def __init__(self, address, bridge, web_root, allowed_hosts=(), default_look=None):
        super().__init__(address, Handler)
        self.bridge, self.web_root = bridge, web_root.resolve() if web_root else None
        bridge.web_root = self.web_root or Path(__file__).parent
        self.launcher = boot_launcher().LauncherLink(
            bridge.library, self.web_root, bridge.desktop_frontend
        ) if self.web_root and not os.environ.get("MC2_STANDALONE") else None
        self.default_look = default_look or ("voxel" if getattr(bridge, "voxels", False) else None)
        self.secret = secrets.token_bytes(32)
        self.controller = None
        self.controller_seen = 0.0
        self.controller_lock = threading.Lock()
        self.gzip_cache = {}
        self.gzip_lock = threading.Lock()
        host, _ = address
        port = self.server_port
        self.allowed_hosts = {f"{host}:{port}", *(host_alias(alias) for alias in allowed_hosts)}
        if host in ("127.0.0.1", "localhost"):
            self.allowed_hosts.update({f"127.0.0.1:{port}", f"localhost:{port}",
                                       "127.0.0.1:8878", "localhost:8878"})


class Handler(BaseHTTPRequestHandler):
    server: Server

    def log_message(self, fmt, *args): pass

    def send_data(self, status, data, content_type="application/json", cookie=None, content_encoding=None,
                  scene_pending=False, cache_control="no-store", uncompressed_length=None, vary=None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", cache_control)
        self.send_header("X-Content-Type-Options", "nosniff")
        if scene_pending: self.send_header("X-Scene-Pending", "1")
        if content_encoding: self.send_header("Content-Encoding", content_encoding)
        if uncompressed_length is not None: self.send_header("X-Uncompressed-Length", str(uncompressed_length))
        if vary: self.send_header("Vary", vary)
        if cookie: self.send_header("Set-Cookie", f"mc_original={cookie}; HttpOnly; SameSite=Strict; Path=/")
        self.end_headers()
        try: self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError): pass

    def send_compressible(self, cache_key, raw, content_type, cache_control="no-store"):
        accepts_gzip = any(part.strip().lower().split(";", 1)[0] == "gzip"
                           for part in self.headers.get("Accept-Encoding", "").split(","))
        if accepts_gzip and len(raw) >= 4096:
            key = (cache_key, len(raw))
            with self.server.gzip_lock:
                compressed = self.server.gzip_cache.get(key)
            if compressed is None:
                compressed = gzip.compress(raw, compresslevel=1)
                with self.server.gzip_lock:
                    if len(self.server.gzip_cache) >= 24:
                        self.server.gzip_cache.clear()
                    self.server.gzip_cache[key] = compressed
            return self.send_data(
                200, compressed, content_type,
                content_encoding="gzip",
                cache_control=cache_control,
                uncompressed_length=len(raw),
                vary="Accept-Encoding",
            )
        return self.send_data(200, raw, content_type, cache_control=cache_control, uncompressed_length=len(raw))

    def send_json(self, status, data, cookie=None):
        self.send_data(status, json.dumps(data, separators=(",", ":")).encode(), cookie=cookie)

    def send_wave(self, source, size):
        try: selected = byte_range(self.headers.get('Range'), size)
        except ValueError:
            self.send_response(416)
            self.send_header('Content-Range', f'bytes */{size}')
            self.send_header('Content-Length', '0')
            self.end_headers()
            return
        start, end = selected if selected else (0, size - 1)
        self.send_response(206 if selected else 200)
        self.send_header('Content-Type', 'audio/wav')
        self.send_header('Accept-Ranges', 'bytes')
        self.send_header('Content-Length', str(end - start + 1))
        if selected: self.send_header('Content-Range', f'bytes {start}-{end}/{size}')
        self.send_header('Cache-Control', 'no-store')
        self.send_header('X-Content-Type-Options', 'nosniff')
        self.end_headers()
        source.seek(start)
        remaining = end - start + 1
        try:
            while remaining:
                chunk = source.read(min(1024 * 1024, remaining))
                if not chunk: break
                self.wfile.write(chunk)
                remaining -= len(chunk)
        except (BrokenPipeError, ConnectionResetError): pass

    def host_allowed(self):
        return self.headers.get("Host", "") in self.server.allowed_hosts

    def controller_cookie(self):
        jar = cookies.SimpleCookie()
        try: jar.load(self.headers.get("Cookie", ""))
        except cookies.CookieError: return None
        if "mc_original" not in jar: return None
        value = jar["mc_original"].value
        nonce, separator, signature = value.partition(".")
        if not separator or len(nonce) > 64: return None
        expected = hmac.new(self.server.secret, nonce.encode(), hashlib.sha256).hexdigest()
        return value if secrets.compare_digest(signature, expected) else None

    def modern_asset(self, path):
        parts = path.split('/')
        if len(parts) != 5 or parts[:3] != ['', 'original-api', 'modern-assets']:
            return self.send_json(404, {'error': 'not found'})
        family, name = parts[3:]
        if family not in ('characters', 'world') or not re.fullmatch(r'[A-Za-z0-9_.-]+', name) or name in ('.', '..'):
            return self.send_json(404, {'error': 'not found'})
        root = (MODERN_ASSETS / family).resolve()
        if not root.is_relative_to(MODERN_ASSETS.resolve()): return self.send_json(404, {'error': 'not found'})
        manifest_path = root / 'manifest.json'
        try:
            with open_asset_file(manifest_path) as source:
                info = os.fstat(source.fileno())
                if not stat.S_ISREG(info.st_mode) or info.st_size > 1_000_000: raise ValueError('invalid manifest')
                raw = source.read(1_000_001)
                if len(raw) > 1_000_000: raise ValueError('invalid manifest')
            manifest = json.loads(raw)
            if manifest.get('schema') != f'mc-browser-modern-{family}/v1' or not isinstance(manifest.get('files'), dict):
                raise ValueError('invalid manifest')
            if name == 'manifest.json': return self.send_data(200, raw, 'application/json')
            entry = manifest['files'].get(name) or manifest['files'].get(f'{family}/{name}')
            if not isinstance(entry, dict): return self.send_json(404, {'error': 'asset not allowlisted'})
            expected_size, expected_hash = entry.get('bytes'), entry.get('sha256')
            if type(expected_size) is not int or not 0 <= expected_size <= 100_000_000 or not isinstance(expected_hash, str) or not re.fullmatch(r'[0-9a-f]{64}', expected_hash):
                raise ValueError('invalid asset receipt')
            asset = root / name
            with open_asset_file(asset) as source:
                info = os.fstat(source.fileno())
                if not stat.S_ISREG(info.st_mode) or info.st_size != expected_size: raise ValueError('asset size mismatch')
                digest = hashlib.sha256()
                while chunk := source.read(1024 * 1024): digest.update(chunk)
                if digest.hexdigest() != expected_hash: raise ValueError('asset hash mismatch')
                source.seek(0)
                self.send_response(200)
                self.send_header('Content-Type', mimetypes.guess_type(name)[0] or 'application/octet-stream')
                self.send_header('Content-Length', str(expected_size))
                self.send_header('Cache-Control', 'no-store')
                self.send_header('X-Content-Type-Options', 'nosniff')
                self.end_headers()
                try:
                    while chunk := source.read(1024 * 1024): self.wfile.write(chunk)
                except (BrokenPipeError, ConnectionResetError): pass
        except (OSError, ValueError, TypeError, json.JSONDecodeError):
            return self.send_json(503, {'error': 'modern asset pack unavailable or invalid'})

    def do_GET(self):
        if not self.host_allowed(): return self.send_json(403, {"error": "invalid host"})
        target = urlsplit(self.path); bridge = self.server.bridge
        if target.path == "/api/boot/catalog":
            return self.send_json(200, ai_catalog())
        if target.path == "/original-api/stream":
            return self.game_stream(parse_qs(target.query))
        if target.path == '/original-api/startup-menu':
            try:
                cache_dir = (bridge.help_cache or INSTALLED_FRONTEND / 'menu').resolve(strict=True)
                manifest = json.loads((cache_dir / 'manifest.json').read_text(encoding='utf-8'))
                lang_manifest = json.loads((cache_dir / 'language/manifest.json').read_text(encoding='utf-8'))
                loc = lang_manifest['locales'][0]
                records_bytes = (cache_dir / 'language' / loc['records_path']).read_bytes()
                help_texts = {}
                for row in list(manifest['startup'].get('buttons', [])) + list(manifest['startup'].get('help', [])):
                    sel = row.get('text_selector')
                    if sel is not None and sel not in help_texts and sel < len(loc['records']):
                        rec = loc['records'][sel]
                        help_texts[str(sel)] = records_bytes[rec['offset']:rec['offset'] + rec['bytes']].decode('ascii', errors='replace')
                return self.send_json(200, {
                    'startup': manifest['startup'],
                    'click_sound': manifest.get('click_sound'),
                    'help_texts': help_texts,
                })
            except (OSError, ValueError, KeyError, TypeError) as exc:
                return self.send_json(503, {'error': str(exc)})
        if target.path.startswith('/original-api/startup-menu/file/'):
            name = Path(target.path).name
            if not name or name != target.path.split('/original-api/startup-menu/file/', 1)[1]:
                return self.send_json(400, {'error': 'invalid startup-menu filename'})
            cache_dir = (bridge.help_cache or INSTALLED_FRONTEND / 'menu').resolve(strict=True)
            file_path = (cache_dir / name).resolve()
            if not file_path.is_relative_to(cache_dir) or not file_path.is_file():
                return self.send_json(404, {'error': 'startup-menu file not found'})
            ctype = 'audio/wav' if name.endswith('.wav') else 'application/octet-stream'
            return self.send_data(200, file_path.read_bytes(), ctype)
        if target.path == '/original-api/frontend-art' or target.path in (
            '/original-api/frontend-art/map.png', '/original-api/frontend-art/title.png',
            '/original-api/frontend-art/settings.png', '/original-api/frontend-art/available.png',
            '/original-api/frontend-art/completed.png',
        ):
            try:
                art = frontend_art(bridge.help_cache or INSTALLED_FRONTEND / 'menu')
                if target.path == '/original-api/frontend-art':
                    return self.send_json(200, art.manifest)
                name = Path(target.path).stem
                return self.send_data(200, art.images[name], 'image/png')
            except (OSError, ValueError, KeyError, TypeError) as exc:
                return self.send_json(503, {'error': str(exc)})
        if target.path.startswith('/original-api/modern-assets/'):
            return self.modern_asset(target.path)
        if target.path == "/original-api/status":
            token = self.controller_cookie()
            if not token:
                nonce = secrets.token_urlsafe(24)
                token = nonce + "." + hmac.new(self.server.secret, nonce.encode(), hashlib.sha256).hexdigest()
            q = parse_qs(target.query)
            slot_arg = int(q["slot"][0]) if "slot" in q and q["slot"][0].isdigit() else None
            status = bridge.status(slot=slot_arg)
            art = getattr(bridge, "art_override", None)
            status["visual_pack"] = bool(art and (art[1] / "pack.json").is_file() or
                                         self.server.web_root and (self.server.web_root / "assets/visual-pack/pack.json").is_file())
            status["legacy_repaint"] = bool(
                art and art[0] == "repainted" and (art[1] / "manifest.json").is_file() or
                self.server.web_root and (self.server.web_root / "assets/review/nightspire-art/repainted/manifest.json").is_file())
            return self.send_json(200, status, cookie=token)
        if target.path in ('/original-api/media/metadata', '/original-api/media/frame', '/original-api/media/audio', '/original-api/media/credits'):
            media = bridge.media
            if not media: return self.send_json(503, {'error': 'media is not bound'})
            try:
                params = parse_qs(target.query)
                if target.path.endswith('/metadata'): return self.send_json(200, media.metadata)
                if target.path.endswith('/audio'):
                    index = int(params['index'][0])
                    return self.send_data(200, media.audio_bytes(index), 'audio/wav')
                if target.path.endswith('/credits'):
                    with bridge.lock: view = bridge.media_view
                    if not view or (view.get('campaign_return') or {}).get('phase') != 'credits':
                        return self.send_json(410, {'error': 'credits are not active'})
                    return self.send_data(200, media.credits_frame(), 'application/octet-stream')
                epoch, frame = int(params['epoch'][0]), int(params['frame'][0])
                with bridge.lock: view = bridge.media_view
                if not view or (view['epoch'], view['frame_index']) != (epoch, frame):
                    return self.send_json(410, {'error': 'media frame is stale'})
                return self.send_data(200, media.frame(view), 'application/octet-stream')
            except (KeyError, ValueError, IndexError, OSError) as exc:
                return self.send_json(503, {'error': str(exc)})
        if target.path in ("/original-api/assets/manifest", "/original-api/assets/blob"):
            token = parse_qs(target.query).get("preview", [None])[0]
            assets, revision = display_assets(bridge, token, landscape=False)
            if not assets: return self.send_json(503, {"error": "loading"})
            if target.path.endswith("/manifest"):
                return self.send_compressible(("hud-manifest", revision),
                                              json.dumps(assets.manifest, separators=(",", ":")).encode(), "application/json")
            return self.send_compressible(("hud-blob", revision), assets.blob, "application/octet-stream")
        if target.path in ('/original-api/assets/gameplay-music', '/original-api/assets/title-music'):
            try:
                if target.path.endswith('/title-music'):
                    source, size = bridge.owner_media().open_title_music()
                else:
                    revision = int(parse_qs(target.query)['revision'][0])
                    with bridge.lock:
                        asset, current = bridge.music_asset, bridge.asset_revision
                    if revision != current: return self.send_json(410, {'error': 'music revision is stale'})
                    if asset is None: return self.send_json(404, {'error': 'campaign music is unavailable'})
                    source, size = asset.open()
                with source:
                    self.send_wave(source, size)
            except (KeyError, ValueError, OSError) as exc:
                return self.send_json(503, {'error': str(exc)})
            return
        if target.path == '/original-api/assets/gameplay-sound':
            try:
                params = parse_qs(target.query)
                sound, revision = int(params['id'][0]), int(params['revision'][0])
                with bridge.lock:
                    samples = bridge.gameplay_samples if bridge.asset_revision == revision else None
                data = samples.sample(sound) if samples else None
                if data is None: return self.send_json(404, {'error': 'gameplay sound unavailable'})
                return self.send_data(200, data, 'audio/wav')
            except (KeyError, ValueError, IndexError):
                return self.send_json(400, {'error': 'invalid gameplay sound request'})
        if target.path == '/original-api/assets/objective-speech':
            try:
                params = parse_qs(target.query)
                generation, sequence, revision = (int(params[key][0]) for key in ('generation', 'sequence', 'revision'))
                with bridge.lock:
                    data = bridge.speech_segments.get((generation, sequence)) if bridge.asset_revision == revision else None
                if data is None: return self.send_json(404, {'error': 'objective speech unavailable or stale'})
                return self.send_data(200, data, 'audio/wav')
            except (KeyError, ValueError, IndexError):
                return self.send_json(400, {'error': 'invalid objective speech request'})
        if target.path in ("/original-api/world-assets/manifest", "/original-api/world-assets/blob"):
            token = parse_qs(target.query).get("preview", [None])[0]
            assets, revision = display_assets(bridge, token, landscape=True)
            if not assets: return self.send_json(503, {"error": "world assets unavailable"})
            base_only = parse_qs(target.query).get("frames") == ["base"]
            manifest, blob = assets.base_frames if base_only else (assets.manifest, assets.blob)
            if target.path.endswith("/manifest"):
                return self.send_compressible(("world-manifest", revision, base_only),
                                              json.dumps(manifest, separators=(",", ":")).encode(), "application/json")
            return self.send_compressible(("world-blob", revision, base_only), blob, "application/octet-stream")
        if target.path in ("/original-api/frame", "/original-api/world-frame", "/original-api/world-packet", "/original-api/modern-frame", "/original-api/terrain", "/original-api/state", "/original-api/observation", "/original-api/world-map", "/original-api/voxel"):
            params = parse_qs(target.query)
            bundling = target.path.endswith('/world-packet')
            if bundling and (bridge.renderer != 'geometry' or bridge.modern):
                return self.send_json(404, {"error": "renderer unavailable"})
            try:
                requested = int(params["sequence"][0]) if "sequence" in params else None
                if requested is not None and requested < 0: raise ValueError()
                after = int(params["after"][0]) if bundling and "after" in params else None
                generation = int(params["generation"][0]) if bundling and "generation" in params else None
                slot_arg = int(params["slot"][0]) if "slot" in params else None
                if slot_arg is not None and not 0 <= slot_arg < 4: raise ValueError()
                if after is not None and not 0 <= after < 2**64: raise ValueError()
                if generation is not None and not 0 <= generation < 2**64: raise ValueError()
            except (ValueError, IndexError): return self.send_json(400, {"error": "invalid publication sequence"})
            if bundling and after is not None and generation is not None and params.get("wait") == ["1"]:
                publication = bridge.wait_publication(after, generation, slot=slot_arg)
            else:
                publication = bridge.publication(requested, slot=slot_arg)
            if publication is None:
                if requested is None and bridge.ready and bridge.phase not in ("playing", "paused"):
                    return self.send_data(204, b"", "application/octet-stream")
                return self.send_json(410 if requested is not None else 503, {"error": "publication unavailable"})
            if bundling:
                sequence, frame, state, observation, *_ = publication
                if sequence == after and state["runtime_generation"] == generation:
                    return self.send_data(204, b"", "application/octet-stream", scene_pending=True)
                state_bytes = json.dumps(state, default=list, separators=(",", ":")).encode()
                header = WORLD_PUBLICATION_HEADER.pack(b"MCB1", len(frame), len(state_bytes), len(observation))
                return self.send_data(200, b"".join((header, frame, state_bytes, observation)), "application/octet-stream")
            if target.path.endswith('/modern-frame'):
                if bridge.renderer != 'geometry': return self.send_json(404, {'error': 'renderer unavailable'})
                if publication[6] is None: return self.send_json(503, {'error': bridge.modern_error or 'modern observation unavailable'})
                return self.send_data(200, publication[6], 'application/octet-stream')
            if target.path.endswith('/voxel'):
                if len(publication) < 8 or publication[7] is None: return self.send_json(404, {'error': 'voxel world unavailable'})
                return self.send_json(200, publication[7])
            if target.path in ("/original-api/frame", "/original-api/world-frame"):
                expected = "geometry" if target.path.endswith("/world-frame") else "indexed"
                if bridge.renderer != expected: return self.send_json(404, {"error": "renderer unavailable"})
                return self.send_data(200, publication[1], "application/octet-stream")
            if target.path.endswith("/terrain"):
                if publication[5] is None: return self.send_json(404, {"error": "terrain unavailable"})
                if any(part.strip().lower() == 'gzip' for part in self.headers.get('Accept-Encoding', '').split(',')):
                    return self.send_data(200, compressed_terrain(publication[5]), "application/octet-stream", content_encoding="gzip")
                return self.send_data(200, publication[5], "application/octet-stream")
            if target.path.endswith("/observation"): return self.send_data(200, publication[3], "application/octet-stream")
            if target.path.endswith("/world-map"):
                if publication[4] is None: return self.send_json(404, {"error": "world map is closed"})
                return self.send_data(200, publication[4], "application/octet-stream")
            return self.send_data(200, json.dumps(publication[2], default=list, separators=(",", ":")).encode())
        art = getattr(bridge, "art_override", None)
        if art and target.path.startswith("/assets/visual-pack/") and (art[1] / "pack.json").is_file():
            relative = target.path.removeprefix("/assets/visual-pack/")
            path = (art[1] / relative).resolve()
            if path.is_relative_to(art[1].resolve()) and path.is_file():
                ctype = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
                cache = "no-store" if path.suffix.lower() == ".json" else "public, max-age=86400"
                if path.suffix.lower() == ".png":
                    # The atlas already contains a DEFLATE stream. Compressing
                    # multi-megabyte images again delays the first byte.
                    return self.send_data(200, path.read_bytes(), ctype, cache_control=cache)
                return self.send_compressible(("v2-pack", str(path), int(path.stat().st_mtime_ns)), path.read_bytes(), ctype, cache_control=cache)
            return self.send_json(404, {"error": "visual pack asset not found"})
        if art and target.path.startswith(f"/assets/review/nightspire-art/{art[0]}/"):
            name = target.path.rsplit("/", 1)[-1]
            if name in ("manifest.json", "terrain.png", "sprites.png", "sky.png"):
                try:
                    return self.send_data(200, (art[1] / name).read_bytes(),
                                          mimetypes.guess_type(name)[0] or "application/octet-stream")
                except OSError as error:
                    return self.send_json(404, {"error": str(error)})
        if self.server.web_root and target.path == "/" and self.server.default_look:
            query = dict(parse_qsl(target.query))
            query.setdefault("visual", self.server.default_look)
            self.send_response(302)
            self.send_header("Location", "/original.html?" + urlencode(query))
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if self.server.web_root and (target.path in ("/", "/original.html") or target.path.startswith("/assets/")):
            name = "original.html" if target.path == "/" else target.path.lstrip("/")
            path = (self.server.web_root / name).resolve()
            if path.is_relative_to(self.server.web_root) and path.is_file():
                content_type = mimetypes.guess_type(path.name)[0] or "application/octet-stream"
                if path.suffix in (".html", ".js", ".css", ".wasm"):
                    # Only Vite's content-addressed modules are immutable. The
                    # entry point and per-session API responses must stay fresh.
                    hashed = re.fullmatch(r"assets/[\w.-]+-[\w-]{8,}\.(?:js|css|wasm)", name)
                    return self.send_compressible(
                        ("web", name, path.stat().st_mtime_ns), path.read_bytes(), content_type,
                        cache_control="private, max-age=31536000, immutable" if hashed else "no-store",
                    )
                return self.send_data(200, path.read_bytes(), content_type)
        self.send_json(404, {"error": "not found"})

    def controller_slot(self, params):
        token = self.controller_cookie()
        if not token:
            raise PermissionError("controller cookie required")
        coop_slot = None
        if "slot" in params:
            try:
                coop_slot = int(params["slot"][0])
                if not 0 <= coop_slot < 4: raise ValueError()
            except ValueError:
                raise ValueError("invalid co-op slot")
        coop_state = self.server.bridge.coop
        coop_active = (
            coop_state is not None
            and coop_slot is not None
            and 0 <= coop_slot < coop_state.get("human_count", coop_state["player_count"])
        )
        if coop_state is not None and coop_slot is not None and not coop_active:
            raise ValueError("invalid co-op slot")
        with self.server.controller_lock:
            now = time.monotonic()
            if not coop_active:
                if self.server.controller not in (None, token):
                    if now - self.server.controller_seen <= 1.5 or self.server.bridge.running:
                        raise BlockingIOError("another controller is active")
                self.server.controller = token
            self.server.controller_seen = now
        return coop_slot if coop_active else None

    def admission_error(self, exc):
        status = 403 if isinstance(exc, PermissionError) else 409 if isinstance(exc, BlockingIOError) else 400
        return self.send_json(status, {"error": str(exc)})

    def game_command(self, kind, data, slot, stream_event=None):
        control_fields = {"debug_command": {"request"}, "debug_warp": {"level_id"},
                          "ai_setup": {"mod", "tier", "wingmen"}, "squad_ping": {"ping", "session"},
                          "visual_preset": {"preset"}, "timescale": {"scale"}, "menu": {"menu_action"}, "select_spell": {"spell_id"},
                          "select_mission": {"level_id"},
                          "media_frame": {"elapsed_us", "input", "escape"},
                          "frontend_frame": {"elapsed_us", "events", "full"},
                          "save_settings": {"preferences"},
                          "save_slot": {"slot", "name"},
                          "load_slot": {"slot"},
                          "source_viewport": {"direction"},
                          "mark_spell": {"spell_id", "hand", "holder_actor"},
                          "cycle_marked_spell": {"hand", "direction"},
                          "audio_complete": {"generation", "voice", "event_sequence"},
                          "speech_complete": {"generation", "event_sequence"},
                          "tmap_draw": {"runtime_generation", "session_generation", "tick", "yaw", "selectors"},
                          "assign_spell": {"spell_id", "tier", "hand"}}
        expected = ({"sequence", "command"} if kind == "input" else
                    {"sequence", "action"} | control_fields.get(data.get("action"), set()))
        if kind == "control" and data.get("action") == "tmap_draw" and "draw_sequence" in data:
            expected.add("draw_sequence")
        if kind == "control" and data.get("action") == "frontend_frame" and "map_delta" in data:
            if type(data["map_delta"]) is not bool:
                raise ValueError("invalid map delta flag")
            expected.add("map_delta")
        if set(data) != expected: raise ValueError("invalid request fields")
        data["kind"] = kind
        if slot is not None:
            data["_coop_slot"] = slot
        if stream_event is not None:
            data["_stream_event"] = stream_event
        return self.server.bridge.request(data)

    def game_stream(self, params):
        origin = urlsplit(self.headers.get("Origin", ""))
        if origin.scheme not in ("http", "https") or origin.netloc != self.headers.get("Host"):
            return self.send_json(403, {"error": "same-origin stream required"})
        bridge = self.server.bridge
        if bridge.renderer != "geometry" or bridge.modern:
            return self.send_json(404, {"error": "geometry stream unavailable"})
        try:
            slot = self.controller_slot(params)
        except (ValueError, PermissionError, BlockingIOError) as exc:
            return self.admission_error(exc)
        stream_id = secrets.token_hex(8)
        last_id = 0

        def dispatch(message, send):
            nonlocal last_id
            if not isinstance(message, dict) or self.controller_slot(params) != slot:
                raise ValueError("invalid stream controller")
            serial = message.get("id")
            data = message.get("data")
            if type(serial) is not int or serial != last_id + 1 or not isinstance(data, dict):
                raise ValueError("invalid stream command")
            last_id = serial
            kind = message.get("kind")
            if kind not in ("control", "input"): raise ValueError("invalid command kind")
            fast = kind == "input" or data.get("action") in ("tmap_draw", "reset_input")
            if kind == "input":
                if not isinstance(data.get("command"), dict):
                    raise ValueError("invalid input command")
                data["command"] = {**NEUTRAL, **data["command"]}
            if fast: data["sequence"] = 0
            try:
                result = self.game_command(kind, data, slot, [stream_id, serial] if fast else None)
            except (ValueError, queue.Full) as exc:
                if fast: raise ValueError(str(exc)) from exc
                send(1, json.dumps({"id": serial, "error": str(exc)}).encode())
                return
            if not fast:
                send(1, json.dumps({"id": serial, "result": result}, separators=(",", ":")).encode())

        def release_input():
            value = {"kind": "stream_closed", "_stream_id": stream_id, "_coop_slot": slot}
            try: bridge.request(value)
            except (ValueError, queue.Full): pass

        return stream_game(self, slot, dispatch, stream_id, release_input,
                           flow_control=params.get("flow") == ["1"])

    def do_POST(self):
        if not self.host_allowed(): return self.send_json(403, {"error": "invalid host"})
        origin = urlsplit(self.headers.get("Origin", ""))
        if origin.scheme not in ("http", "https") or origin.netloc != self.headers.get("Host"):
            return self.send_json(403, {"error": "same-origin request required"})
        target = urlsplit(self.path)
        params = parse_qs(target.query)
        if target.path == "/original-api/coop/start":
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if not 0 < length <= 4096: raise ValueError("invalid request length")
                data = json.loads(self.rfile.read(length))
                if not isinstance(data, dict): raise ValueError("request must be an object")
                data["kind"] = "coop_start"
                return self.send_json(200, self.server.bridge.request(data))
            except (ValueError, json.JSONDecodeError, queue.Full, queue.Empty) as exc:
                return self.send_json(400, {"error": str(exc) or "request timeout"})
        try:
            slot = self.controller_slot(params)
        except (ValueError, PermissionError, BlockingIOError) as exc:
            return self.admission_error(exc)
        if target.path == "/api/feedback" and os.environ.get("MC2_FEEDBACK_DIR"):
            from original_feedback import save_report
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if not 0 < length <= 4_000_000:
                    raise ValueError("Invalid report size")
                data = json.loads(self.rfile.read(length))
                identifier = save_report(os.environ["MC2_FEEDBACK_DIR"], data)
                return self.send_json(200, {"id": identifier, "local": True})
            except (ValueError, RecursionError) as error:
                return self.send_json(400, {"error": str(error)})
            except OSError:
                return self.send_json(500, {"error": "Could not save report on this computer"})
        if target.path == "/launcher/start" and self.server.launcher:
            host_ok = origin.hostname in ("127.0.0.1", "localhost")
            if not host_ok:
                return self.send_json(403, {"error": "The selector is unavailable for this host"})
            try:
                return self.send_json(200, {"port": self.server.launcher.open()})
            except (ValueError, OSError, queue.Empty) as error:
                return self.send_json(503, {"error": str(error) or "Launcher unavailable"})
        if target.path not in ("/original-api/input", "/original-api/control"):
            return self.send_json(404, {"error": "not found"})
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 4096: raise ValueError("invalid request length")
            data = json.loads(self.rfile.read(length))
            if not isinstance(data, dict): raise ValueError("request must be an object")
            kind = "input" if target.path.endswith("/input") else "control"
            return self.send_json(200, self.game_command(kind, data, slot))
        except (ValueError, json.JSONDecodeError, queue.Full, queue.Empty) as exc:
            return self.send_json(400, {"error": str(exc) or "request timeout"})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--library", type=Path, help="native runtime library")
    parser.add_argument("--packages", type=Path, help="use an explicit campaign package list")
    parser.add_argument("--game", type=Path, help="open a game manifest or installed slug")
    parser.add_argument("--check-multiplayer", action="store_true", help="verify installed network maps and their rosters, then exit")
    parser.add_argument("--mc2-demo", action="store_true", help="require a scoped multiplayer demo installation")
    parser.add_argument("--pack", help="select a visual preset or art directory")
    parser.add_argument("--launcher", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--entry-choice", choices=("Full intro", "Title disc", "Quick flight"),
                        help=argparse.SUPPRESS)
    entry = parser.add_mutually_exclusive_group()
    entry.add_argument("--replay", type=Path, help="start at this read-only campaign replay")
    entry.add_argument("--title", action="store_true", help="start at the campaign main menu")
    entry.add_argument("--probe-frame", type=Path)
    parser.add_argument("--desktop-frontend", action="store_true", help="use the desktop UI and its native runtime library")
    parser.add_argument("--intro", action="store_true", help="when starting with --title, play the startup intro first")
    parser.add_argument("--help-cache", type=Path, help="use this owner-local gameplay help cache")
    parser.add_argument("--speech-cache", type=Path, help="use this owner-local campaign speech cache")
    parser.add_argument("--profile", type=Path, default=PRIVATE / "generated/original-web-20261116/profile",
                        help="browser-owned player preferences directory")
    parser.add_argument("--renderer", choices=("indexed", "geometry"), default="indexed")
    parser.add_argument("--modern", action="store_true", help="publish native Modern observations with geometry")
    voxel = parser.add_mutually_exclusive_group()
    voxel.add_argument("--voxel", action='store_true', help="enable native NightSpire voxels from current owner terrain")
    voxel.add_argument("--voxel-seed", type=Path, help="use retained seam samples for native NightSpire voxels")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--default-look", choices=("original", "classic", "indexed", "voxel", "upscaled", "repainted", "tribute", "modern"),
                        help="open the root URL directly in this presentation")
    parser.add_argument("--port", type=int, default=8881)
    parser.add_argument("--allow-host", type=host_alias, action="append", default=[],
                        help="allow an additional exact hostname:port (repeatable)")
    parser.add_argument("--web-root", type=Path)
    parser.add_argument("--save", type=Path, default=PRIVATE / "generated/original-web-20261116/save.json")
    args = parser.parse_args()
    if args.check_multiplayer and not args.game:
        parser.error("--check-multiplayer requires --game")
    if args.mc2_demo and (not args.game or args.launcher):
        parser.error("--mc2-demo requires a dedicated --game manifest")
    if args.library is None:
        args.library = LIBRARY
    launcher = boot_launcher()
    local = Path(os.environ.get("MC_LAUNCHER_LOCAL", Path.cwd()))
    if args.launcher or args.pack or (args.game and not args.game.exists()):
        catalog = launcher.discover(args.library, ROOT, local)
        if args.launcher and not args.game and not args.pack and args.web_root and (
            len(catalog["games"]) > 1 or catalog["packs"] or discover_ai_mods(ROOT, local)
        ):
            return launcher.serve(args, ROOT, local)
        if args.game is not None:
            args.game = launcher.game_path(catalog, args.game)
        if args.pack:
            pack_path = Path(args.pack)
            if pack_path.name == "pack.json":
                pack_path = pack_path.parent
            if (pack_path / "pack.json").is_file():
                descriptor = json.loads((pack_path / "pack.json").read_text())
                if descriptor.get("schema") != "carpet-visual-pack/v2":
                    parser.error("unsupported visual pack schema")
                pack_tag = f"{descriptor.get('id', '')} {descriptor.get('name', '')}".lower()
                # A v2 pack can supply textures to Living World without changing
                # the requested renderer to the indexed art presentation.
                if args.default_look != "tribute":
                    args.default_look = "repainted" if "repaint" in pack_tag else "upscaled"
                art_path = pack_path.resolve()
            else:
                args.default_look, art_path = launcher.browser_preset(args.pack, catalog)
            args.renderer = "indexed" if args.default_look == "classic" else "geometry"
            args.modern = args.default_look == "modern"
            args.voxel = args.default_look == "voxel"
            if art_path and args.web_root:
                args.art_override = (args.default_look, art_path)
    game_id, media_cache, title_music_path, hud_cache = None, None, None, None
    if args.game:
        if args.packages or args.replay or args.probe_frame or args.intro:
            parser.error("--game cannot be combined with source campaign entry options")
        from authored_bridge import resolve_manifest, serve_game
        manifest = resolve_manifest(args.library, args.game)
        packages = manifest['packages']
        if args.mc2_demo:
            from prepare_multiplayer_demo import validate_demo
            validate_demo(args.game, packages)
        if args.check_multiplayer:
            native = Native(args.library, packages, start_at_title=True)
            try:
                maps = discover_multiplayer_maps(packages, native.multiplayer_level_info)
                playable = sorted(info["source_index"] for info, _ in maps.values() if info["playable"])
                last = 54 if args.mc2_demo else 59
                if playable != list(range(50, last + 1)):
                    parser.error(f"Expected PvP maps 50–{last} for 2, 3 and 4 players. Ready maps: {playable}")
                print(f"Verified {len(playable)} PvP maps for 2, 3 and 4 players.")
            finally:
                native.close()
            return
        schemas = {json.loads((Path(row['package_dir']) / 'manifest.json').read_text())['schema'] for row in packages}
        if schemas == {'authored-world-package/v1'}:
            if args.pack and args.pack != "classic":
                parser.error("authored games use the classic visual preset")
            return serve_game(args.game, args.library, args.host, args.port, args.web_root, args.entry_choice)
        if not all(schema.startswith('mc2-owner-campaign-package/') for schema in schemas):
            parser.error('game manifest has mixed or unsupported package types')
        game_id = manifest['game_id']
        frontend = manifest['frontend']
        args.help_cache = Path(frontend['menu_cache_dir']) if frontend['menu_cache_dir'] else None
        args.speech_cache = Path(frontend['speech_cache_dir']) if frontend['speech_cache_dir'] else None
        media_cache = Path(frontend['media_cache_dir']) if frontend['media_cache_dir'] else None
        title_music_path = Path(frontend['title_music_path']) if frontend['title_music_path'] else None
        hud_cache = Path(frontend['hud_cache_dir']) if frontend['hud_cache_dir'] else None
        data_home = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share'))
        profile = data_home / manifest['save_namespace'] / 'web'
        profile.mkdir(parents=True, exist_ok=True)
        args.profile, args.save, args.title = profile, profile / 'save.json', args.entry_choice != 'Quick flight'
        args.intro = args.entry_choice == 'Full intro'
    else:
        if args.packages is not None:
            packages = campaign_packages(args.packages)
        else:
            from authored_bridge import resolve_manifest
            installed = resolve_manifest(args.library, DEFAULT_GAME)
            packages = installed["packages"]
            game_id = installed['game_id']
            frontend = installed['frontend']
            args.help_cache = args.help_cache or (Path(frontend['menu_cache_dir']) if frontend['menu_cache_dir'] else None)
            args.speech_cache = args.speech_cache or (Path(frontend['speech_cache_dir']) if frontend['speech_cache_dir'] else None)
            media_cache = Path(frontend['media_cache_dir']) if frontend['media_cache_dir'] else None
            title_music_path = Path(frontend['title_music_path']) if frontend['title_music_path'] else None
            hud_cache = Path(frontend['hud_cache_dir']) if frontend['hud_cache_dir'] else None
    if not isinstance(packages, list) or not packages:
        parser.error("the campaign package list is empty or invalid")
    if args.replay is not None and args.save.resolve() == args.replay.resolve():
        parser.error("--replay and the writable --save slot must be different files")
    if args.probe_frame:
        runtime = Native(args.library, packages, args.profile)
        try:
            frame = runtime.frame(1)
            args.probe_frame.parent.mkdir(parents=True, exist_ok=True)
            args.probe_frame.write_bytes(frame)
            print(json.dumps({"identity": runtime.identity_value, "frame_bytes": len(frame),
                              "frame_sha256": hashlib.sha256(frame).hexdigest(), "file": str(args.probe_frame)}))
        finally: runtime.close()
        return
    voxel_seed = None
    if (args.voxel or args.voxel_seed) and args.renderer != 'geometry':
        parser.error('--voxel and --voxel-seed require the original geometry campaign')
    if args.voxel_seed:
        try:
            retained = json.loads(args.voxel_seed.read_text())
            changes = retained.get('voxel_mode_changes', [])
            if len(changes) != 1: raise ValueError('expected one retained voxel mode change')
            voxel_seed = changes[0]['seed']
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as exc:
            parser.error(f'invalid --voxel-seed: {exc}')
    if sys.platform in ("darwin", "win32") and os.environ.get("MC2_STANDALONE"):
        # The owner thread enters the same Rust runtime as the desktop player.
        threading.stack_size(16 * 1024 * 1024)
    bridge = Bridge(args.library, packages, args.save, args.renderer, args.modern, args.replay,
                    args.help_cache, args.speech_cache, args.profile, start_at_title=args.title,
                    start_at_intro=args.intro, desktop_frontend=args.desktop_frontend, expected_game_id=game_id, media_cache=media_cache, voxel_seed=voxel_seed,
                    voxels=args.voxel, title_music_path=title_music_path, hud_cache=hud_cache, mc2_demo=args.mc2_demo)
    server = Server((args.host, args.port), bridge, args.web_root, args.allow_host, args.default_look)
    bridge.art_override = getattr(args, "art_override", None)
    if os.environ.get("MC2_SERVER_PIPE"):
        # The launcher's end of the pipe also closes if the window crashes.
        def watch_window():
            sys.stdin.buffer.read(1)
            server.shutdown()
        threading.Thread(target=watch_window, daemon=True).start()
    print(f"Original native bridge: http://{args.host}:{server.server_port}", flush=True)
    try: server.serve_forever(poll_interval=.2)
    except KeyboardInterrupt: pass
    finally: server.server_close(); bridge.close()


if __name__ == "__main__":
    main()
