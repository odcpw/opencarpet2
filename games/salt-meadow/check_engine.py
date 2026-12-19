"""Compare a complete build with a copy lacking campaign simulation sources."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SAMPLE = Path("games/salt-meadow")
CORE = ROOT / "crates/sim-core/src"
TRACE = "salt-meadow-trace "


def exclude(directory, names):
    omitted = {"target", "__pycache__", ".generated", "campaign_bindings.rs"}
    if Path(directory) == CORE:
        omitted.update({
            "campaign", "campaign.rs", "level1_mission", "level1_mission.rs",
            "level1_parity", "level1_parity.rs", "mission_content", "mission_content.rs",
            "native_world.rs",
        })
    if Path(directory) == ROOT / "crates/sim-definition/src":
        omitted.update({"adapter", "adapter.rs"})
    return omitted.intersection(names)


def isolate(destination):
    # Keep the workspace manifests intact so both compiles use the same lockfile.
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copyfile(ROOT / name, destination / name)
    for path in (Path("crates"), SAMPLE):
        shutil.copytree(ROOT / path, destination / path, ignore=exclude)
    assert not (destination / "crates/sim-core/src/campaign").exists()


def replay(root, *options):
    command = ["cargo", "test", "--locked", "-p", "sim-core", "--lib", *options,
               "salt_meadow_engine_trace", "--", "--nocapture"]
    result = subprocess.run(command, cwd=root, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        print(result.stdout)
        result.check_returncode()
    traces = [json.loads(line.removeprefix(TRACE)) for line in result.stdout.splitlines()
              if line.startswith(TRACE)]
    if len(traces) != 1 or not traces[0]:
        raise SystemExit(f"Expected one nonempty trace, got {result.stdout}")
    return traces[0]


def main():
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as path:
        isolated = Path(path)
        isolate(isolated)
        engine = replay(isolated, "--no-default-features", "--target-dir", str(isolated / "target"))
    game = replay(ROOT)
    if len(engine) != len(game):
        raise SystemExit(f"Replay lengths differ ({len(engine)} vs {len(game)})")
    for tick, (left, right) in enumerate(zip(engine, game), 1):
        if left != right:
            raise SystemExit(f"State mismatch at input {tick} ({left} vs {right})")
    print(f"Both Salt Meadow missions matched on all {len(engine)} inputs.")


if __name__ == "__main__":
    main()
