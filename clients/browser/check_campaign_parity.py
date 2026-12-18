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


def capture(library, packages, commands):
    game = Native(library, packages, start_at_title=True)
    try:
        game.open_campaign_map()
        missions = []
        for number in range(1, 6):
            game.campaign_menu("start_mission")
            game.open_pending()
            level = game.identity_value["active_runtime_flow"]["bound_level_id"]
            frames = [game.observe()]
            for command in commands:
                game.step(command)
                frames.append(game.observe())
            missions.append(
                {"level": level, "frames": [base64.b64encode(frame).decode("ascii") for frame in frames]}
            )
            if number < 5:
                game.debug_command({"operation": "execute", "line": "win"})
                game.finish_if_ready()
                game.campaign_menu("dismiss_results")
        return missions
    finally:
        game.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installation", type=Path)
    parser.add_argument("library", type=Path)
    parser.add_argument("player", type=Path, help="Staged public/play directory")
    args = parser.parse_args()
    os.environ["MC2_STANDALONE"] = "1"
    library = args.library.resolve()
    packages = resolve_manifest(library, args.installation.resolve() / "game-manifest.json")["packages"]
    if len(packages) != 30:
        parser.error("the baseline must be the full thirty-mission game")
    commands = flight_inputs()
    # Give each reference run a clean native handle registry. This keeps
    # runtime and session IDs comparable without masking them in the test.
    with ProcessPoolExecutor(max_workers=1, mp_context=get_context("spawn")) as pool:
        full = pool.submit(capture, library, packages, commands)
        baseline = {
            "commands": commands,
            "demo": capture(library, packages[:5], commands),
            "full": full.result(),
        }
    subprocess.run(
        ["node", Path(__file__).parent / "tests/campaign-parity.mjs", args.player.resolve()],
        input=json.dumps(baseline).encode(),
        check=True,
    )


if __name__ == "__main__":
    main()
