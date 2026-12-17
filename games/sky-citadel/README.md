# Sky Citadel

The floating citadel has lost contact with Glasswake. Take a courier carpet
through the archipelago and reopen the signal relay. Fly straight out of the
launch point to reach the relay and return to the citadel.

## Build and play

From the engine checkout, use Python 3 and the pinned Rust toolchain.

```sh
python3 games/sky-citadel/build_vertical_slice.py
./play desktop --game games/sky-citadel/game-manifest.json
./play browser --game games/sky-citadel/game-manifest.json
```

The builder asks the Rust engine for terrain and writes the original art and
mission data under `games/sky-citadel/.generated/archipelago_01/`. That
directory contains a portable game manifest and its smoke recording. Use
`--sim-cli` to supply an existing matching CLI binary, or `--output` to
build in a different directory.

```sh
./play desktop --game games/sky-citadel/game-manifest.json --smoke-game
python3 -m unittest discover -s games/sky-citadel/tests -v
```

## Run the headless sortie

```sh
cargo run --locked -p sim-cli -- sky-citadel-demo --seed 42 --players 2 --ticks 24 --order escort
```

The sortie uses the same seed settings as the mission builder. Its scripted
squad casts Fire Tornado into a generated voxel fort, and the engine advances
the squad, wingman, and rival using fixed-point flight. Try `gather_mana`,
`attack_target`, or `defend_castle` to change the wingman's order. The receipt's
`world_sha256` identifies the versioned procedural inputs for the archipelago.
