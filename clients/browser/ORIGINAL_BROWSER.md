# Original campaign in the browser

The native Rust runtime owns gameplay, input admission, RNG, scheduling and
save/load. The player launcher builds the desktop frontend library, which exports
the simulation ABI and attaches the original menu presenter to that same game handle.
The normal entry starts with the original introductory media and title screen. It uses the Original launcher's 25 ordinary and five secret
mission packages. Campaign progress unlocks later missions. Use `--packages`
to select a different installed package set for a specific replay. The default route
now renders the terrain, source-selected original sprite frames, water motion
and indexed particle blends locally with Three.js/WebGL2. The browser also
composes the source HUD, spell grid, objectives and minimap. There is no Unity
process, streamed world image, or second gameplay simulation in the default route.

## Living World

From the checkout root, run `./play browser --look living`. Append
`--pack path/to/your.carpetpack` to supply optional v2 textures. Source
tiles and animated sprites work without a repaint pack.

Outdoor vegetation follows the mission's material bank. Mixed tiles
use the grass, sand, snow and rock pigments in that bank. Tree locations
come from the published scene. A low wet margin can carry reeds, while
exposed rock stays open. For the alternate broadleaf trees, flower
meadows and night heath, append `&flora=meadow` to a Living World URL.
This option affects only outdoor scenery. Remove it to restore the
campaign treatment.

Press **G** to switch between Ultra and Laptop and **T** to switch between
the two lighting palettes. With Auto resolution, Laptop starts with up to
1.6 million pixels for the world (1600×1000 on a 16:10 display). Sustained
draw rates below 51 fps reduce that budget to 1280×720 pixels for the
renderer’s lifetime. The fallback ignores recording, hidden tabs and long
pauses. Recognized software and mobile GPUs start at the smaller budget.
The HUD always uses the canvas resolution. An explicit resolution overrides
the automatic budget. Laptop also shortens the range
of detailed foliage and reduces the size and refresh rate of reflections.

The flight HUD skins the original map, castle, balloon, player and hand
panels. The same painter drives both styles. Each mark beneath a spell
represents one cast and the partial fill shows progress toward the next.
Hold Ctrl for the original selection grid, tiers and mana costs. Tab opens
a rotating map beside the live view. The chart samples the terrain grid
with the original map projection, cave mask, markers and inspection targets.
Click an exit for its caption. Hold Alt for player information or O in flight
for your objective. Text, spell instructions and nameplates share the flight
panel finish. Append `&hud=classic` to a Living World URL for the original
instruments, map and text, or `&fps=1` for performance counters.

Terrain relief, recessed stonework, roof trim and shore detail follow the
published map. The wall arches are surface detail, with no new passages.
The renderer generates clay courses, plaster, doors and glass in the
orientation of the campaign tile. Near roofs have
overlapping curved tiles fitted to the live corner heights and triangle
diagonal. Steep faces, distant roofs and overflow beyond 256 panels keep
the painted finish. Nearby planar walls also support projecting
sills, cornices and individual arch stones fitted to each opening.
Broken corners lose that trim. Falling chips are a visual
effect driven by drops in the published building heights.

Living World IV adds local rock relief to nearby natural slopes. The finer
triangles follow the original diagonal, fade into the original mesh in the
distance and leave building borders and the waterline in place. Fractured
rock, turf and eroded lime plaster share a mipmapped texture array. At sea,
two moving wave scales drive reflection, foam and sun glints. These changes
are visual. The simulation still determines heights, collisions, map
contents and destruction.

The outdoor light camera caches a 2048×2048 depth map for nearby terrain,
roofs, projecting stonework and foliage. A change in terrain or visible
trees refreshes the cache, as does moving beyond its anchor. Leaf motion
refreshes it at about 12 Hz. The world composite adds short contact shadows
from the view depth, including in caves. Disabling shadows skips both passes.

The renderer caches sky access, stone bounce, liquid light and window glow
on the terrain grid. It computes a second diffuse bounce from neighbouring
cells that share open space. A local edit refreshes the affected blocks,
including across world seams. Exposure adapts to the view independently of
the instruments. Ultra uses a half-float scene buffer on hardware that supports
the required multisampling. Laptop keeps its lower bandwidth target.
The outdoor sky integrates moving cloud layers. Daylight uses the same
field to soften terrain lighting beneath heavy clouds. Glow and local
contrast sample the resolved world before the instruments are drawn.

Broadleaf canopies appear only for visible live tree sprites. A burned tree
returns to its native sprite, and a removed tree leaves no canopy or leaf
shadow. The near branches carry cutout leaf sprays. Wind moves the short grass
and seed heads on the terrain triangles. They fade out by 49 world units.
The browser and desktop launcher share the Living World sprite renderer.
Rust supplies the facing, mirror, dimensions, animation frame and palette.
Each Day, Night and Cave image has a material in `living-finishes.ts`.
Opaque sprites pick up texture, nearby spells and biome light. Translucent
effects keep their palette blend. Fine detail fades as the sprite shrinks.

`living-craft.ts` draws balloon rigging and both arrow families.
`living-figures.ts` adds details to costumes, carpets and small objects
inside their original silhouettes. Each illustration is built once on
first use and released with the world. Moving frames update the mask and
vertical alignment. These illustrations take precedence over the optional
static paint atlas. Classic, Repainted and the native SDL view keep their
own presentation.

Nearby bees use instanced bodies and beating wings. The four cave mushroom
sizes use the published height and frame aspect, with the cap, stem and
gills rendered together. The nearest three visible mushrooms within 24
world units cast warm light on nearby rock. The radius follows cap height
and cave geometry occludes the light. These lights leave all spell lights
available. Distant or excess instances keep their selected sprite. The lava
crust and glowing seams move with the presentation clock. The heat field also
lights suspended ash over molten pools.

Standing fire, native smoke and explosions share a filtered turbulence
texture. The explosion front advances on simulation ticks. Bright fragments
follow an arc, while the flying shot sheds only short-lived sparks. Water
contacts produce steam and droplets. Hot pools shed cinders. These effects
leave the simulation, spell timing and collision geometry unchanged.

### Sound and recording

The browser campaign plays the map briefing and the objective lines chosen
by the Rust simulation. Press **F4** in flight to toggle speech for this
session. Music and effects quiet down during each spoken objective.

The five-mission demo loads individual clips as needed. For the full
campaign, choose the folder containing both `MC2.dat` and `MC2.cfg`, or
the game data with `speech/TRACK01.wav` through `speech/TRACK27.wav` from
the desktop importer. The browser reads the audio locally. `LEVELS.DAT`
alone contains no recordings.

Wind responds to flight speed. Surf and lava follow the nearby liquid cells
as you turn. These sounds share the game effects volume, quiet down during
speech and stop on pause. They use separate browser audio nodes so all ten
native voices remain available to the campaign.

Press **Shift+F8** during flight to record the game canvas and game sound.
Press it again to stop and download the clip. **F10** also offers **Record flight**,
**Stop & save** and **Save last clip**. Save before closing the
page. Each take ends at five minutes or about 256 MiB, whichever comes first.
The file stays local. The browser chooses WebM or MP4 based on encoder
support. Laptop at Auto can reduce the capture resolution temporarily and
restores the full canvas when the recording ends.

## NightSpire voxel presentation

Run `./run-original.sh --voxel` and open <http://127.0.0.1:8893/>. Choose Play Game
on the original stone disc, then choose the first portal on the campaign map.
Use P for the original pause icons, Tab for the split map and the configured spell key for the spell grid.
Title, options, named saves, pause and results use the desktop game's own artwork,
hit testing and audio mixer. The browser presents changed menu pixels at 640×480.
The game world and HUD continue to render locally. Introductory media, intermissions
and credits use the verified owner media cache. Developer comparisons live outside the player.

The downloadable Linux player includes its Python runtime and prebuilt browser
files. Development builds use Python, Cargo, SDL2 development headers, rsync and
the installed browser dependencies. The menu encoder uses Python's standard library.
`MC2_FRONTEND_LIBRARY` selects a prebuilt
`libmc2_frontend.so`. `--title` starts on the stone disc. `--replay` opens a
retained native save against its matching installed campaign packages.
The normal Rust-backed geometry bridge supplies the terrain, actors, input and HUD.
The voxel view follows the source triangles and tile orientation on undamaged
ground, keeps the original textured facades, and uses the source sprite frames
for creatures. Damaged cells expose voxel faces. Moonlight, emissive window pixels, and lights on active spells
come from the browser renderer. The Rust voxel world currently covers the
authored house at slot 38 and its local terrain patch. A Fireball opens the
faces adjoining the cells Rust actually removed. The browser fetches that
projection when its revision changes.

## Browser campaign on Pages

The full campaign is the reference for both browser transports. The hosted
player calls the Rust runtime through the native library. The static player
compiles the same desktop frontend library for WASI. Both use the same flight
renderer, spell grid, map and keyboard and pointer adapter. The worker accepts
input immediately and reports which sample Rust consumed. It copies terrain
when the engine reports a mutation or the game session changes.

The five-mission demo and the local-folder campaign use the same WASM file.
Choosing a supported installation supplies the full campaign package set.
The original save scroll writes to this browser’s storage for the current site.
The installations have separate slots and preferences. Reloading a saved
flight from the title disc loads that mission’s environment and resumes from
the saved pause. Keep the original installation available for folder play.
Clearing site data also removes these saves.

To compare a staged player with a known full installation, run
`python3 -B clients/browser/check_campaign_parity.py "$INSTALL" "$LIBRARY" "$PLAYER"`
from the repository root. Use the installation directory, native frontend
library, and staged play directory. This compares the render observations
turn by turn, allowing the campaign graph to differ between package sets.

## Single-mission development fixture

This opt-in route runs the same package-backed Rust runtime in a browser worker.
The existing Three.js client receives guarded world, HUD and input data from the
worker. The worker uses the WASI in-memory filesystem to load installed packages
through the native loader. The initial package download requires the static host.
The one-mission build supports flight, casting, maps, pause and restart. Audio,
save/load and continuing to another mission use the server-backed route.

Build from the `clients/browser` directory with its locked dependencies installed:

```sh
rustup target add --toolchain 1.98.0 wasm32-wasip1
cargo +1.98.0 build --locked --manifest-path ../../Cargo.toml -p sim-capi --release --target wasm32-wasip1
target=../../target/wasm32-wasip1/release
output=../../private/generated/private-wasm-playtest
python3 prepare_wasm_playtest.py "$output/original-api"
cp "$target/sim_capi.wasm" "$output/original-api/"
pnpm exec vite build --mode original --outDir "$output"
python3 serve_wasm_playtest.py "$output"
```

Open `http://127.0.0.1:8892/original.html?runtime=wasm`. The output includes
owner-local data and stays private. Use a fresh generated directory for each
build. A custom `CARGO_TARGET_DIR` changes the source path for `sim_capi.wasm`.

The prior streamed PoC is retained with `--renderer indexed`. It shares controls
and uses Rust's software world renderer. The optional Modern mesh consumer is described below.

Desktop and browser builds use the same Rust steering and controller code in
`crates/sim-input/src/flight.rs`. The pinned toolchain includes
`wasm32-unknown-unknown`. Vite compiles that input module and embeds it in
the hashed player, including the multiplayer client. No extra HTTP request
is needed. The solo campaign presenter also needs `wasm32-wasip1`.

From `clients/browser/`, after `pnpm install --frozen-lockfile`:

```sh
./run-original.sh --title
```

Open <http://127.0.0.1:8881/>. The launcher builds the Original browser entry
and its Rust frontend library, then serves the client and native API from one
origin. The installed MC2 game supplies the mission packages, palette and
decoded source assets. Set `MC2_FRONTEND_LIBRARY` to use a prebuilt library
with the same game and frontend interfaces.

**Open campaign** enters the campaign map. Select a mission, choose **Enter
mission**, then press **Play** when it is ready to activate flight and audio.
Use **Play menu music** on the main menu to start its soundtrack.
The Rust campaign unlocks missions as you progress. Use **Settings** in the
main menu, on the map, or while paused to
change the player name, audio levels, objective speech, help, and flight assistance.
By default the browser stores its player preferences under
`private/generated/original-web-20261116/profile`. Pass
`--profile DIRECTORY` to use another profile. The campaign save has its own path.

### Open an Original mission replay

Use the native-backed geometry renderer with the same installed package set,
authored workspace and native revision that accept the replay. For example,
from the browser directory:

```sh
./run-original.sh --port 8891 \
  --packages ../../private/generated/three-exit-20261124/resources.json \
  --replay ../../private/generated/original-exit-hint-20261124/source4-first-visit-t301.mcs \
  --help-cache ../../private/generated/exit-help-row83-20261124-candidate \
  --save ../../private/generated/three-exit-20261124/browser-slot.mcs
```

The runtime validates the replay. The bridge matches its campaign package
hash to the owner-supplied package list and loads that mission's terrain,
sprites, palette and map symbols. The replay file is read-only. Choose
**Save** in the utility menu to write to the separate save slot. To open a
different mission's replay, use the same command with its matching resources.

At an earned ordinary exit, let the exit animation finish. Results shows the
five statistics from the Rust campaign. Choose **Continue**, select an unlocked
mission, then choose **Enter mission**. The browser loads the selected mission’s
terrain and sprites. Rust carries the player’s learned spells and experience
into that mission. Opening an earned Results or mission-selection save starts
at that screen. The browser uses text and a mission picker for these screens.

In T’Klom, open the map with Tab and click or tap the exit symbol to inspect
its English help text. Clicking again or closing the map dismisses it.
The full map uses the native marker positions and current terrain. The
browser draws the map and the three-dimensional flight view locally. This
interaction is specific to the browser; the Unity automatic help popup has
its own admission and lifetime. The top status panel still uses the
experiment's original Night HUD artwork.

Original uses the four movement keys saved in the native profile. By default
Up/Down controls speed, Left/Right strafes and the mouse steers. W/S and A/D
also work for their default actions when those letters have no other binding.
The mouse and trackpad move a persistent steering position, as in the native
desktop player. Pull back to climb, push forward to dive, and move back to
center to level out. Backspace brakes and centers. In solo play, F2 toggles
automatic centering after idle input and on opening the spell grid. With
assistance off, selecting a spell preserves your aim.
The touch pad controls speed and turns independently of keyboard preferences. The
mouse buttons cast from their assigned hands, and the touch Cast button casts the
selected spell. In Original, Space requests recovery after defeat. Hold the
saved spell-menu key (LeftControl by default) to open the spell grid and click
to assign a tier to a hand. LeftShift or the saved mark key plus a click marks
a spell for that hand. In flight, LeftShift or the saved next key plus a click
advances through its marks; LeftAlt or the saved previous key goes back. O shows
the objective. Press the configured map key (Return by default), or press both
mouse buttons together, to toggle the map. Tab also works while Return remains
the configured map key. On the map, hold LeftAlt, the saved information key, or
the saved previous key for player information. Esc opens the abandon
confirmation and P pauses. F5 toggles sound effects, F6 toggles music
and F9 loads the save slot. The utility menu provides resume, save, load,
restart and fullscreen. Clicking the view captures
the mouse; Esc releases it. Touch users drag the view to steer and use the
flight pad and Cast button. Spells opens a tap grid with a Left/Right hand
selector; flight controls move clear of it. The world fills portrait/landscape
viewports, while HUD regions stay anchored at the top, centre and bottom.

MCW1 binary sprite rows, MCPO and HUD state must match sequence, runtime
generation, session generation and tick. Terrain planes are fetched per native
revision, compressed on the wire, with only changed terrain chunks rebuilt.
The geometry route retains 32 immutable publications for slower clients. Source
map-chain membership, wrapped XY range, forward near-plane and GPU frustum tests
control sprite admission. Directional selectors and animation actions remain
native. A local top-down terrain view supplies the large map.

Indexed tile arrays and a shared sprite atlas render to a GPU palette-index
target. Destination-dependent particle operations use source TABLESN lookup
tables. Screen-disjoint sprites are batched into ordered layers; GPU copies
cover only affected rectangles. No CPU framebuffer readback is used for play.
Only active instance ranges upload. The native update target is 30 Hz; visual
camera interpolation and GPU draws run on browser animation frames.
`originalWorldMetrics` reports real frame intervals, draw calls and triangles;
`originalMetrics.received_hz` measures state delivery separately. The latter is
not maximum GPU FPS. `bytes_received` counts world packets, not total traffic.
Indexed PoC mode retains its source scene-history path.

Focused checks:

```sh
node --test tests/original-world.test.ts tests/original-adapter.test.ts tests/original-hud.test.ts
pnpm typecheck
python3 tests/test_original_assets.py
python3 tests/test_original_world_assets.py
python3 tests/original_bridge_test.py
ORIGINAL_PROOF=/absolute/disk/path DISPLAY=:1 node tests/original-browser.mjs
```

Set `ORIGINAL_URL` to the exact deployed entry for the browser check. It uses
installed Chrome, FFmpeg for capture inspection, and a fresh Playwright profile,
with real HTTP/native calls. Browser plugin not available; Playwright is the
validation fallback. No physical phone GPU has been benchmarked.
`?automation=1` only skips pointer capture; it does not replace the simulation.
The check restarts Level 1 and overwrites that session's save slot. Use a separate
service/save path for qualification when preserving a play session matters.

Self-verification on 2026-11-16 exercised visible source terrain/sprites/HUD,
flight with changed native pose, objective and map admission, the spell grid,
casting with native mana consumption, pause with stable tick, and save/load with
restored pose and tick. Desktop 1280×960 and portrait 390×844 captures are kept
outside Git. Chrome reported the real NVIDIA RTX 3090 renderer; no console or
HTTP errors were observed in the passing interaction run. The deployed built
route also passed actual mouse capture and Escape pause after reloading.
Mobile emulation exercised real touch events for steering, casting and hand
assignment; a capture check rejects a repeated top HUD in portrait. Browser
request tracing rejects streamed `/frame` or `/world-map` calls in geometry mode.
The final checked 1280×960 sample averaged 56.9 FPS with 16.8 ms p95 on the 60 Hz
desktop; this is not a maximum-throughput or real-phone FPS claim. Native smoke and source
palette were checked against a separate software-rendered tick-100 reference.
The installed native library used for final browser qualification had SHA-256
`889b470467245f07a552d3e67133b3679db62a297adaa9633cbbdfb909a75d39`;
this identifies the tested binary rather than certifying the moving port source.

UBS on the owned source reported zero critical findings. Full-file warnings
include document-lifetime listeners/timer, dense typed arrays labelled sparse,
the already-caught request promise, typed Three.js uniforms, bounded array
accesses and divisions whose dimensions/depths are checked. The launcher uses
`set -e` for its flagged `cd`. These were reviewed; warnings were not suppressed.
Whole-file totals include the existing HUD and are not a new-defect count.

Beyond Sight uses the Rust session's wizard visibility, coordinates and colours
on both maps. The browser draws each name beside its dot using the selected
environment's FONT1. In the paid Perilium save, the full map displayed Nyphur,
Rahn and Belix. All 142 sampled glyph pixels matched the owner masks and
palette, and the names disappeared when the spell expired at tick 184.

The flight audio player reads source voice commands and samples from the
selected mission bank. One paid Fireball in Payahandra produced the launch
and impact waveforms in Chrome's Web Audio output. Flight music streams the
owner recording for the active Night, Day or Cave bank. The Rust music clock
drives its volume envelope. In NightSpire, Chrome played the idle-to-combat
rise and return to idle. Pausing stopped playback; resuming restarted it.
Chrome also played the Cave track. The Day track passed native and asset
checks. Physical speaker output remains unverified.

The full map briefly shows the chosen hand after an accepted marked-spell
cycle. In Payahandra the left Fireball panel appeared and cleared with its
eight native countdown steps. The remaining original options, pause submenus
and source shadow/reflection passes are still open in this client.
The geometry renderer reads
the current native campaign palette for both world and HUD. On a saved
Payahandra entry, its objective flash and fade matched the indexed renderer
through recovery in Chrome. Terrain
waves/fog use local floating-point projection; native fixed-point raster parity
is not claimed. SS2 delta images are decoded from source; their selector-global
animation clock is unavailable, so texture cycling uses a stated presentation
approximation (one transition per four native ticks). Native creature frame
selection remains authoritative. In Original geometry mode, the minimap uses
the mission's panel setting and blends translucent pixels against the world
using the original palette table.
This route does not establish a complete mission playthrough or full Original
port completion. Existing Rust gameplay defects remain with the Original team.

## Modern Level 1 assets

Open the local address printed by the bridge with `?visual=modern`.

The owner-local pack at `../../private/generated/browser-level1-assets` contains twelve
rigged character GLBs (Goat, Archer, four residents, Builder, Trader, Firefly,
Worm head/segment and Collector), eight world GLBs, source mana colours, terrain
textures, 17 building profiles and seven Castle profiles. Textures are bounded
browser derivatives; approved masters remain unchanged. Reproduce the exports
with `../../character-pipeline/export_browser_characters.py --help` and
`../../character-pipeline/export_browser_world.py --help`. Both are free local
Blender conversions. No paid generation is needed. Generated owner assets must
not be committed or distributed with the source repository.

Build and start a separate Modern client from this directory:

```sh
pnpm exec vite build --mode original --outDir ../../private/generated/modern-browser-client --emptyOutDir
python3 original_bridge.py --renderer geometry --modern \
  --web-root ../../private/generated/modern-browser-client --port 8884 \
  --save ../../private/generated/modern-web-20261116/save.json
```

Append the `--host` and matching `--allow-host` options above for tailnet access.
The installed 8884 service is a transient user service named
`magiccarpet-browser-modern.service`. It loads the installed native library
directly. The November 19 lighting comparison used native SHA-256
`327b91e693efe5ef6fc72601e0b2af76ea6be10c4908dff727569b6e6ae3dddc`
for both builds.

Native MCD1 character/building/tree/mana rows and MCW1 geometry must have the
same publication identity. Source controls determine births, actions, shots,
collection and removal. The browser only interpolates positions and drives
rig clips. Native terrain planes are compared byte-for-byte; revisions and
compressed payloads change only when bytes change or reset/load creates a new
epoch. Visual landform/scatter also cache their actual inputs. This removes
repeated terrain reconstruction without reducing geometry or texture quality.
The shoreline uses the source reflective-material table and actual atlas water
pixels, including calm water outside the wave flag. Smoothing and submerged
banks affect presentation only; Rust collision stays authoritative.

Focused Modern checks, in addition to the shared tests above:

```sh
node --test tests/modern-runtime.test.ts tests/modern-characters.test.ts tests/modern-world-objects.test.ts tests/modern-environment.test.ts
MODERN_PROOF=/absolute/disk/path DISPLAY=:1 node tests/modern-browser.mjs
MODERN_PROOF=/absolute/disk/path DISPLAY=:1 node tests/modern-render-profile.mjs
```

The interaction test resets the real session and uses its save slot. It checks
33 native opening Goats, 41 matched architectural buildings, flight/casting,
map, pause, save/load identity and portrait touch controls. The profile check
uses a seven-second warmup followed by a six-second actual animation-frame
sample; `MODERN_CPU=1` adds Chrome CPU sampling. On the 3090 at 1280×960 the
checked opening village sample was 60.0 FPS, 16.8 ms p95/p99 on a 60 Hz desktop.
Startup/reset stalls are excluded from that steady sample; the interaction
run including those stalls averaged about 49–52 FPS. This is not maximum GPU
throughput, a full-mission benchmark, or physical-phone FPS. The shared Original
browser regression also passes against this integrated source build.

Live close-ups covered moving Goat/Villager meshes, masonry, roof surfaces and
lit windows. Archer bow morphs and the arrow shaft/release were inspected with
the actual loaded rig in a staged art check; that is not native Archer firing
proof. `inspect=Goat`/`inspect=Villager` and `inspectBuilding=1` are read-only
art-review cameras; `modernMetrics.camera_mode` labels these inspections.

Still open: native-spawned Archer/Firefly/Worm/Collector visual qualification,
per-hoof contact IK, dynamic Castle/construction placement, live mana collection,
tree burning and low shoreline foundations. The full building library is
prepared, but only the 41 unchanged opening stamps are admitted by the current
building presenter. Water/cloud shaders are inexpensive browser presentation,
not parity with Unity's spectral-water/steam system. Shared audio/menu omissions
and unfinished Original gameplay remain open. No complete Level 1 mission or
finished Voxel browser consumer is claimed.

### Rendering ideas to compare across clients

[Dimillian's notes](https://x.com/Dimillian/status/2123333836268294258) are a
reference for the Three.js, Unity Modern and Voxel visual comparisons.

| Technique | What to compare |
| --- | --- |
| PBR, normal maps and bump maps | Start with material response under the same lighting. Three.js already uses PBR and terrain normal maps. Try bump detail where the texture calls for it. |
| MSAA, FXAA, TAA and temporal upsampling | Three.js uses 2× MSAA. Compare foliage shimmer and motion stability at matched resolution before trying temporal AA or upsampling. FXAA is a cheaper edge pass to compare on phones. |
| HDR, exposure and bloom | Compare warm lights and readable shadow detail without bleaching the night sky. Three.js adds bloom in HDR before tone mapping and composites the HUD afterward. |
| Camera and lens effects | Test stylistic grades, grain and similar effects in separate captures. Keep landmarks and controls readable in motion. |
| Planar reflections | Compare coastal flybys. Three.js renders a low-resolution view of cliffs, buildings and sky when water is in view. Use `reflections=0` to check the same scene with that pass disabled. |
| Volumetric lighting | Try local fog and shafts where geometry and illumination make their depth apparent. Compare their cost in a moving scene. |
| Baked global illumination | Try baked light on static walls and terrain. Check how it holds up when buildings or terrain change. |
| Parallax occlusion mapping | Reserve for prominent materials seen close up. Compare against simple modeling of silhouettes, sills and roof edges. |

The browser village now uses recessed glazing, projecting sills and roof trim.
Nearby windows, observed fire and authored torch emitters share eight local
lights. Fireballs and mana feed the same bloom pass as windows. The reflection
scene shares static mesh geometry and uses separate materials and lights so its
camera and clipping cannot affect the main pass.

The November 19 comparison used `MODERN_FLY=1` with the browser profile command
above. Both builds ran at 60.0 FPS with 16.8 ms p95 and p99 during a six-second
forward flight at 1280×960 on the 3090's 60 Hz desktop. Portrait controls also
passed in emulation. The opening run contained windows and a cast fireball.
Authored torches and mana spheres still need a natural gameplay sighting in
this client.


### NightSpire optics study

The voxel view supports isolated developer trials through URL parameters. The
native graphics preferences also control sky, reflections, shadows and flat shading.

| Effect | Study parameter |
| --- | --- |
| Source-derived relief, roughness and close parallax | `relief`, `parallax` |
| Original shade field and ground contact | `sourceShade`, `contact` |
| Height mist and directional scattering | `mist`, `shafts` |
| Coastal reflection | `reflection` |
| Half-float world target, highlight shoulder and glow | `hdr`, `bloom` |
| Camera grade and film grain | `grade`, `grain` |
| Edge filtering, temporal reconstruction and upscaling | `aa` accepts `off`, `fxaa`, `msaa`, `temporal` or `upscale` |

FXAA is the default. Grain is opt-in. The original HUD is drawn after these
world effects. `tests/voxel-optics-flight.mjs` records an actual native flight
from an isolated gameplay bridge and plays its timed world publications back
through each display treatment on Intel WebGL. It records the packet-stream
hash, frame intervals, resolution, draw calls and images at matching poses.


### NightSpire art packs

Use `./run-original.sh --look original` for the Rust indexed framebuffer,
`--look voxel` for the destructible presentation, `--look upscaled` for
the 4× edge-aware original art, or `--look repainted` for generated terrain,
sky and sprites. Each starts in the original game UI. The two sprite modes
draw the original terrain topology and keep source animation timing, sprite
pivots, palette lighting and transparency. The tile sampler translates the
exported bottom-up texture coordinates to the source sheet’s top-down rows.
The packs activate on NightSpire's
native mission ID. The HUD and menus use the original art in every look.

The launcher reads the two private pack directories from
`private/generated/nightspire-sprite-repaint`. Override their parent
with `MC2_NIGHTSPIRE_ART`. Each pack contains `manifest.json`, `terrain.png`,
`sprites.png` and `sky.png`.
