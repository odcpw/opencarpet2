import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
MISSION = "archipelago_01"
FORBIDDEN = re.compile(b"|".join((b"re" + b"mc" + b"2", b"mc" + b"2",
                                 b"magic.carpet." + b"ii", rb"pri" + rb"vate[/\\]",
                                 rb"layer[ -]?" + b"2")), re.I)


def read_json(path):
    return json.loads(path.read_bytes())


class SkyCitadelTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.outputs = [Path(temp.name) / name for name in ("first", "second")]
        for output in cls.outputs:
            build = subprocess.run(
                [sys.executable, str(ROOT / "build_vertical_slice.py"), "--output", str(output)],
                capture_output=True, text=True, check=False,
            )
            if build.returncode:
                raise RuntimeError(build.stderr)
        cls.package = cls.outputs[0] / MISSION

    def test_deterministic_generation(self):
        def files(root):
            return {p.relative_to(root): p.read_bytes() for p in root.rglob("*") if p.is_file()}

        self.assertEqual(files(self.outputs[0]), files(self.outputs[1]))

    def test_manifest_and_artifacts(self):
        game = read_json(self.package / "game-manifest.json")
        self.assertEqual(game["schema"], "flying-carpet-game-manifest/v1")
        self.assertEqual(game["game_id"], "game.sky_citadel")
        self.assertEqual(game["packages"], [{"package_dir": "."}])
        self.assertEqual(read_json(ROOT / "game-manifest.json")["packages"],
                         [{"package_dir": f".generated/{MISSION}"}])
        smoke = read_json(self.package / game["smoke_replay"])
        self.assertEqual(smoke["schema"], "flying-carpet-smoke-input/v1")

        content = self.package / "content"
        graph = read_json(content / "package.json")
        self.assertEqual(graph["schema"], "carpet-flight-game-package/v1")
        self.assertEqual(graph["provenance"]["kind"], "synthetic")
        self.assertEqual(graph["provenance"]["distribution"], "redistributable")
        artifacts = {artifact["id"]: artifact for artifact in graph["artifacts"]}
        self.assertEqual(len(artifacts), len(graph["artifacts"]))
        for artifact in artifacts.values():
            payload = (content / artifact["path"]).read_bytes()
            self.assertEqual(len(payload), artifact["bytes"])
            self.assertEqual(hashlib.sha256(payload).hexdigest(), artifact["sha256"])
            self.assertLessEqual(set(artifact["dependencies"]), artifacts.keys())
        world = read_json(self.package / "manifest.json")
        self.assertEqual(world["schema"], "authored-world-package/v1")
        self.assertEqual(world["game_id"], game["game_id"])
        self.assertEqual(world["runtime_flow"]["entry_level_id"], world["level_id"])
        self.assertEqual(world["runtime_flow"]["entries"][0]["level_id"], world["level_id"])
        self.assertEqual((content / "world.json").read_bytes(),
                         (self.package / "manifest.json").read_bytes())
        self.assertEqual(graph["provenance"]["source_sha256"],
                         artifacts["world.authored_manifest"]["sha256"])
        self.assertEqual((world["terrain"]["width"], world["terrain"]["height"]), (256, 256))
        for plane in ("ground", "water", "material"):
            self.assertEqual(artifacts[world["terrain"][plane]]["bytes"], 256**2)
        self.assertEqual(world["visual_profile"], read_json(self.package / "run_spec.json")["visual_profile"])

    def test_run_spec(self):
        spec = read_json(self.package / "run_spec.json")
        self.assertEqual(spec, read_json(ROOT / "run_spec.json"))
        self.assertEqual(spec["schema"], "sky-citadel-run/v1")
        world = spec["procedural_world"]
        self.assertEqual(world["biome"], "archipelago")
        self.assertTrue(world["voxel_forts"])
        self.assertGreaterEqual(world["poi_count"], 4)
        self.assertTrue(spec["coop"]["enabled"])
        self.assertIn(spec["coop"]["player_count"], range(2, 5))
        recipes = {recipe["id"]: set(recipe["inputs"]) for recipe in spec["spell_combinators"]}
        self.assertEqual(recipes["fire_tornado"], {"fire_wall", "whirlwind"})
        self.assertEqual(recipes["shatter_nova"], {"freeze", "meteor"})
        self.assertEqual(spec["meta_progression"]["completed_runs"], 0)
        self.assertTrue(spec["visual_profile"]["voxels_enabled"])
        self.assertTrue(spec["visual_profile"]["reflections"])
        self.assertEqual(spec["ai"]["wingman"]["personality"], "coop_wingman")
        self.assertEqual(spec["ai"]["wingman"]["order"], "escort")
        self.assertEqual(spec["ai"]["rival"]["personality"], "aggressive_duelist")

    def test_authored_runtime_reaches_relay(self):
        commands = []

        def request(operation, **fields):
            commands.append(json.dumps({
                "contract": "carpet-flight-command-stream/v1", "id": str(len(commands) + 1),
                "command": {"operation": operation, **fields},
            }))

        request("open", guard={"runtime_id": "1", "generation": "1"})
        request("open_pending", guard={"runtime_id": "1", "generation": "2"})
        smoke = read_json(self.package / "smoke-input.json")["steps"][0]
        for tick in range(smoke["repeat"]):
            request("step", guard={"runtime_id": "1", "generation": "3"},
                    session_guard={"session_id": "1", "generation": "1", "expected_tick": str(tick)},
                    input=smoke["command"])

        result = subprocess.run(
            ["cargo", "run", "--quiet", "--locked", "-p", "sim-cli", "--",
             "--game", str(self.package / "game-manifest.json")],
            cwd=ROOT.parents[1], input="\n".join(commands) + "\n", capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        responses = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(responses), len(commands))
        for response in responses:
            self.assertTrue(response["ok"], response.get("error"))
        end = responses[-1]["data"]["authored_state"]
        self.assertEqual(end["tick"], smoke["repeat"])
        self.assertTrue(end["completed"])

    def test_source_and_mission_boundary(self):
        for root in (ROOT, self.package):
            for path in root.rglob("*"):
                relative = path.relative_to(root)
                if relative.parts[0] in {".generated", "__pycache__"}:
                    continue
                self.assertIsNone(FORBIDDEN.search(relative.as_posix().encode()), path)
                if path.is_file() and path.suffix in {".json", ".md", ".py"}:
                    self.assertIsNone(FORBIDDEN.search(path.read_bytes()), path)


if __name__ == "__main__":
    unittest.main()
