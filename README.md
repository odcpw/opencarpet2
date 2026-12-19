# OpenCarpet2

A tribute to Bullfrog’s *Magic Carpet II*, powered by [CarpetEngine](https://github.com/odcpw/carpetengine).

[Play now](https://opencarpet2.fly/play/) · [Multiplayer demo](https://opencarpet2.fly/#multiplayer) · [Desktop downloads](https://github.com/odcpw/opencarpet2/releases/tag/v0.1.7) · [Watch the trailer](https://opencarpet2.fly/) · [Explore Living World](https://opencarpet2.fly/#biomes)

## Choose how to play

- **Browser demo** — Play the first five missions in WebAssembly. Solo runs on your computer. Save in the pause menu before closing your tab. Our public multiplayer server hosts those five missions in co-op and the first five original PvP maps.
- **Full campaign** — [Choose your game folder](https://opencarpet2.fly/play/?folder=1) to play all 30 missions with your English CD or GOG installation. Your files stay on your device. Your browser stores demo and full-game saves separately. Clearing site data removes them. The desktop launcher also supports offline play.
- **Full multiplayer** — Choose **Host friends** in the desktop launcher. The host runs the game on their own computer and shares a private invitation. Friends join in their browsers on a trusted LAN or VPN. Only the host needs the game files.

[Get Magic Carpet II on GOG](https://www.gog.com/en/game/magic_carpet_2_the_netherworlds) · [Player guide](tools/launcher/PLAY.md) · [Report a bug](https://github.com/odcpw/opencarpet2/issues)

## Desktop preview

Download the archive for Windows x64, Apple Silicon, Intel Mac or Linux x86-64. Check its SHA-256 file, extract the entire archive and open OpenCarpet2. Windows builds are unsigned. Mac builds are ad-hoc signed and lack Apple notarization.

Choose the English GOG offline installer, an installed folder or the matching CD. Use Living World, Repainted or Classic in the browser, or select Desktop for the native SDL player. The [build guide](tools/launcher/README.md) explains how to package the launcher.

## Build from source

From the repository root, install Python 3.11+, the pinned Rust toolchain and SDL2 development headers. To play the retail campaign, first prepare your own game files as described in the [MC2 guide](games/mc2/README.md):

```sh
./play desktop
./play browser
```

For browser development, install dependencies with `pnpm --dir clients/browser install --frozen-lockfile`. See the [browser guide](clients/browser/ORIGINAL_BROWSER.md) for controls and rendering options.

To check the preview with no retail data, run `python3 tools/provenance/check_public.py` after installing the browser dependencies. The full compatibility suite also requires private fixtures. See the release notes for current limitations.

The engine includes two sample games that run without retail data.

```sh
python3 games/salt-meadow/build_sample.py
./play desktop --game games/salt-meadow/game-manifest.json
./play browser --game games/salt-meadow/game-manifest.json

python3 games/sky-citadel/build_vertical_slice.py
./play desktop --game games/sky-citadel/game-manifest.json
./play browser --game games/sky-citadel/game-manifest.json
```

Run a local two-peer lockstep transport exercise in separate terminals (the CLI runner is a network test, not the interactive game client):

```sh
cargo build --release --locked -p sim-cli
target/release/sim-cli net host --bind localhost:45678 --mode pvp --players 2 --map test-arena --ticks 100 --seed 42 --name Host
# In a second terminal:
target/release/sim-cli net join --addr localhost:45678 --transport ws --name Guest --ticks 100
```

Evaluate the [Neural Wizards](mods/neural-wizards/) policies or build a Salt Meadow visual pack.

```sh
cargo build --release --locked -p sim-env --bin sim_ai_eval
target/release/sim_ai_eval eval --mod-dir mods/neural-wizards --episodes 8 --seed 42

# Requires NumPy and Pillow.
python3 experiments/carpetpack-v2/build_carpetpack_v2.py --mode upscaled \
  --game salt-meadow --output /tmp/salt-meadow.carpetpack
```

See the [AI training guide](tools/ai-training/README.md), [visual pack guide](experiments/carpetpack-v2/README.md), and [ENGINE.md](ENGINE.md) for development details. The reusable engine lives in [crates/](crates/), with desktop and browser presentation in [clients/](clients/) and games in [games/](games/).

## License and clean-room provenance

OpenCarpet2 and CarpetEngine code is licensed **MIT OR Apache-2.0**. See the [source export checks](tools/provenance/README.md) and the [public asset manifest](tools/provenance/public-asset-manifest.json). The repository and standalone downloads exclude retail *Magic Carpet II* data. The campaign requires an owner-supplied installation. In hosted play, browsers receive game resources from the host for local rendering and audio. The projects are independent and are not affiliated with or endorsed by Electronic Arts or Bullfrog Productions.
