"""Unit tests for the live 30 Hz AI Wingman pilot (`coop_wingman.py`)."""
from __future__ import annotations

import math
import sys
import unittest
from pathlib import Path

BROWSER_DIR = Path(__file__).resolve().parents[1]
if str(BROWSER_DIR) not in sys.path:
    sys.path.insert(0, str(BROWSER_DIR))

from types import SimpleNamespace
import ctypes as c

from coop_wingman import (
    CLASS_CREATURE,
    CLASS_WIZARD_OR_CASTLE,
    CLASS_WORLD_OBJECT,
    CoopWingmanPilot,
    GOAT_BASE_TMAP,
    GOAT_RENDER_PARAMETER_INDEX,
    MODEL_CASTLE,
    MODEL_GOAT,
    MODEL_HOUSE,
    ally_in_line_of_fire,
    desired_yaw,
    extract_world_intel,
    normalize_order,
    wrap_delta,
    yaw_error,
)
from original_bridge import PingAim, validate_command
from original_world import EntityPresentation


class TestToroidalMathAndYaw(unittest.TestCase):
    def test_wrap_delta_across_seam(self) -> None:
        self.assertEqual(wrap_delta(100, 65500), 136)
        self.assertEqual(wrap_delta(65500, 100), -136)
        self.assertEqual(wrap_delta(0, 65535), 1)
        self.assertEqual(wrap_delta(65535, 0), -1)

    def test_cardinal_desired_yaw_matches_sim_core(self) -> None:
        # sim-core move_entity: dx = +sin(yaw), dy = -cos(yaw)
        self.assertEqual(desired_yaw(0, -1000), 0)      # North (-y)
        self.assertEqual(desired_yaw(1000, 0), 512)     # East (+x)
        self.assertEqual(desired_yaw(0, 1000), 1024)    # South (+y)
        self.assertEqual(desired_yaw(-1000, 0), 1536)   # West (-x)

    def test_yaw_error_shortest_turn_and_sign(self) -> None:
        # Turning from 2000 -> 50 should turn clockwise (+98 -> positive roll_axis)
        self.assertEqual(yaw_error(50, 2000), 98)
        # Turning from 50 -> 2000 should turn counter-clockwise (-98 -> negative roll_axis)
        self.assertEqual(yaw_error(2000, 50), -98)

    def test_toroidal_steering_turns_toward_target_across_seam(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # Wingman at x=65400, y=1000 facing North (yaw=0).
        # Target enemy across the seam at x=1200, y=1000 (dx=+1336 East, dy=0 -> desired_yaw=512).
        # Turning from 0 -> 512 MUST produce positive roll_axis (clockwise toward East).
        cmd_east = pilot.compute_command(
            bslot=1,
            tick=10,
            pose=(65400, 1000, 600, 0),
            leader_pose=(65000, 1000, 600, 0),
            entities=[{"kind": "enemy", "x": 1200, "y": 1000, "z": 600}],
            ping={"order": "attack", "targetX": 1200, "targetY": 1000},
        )
        validate_command(cmd_east)
        self.assertGreater(cmd_east["roll_axis"], 0)
        self.assertEqual(cmd_east["longitudinal"], "accelerate")

        # Mirror across seam: wingman at x=100, y=1000 facing North (yaw=0).
        # Target across seam at x=64300, y=1000 (dx=-1336 West -> desired_yaw=1536).
        # Turning from 0 -> 1536 MUST produce negative roll_axis (counter-clockwise toward West).
        cmd_west = pilot.compute_command(
            bslot=1,
            tick=20,
            pose=(100, 1000, 600, 0),
            leader_pose=(500, 1000, 600, 0),
            entities=[{"kind": "enemy", "x": 64300, "y": 1000, "z": 600}],
            ping={"order": "attack", "targetX": 64300, "targetY": 1000},
        )
        validate_command(cmd_west)
        self.assertLess(cmd_west["roll_axis"], 0)
        self.assertEqual(cmd_west["longitudinal"], "accelerate")


class TestSmartPingOrders(unittest.TestCase):
    def test_order_aliases(self) -> None:
        self.assertEqual(normalize_order(None), "escort")
        self.assertEqual(normalize_order({"order": "escort"}), "escort")
        self.assertEqual(normalize_order({"order": "gather"}), "gather")
        self.assertEqual(normalize_order({"order": "gather_mana"}), "gather")
        self.assertEqual(normalize_order({"order": "attack"}), "attack")
        self.assertEqual(normalize_order({"order": "attack_target"}), "attack")
        self.assertEqual(normalize_order({"order": "defend"}), "defend")
        self.assertEqual(normalize_order({"order": "defend_castle"}), "defend")

    def test_escort_flies_formation_and_engages_nearby_hostile(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # Far from leader, no enemies: accelerate toward formation near leader.
        cmd_follow = pilot.compute_command(
            bslot=1,
            tick=1,
            pose=(10000, 14000, 600, 0),
            leader_pose=(10000, 10000, 600, 0),
            entities=[],
            ping=None,
        )
        validate_command(cmd_follow)
        self.assertEqual(cmd_follow["longitudinal"], "accelerate")
        self.assertFalse(cmd_follow["cast_left"])
        self.assertFalse(cmd_follow["cast_right"])

        # Near formation with hostile directly ahead (North, yaw=0) within 3500 units.
        cmd_engage = pilot.compute_command(
            bslot=1,
            tick=20,
            pose=(10520, 10340, 600, 10),
            leader_pose=(10000, 10000, 600, 0),
            entities=[{"kind": "creature", "x": 10520, "y": 8500, "z": 600}],
            ping={"order": "escort", "targetX": 10000, "targetY": 10000},
        )
        validate_command(cmd_engage)
        self.assertTrue(cmd_engage["cast_left"])
        self.assertFalse(cmd_engage["cast_right"])

        # Cooldown suppresses immediate next-tick spam.
        cmd_cooldown = pilot.compute_command(
            bslot=1,
            tick=21,
            pose=(10520, 10340, 600, 10),
            leader_pose=(10000, 10000, 600, 0),
            entities=[{"kind": "creature", "x": 10520, "y": 8500, "z": 600}],
            ping={"order": "escort", "targetX": 10000, "targetY": 10000},
        )
        validate_command(cmd_cooldown)
        self.assertFalse(cmd_cooldown["cast_left"])

    def test_gather_flies_to_mana_and_casts_possess(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # Far from mana: fly toward it without casting prematurely.
        cmd_far = pilot.compute_command(
            bslot=1,
            tick=1,
            pose=(10000, 13000, 500, 0),
            leader_pose=(10000, 14000, 500, 0),
            entities=[{"kind": "mana", "x": 10000, "y": 10000, "z": 400}],
            ping={"order": "gather_mana", "targetX": 10000, "targetY": 10000},
        )
        validate_command(cmd_far)
        self.assertEqual(cmd_far["longitudinal"], "accelerate")
        self.assertFalse(cmd_far["cast_right"])

        # Within possess range and aimed at mana sphere -> cast_right=True.
        cmd_possess = pilot.compute_command(
            bslot=1,
            tick=10,
            pose=(10000, 10900, 500, 0),
            leader_pose=(10000, 14000, 500, 0),
            entities=[{"kind": "mana", "x": 10000, "y": 10000, "z": 400}],
            ping={"order": "gather", "targetX": 10000, "targetY": 10000},
        )
        validate_command(cmd_possess)
        self.assertTrue(cmd_possess["cast_right"])
        self.assertFalse(cmd_possess["cast_left"])

    def test_attack_charges_and_fires_at_target(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # Enemy directly East (yaw=512) at 1800 units.
        cmd = pilot.compute_command(
            bslot=1,
            tick=15,
            pose=(20000, 20000, 600, 512),
            leader_pose=(19000, 20000, 600, 512),
            entities=[{"kind": "rival", "x": 21800, "y": 20000, "z": 600}],
            ping={"order": "attack_target", "targetX": 21800, "targetY": 20000},
        )
        validate_command(cmd)
        self.assertEqual(cmd["longitudinal"], "accelerate")
        self.assertTrue(cmd["cast_left"])

    def test_defend_orbits_anchor_and_engages_intruder(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # No enemies: wingman at anchor aligned toward orbit point (~700 units East-Southeast) accelerates onto orbit.
        cmd_orbit = pilot.compute_command(
            bslot=1,
            tick=10,
            pose=(30000, 30000, 600, 640),
            leader_pose=(25000, 25000, 600, 0),
            entities=[],
            ping={"order": "defend_castle", "targetX": 30000, "targetY": 30000},
        )
        validate_command(cmd_orbit)
        self.assertEqual(cmd_orbit["longitudinal"], "accelerate")
        self.assertFalse(cmd_orbit["cast_left"])

        # Orbit waypoint advances over time (different steering direction later in orbit).
        cmd_orbit_later = pilot.compute_command(
            bslot=1,
            tick=80,
            pose=(30000, 30000, 600, 640),
            leader_pose=(25000, 25000, 600, 0),
            entities=[],
            ping={"order": "defend_castle", "targetX": 30000, "targetY": 30000},
        )
        validate_command(cmd_orbit_later)
        self.assertNotEqual(cmd_orbit["roll_axis"], cmd_orbit_later["roll_axis"])

        # Intruder approaches within defend radius directly ahead -> fire!
        cmd_intruder = pilot.compute_command(
            bslot=1,
            tick=25,
            pose=(30000, 30500, 600, 0),
            leader_pose=(25000, 25000, 600, 0),
            entities=[{"kind": "creature", "x": 30000, "y": 28800, "z": 600}],
            ping={"order": "defend", "targetX": 30000, "targetY": 30000},
        )
        validate_command(cmd_intruder)
        self.assertTrue(cmd_intruder["cast_left"])


class TestFriendlyFireAndSafety(unittest.TestCase):
    def test_line_of_fire_suppresses_cast_left_when_ally_blocks(self) -> None:
        # Wingman at (10000, 12000) facing North (yaw=0), enemy at (10000, 10000),
        # ally directly between them at (10000, 11000).
        self.assertTrue(ally_in_line_of_fire(10000, 12000, 10000, 10000, [(10000, 11000)]))
        # Across the 0/65535 map seam too!
        self.assertTrue(ally_in_line_of_fire(65000, 1000, 500, 1000, [(65500, 1000)]))
        # Ally safely off to the side -> clear line of fire.
        self.assertFalse(ally_in_line_of_fire(10000, 12000, 10000, 10000, [(10800, 11000)]))
        # Ally behind shooter -> clear line of fire.
        self.assertFalse(ally_in_line_of_fire(10000, 12000, 10000, 10000, [(10000, 13000)]))

        pilot = CoopWingmanPilot([1], [0, 1])
        blocked = pilot.compute_command(
            bslot=1,
            tick=30,
            pose=(10000, 12000, 600, 0),
            leader_pose=(10000, 11000, 600, 0),
            entities=[{"kind": "enemy", "x": 10000, "y": 10000, "z": 600}],
            ping={"order": "attack", "targetX": 10000, "targetY": 10000},
            allies=[(10000, 11000)],
        )
        validate_command(blocked)
        self.assertFalse(blocked["cast_left"])

        # Move ally out of the corridor -> wingman opens fire.
        clear = pilot.compute_command(
            bslot=1,
            tick=31,
            pose=(10000, 12000, 600, 0),
            leader_pose=(10900, 11000, 600, 0),
            entities=[{"kind": "enemy", "x": 10000, "y": 10000, "z": 600}],
            ping={"order": "attack", "targetX": 10000, "targetY": 10000},
            allies=[(10900, 11000)],
        )
        validate_command(clear)
        self.assertTrue(clear["cast_left"])

    def test_low_altitude_climbs_with_negative_pitch(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # Flat terrain at height byte 20 -> ground_z = 640 -> safe_floor = 880.
        heights = bytes([20]) * 65536
        cmd = pilot.compute_command(
            bslot=1,
            tick=5,
            pose=(10000, 10000, 660, 0),
            leader_pose=(10000, 9000, 900, 0),
            entities=[],
            terrain_heights=heights,
        )
        validate_command(cmd)
        # In sim-core, negative pitch_axis pitches nose UP to increase z.
        self.assertLess(cmd["pitch_axis"], 0)

    def test_downed_wingman_recovers(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        cmd = pilot.compute_command(
            bslot=1,
            tick=10,
            pose=(10000, 10000, 500, 0),
            leader_pose=(10000, 9000, 500, 0),
            life=-10,
        )
        validate_command(cmd)
        self.assertTrue(cmd.get("recover_player"))

    def test_step_all_handles_multiple_wingmen_with_ally_awareness(self) -> None:
        pilot = CoopWingmanPilot([1, 2], [0, 1, 2])
        cmds = pilot.step_all(
            tick=40,
            wingman_poses={
                1: (10000, 12000, 600, 0),
                2: (10000, 11000, 600, 0),  # wingman 2 is directly ahead of wingman 1
            },
            leader_pose=(12000, 12000, 600, 0),
            entities=[{"kind": "enemy", "x": 10000, "y": 10000, "z": 600}],
            ping={"order": "attack", "targetX": 10000, "targetY": 10000},
        )
        validate_command(cmds[1])
        validate_command(cmds[2])
        # Wingman 1 is blocked by Wingman 2; Wingman 2 has a clear shot.
        self.assertFalse(cmds[1]["cast_left"])
        self.assertTrue(cmds[2]["cast_left"])


class TestTargetDisciplineAndFiltering(unittest.TestCase):
    @staticmethod
    def _row(
        entity_index: int,
        x: int,
        y: int,
        z: int = 400,
        render_mode: int = 0,
        base_tmap: int = 0,
        render_parameter_index: int = 0,
        draw_order: int = 1,
    ):
        return SimpleNamespace(
            entity_index=entity_index,
            x=x,
            y=y,
            z=z,
            render_mode=render_mode,
            base_tmap=base_tmap,
            render_parameter_index=render_parameter_index,
            draw_order=draw_order,
        )

    def test_extract_world_intel_excludes_houses_castles_goats_and_villagers(self) -> None:
        rows = [
            self._row(10, 10000, 9000),  # Archer (class 5, model 4, help 19) -> HOSTILE
            self._row(11, 10200, 9000, render_parameter_index=GOAT_RENDER_PARAMETER_INDEX, base_tmap=GOAT_BASE_TMAP),  # Goat -> PASSIVE
            self._row(12, 10400, 9000),  # House (class 10, model 45, help 21) -> BUILDING
            self._row(13, 10600, 9000),  # Castle (class 3, model 2, help 25) -> BUILDING
            self._row(14, 10800, 9000),  # Villager (class 5, model 13, help 0) -> CIVILIAN
            self._row(15, 11000, 9000, render_mode=21, base_tmap=58),  # Unpossessed mana sphere (10, 39, help 18) -> MANA
            self._row(16, 11200, 9000, render_mode=21, base_tmap=58),  # Already-possessed mana sphere (10, 39, help 0) -> IGNORE
            self._row(17, 11400, 9000),  # Rival wizard (slot 3) -> HOSTILE
            self._row(18, 11600, 9000),  # Allied wingman (slot 1) -> ALLY
        ]
        minimap = {
            "entities": [
                {"subject_entity_index": 10, "help_selector": 19},
                {"subject_entity_index": 11, "help_selector": 19},
                {"subject_entity_index": 12, "help_selector": 21},
                {"subject_entity_index": 13, "help_selector": 25},
                {"subject_entity_index": 14, "help_selector": 0},
                {"subject_entity_index": 15, "help_selector": 18},
                {"subject_entity_index": 16, "help_selector": 0},
            ]
        }
        wizards = [
            {"source_slot": 0, "entity": 1, "is_ai": False, "life": 1000},
            {"source_slot": 1, "entity": 18, "is_ai": False, "life": 1000},
            {"source_slot": 3, "entity": 17, "is_ai": True, "life": 1000},
        ]
        entity_classes = {
            10: (CLASS_CREATURE, 4),                # Archer
            11: (CLASS_CREATURE, MODEL_GOAT),       # Goat
            12: (CLASS_WORLD_OBJECT, MODEL_HOUSE),  # House
            13: (CLASS_WIZARD_OR_CASTLE, MODEL_CASTLE),  # Castle
            14: (CLASS_CREATURE, 13),               # Villager
            15: (CLASS_WORLD_OBJECT, 39),           # Unpossessed Mana Sphere
            16: (CLASS_WORLD_OBJECT, 39),           # Possessed Mana Sphere
        }

        intel = extract_world_intel(
            rows,
            len(rows),
            minimap,
            wizards,
            allied_sim_slots={0, 1},
            entity_classes=entity_classes,
        )
        enemy_ids = {e["entity"] for e in intel["enemies"]}
        mana_ids = {m["entity"] for m in intel["mana"]}
        self.assertEqual(enemy_ids, {10, 17})
        self.assertEqual(mana_ids, {15})

        # Fallback without entity_classes must STILL exclude houses, castles, and goat presentation!
        intel_fallback = extract_world_intel(
            rows,
            len(rows),
            minimap,
            wizards,
            allied_sim_slots={0, 1},
            entity_classes=None,
        )
        self.assertEqual({e["entity"] for e in intel_fallback["enemies"]}, {10, 17})
        self.assertEqual({m["entity"] for m in intel_fallback["mana"]}, {15})

    def test_houses_buildings_and_goats_are_never_fired_upon_in_any_order(self) -> None:
        non_hostiles = [
            {"kind": "house", "x": 10000, "y": 9000, "z": 500},
            {"kind": "building", "x": 10000, "y": 8800, "z": 500},
            {"kind": "castle", "x": 10000, "y": 8600, "z": 500, "help_selector": 25},
            {"kind": "goat", "x": 10000, "y": 9200, "z": 500, "help_selector": 19},
            {"kind": "villager", "x": 10000, "y": 9400, "z": 500},
        ]
        for order in ("escort", "gather", "attack", "defend"):
            pilot = CoopWingmanPilot([1], [0, 1])
            for tick in range(1, 60):
                cmd = pilot.compute_command(
                    bslot=1,
                    tick=tick,
                    pose=(10000, 10000, 500, 0),
                    leader_pose=(9480, 10340, 500, 0),
                    entities=non_hostiles,
                    ping={"order": order, "targetX": 10000, "targetY": 9000},
                )
                validate_command(cmd)
                self.assertFalse(cmd["cast_left"], f"order={order} tick={tick} fired Fireball at non-hostiles!")
                self.assertFalse(cmd["cast_right"], f"order={order} tick={tick} blind-cast Possess with no mana!")

    def test_gather_never_casts_fireball_even_with_hostiles_present(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        mixed_entities = {
            "enemies": [
                {"kind": "creature", "x": 10000, "y": 9000, "z": 500},
                {"kind": "rival", "x": 10000, "y": 9200, "z": 500},
                {"kind": "house", "x": 10000, "y": 9100, "z": 500},
                {"kind": "goat", "x": 10000, "y": 9300, "z": 500},
            ],
            "mana": [
                {"kind": "mana", "x": 10000, "y": 9100, "z": 450},
            ],
        }
        possessed = False
        for tick in range(1, 60):
            cmd = pilot.compute_command(
                bslot=1,
                tick=tick,
                pose=(10000, 10000, 500, 0),
                leader_pose=(9000, 10500, 500, 0),
                entities=mixed_entities,
                ping={"order": "gather_mana", "targetX": 10000, "targetY": 9100},
            )
            validate_command(cmd)
            self.assertFalse(cmd["cast_left"], f"gather mode cast Fireball on tick {tick}!")
            possessed = possessed or cmd["cast_right"]
        self.assertTrue(possessed, "gather mode should cast Possess on actual mana sphere")

    def test_escort_does_not_autofire_at_distant_hostiles_and_enforces_cadence(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        self.assertGreaterEqual(pilot.fire_cooldown_ticks, 15)
        # Hostile at 2600 units (outside 2000-unit escort threat range) -> NO autofire!
        cmd_far = pilot.compute_command(
            bslot=1,
            tick=10,
            pose=(10520, 10340, 600, 0),
            leader_pose=(10000, 10000, 600, 0),
            entities=[{"kind": "creature", "x": 10520, "y": 7740, "z": 600}],
            ping={"order": "escort", "targetX": 10000, "targetY": 10000},
        )
        validate_command(cmd_far)
        self.assertFalse(cmd_far["cast_left"])

        # Hostile within close threat range (1500 units) fires once, then waits full cooldown.
        fired_ticks = []
        for tick in range(1, 45):
            cmd = pilot.compute_command(
                bslot=1,
                tick=tick,
                pose=(10520, 10340, 600, 0),
                leader_pose=(10000, 10000, 600, 0),
                entities=[{"kind": "creature", "x": 10520, "y": 8840, "z": 600}],
                ping={"order": "escort", "targetX": 10000, "targetY": 10000},
            )
            validate_command(cmd)
            if cmd["cast_left"]:
                fired_ticks.append(tick)
        self.assertGreaterEqual(len(fired_ticks), 2)
        for prev_t, next_t in zip(fired_ticks, fired_ticks[1:]):
            self.assertGreaterEqual(next_t - prev_t, pilot.fire_cooldown_ticks)

    def test_attack_does_not_blind_fire_when_no_hostile_near_ping(self) -> None:
        pilot = CoopWingmanPilot([1], [0, 1])
        # Only a house near ping (10000, 9000), and a distant archer far away (30000, 30000).
        entities = [
            {"kind": "house", "x": 10000, "y": 9000, "z": 500},
            {"kind": "creature", "x": 30000, "y": 30000, "z": 500},
        ]
        for tick in range(1, 50):
            cmd = pilot.compute_command(
                bslot=1,
                tick=tick,
                pose=(10000, 10000, 500, 0),
                leader_pose=(9000, 10500, 500, 0),
                entities=entities,
                ping={"order": "attack_target", "targetX": 10000, "targetY": 9000},
            )
            validate_command(cmd)
            self.assertFalse(cmd["cast_left"], f"attack mode blind-fired on tick {tick}!")


class TestPingAimClassification(unittest.TestCase):
    @staticmethod
    def _make_aim():
        aim = object.__new__(PingAim)
        aim.native = None
        return aim

    @staticmethod
    def _pack_rows(specs: list[dict]) -> bytes:
        arr = (EntityPresentation * len(specs))()
        for i, spec in enumerate(specs):
            r = arr[i]
            r.entity_index = spec["entity"]
            r.x = spec["x"]
            r.y = spec["y"]
            r.z = spec.get("z", 320)
            r.logical_height = spec.get("height", 180)
            r.render_mode = spec.get("render_mode", 0)
            r.base_tmap = spec.get("base_tmap", 0)
            r.render_parameter_index = spec.get("render_parameter_index", 0)
            r.draw_order = spec.get("draw_order", 1)
        return bytes(arr)

    def test_ping_aim_distinguishes_archer_goat_house_mana_and_castle(self) -> None:
        aim = self._make_aim()
        # Flat terrain at height byte 10 -> altitude = 320.
        terrain = bytes([0] * 65536 + [10] * 65536)
        camera = {"x": 10000, "y": 10000, "z": 400, "yaw": 0, "pitch": 0, "roll": 0, "fov": 256}
        base_state = {
            "player_pose": {"x": 10000, "y": 10000, "z": 400, "yaw": 0},
            "hud": {"local_player_life": 1000, "local_player_entity_index": 1},
            "minimap": {
                "entities": [
                    {"subject_entity_index": 20, "help_selector": 19},  # Archer
                    {"subject_entity_index": 21, "help_selector": 19},  # Goat
                    {"subject_entity_index": 22, "help_selector": 21},  # House
                    {"subject_entity_index": 23, "help_selector": 18},  # Mana sphere
                    {"subject_entity_index": 24, "help_selector": 24},  # Own castle
                ]
            },
        }
        classes = {
            20: (CLASS_CREATURE, 4),                # Archer
            21: (CLASS_CREATURE, MODEL_GOAT),       # Goat
            22: (CLASS_WORLD_OBJECT, MODEL_HOUSE),  # House
            23: (CLASS_WORLD_OBJECT, 39),           # Mana sphere
            24: (CLASS_WIZARD_OR_CASTLE, MODEL_CASTLE),  # Own castle
        }

        # Aiming at Archer -> "enemy" (Attack Target)
        archer_res = aim.read(
            1, 1, camera, 40, base_state,
            self._pack_rows([{"entity": 20, "x": 10000, "y": 8800, "z": 320, "height": 220}]),
            terrain, entity_classes=classes,
        )
        self.assertEqual(archer_res["kind"], "enemy")

        # Aiming at passive Goat -> "sky" (neutral, NEVER "ground" / Gather Mana and NEVER "enemy")
        goat_res = aim.read(
            1, 1, camera, 40, base_state,
            self._pack_rows([{"entity": 21, "x": 10000, "y": 8800, "z": 320, "height": 160}]),
            terrain, entity_classes=classes,
        )
        self.assertEqual(goat_res["kind"], "sky")

        # Aiming at House -> "sky" (neutral, NEVER "enemy")
        house_res = aim.read(
            1, 1, camera, 40, base_state,
            self._pack_rows([{"entity": 22, "x": 10000, "y": 8800, "z": 320, "height": 320}]),
            terrain, entity_classes=classes,
        )
        self.assertEqual(house_res["kind"], "sky")

        # Aiming at unpossessed Mana sphere -> "ground" (Gather Mana)
        mana_res = aim.read(
            1, 1, camera, 40, base_state,
            self._pack_rows([{"entity": 23, "x": 10000, "y": 8800, "z": 360, "height": 120, "render_mode": 21, "base_tmap": 58}]),
            terrain, entity_classes=classes,
        )
        self.assertEqual(mana_res["kind"], "ground")

        # Aiming at Own Castle -> "castle" (Defend Castle)
        castle_res = aim.read(
            1, 1, camera, 40, base_state,
            self._pack_rows([{"entity": 24, "x": 10000, "y": 8800, "z": 320, "height": 400}]),
            terrain, entity_classes=classes,
        )
        self.assertEqual(castle_res["kind"], "castle")


if __name__ == "__main__":
    unittest.main()
