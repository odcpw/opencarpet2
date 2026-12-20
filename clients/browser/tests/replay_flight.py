"""Feed campaign_swarm inputs to an isolated co-op host. Never used by the game launcher."""
import json
from pathlib import Path
import sys


def main():
    recording = json.loads(Path(sys.argv[1]).read_bytes())
    case = recording["case"]
    slots = recording["slots"]
    if (case["level"] != 1 or case["mode"] != f"coop{len(slots)}"
            or case["policy"] != "mission" or recording["outcome"] != "completed"):
        raise ValueError("Expected a completed Night Spire co-op mission")

    sys.argv = sys.argv[2:]
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    import original_bridge

    class Playback(original_bridge.Native):
        def configure_coop(self, player_count, friendly_fire_mode):
            actual = super().configure_coop(player_count, friendly_fire_mode)
            if actual != slots:
                raise ValueError("Test room roster differs from recorded seats")
            self.turns = iter(recording["commands"])
            return actual

        def step_batch(self, commands_by_sim_slot):
            # Keep the host clock, renderer, C ABI and native exit checks live.
            # Only the source of flight input changes during playback.
            batch = next(self.turns, None)
            if batch is None:
                raise RuntimeError("Flight exhausted its recording before the exit")
            super().step_batch(dict(zip(slots, batch, strict=True)))

    original_bridge.Native = Playback
    original_bridge.main()


if __name__ == "__main__":
    main()
