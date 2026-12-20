# The Five Gates

Fly five short, original time trials in your browser. The Rust arena generates
the islands, settles objectives and runs every tick in WebAssembly. Terrain,
trees, water, gates and sound effects are procedural. No game data is required.

| Island | Flight |
| --- | --- |
| The Glass Strait | Follow the amber mana across the water and fly through three gates. |
| The Ochre Stair | Raise a castle on your terrace before the desert pass. |
| Mirror of the Moon | Defeat a guardian and gather mana above the night channels. |
| The Cinder Vault | Build a refuge and thread the basalt vault over lava. |
| Crown of Ash | Upgrade a castle, gather mana and defeat a guardian under pressure from a rival. |

Use a keyboard and mouse. W and S adjust speed, A and D strafe, and the mouse
or arrows steer. Select a spell with 1–8 and cast with Space or a click.
Use 1 for Fireball and 3 for Castle. The chart tracks completed islands in
local storage on this site. A flight has no mid-round save.

## Build and play

Install the repository's Rust toolchain, Node 24 and pnpm. From the root run

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --locked -p sim-arena-wasm --target wasm32-unknown-unknown
pnpm --dir clients/browser install --frozen-lockfile
pnpm --dir clients/browser exec vite build --mode gates --emptyOutDir
python3 -m http.server 8080 --bind 127.0.0.1 --directory target/gates/dist
```

Open [the island chart](http://127.0.0.1:8080/gates.html). The directory
`target/gates/dist` works under a static subpath. Serve the WASM file as
`application/wasm`. The normal solo build only requests its own static files.

## Fly together

Stop the static server first. Run this command to try a room on one machine.

```sh
cargo run --release --locked -p sim-lobby -- --gates-only --bind 127.0.0.1:8080 --web-dir target/gates/dist
```

Open [the room host](http://127.0.0.1:8080/), choose an island, select co-op
or PvP and create a room. Send the invite link to the other pilots. Everyone
clicks Ready up, then the host launches. Co-op shares objectives. PvP uses
the same terrain and separate launch terraces for a last-pilot-standing match.
Bring two to four people. Start a new room if a pilot drops mid-flight.

For friends, replace the loopback address with an address on your trusted
private network. Everyone must be able to reach that address. Unlisted room
codes are short and do not authenticate players. Keep the service private.
Serve only the dedicated build. The relay needs WebSockets on the same origin
as the game. A static site can link to that server for the multiplayer launch.

## Verify

The first check completes each solo island with player commands. The second
runs Chrome in independent contexts against a running test relay and checks
joining, launching, input and agreement in the opening ticks of both modes.
Set `CHROME` to a browser executable if using a system installation.

```sh
node clients/browser/tests/gates-wasm.mjs
GATES_HUB=http://127.0.0.1:8080/ node clients/browser/tests/gates-play.mjs
GATES_HUB=http://127.0.0.1:8080/ GATES_PLAYERS=4 GATES_ISLANDS=1,5 node clients/browser/tests/gates-play.mjs
```
