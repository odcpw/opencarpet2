# OpenCarpet2

Fly Bullfrog’s *Magic Carpet II* in your browser or on your desktop. OpenCarpet2 is an independent tribute built with [CarpetEngine](https://github.com/odcpw/carpetengine).

**[Play now](https://opencarpet2.fly/play/)** · [Multiplayer and trailer](https://opencarpet2.fly/) · [Desktop downloads](https://github.com/odcpw/opencarpet2/releases/tag/v0.1.13) · [Explore Living World](https://opencarpet2.fly/#biomes) · [Player guide](tools/launcher/PLAY.md) · [Changelog](CHANGELOG.md)

## I bought the magazine for *TIE Fighter*

Then I came across an article about *Magic Carpet*. I kept looking at the artwork and wondering how you got from a picture on a page to a world you could fly through.

When *Magic Carpet* came out, I loved playing it. I loved the sequel even more.

Years later, AI gave me a chance to try answering that question myself. I can spend hours getting the carpet to bank the way I remember. Then I think about the people who learned to program by hand and made a whole world run on the computers we had back then.

OpenCarpet2 is my way of saying [thank you](#thank-you-bullfrog).

## Choose how to play

- **Browser demo.** [Play the first five original missions](https://opencarpet2.fly/play/) in WebAssembly on your computer. For co-op or PvP, choose **Multiplayer** on the [homepage](https://opencarpet2.fly/). The public server hosts those five missions and the first five original PvP maps.
- **Full campaign.** [Choose your game folder](https://opencarpet2.fly/play/?folder=1) to play all 30 missions with your English CD or GOG installation. Your files stay on your device. The desktop launcher also supports offline play.
- **Full multiplayer.** Choose **Host friends** in the desktop launcher and share a private invitation. Friends join in their browsers on a trusted LAN or VPN. Only the host needs the game files.

Save in the pause menu before closing your tab. Your browser keeps demo and full-game saves separate. Clearing site data removes both.

[Get Magic Carpet II on GOG](https://www.gog.com/en/game/magic_carpet_2_the_netherworlds) · [Host a private game](https://opencarpet2.fly/#friends) · [Report a bug](https://github.com/odcpw/opencarpet2/issues/new?title=%5BBug%5D+OpenCarpet2&body=What+happened%3F%0A%0ASteps+to+reproduce%0A1.+%0A%0AExpected+behavior%0A%0APlatform+and+mission%0A)

Press **F9** to preview the game screen. Choose **Copy screenshot** if you want to include it, then **Open GitHub issue**. Paste with Ctrl+V or ⌘V and review the draft before publishing. Keep invites, passwords and game files private.

## Desktop preview

Download the archive for Windows x64, Apple Silicon, Intel Mac or Linux x86-64. Check its SHA-256 file, extract the entire archive and open OpenCarpet2. Windows builds are unsigned. Mac builds are ad-hoc signed and lack Apple notarization.

Choose the English GOG offline installer, an installed folder or the matching CD. Use Living World, Repainted or Classic in the browser, or select Desktop for the native SDL player. The [build guide](tools/launcher/README.md) explains how to package the launcher.

## Build from source

From the repository root, install Python 3.11+, the pinned Rust toolchain and SDL2 development headers. To play the retail campaign, first prepare your own game files as described in the [MC2 guide](games/mc2/README.md).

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

To test two-peer lockstep networking locally, run the host and guest commands in separate terminals.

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

## Thank you, Bullfrog

Thank you for all those lovely games. These are some of the people whose work you can still feel every time the carpet takes off.

| Work | People |
| --- | --- |
| Engine | Glenn Corpes ([@GlennCorpes](https://x.com/GlennCorpes)) |
| *Magic Carpet* | Lead programmers Sean Cooper ([@seantcooper](https://x.com/seantcooper)) and Mark Huntley, and executive producer Peter Molyneux ([@pmolyneux](https://x.com/pmolyneux)) |
| *Magic Carpet II* | Project lead and lead programmer Alan Wright, programmers Mark Adami and Mark Lamport, and producer Sean Cooper |
| Art | Eoin Rogan, lead artist on the sequel, and Findlay McGechie worked on both games. The original also featured artwork by Mark Healey ([@marcoshealey](https://x.com/marcoshealey)). |
| Level design on both games | Barry Meade ([@Fireproof_Barry](https://x.com/Fireproof_Barry)) and Sean Masterson, who also scripted the sequel |
| More level designers on *Magic Carpet* | Jonty Barnes ([@jontyb](https://x.com/jontyb)), Daniel Russell and Alex Trowers |
| More level designers on *Magic Carpet II* | Vince Farquharson ([@vfarquharson](https://x.com/vfarquharson)) and Adrian Moore ([@moore_adrian](https://x.com/moore_adrian)) |
| Sound and music | Russell Shaw ([@\_GoesLikeThis\_](https://x.com/_GoesLikeThis_/)) composed the music and created the sound for both games. Hugo Myatt gave the sequel its voice. |

The full DOS credits for [*Magic Carpet*](https://www.mobygames.com/game/361/magic-carpet/credits/dos/) and [*Magic Carpet II*](https://www.mobygames.com/game/790/magic-carpet-2-the-netherworlds/credits/dos/) name the many other people who made these games possible.

## A few more thank-yous

- **banteg** ([@banteg](https://x.com/banteg)), whose reverse engineering work made me want to try it myself.
- **[Tomáš Veselý](https://github.com/turican0) and the [remc2](https://github.com/turican0/remc2) contributors**, for reverse engineering *Magic Carpet II*. Thanks also to **[Tim Hobbs](https://github.com/thobbsinteractive) and the [Magic Carpet 2 HD](https://github.com/thobbsinteractive/magic-carpet-2-hd) team** for carrying that work forward. Their research helped me check how the original game behaved. The CD recordings preserved by remc2 also helped me track down the static in the mission briefings.
- **[Jeff Emanuel](https://github.com/Dicklesworthstone)** ([@doodlestein](https://x.com/doodlestein)), for the tools I used along the way.
- **Tibo** ([@thsottiaux](https://x.com/thsottiaux)), for the many, many Codex limit resets.
- **Thomas Ricouard** ([@Dimillian](https://x.com/Dimillian)), for the stunning effects.

## License and clean-room provenance

The code in OpenCarpet2 and CarpetEngine is licensed under **MIT OR Apache-2.0**. See the [source export checks](tools/provenance/README.md) and the [public asset manifest](tools/provenance/public-asset-manifest.json). The repository and standalone downloads exclude retail *Magic Carpet II* data. The campaign requires an owner-supplied installation. In hosted play, browsers receive game resources from the host for local rendering and audio. The projects are independent and are not affiliated with or endorsed by Electronic Arts or Bullfrog Productions.
