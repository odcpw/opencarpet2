"""Run the browser co-op and PvP checks on separate supervised loopback hubs."""
import argparse
import os
from pathlib import Path
import secrets
import socket
import time
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[3]


def bridge_listening(port):
    with socket.socket() as probe:
        probe.settimeout(0.5)
        return probe.connect_ex(("127.0.0.1", port)) == 0


def run(args, arena):
    if bridge_listening(args.port):
        raise RuntimeError("Test bridge port already in use")
    with TemporaryDirectory(dir=ROOT / "private", prefix="flight-") as name:
        work = Path(name)
        token = secrets.token_urlsafe(24)
        cmd = [args.lobby.resolve(), "--supervised", "--bind", "127.0.0.1:0",
               "--feedback-dir", work / "feedback", "--stats-dir", work / "stats",
               "--mc2-profile-root", work / "profiles", "--mc2-pool-max", "1",
               "--mc2-pool-base-port", str(args.port), "--mc2-spawn-bin", sys.executable]
        recording = args.results if not arena else None
        driver = (Path(__file__).with_name("replay_flight.py").resolve(), recording.resolve()) if recording else ()
        for arg in ("-EsB", *driver, ROOT / "clients/browser/original_bridge.py", "--host", "127.0.0.1",
                    "--port", "{port}", "--library", args.library.resolve(),
                    "--game", args.manifest.resolve(), "--web-root", args.web.resolve(),
                    "--renderer", "geometry", "--entry-choice", "Full intro", "--desktop-frontend"):
            cmd.extend(("--mc2-spawn-arg", arg))
        env = dict(os.environ, MC_REPO_ROOT=str(ROOT), MC_LAUNCHER_LOCAL=str(work))
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env) as hub:
            try:
                hub.stdin.write(token + "\n")
                hub.stdin.flush()
                line = hub.stdout.readline().strip()
                if not line.startswith("Lobby listening on http://127.0.0.1:"):
                    raise RuntimeError("Local hub failed to start")
                env.update(MC2_TEST_HUB=line.split()[-1], MC2_TEST_INVITE=token, MC2_TEST_REJOIN="1",
                           MC2_TEST_SECONDS=str(args.seconds), MC2_TEST_PLAYERS=str(args.players), MC2_TEST_GUEST_LOOK="living")
                if args.launch_budget_ms is not None:
                    env["MC2_TEST_LAUNCH_BUDGET_MS"] = str(args.launch_budget_ms)
                env.pop("MC2_TEST_ARENA", None)
                env["MC2_TEST_RESULTS"] = "1" if args.results else "0"
                if arena:
                    env["MC2_TEST_ARENA"] = arena
                rounds = 2 if env.get("MC2_TEST_REMATCH") == "1" else 1
                timeout = 720 if recording else 270 + args.seconds
                subprocess.run(["node", ROOT / "clients/browser/tests/hub-coop.mjs"], env=env,
                               check=True, timeout=rounds * timeout)
                if args.crash:
                    if not bridge_listening(args.port):
                        raise RuntimeError("Missing test bridge")
                    hub.kill()
            finally:
                hub.stdin.close()
                hub.wait(timeout=25)
            for _ in range(100):
                if not bridge_listening(args.port):
                    break
                time.sleep(.1)
            else:
                raise RuntimeError("Orphaned bridge after hub exit")
            if args.crash:
                print("PASS bridge stopped after abrupt lobby exit", flush=True)
            elif hub.returncode:
                raise RuntimeError("Hub did not shut down cleanly")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--lobby", type=Path, default=ROOT / "target/release/sim-lobby")
    parser.add_argument("--library", type=Path, default=ROOT / "target/release/libmc2_frontend.so")
    parser.add_argument("--web", type=Path, default=ROOT / "target/release/web")
    parser.add_argument("--port", type=int, default=18223)
    parser.add_argument("--players", type=int, choices=[2, 3, 4], default=2)
    parser.add_argument("--seconds", type=int, default=0)
    parser.add_argument("--launch-budget-ms", type=int, help="Maximum Launch to last rendered player time per room")
    ending = parser.add_mutually_exclusive_group()
    ending.add_argument("--crash", action="store_true", help="Kill the isolated test lobby after flight")
    ending.add_argument("--results", type=Path, metavar="COOP_RECORDING",
                        help="Play an earned Night Spire co-op recording and finish a live PvP match")
    options = parser.parse_args()
    for map_id in (None, "50"):
        run(options, map_id)
