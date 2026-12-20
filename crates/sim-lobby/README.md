# Testing one-host co-op and PvP

The host needs one prepared English campaign. Players open the hub in separate
browsers. The hub assigns a room one Rust simulation and gives each player a
different slot. The players can choose different graphics modes.

The browser renders locally. It receives map and presentation data, including
textures, sprites and audio, from the host. This is different from streaming a
video of a desktop. Keep the test private. A room code identifies a room.
Access to the server is controlled separately. In the [standalone player](../../tools/launcher/PLAY.md#play-with-friends),
choose **Host friends** for a private lobby with a per-session password.
The usual **Play** action keeps solo play on this computer.

The separate public multiplayer demo uses `--mc2-demo` and a dedicated
five-mission installation. The launcher never selects this mode. Full-game
rooms and invitations stay on the player's own server.

The room shares one session during setup and play. Living World browsers
can prepare the selected map's static artwork before launch. The server
confirms which package Rust opened before the browser uses that scene.
A change in PvP player count can require a different package. In that
case the client discards the preview and loads the selected world.
Input and simulation updates start only after seat assignment. If the last
player leaves a waiting room, the lobby releases the unused bridge.
After launch, the last explicit return to the hub releases that room's
bridge when its last stream or request closes. If everyone loses their room
connection, the server allows 30 seconds of inactivity for recovery, capped
by the configured idle timeout. Ongoing game streams keep their lease.
Set `MC2_TEST_DIRECT_INVITE=1` to exercise the room URL and name prompt
instead of manual code entry. The browser test also checks the in-flight
menu and prints times to the roster and to flight.
Set `MC2_TEST_REJOIN=1` to disconnect and rejoin the waiting room and
`MC2_TEST_SWITCH_LOOK=1` to switch a guest to Repainted mid-flight.
Use `MC2_TEST_GUEST_LOOK=living` for everyone to use the default graphics.
Set `MC2_TEST_PLAYERS` to 2, 3 or 4. Each browser must render its first
frame and advance another 30 simulation ticks in the same game process.
For a four-seat timing check use `clients/browser/tests/hosted_flight.py`
with the installed manifest, `--players 4 --launch-budget-ms 5000` and
the paths to the built lobby, web root and frontend library. This measures
from the host's Launch action through the animation frame following each
player's first world and HUD draw. Every seat must meet the budget in
both modes. Report room entry separately because it overlaps preparation.

Set `MC2_TEST_REMATCH=1` to have the host leave first, verify a guest keeps
flying, then return everyone to the hub and launch another room on the same
server. For a test on several machines, give each guest a disposable
Chromium profile and forward its loopback debugging port over SSH. Set
`MC2_TEST_GUEST_PORTS` to the comma-separated list of local forwarded ports
in guest order. Keep debugging ports private. The hub URL must work from
every machine, so forward a loopback hub to the same port on each guest.
The host stays local. Before joining, the test estimates each clock offset
from seven round trips and reports the shortest for each browser.
The same guest port list works with `tribute/test_campaign_demo.cjs`.

## Check complete matches

In a development checkout, set `MC2_TEST_MANIFEST` to the installed campaign
manifest and prepare the binaries and browser files below. Choose a new
recording directory for each run.

```bash
flight="target/coop-exit-$$"
cargo run --release --locked -p sim-cli --example campaign_swarm -- \
  --game "$MC2_TEST_MANIFEST" --levels 1 --modes coop4 --policy mission \
  --ticks 16000 --require-wins --out "$flight"
MC2_TEST_REMATCH=1 python3 -B clients/browser/tests/hosted_flight.py \
  "$MC2_TEST_MANIFEST" --players 4 --results "$flight/01-coop4-0.json"
```

The isolated test host feeds the recorded commands to the native co-op
session. Every browser still consumes the live world, HUD, minimap and
result. The co-op exit checks the shared turn while flight clocks stop.
PvP uses real keyboard input on Thrull. Three wizards surrender, then press
Space without a castle. The rematch switches the winning seat between a
guest and the host. Each browser must see the correct outcome and return
to the hub, and the room must release its server process.

Run the normal flight check separately for sustained controls, reconnects
and abrupt host shutdown. Recorded flight replaces the controls in that
part of the co-op test.

## Reproduce on Linux

This check uses a loopback-only hub, a separate test profile, and two isolated
Chromium contexts. Run the commands from the checkout root with Python 3.11+,
Rust, SDL2 development headers, Node, pnpm and a systemd user session. Install
the campaign with the [player](../../tools/launcher/PLAY.md) first.

```sh
cargo build --locked --release -p sim-lobby
cargo build --locked --release --manifest-path clients/desktop/Cargo.toml --features browser-frontend --lib
pnpm --dir clients/browser install --frozen-lockfile
pnpm --dir clients/browser build:players
```

Set `MC2_TEST_MANIFEST` to a different prepared campaign manifest if needed.
Use an unused port and a fresh test directory. Run this block in Bash.

```bash
(
  set -eu
  data="${XDG_DATA_HOME:-$HOME/.local/share}"
  manifest="${MC2_TEST_MANIFEST:-$data/opencarpet2/private/current/game-manifest.json}"
  test -f "$manifest"
  export MC2_TEST_HUB=http://127.0.0.1:18788
  mkdir -p private
  session=$(mktemp -d "$PWD/private/coop-check.XXXXXXXX")
  unit="opencarpet2-check-$$"
  flags=()
  for arg in "$PWD/clients/browser/original_bridge.py" \
      --host 127.0.0.1 --port '{port}' --allow-host 127.0.0.1:18788 \
      --game "$(realpath "$manifest")" --entry-choice 'Full intro' \
      --library "$PWD/target/release/libmc2_frontend.so" \
      --web-root "$PWD/clients/browser/dist" --renderer geometry --desktop-frontend; do
    flags+=(--mc2-spawn-arg "$arg")
  done
  systemd-run --user --collect --unit="$unit" --working-directory="$PWD" \
    --setenv=MC_REPO_ROOT="$PWD" --setenv=MC_LAUNCHER_LOCAL="$PWD" \
    "$PWD/target/release/sim-lobby" --bind 127.0.0.1:18788 --public-url "$MC2_TEST_HUB" \
    --feedback-dir "$session/feedback" --stats-dir "$session/stats" \
    --mc2-profile-root "$session/profiles" --mc2-pool-max 2 --mc2-pool-base-port 18223 \
    --mc2-spawn-bin "$(command -v python3)" "${flags[@]}"
  trap 'systemctl --user stop "$unit"' EXIT
  curl --retry 5 --retry-connrefused -fsS "$MC2_TEST_HUB/api/health"
  systemctl --user is-active --quiet "$unit"
  CHROME="${CHROME:-$(command -v chromium)}" node clients/browser/tests/hub-coop.mjs
)
```

The check creates a room, joins by code, readies both players and launches
Mission 1. It requires distinct slots, both clients reporting two humans and
advancing 30 or more ticks, and one active campaign process. The transient unit
stops the hub and its children when the check exits. Test profiles stay under
`private/`. Run [the solo audio check](../../clients/browser/tests/hub-launch.mjs)
against a separate disposable hub with the intro enabled.

This exercise covers room admission and entry into flight. Disconnect recovery,
campaign transitions and full-length sessions need separate playtests.
