"""Compare a packaged Pages player with the five- and thirty-mission native runtime."""

import argparse
import base64
import json
import os
import subprocess
from concurrent.futures import ProcessPoolExecutor
from multiprocessing import get_context
from pathlib import Path

from authored_bridge import resolve_manifest
from original_bridge import NEUTRAL, Native


def flight_inputs():
    # Include sustained climbs, spell selection at pitch, a dive, a map toggle and
    # enough idle turns for an unintended flight-assistance reset to show.
    menus = {32: "open_spell_menu", 53: "close_spell_menu",
             69: "toggle_gameplay_map", 74: "toggle_gameplay_map"}
    return [
        dict(
            NEUTRAL,
            elapsed_centiseconds=(3, 3, 4)[i % 3],
            longitudinal="accelerate" if 5 < i < 31 or 54 < i < 65 else "coast",
            roll_axis=16 if 10 < i < 30 else 127 if 80 <= i < 90 else 0,
            pitch_axis=-100 if 15 <= i < 55 else 127 if 55 <= i < 68 else 0,
            cast_left=i in (13, 27, 65),
            **({"abandon_action": menus[i]} if i in menus else {}),
        )
        for i in range(144)
    ]


def earned_route(directory):
    route = []
    for number in range(1, 6):
        flight = json.loads((directory / f"{number:02}-campaign.json").read_bytes())
        case = flight["case"]
        if (flight["outcome"] != "completed" or case["level"] != number
                or case["mode"] != "solo" or case["arena"] or not flight["commands"]):
            raise ValueError(f"Expected earned solo completion for mission {number}")
        commands = [command for command, in flight["commands"]]
        route.append({"level": case["id"], "commands": commands, "reload": len(commands) // 2})
    return route


def capture(library, packages, route, earned):
    game = Native(library, packages, start_at_title=True)
    try:
        game.open_campaign_map()
        missions = []
        for number, leg in enumerate(route, 1):
            game.campaign_menu("start_mission")
            game.open_pending()
            level = game.identity_value["active_runtime_flow"]["bound_level_id"]
            if earned and level != leg["level"]:
                raise RuntimeError(f"Unexpected mission {level} at portal {number}")
            frames = {}

            def sample(tick):
                frames[tick] = base64.b64encode(game.observe()).decode("ascii")

            sample(0)
            for tick, command in enumerate(leg["commands"], 1):
                game.step(command)
                if tick == leg.get("reload"):
                    before = game.counters()[-1]
                    game.control("load", game.control("save", None))
                    if game.counters()[-1] != before:
                        raise RuntimeError(f"Save changed tick on {level}")
                if (not earned or tick % 60 == 0 or tick == len(leg["commands"])
                        or tick == leg.get("reload")):
                    sample(tick)
            missions.append({"level": level, "frames": frames})
            if earned or number < len(route):
                if not earned:
                    game.debug_command({"operation": "execute", "line": "win"})
                if not game.finish_if_ready():
                    raise RuntimeError(f"No completion on {level} after {tick} inputs")
                menu = game.identity_value["campaign_menu"]
                if (menu["phase"] != "results"
                        or menu["completed_levels"] != [m["level"] for m in missions]):
                    raise RuntimeError(f"Unexpected campaign progress after {level}")
                if number < len(route):
                    game.campaign_menu("dismiss_results")
            print(f"native {len(packages)} {level} {tick} inputs", flush=True)
        return missions
    finally:
        game.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installation", type=Path)
    parser.add_argument("library", type=Path)
    parser.add_argument("player", type=Path, help="Staged public/play directory")
    parser.add_argument("--earned", type=Path, help="Directory from campaign_swarm --continuous")
    args = parser.parse_args()
    os.environ["MC2_STANDALONE"] = "1"
    library = args.library.resolve()
    packages = resolve_manifest(library, args.installation.resolve() / "game-manifest.json")["packages"]
    if len(packages) != 30:
        parser.error("the baseline must be the full thirty-mission game")
    earned = args.earned is not None
    route = earned_route(args.earned) if earned else [{"commands": flight_inputs()} for _ in range(5)]
    # Give each reference run a clean native handle registry. This keeps
    # runtime and session IDs comparable without masking them in the test.
    with ProcessPoolExecutor(max_workers=1, mp_context=get_context("spawn")) as pool:
        full = pool.submit(capture, library, packages, route, earned)
        baseline = {
            "route": route, "earned": earned,
            "demo": capture(library, packages[:5], route, earned),
            "full": full.result(),
        }
    subprocess.run(
        ["node", Path(__file__).parent / "tests/campaign-parity.mjs", args.player.resolve()],
        input=json.dumps(baseline).encode(),
        check=True,
    )


if __name__ == "__main__":
    main()
