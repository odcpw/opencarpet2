"""Live 30 Hz AI Wingman pilot for Magic Carpet II co-op and solo+wingman missions.

Zero-dependency module operating strictly on authoritative simulation observations:
- 16-bit toroidal world coordinates [0..65535]
- 11-bit MC2 yaw headings [0..2047] where:
    0 = North (-y), 512 = East (+x), 1024 = South (+y), 1536 = West (-x)
- Flight command axes matching sim-core:
    roll_axis > 0 increases yaw (turns clockwise / right)
    roll_axis < 0 decreases yaw (turns counter-clockwise / left)
    pitch_axis < 0 pitches nose up (climbs / increases z)
    pitch_axis > 0 pitches nose down (descends / decreases z)
"""
from __future__ import annotations

import math

NEUTRAL_COMMAND = {
    "longitudinal": "coast",
    "lateral": "neutral",
    "roll_axis": 0,
    "pitch_axis": 0,
    "cast_selected": False,
    "cast_left": False,
    "cast_right": False,
}

ORDER_ALIASES = {
    "escort": "escort",
    "gather": "gather",
    "gather_mana": "gather",
    "attack": "attack",
    "attack_target": "attack",
    "defend": "defend",
    "defend_castle": "defend",
}

# Formation offsets (right_offset, forward_offset) relative to leader heading
# so 1..3 wingmen fan out cleanly beside and slightly behind the leader.
FORMATION_OFFSETS = (
    (520.0, -340.0),
    (-520.0, -340.0),
    (0.0, -640.0),
)

# Authoritative MC2 entity class/model identifiers (from sim-core rules).
CLASS_WIZARD_OR_CASTLE = 3
MODEL_CASTLE = 2
MODEL_BALLOON = 3

CLASS_CREATURE = 5
MODEL_GOAT = 1
# Passive / non-hostile class-5 models: Goat (1), Builder (12), Villager (13),
# Trader (14), and neutral/possessable Creature 22 (22).
PASSIVE_CREATURE_MODELS = frozenset({1, 12, 13, 14, 22})

CLASS_WORLD_OBJECT = 10
MANA_SPHERE_MODELS = frozenset({39, 57})
MODEL_HOUSE = 45

# Presentation fallback identifiers for Goats when CampaignEntity class/model
# data is unavailable.
GOAT_RENDER_PARAMETER_INDEX = 238
GOAT_BASE_TMAP = 152

# Entity kinds that must NEVER be treated as hostile targets.
NON_HOSTILE_KINDS = frozenset({
    "house",
    "building",
    "castle",
    "friendly_castle",
    "enemy_castle",
    "goat",
    "villager",
    "civilian",
    "builder",
    "trader",
    "mana",
    "mana_sphere",
    "tree",
    "scenery",
    "ally",
    "balloon",
})
HOSTILE_KINDS = frozenset({"enemy", "creature", "rival", "hostile", "archer", "monster"})
MANA_KINDS = frozenset({"mana", "mana_sphere"})


def wrap_delta(target: int | float, origin: int | float) -> int:
    """Return signed shortest toroidal delta in [-32768, 32767] on a 16-bit world."""
    return ((int(round(target)) - int(round(origin)) + 32768) & 65535) - 32768


def wrap_coord(value: int | float) -> int:
    """Wrap a world coordinate into [0, 65535]."""
    return int(round(value)) & 65535


def desired_yaw(dx: float, dy: float) -> int:
    """Compute MC2 11-bit yaw [0..2047] pointing along (dx, dy).

    Matches sim-core move_entity:
      dx_step = +speed * sin(yaw * pi / 1024)
      dy_step = -speed * cos(yaw * pi / 1024)
    """
    if dx == 0.0 and dy == 0.0:
        return 0
    return int(round(math.atan2(dx, -dy) * 1024.0 / math.pi)) & 2047


def yaw_error(target_yaw: int, current_yaw: int) -> int:
    """Return signed shortest yaw turn in [-1024, 1023] from current_yaw to target_yaw."""
    return ((int(target_yaw) - int(current_yaw) + 1024) & 2047) - 1024


def normalize_order(ping: dict | None) -> str:
    """Normalize Smart Ping order aliases to ('escort'|'gather'|'attack'|'defend')."""
    if not isinstance(ping, dict):
        return "escort"
    raw = str(ping.get("order") or "escort").strip().lower()
    return ORDER_ALIASES.get(raw, "escort")


def _unpack_pose(pose) -> tuple[int, int, int, int]:
    """Accept either (x, y, z, yaw) sequence or {'x','y','z','yaw'} dict."""
    if isinstance(pose, dict):
        return (
            int(pose["x"]) & 65535,
            int(pose["y"]) & 65535,
            int(pose.get("z", 512)),
            int(pose.get("yaw", 0)) & 2047,
        )
    return (int(pose[0]) & 65535, int(pose[1]) & 65535, int(pose[2]), int(pose[3]) & 2047)


def ally_in_line_of_fire(
    shooter_x: int,
    shooter_y: int,
    target_x: int,
    target_y: int,
    allies,
    corridor_half_width: float = 280.0,
) -> bool:
    """Return True if any allied wizard lies near the shot ray between shooter and target."""
    if not allies:
        return False
    tx = wrap_delta(target_x, shooter_x)
    ty = wrap_delta(target_y, shooter_y)
    dist = math.hypot(tx, ty)
    if dist < 1.0:
        return False
    ux = tx / dist
    uy = ty / dist
    for ally in allies:
        ax = int(ally["x"]) if isinstance(ally, dict) else int(ally[0])
        ay = int(ally["y"]) if isinstance(ally, dict) else int(ally[1])
        adx = wrap_delta(ax, shooter_x)
        ady = wrap_delta(ay, shooter_y)
        # Skip self if accidentally included.
        if abs(adx) < 16 and abs(ady) < 16:
            continue
        along = adx * ux + ady * uy
        if along <= 32.0 or along >= dist + 200.0:
            continue
        perp = abs(adx * (-uy) + ady * ux)
        if perp <= corridor_half_width:
            return True
    return False


def _is_goat_presentation(row) -> bool:
    """Return True if a presentation row matches the passive Goat sprite signature."""
    return (
        getattr(row, "render_parameter_index", None) == GOAT_RENDER_PARAMETER_INDEX
        or getattr(row, "base_tmap", None) == GOAT_BASE_TMAP
    )


def extract_world_intel(
    rows,
    row_count: int,
    minimap: dict | None,
    wizard_entities: list[dict] | None,
    allied_sim_slots: set[int],
    human_poses: dict[int, tuple[int, int, int, int]] | None = None,
    terrain_heights=None,
    entity_classes: dict[int, tuple[int, int]] | None = None,
) -> dict:
    """Extract verified hostile targets, unpossessed mana spheres, ally poses, and terrain heights.

    Houses, buildings, castles, passive goats, and civilians are NEVER added to `enemies`.
    Only verified hostile creatures (e.g. archers, monsters) and non-allied rival wizards
    enter `enemies`, and only actual unpossessed mana spheres enter `mana`.
    """
    help_by_entity = {}
    if minimap and isinstance(minimap.get("entities"), list):
        for entry in minimap["entities"]:
            idx = entry.get("subject_entity_index")
            if idx:
                help_by_entity[idx] = entry.get("help_selector", 0)

    wizard_by_entity = {}
    if wizard_entities:
        for wiz in wizard_entities:
            ent = wiz.get("entity")
            if ent:
                wizard_by_entity[ent] = wiz

    enemies = []
    mana = []
    for i in range(row_count):
        row = rows[i]
        if row.draw_order == 0xFFFFFFFF:
            continue
        ent_idx = int(row.entity_index)
        wiz = wizard_by_entity.get(ent_idx)
        if wiz is not None:
            if wiz.get("source_slot") in allied_sim_slots:
                continue
            life = wiz.get("life")
            if life is None or life >= 0:
                enemies.append({
                    "kind": "rival",
                    "entity": ent_idx,
                    "x": int(row.x),
                    "y": int(row.y),
                    "z": int(row.z),
                })
            continue

        help_sel = help_by_entity.get(ent_idx)
        cls_model = entity_classes.get(ent_idx) if entity_classes else None

        if cls_model is not None:
            class_id, model = cls_model
            # Houses/buildings (10, 45) and castles (3, 2) must NEVER be targeted.
            if (class_id == CLASS_WORLD_OBJECT and model == MODEL_HOUSE) or (
                class_id == CLASS_WIZARD_OR_CASTLE and model in (MODEL_CASTLE, MODEL_BALLOON)
            ) or help_sel in (21, 24, 25):
                continue
            # Unpossessed mana spheres only (help_selector == 18 when unpossessed).
            if class_id == CLASS_WORLD_OBJECT and model in MANA_SPHERE_MODELS:
                if help_sel == 18 or ent_idx not in help_by_entity:
                    mana.append({
                        "kind": "mana",
                        "entity": ent_idx,
                        "x": int(row.x),
                        "y": int(row.y),
                        "z": int(row.z),
                    })
                continue
            # Verified hostile creatures only: exclude passive goats (1), civilians (12..14),
            # neutral creature_22 (22), and allied units (help_sel != 19).
            if class_id == CLASS_CREATURE and model not in PASSIVE_CREATURE_MODELS and help_sel == 19:
                enemies.append({
                    "kind": "creature",
                    "entity": ent_idx,
                    "x": int(row.x),
                    "y": int(row.y),
                    "z": int(row.z),
                })
            continue

        # Fallback when CampaignEntity class/model metadata is unavailable.
        # Houses (21) and castles (24, 25) must NEVER enter hostiles.
        if help_sel in (21, 24, 25):
            continue
        is_mana_presentation = row.render_mode == 21 and row.base_tmap in (58, 67)
        if help_sel == 18 or (is_mana_presentation and ent_idx not in help_by_entity):
            mana.append({
                "kind": "mana",
                "entity": ent_idx,
                "x": int(row.x),
                "y": int(row.y),
                "z": int(row.z),
            })
        elif help_sel == 19 and not _is_goat_presentation(row):
            enemies.append({
                "kind": "creature",
                "entity": ent_idx,
                "x": int(row.x),
                "y": int(row.y),
                "z": int(row.z),
            })

    return {
        "enemies": enemies,
        "mana": mana,
        "human_poses": dict(human_poses) if human_poses else {},
        "terrain_heights": terrain_heights,
    }


def _is_verified_hostile_item(item: dict) -> bool:
    """Return True iff an entity dict represents a verified hostile creature or rival wizard."""
    if not isinstance(item, dict) or item.get("visible") == 0:
        return False
    kind = str(item.get("kind") or "").strip().lower()
    if kind in NON_HOSTILE_KINDS:
        return False
    class_id = item.get("class_id")
    model = item.get("model")
    if class_id is not None and model is not None:
        if (class_id == CLASS_WORLD_OBJECT and model == MODEL_HOUSE) or (
            class_id == CLASS_WIZARD_OR_CASTLE and model in (MODEL_CASTLE, MODEL_BALLOON)
        ):
            return False
        if class_id == CLASS_CREATURE and model in PASSIVE_CREATURE_MODELS:
            return False
    help_sel = item.get("help_selector")
    if help_sel in (18, 21, 24, 25):
        return False
    if kind:
        return kind in HOSTILE_KINDS
    return help_sel == 19


def _is_mana_item(item: dict) -> bool:
    """Return True iff an entity dict represents an actual mana sphere."""
    if not isinstance(item, dict) or item.get("visible") == 0:
        return False
    kind = str(item.get("kind") or "").strip().lower()
    if kind in MANA_KINDS:
        return True
    if kind and kind not in MANA_KINDS:
        return False
    return item.get("help_selector") == 18


def _split_entities(entities) -> tuple[list[dict], list[dict]]:
    """Normalize either a dict {'enemies': [...], 'mana': [...]} or a flat entity list.

    Always filters out houses, buildings, castles, passive goats, and civilians from enemies.
    """
    if not entities:
        return [], []
    if isinstance(entities, dict):
        raw_enemies = entities.get("enemies") or ()
        raw_mana = entities.get("mana") or ()
        enemies = [item for item in raw_enemies if _is_verified_hostile_item(item)]
        mana = [item for item in raw_mana if _is_mana_item(item)]
        return enemies, mana
    enemies = []
    mana = []
    for item in entities:
        if not isinstance(item, dict) or item.get("visible") == 0:
            continue
        if _is_mana_item(item):
            mana.append(item)
        elif _is_verified_hostile_item(item):
            enemies.append(item)
    return enemies, mana


def _nearest_entity(
    origin_x: int,
    origin_y: int,
    candidates: list[dict],
    max_dist: float,
    anchor_x: int | None = None,
    anchor_y: int | None = None,
    max_anchor_dist: float | None = None,
) -> tuple[dict | None, float]:
    best = None
    best_dist = max_dist
    for item in candidates:
        ex = int(item["x"]) & 65535
        ey = int(item["y"]) & 65535
        if anchor_x is not None and anchor_y is not None and max_anchor_dist is not None:
            ad = math.hypot(wrap_delta(ex, anchor_x), wrap_delta(ey, anchor_y))
            if ad > max_anchor_dist:
                continue
        d = math.hypot(wrap_delta(ex, origin_x), wrap_delta(ey, origin_y))
        if d <= best_dist:
            best_dist = d
            best = item
    return best, best_dist


def _formation_point(leader_x: int, leader_y: int, leader_yaw: int, rank: int) -> tuple[int, int]:
    right_off, fwd_off = FORMATION_OFFSETS[rank % len(FORMATION_OFFSETS)]
    rad = (leader_yaw & 2047) * math.pi / 1024.0
    sin_y = math.sin(rad)
    cos_y = math.cos(rad)
    # Forward = (sin_y, -cos_y); Right = (cos_y, sin_y)
    fx = leader_x + fwd_off * sin_y + right_off * cos_y
    fy = leader_y - fwd_off * cos_y + right_off * sin_y
    return wrap_coord(fx), wrap_coord(fy)


def _steer_roll(err: int) -> int:
    if abs(err) <= 6:
        return 0
    raw = int(round(err / 4.0))
    if raw == 0:
        raw = 2 if err > 0 else -2
    return max(-48, min(48, raw))


def _altitude_pitch(
    x: int,
    y: int,
    z: int,
    desired_z: int,
    terrain_heights=None,
) -> int:
    safe_floor = 320
    if terrain_heights is not None and len(terrain_heights) >= 65536:
        tile_idx = ((y >> 8) & 255) * 256 + ((x >> 8) & 255)
        ground_z = int(terrain_heights[tile_idx]) * 32
        safe_floor = max(280, ground_z + 240)
    target_z = max(safe_floor, int(desired_z))
    if z < safe_floor:
        # Climb decisively (negative pitch_axis raises z in sim-core).
        deficit = safe_floor - z
        return max(-32, min(-10, -int(round(deficit / 8.0)) - 8))
    dz = target_z - z
    if abs(dz) <= 90:
        return 0
    # Positive dz (target above) -> negative pitch_axis (climb).
    # Negative dz (target below) -> positive pitch_axis (descend).
    return max(-24, min(24, int(round(-dz / 12.0))))


class CoopWingmanPilot:
    """Computes live 30 Hz GameCommands for AI wingman slots in Co-op / Solo+Wingman."""

    def __init__(
        self,
        wingman_slots: list[int],
        sim_slots: list[int] | None = None,
        fire_cooldown_ticks: int = 18,
        possess_cooldown_ticks: int = 15,
    ) -> None:
        self.wingman_slots = list(wingman_slots)
        self.sim_slots = list(sim_slots) if sim_slots is not None else []
        self.fire_cooldown_ticks = max(1, int(fire_cooldown_ticks))
        self.possess_cooldown_ticks = max(1, int(possess_cooldown_ticks))
        self._last_fire_tick: dict[int, int] = {}
        self._last_possess_tick: dict[int, int] = {}
        self._last_recover_tick: dict[int, int] = {}

    def reset(self) -> None:
        self._last_fire_tick.clear()
        self._last_possess_tick.clear()
        self._last_recover_tick.clear()

    def _can_fire(self, bslot: int, tick: int) -> bool:
        last = self._last_fire_tick.get(bslot)
        return last is None or (tick - last) >= self.fire_cooldown_ticks

    def _can_possess(self, bslot: int, tick: int) -> bool:
        last = self._last_possess_tick.get(bslot)
        return last is None or (tick - last) >= self.possess_cooldown_ticks

    def compute_command(
        self,
        bslot: int,
        tick: int,
        pose,
        leader_pose,
        entities=None,
        ping: dict | None = None,
        allies=None,
        life: int | None = None,
        terrain_heights=None,
    ) -> dict:
        """Compute one validated GameCommand dict for AI wingman `bslot` at `tick`."""
        cmd = dict(NEUTRAL_COMMAND)
        if life is not None and life < 0:
            last_rec = self._last_recover_tick.get(bslot)
            if last_rec is None or (tick - last_rec) >= 15:
                self._last_recover_tick[bslot] = tick
                cmd["recover_player"] = True
            return cmd

        wx, wy, wz, wyaw = _unpack_pose(pose)
        hx, hy, hz, hyaw = _unpack_pose(leader_pose)
        rank = self.wingman_slots.index(bslot) if bslot in self.wingman_slots else 0

        ally_coords = []
        if allies:
            for item in allies:
                if isinstance(item, dict):
                    ally_coords.append((int(item["x"]) & 65535, int(item["y"]) & 65535))
                else:
                    ally_coords.append((int(item[0]) & 65535, int(item[1]) & 65535))
        else:
            ally_coords.append((hx, hy))

        enemies, mana = _split_entities(entities)
        order = normalize_order(ping)
        ping_x = int(ping["targetX"]) & 65535 if isinstance(ping, dict) and "targetX" in ping else hx
        ping_y = int(ping["targetY"]) & 65535 if isinstance(ping, dict) and "targetY" in ping else hy

        nav_x, nav_y = _formation_point(hx, hy, hyaw, rank)
        desired_z = max(480, hz)
        stop_dist = 240.0
        cast_left = False
        cast_right = False

        if order == "escort":
            # Default mode: fly smoothly in formation beside the leader — ZERO autofiring.
            # Only engage a verified hostile creature or rival wizard within close threat range (~2000).
            form_x, form_y = _formation_point(hx, hy, hyaw, rank)
            form_dist = math.hypot(wrap_delta(form_x, wx), wrap_delta(form_y, wy))
            hostile, h_dist = _nearest_entity(wx, wy, enemies, 2000.0)

            if hostile is not None and form_dist <= 1600.0:
                tx, ty = int(hostile["x"]) & 65535, int(hostile["y"]) & 65535
                nav_x, nav_y = tx, ty
                desired_z = max(480, int(hostile.get("z", hz)) + 80)
                stop_dist = 950.0
                aim_err = yaw_error(desired_yaw(wrap_delta(tx, wx), wrap_delta(ty, wy)), wyaw)
                if (
                    h_dist <= 2000.0
                    and abs(aim_err) <= 110
                    and self._can_fire(bslot, tick)
                    and not ally_in_line_of_fire(wx, wy, tx, ty, ally_coords)
                ):
                    cast_left = True
                    self._last_fire_tick[bslot] = tick
            else:
                nav_x, nav_y = form_x, form_y
                stop_dist = 220.0

        elif order == "gather":
            # NEVER cast Fireball (cast_left) in gather mode!
            # Seek only actual unpossessed mana spheres (NEVER goats or houses).
            sphere, s_dist = _nearest_entity(wx, wy, mana, 4500.0, ping_x, ping_y, 3500.0)
            if sphere is None:
                sphere, s_dist = _nearest_entity(wx, wy, mana, 3500.0)
            if sphere is not None:
                nav_x, nav_y = int(sphere["x"]) & 65535, int(sphere["y"]) & 65535
                desired_z = max(400, int(sphere.get("z", 420)) + 140)
                stop_dist = 420.0
                aim_err = yaw_error(desired_yaw(wrap_delta(nav_x, wx), wrap_delta(nav_y, wy)), wyaw)
                if s_dist <= 1400.0 and abs(aim_err) <= 180 and self._can_possess(bslot, tick):
                    cast_right = True
                    self._last_possess_tick[bslot] = tick
            else:
                # No actual mana sphere found — fly to pinged point and hold quietly.
                nav_x, nav_y = ping_x, ping_y
                stop_dist = 420.0

        elif order == "attack":
            # Engage ONLY verified hostile creatures / rival wizards near the pinged target.
            # NEVER target houses/buildings and NEVER blind-fire when no hostile is present.
            hostile, h_dist = _nearest_entity(wx, wy, enemies, 5500.0, ping_x, ping_y, 3000.0)
            if hostile is not None:
                tx, ty = int(hostile["x"]) & 65535, int(hostile["y"]) & 65535
                nav_x, nav_y = tx, ty
                desired_z = max(480, int(hostile.get("z", hz)) + 80)
                stop_dist = 750.0
                aim_err = yaw_error(desired_yaw(wrap_delta(tx, wx), wrap_delta(ty, wy)), wyaw)
                if (
                    h_dist <= 3000.0
                    and abs(aim_err) <= 110
                    and self._can_fire(bslot, tick)
                    and not ally_in_line_of_fire(wx, wy, tx, ty, ally_coords)
                ):
                    cast_left = True
                    self._last_fire_tick[bslot] = tick
            else:
                # No verified hostile near the pinged point: fly there and patrol without firing.
                patrol_radius = 550.0
                patrol_angle = (tick * 0.04) + rank * (2.0 * math.pi / 3.0)
                p_dist = math.hypot(wrap_delta(ping_x, wx), wrap_delta(ping_y, wy))
                if p_dist > patrol_radius * 1.5:
                    nav_x, nav_y = ping_x, ping_y
                    stop_dist = 450.0
                else:
                    nav_x = wrap_coord(ping_x + patrol_radius * math.cos(patrol_angle))
                    nav_y = wrap_coord(ping_y + patrol_radius * math.sin(patrol_angle))
                    stop_dist = 200.0

        elif order == "defend":
            # Orbit around (ping_x, ping_y) at ~700 units and engage ONLY verified approaching hostiles.
            orbit_radius = 700.0
            orbit_angle = (tick * 0.045) + rank * (2.0 * math.pi / 3.0)
            orbit_x = wrap_coord(ping_x + orbit_radius * math.cos(orbit_angle))
            orbit_y = wrap_coord(ping_y + orbit_radius * math.sin(orbit_angle))
            hostile, h_dist = _nearest_entity(wx, wy, enemies, 2800.0, ping_x, ping_y, 2500.0)
            dist_from_anchor = math.hypot(wrap_delta(ping_x, wx), wrap_delta(ping_y, wy))

            if hostile is not None and dist_from_anchor <= 2400.0:
                tx, ty = int(hostile["x"]) & 65535, int(hostile["y"]) & 65535
                nav_x, nav_y = tx, ty
                desired_z = max(480, int(hostile.get("z", hz)) + 80)
                stop_dist = 950.0
                aim_err = yaw_error(desired_yaw(wrap_delta(tx, wx), wrap_delta(ty, wy)), wyaw)
                if (
                    h_dist <= 2500.0
                    and abs(aim_err) <= 110
                    and self._can_fire(bslot, tick)
                    and not ally_in_line_of_fire(wx, wy, tx, ty, ally_coords)
                ):
                    cast_left = True
                    self._last_fire_tick[bslot] = tick
            else:
                nav_x, nav_y = orbit_x, orbit_y
                stop_dist = 200.0

        dx = wrap_delta(nav_x, wx)
        dy = wrap_delta(nav_y, wy)
        dist = math.hypot(dx, dy)
        err = yaw_error(desired_yaw(dx, dy), wyaw) if dist >= 16.0 else 0

        cmd["roll_axis"] = _steer_roll(err)
        cmd["pitch_axis"] = _altitude_pitch(wx, wy, wz, desired_z, terrain_heights)

        if dist < stop_dist * 0.55:
            cmd["longitudinal"] = "decelerate"
        elif dist < stop_dist or abs(err) > 512:
            cmd["longitudinal"] = "coast"
        else:
            cmd["longitudinal"] = "accelerate"

        cmd["cast_left"] = cast_left
        cmd["cast_right"] = cast_right
        return cmd

    def step_all(
        self,
        tick: int,
        wingman_poses: dict[int, object],
        leader_pose,
        entities=None,
        ping: dict | None = None,
        human_poses: dict[int, object] | None = None,
        wingman_lives: dict[int, int] | None = None,
        terrain_heights=None,
    ) -> dict[int, dict]:
        """Compute validated GameCommands for all configured AI wingman slots."""
        # Collect all allied wizard positions (all humans + all wingmen) for friendly-fire avoidance.
        all_allies: dict[int, tuple[int, int]] = {}
        hx, hy, _, _ = _unpack_pose(leader_pose)
        all_allies[0] = (hx, hy)
        if human_poses:
            for slot, pose in human_poses.items():
                px, py, _, _ = _unpack_pose(pose)
                all_allies[slot] = (px, py)
        for slot, pose in wingman_poses.items():
            px, py, _, _ = _unpack_pose(pose)
            all_allies[slot] = (px, py)

        commands: dict[int, dict] = {}
        for bslot in self.wingman_slots:
            pose = wingman_poses.get(bslot)
            if pose is None:
                commands[bslot] = dict(NEUTRAL_COMMAND)
                continue
            other_allies = [xy for slot, xy in all_allies.items() if slot != bslot]
            life = wingman_lives.get(bslot) if wingman_lives else None
            commands[bslot] = self.compute_command(
                bslot=bslot,
                tick=tick,
                pose=pose,
                leader_pose=leader_pose,
                entities=entities,
                ping=ping,
                allies=other_allies,
                life=life,
                terrain_heights=terrain_heights,
            )
        return commands
