# Flying-carpet engine and MC2 source map

The Rust SDL desktop runs the campaign from `clients/desktop/src/main.rs`.
Its simulation adapter in `clients/desktop/src/sim.rs` reads the indexed scene, palette
and render observations. The publication encoder lives in
`sim-session/src/render_publication.rs` and the native adapter in
`sim-capi/src/native_v2/render_observation.rs`. A publication identifies the
session generation and tick. Event journals have their own cursors.

MC2 is the first complete game delivered by this engine. Finish its complete
single-player game first; deliver Rust-to-Rust multiplayer separately. Build the
engine so agents can readily change assets, maps, items, rules and behavior.
Content belongs in clear typed definitions; behavior belongs in focused modules
with owned state and narrow interfaces. MC2 is the first game using those
components. Agents may edit code or content directly. An external editing API
for every constant, a mod editor and a scripting runtime are not required.

This map is for implementation workers locating the real owner and consumer of
a feature. Beads hold deliverables and dependencies; this file holds source and
architecture navigation. Update a row when its implementation moves. It is not
a second progress tracker or proof that the mapped behavior already works.

## Runtime ownership

Crate paths below are under `crates/`. Client paths are relative to the repository root.
Established focused modules should be extended directly.

```mermaid
flowchart TD
    MC2[MC2 import and compatibility adapter] --> Domains[Gameplay domains and world constructors]
    MC2 --> Definitions[Typed definitions and retained assets]
    Authoring[Agent authoring operations] --> Definitions
    Domains --> Definitions
    Domains --> Primitives[Deterministic math, flight and collision primitives]
    Runtime[Game and session lifecycle] --> Domains
    Runtime --> Definitions
    Clients[SDL desktop, CLI and C ABI] --> Runtime
    Network[Network session and ordered participant commands] --> Runtime
```

Arrows mean depends on. The MC2 adapter translates raw records, selector tables,
asset banks and default policies. Domains do not import that adapter to obtain
arithmetic. A source-order orchestrator composes domain operations; transports
and presentation never become another simulation.

| Owner | Current code / change boundary | Responsibility and delivery |
|---|---|---|
| Typed content | `sim-definition/src/{level_definition,operation,catalog,package,transaction,presentation_asset,audio_asset}.rs` | Immutable game/class/property/rule/asset definitions, validation and publication. Domain registrations compose a catalog; advertised operations need real consumers. `mc-hkm` |
| Typed session contract | `sim-session/src/lib.rs` | Guarded instance, generation, participant and actor-lifetime identities; commands, bounded observations and events. Split by domain as it grows. `mc-b9s`, `mc-bc0` |
| Deterministic primitives and flight | `sim-core/src/lib.rs`, `sim-input`, `sim-collision` | Integer widths, wrapping arithmetic, flight and collision, with participant-owned state. Move source event tags/default bindings to the adapter. `mc-1pb.17`, `mc-1pb.18`, `mc-bc0` |
| World and arena | `sim-core/src/campaign/{state,source_arena}.rs`, `native_world.rs` | One authoritative composition; allocation/incarnation and lifetime ordering. Domain state moves with its behavior, without a second mutable mirror. `mc-b9s.3`, `mc-b9s.4` |
| Campaign effects | `sim-core/src/campaign/journal.rs`, `campaign/journal/window.rs` | The journal owns sequence numbers, cursor checks and receipts. The window shares history between staged turns and presentation snapshots. |
| MC2 adapter and schedule | `campaign/{spec,dispatch,schedule,source_facts,mc2_level_definition,simulation}.rs`, decoding in `native_world.rs` | `Mc2Simulation` runs every campaign mission; `CampaignSession::simulation()` exposes its single authority. Import source data, bind typed defaults and execute exact source phase/order. Retain source payload for fidelity; public IDs stay semantic. `mc-bhq.6`, `mc-6qf` and family beads |
| Creature families | `native_world/creatures/{bee.rs,bee/,creature_22.rs,creature_22/,creature_24.rs,creature_24/,goat.rs,goat/,settlements.rs,worm/}`, `native_world/creatures/{authored,dragon,firefly}.rs`, NightSpire adapters in `level1_mission/{actors,archers,fireflies,multipart,settlements}.rs` and campaign dispatch in `campaign/simulation/` | Family state, constructor/descendants, movement, combat/death, cleanup and live property/asset/observation bindings. Bee state and callbacks live in `creatures::bee`; `bee/mc2.rs` binds the shared arena, frozen memberships and StageVars. Model22 paired roots/parts and model24 Cave movement/contact use family kernels and StageVar logic with `mc2.rs` adapters over live `SourceArena.entities`. Settlement population state and Builder/Trader decisions live in `creatures::settlements`; `creatures/settlements/trader.rs` adapts the authored arena carrier. `mc-1pb`, Spider `mc-bhq.3` |
| Spells and players | `spell_activation.rs`, `spells/castle.rs`, `native_world/spell_state/`, `native_world/creatures/rival_wizards.rs`, shared spell bodies/carriers | Participant inventory/tiers/costs and each real spell's complete product lifetime. Castle flight guidance, particle-derived collision shape and terrain contact live in `spells/castle.rs`; the MC2 adapter supplies the current source target and retained particle binding. `mc-k5k`, Meteor `mc-bhq.4`, `mc-b9s.2` |
| Shared actor combat | `combat::{actors,collision,projectile}`, `world::mana`, and the family-specific damage consumers | Producer-specific damage mailboxes, linked death, kill credit, collectible mana and reclaim, consumed by real families. `mc-1pb.24`; ordinary StealMana/Duel casts remain `mc-k5k.2`. |
| Economy | `house.rs`, `villager.rs`, `native_world/creatures/settlements.rs`, `native_world/economy/`, `native_world/campaign_arena/` | Castles, mana, balloons and settlements; ownership/transfer/reclaim. House and imported Villager behavior retain their focused owners; settlement population callbacks borrow narrow source, population, RNG and feedback contexts. Remove unrelated state from the economy carrier as its owner is extracted. `mc-bhq.10`, `mc-1pb.16` |
| Terrain and world systems | `mc2_terrain.rs`, `native_world/{terrain_strip,ballistic_scenery,countdown_switch}.rs`, `campaign/objectives.rs` | Separate terrain/cave, scenery, fields/effects, items, switches and objective owners. `mc-bhq`, `mc-6qf` |
| Runtime and persistence | `sim-core/src/game_runtime.rs`, `game_runtime/campaign_menu.rs`, `campaign/backend/mod.rs` | Game/mission/menu lifecycle, with separate content resolver, definition binding, persistence and projections. `mc-paj`, `mc-zdo.3`, `mc-zdo.4`, `mc-hkm.1` |
| Presentation descriptors | `terrain_frame.rs`, `campaign/sprite_render.rs`, existing `sim-*-tmap`/raster crates and live projections, with SDL composition in `clients/desktop/src/gameplay.rs` | Draw order, animation/direction and draw-consumed clocks; read authoritative state and use retained assets. The scene renderer uses live cell and map-chain order and retained TABLES bytes for sprite blending and fog. SDL displays its indexed frame and palette. `mc-oi6`, `mc-hkm.3` |
| In-game objective help | `campaign/objective_speech.rs`, `clients/desktop/src/hud/map_hint.rs` | The campaign maps the objective kind to the original help row. SDL uses the active stage and minimap observations for the popup delay, localized text, and player and waypoint callouts. |
| Network session | `sim-net/src/{coordinator,peer,protocol,websocket}.rs`, `sim-session/src/lib.rs`, `sim-core/src/campaign/simulation/state_digest.rs` | Admission, ordered turn batches and peer verification. Terrain and actor encoding can overlap at a checkpoint. Both paths hash the bytes in the same order. `mc-bc0` |
| Native boundary | `sim-capi/src/native_v2/` | Handle registry and bounded codecs into the same authority. `mc-b9s`, `mc-hkm.1`, `mc-bc0` |
| Human client | `clients/desktop/src/{main,sim,menu,gameplay,hud,keyboard,audio}.rs` | The SDL desktop submits input, presents the campaign, plays audio and manages local save slots through the Rust runtime. |

The MC2 adapter composes the campaign simulation in `campaign/simulation/mod.rs`.
`source_pass.rs` freezes the participants for each pass. Dragon and Skeleton
owners prepare their imported rows before the lists are captured. The campaign
and NightSpire use the collision membership rule in `campaign/source_record.rs`.
`source_routing.rs` resolves the current carrier and `visit.rs` calls its owner.
The scheduler then runs the common end-of-visit update.

Use `CampaignSession::borrow_effects_after` for a reader that finishes within
the current turn. Use `effects_after` for an owned page that survives another
step. Both enforce the same generation, retention and capacity checks.
The contiguous `EffectJournal::records` view may materialize the entire
retained history. Saves and receipts stream the blocks in sequence order.

The production fingerprint in `campaign/simulation/state_digest.rs` binds
sound commands to the turn that produced them. Spells and the arena use the
same terrain hash. One scoped worker can calculate the other four component
hashes while the caller processes terrain. Only the caller feeds the six
results into the final digest, in the original order. The multiplayer
checkpoint uses a separate digest and the same worker policy. On WebAssembly,
one available CPU or a failed thread launch, both paths run sequentially.

The CPU benchmark in `sim-cli/examples/campaign_perf.rs` times live turns
and render observations. It reports network checkpoint time separately.
Run `cargo run --release --locked -p sim-cli --example campaign_perf -- games/mc2/game-manifest.json --players 4`
with a local installation. Omit `--players 4` for solo or add `--pvp` for
competitive rules. Add `--probe-copies` in a separate run to measure how
snapshot cost changes as effects accumulate. Use `--probe-hashes` to record
the production fingerprint and its latency in microseconds after each turn.
Compare the ordered `hash_samples[].state_hash` values along with the final
state, terrain, journal and checkpoint hashes before comparing timings.

Wizard class properties live in `sim-definition/src/level_definition/player.rs`.
`set_wizard_class` publishes a human or rival class for an original campaign
mission. `max_life` and `base_mana_capacity` apply at mission entry and revival.
The MC2 economy adds owned mana to that base on its source-ordered scan.
`initial_mana` sets the entry amount within the resulting capacity.
`revival_wait_visits` controls rival Castle recovery and can add a delay to
the human recovery command. Omitted values preserve captured entry state and
stock revival. Standalone missions use the same human class, recover at their
authored start, and keep their legacy entry and recovery values for omitted fields.

The campaign spell adapters select the local or rival caster. Morph resolves
its body’s current parent, Fireball applies the consequences of impact, and
`spell_dispatch.rs` selects the active effect for both imported and newly
allocated holders. `world/fields.rs` selects the field callback. Archer and
multipart creature owners check their own carriers. The Castle adapter
coordinates building, defense and holder cleanup in source order.
`semantic_binding.rs` checks the carrier against the active definition.
`entity_presentation.rs` reads the actor and asset data needed to publish
sprite candidates, labels and draw order. `campaign/authored_spawn.rs` owns
group admission and the ledger of consumed features. The reset receipt and replay hash
retain the original ordering of those records.

`slot_arena.rs` owns LIFO reuse and generation-bound values. MC2 retains
source-specific replacement rules, RNG and typed economy carriers.
`campaign/backend/` separates package resolution, replay and receipt validation,
spell carry, session wiring and observation.
NightSpire composes its opening state in `level1_mission.rs`. Its public types
cover mission state, actors, events and reset comparison. Callers import
shared spell rules, collision, minimap and source records from their owners.
Its source arena
owns slot replacement, raw record fields, targeting lists and map chains in
`level1_mission/source_pool.rs`. Shared authored records, map searches, minimap
projections and Castle placement live in `mission_content/authored_feature.rs`,
`renderable_map_chain/search.rs`, `presentation/minimap.rs` and
`spells/castle/source.rs`. The campaign and opening tests have dedicated
directories with the original test selectors.

Campaign integration checks live in `sim-core/src/campaign/tests.rs`.
They retain their `campaign::tests` selectors. The campaign module itself
composes the production owners.

The native authored package loader and structural edits live in
`sim-definition/src/authored_world.rs`. The authored runtime in
`sim-core/src/authored_world/` feeds the shared flight, terrain, actor and
observation code. Its replay reader resolves retained workspace revisions.
`sim-definition/src/game_manifest.rs` resolves the packages and client assets
for the SDL desktop, CLI and browser bridge. The two-mission example in
`games/salt-meadow/` includes its original art, sound generator and
recorded input. Run its README commands from the repository root.

### Building the simulation without the imported campaign

For an authored game, depend on `sim-core` with `default-features = false`.
The default `mc2` feature selects the campaign scheduler, source bindings,
imported placements and mission catalog. The native, web and multiplayer
players keep this default. Cargo combines features across a workspace build,
so select the individual package when checking the independent runtime.

```sh
cargo check --locked -p sim-core --lib --no-default-features
python3 games/salt-meadow/check_engine.py
```

The second command copies the locked workspace sources to a temporary
directory under `target/`, omits the campaign and definition adapters, then
replays both scripted missions. It compares each state hash with a full
build and checks the expected snapshots. Shared terrain formats, flight
tables and serializable compatibility fields remain part of the engine.
Use the normal build for importing original game files.

A Goat placement can override `perception_radius` and `decision_cadence`
through `set_goat_properties`. Radius is measured in world units (256 per
tile) and accepts 1–65,535. Cadence is measured in source visits and accepts
1–256. Publish with `session_reset` timing and reopen the definition. An
explicit placement value takes precedence over the assigned class, then the
family's configured default. `sim-definition/src/level_definition/owner_classes.rs`
resolves the overrides. `sim-core/src/native_world/creatures/goat.rs` uses
the resulting values for targeting.

A published campaign workspace can import an indexed Fireball projectile and
a PCM launch sound through `import_authored_asset` and `bind_authored_asset`.
`sim-definition/src/mc2_presentation.rs` validates the semantic slots and
retains their content hashes. The campaign queues the launch cue when it
creates the real projectile. The renderer and the SDL mixer use the assets
from the running revision. Its saves retain that revision. The runtime reads
the published workspace state from the selected directory. Atomic publication
allows picking a game on read-only media while its save slots live in the
player profile.

The campaign and authored worlds call `sim-core/src/spells/fireball.rs` for
projectile launch, motion, lifetime, overlap and surface contact. Each world
supplies its compatible flight and collision rules and routes the resulting
contact through its own arena and damage owners.

Campaign workspaces can publish named classes for all 24 original creature
families, with family-specific properties and retained indexed sprites. The
workspace accepts `create_entity`,
`assign_creature_class` and `remove_entity` for its own placements. Bee births
require Day terrain. `sim-definition/src/level_definition/hosted_placements.rs`
validates supported placements and capacity. `sim-core/src/campaign/creature_placements.rs`
calls the family constructors during reset. The live actor's generation and
semantic placement choose its class art, with the source renderer owning
direction, frame timing and draw order.

Original missions use `create_entity` to add a tree, stone, dolmen, mushroom,
static or ballistic scenery, experience scroll, passive item, reward jar,
mana sphere or house. Give the placement a stable ID and tile coordinates.
A scroll takes its experience award from the placement. A mana sphere takes
its mana amount and ownership. For a house or ballistic object, use the
`source_template` property with the ID of a matching inherited placement.
The house uses the retained building footprint and construction parameters.
The ballistic object uses the template’s original motion model. Cave mushrooms
require cave terrain. Original exit and secret portals have a mission-owned
controller and destination. Use `move_entity` to relocate a source portal or
its overlap trigger. The adapter admits the five original secret pairs by
checking the destination association, a unique portal and trigger, and their
shared activation group. Editing a position preserves the trigger’s target
and the original destination.

`sim-core/src/campaign/world_placements.rs` connects these definitions to the
original constructors. The source scheduler handles collection, damage,
construction and reclamation. Rendering and actor observations use the same
placement ID and live slot generation.

Qualified Day campaign workspaces can publish dry terrain regions, a player
start and indexed terrain tiles through `set_terrain_region`, `set_player_start`
and the existing asset intake. `sim-definition/src/hosted_terrain.rs` validates
the edits against the admitted reset geometry and protected cells.
`sim-core/src/campaign/hosted_terrain.rs` installs that geometry before flight
and creature construction. The visible terrain and collision read the same
session state. The original reset context supplies validation for later retries.

MC2 packs its original hitbox dimensions into the particle records alongside
texture and animation fields. The campaign gives target and area-damage code a
read-only `ParticleCollisionShapes` view from `native_world/particle_collision.rs`.
Presentation bindings can replace the drawn pixels independently. The paired
NightSpire run in `level1-conformance/test_mc2_collision_art.py` compares actual
Fireball damage, positions, gameplay hashes and rendered pixels.

Both MC2 and authored levels use the delivery rule in
`campaign/objectives/delivery_collection.rs`. An authored objective sets
`owned_target_at_location` with a target entity ID and a destination tile.
`authored_world/delivery.rs` reads that object's live ownership and position.
A collected Fireball jar stays at its pickup location. For a moving target, a
Day level can list a Bee placement in `player_summons`. The summoned ally uses
the ordinary Army follow behavior and can spawn from an activation group.

For MC2 class-11 switches, `campaign/simulation/switches/players.rs` reads the
participants eligible on the current pass. Its sibling `controller.rs` reads
and updates the imported or spawned controller. The scheduler still determines
the visit order. The switch publishes its group before its final timer or hide
update, so entities created by that publication see the correct state.

For Castle construction, start with `native_world/economy/castle_construction.rs`.
Construction takes the house family and source arena directly. The source arena owns slot
allocation. The campaign scheduler owns turn order. `castle_state.rs` resolves roots by owner, slot and
generation. Participant and spell state live in `native_world/spell_state/`,
and settlement state lives in `native_world/settlement/`. In live state,
`arena` holds the shared source slots, `arena.objects` holds their dynamic
object state, and `rival_wizards` holds the campaign roster. The fixed Payahandra
import checks its mission-specific census in `native_world/payahandra_census.rs`.

Possession's holder timing is owned by `spell_activation/possession.rs`; its
typed defaults are in `sim-definition/src/level_definition/possession.rs`.
The MC2 projectile/contact and death-marker adapters remain in
`native_world/economy/{possession,possession_source}.rs`, with current target reads and physical
relation transfers in `native_world/source_target.rs`.

Fireball's holder timing is owned by `spell_activation/fireball.rs`, with typed
defaults in `sim-definition/src/level_definition/fireball.rs`. Its MC2 flight,
collision and damage adapters use `native_world/economy/{fireball,projectile_targets,damage}.rs`
and `native_world/source_target.rs`. Shared impact construction and following-pass lifetime
remain in `native_world/effects.rs` and `world/effects.rs`; FireSpheres use the
same canonical source-slot allocator as their ordinary descendants.

Morph's ordered holder transition and rival flicker are in
`spell_activation/morph.rs`; its typed creature choices are in
`sim-definition/src/level_definition/morph.rs`. Controlled bodies are owned by
`native_world/creatures/morph.rs` and the canonical Bee owner. Wyvern and
Cymmerian construction shares the ordinary/Army constructors and counters.
The simulation adapter reads current A4 colour, holder and parent records;
generation-bound body relationships own expiry and following-pass reclaim.

Each playable feature moves its relevant canonical state and behavior to its
owner, then leaves thin registrations in shared roots. A module with unrestricted
whole-session access or only methods on the same god object does not satisfy this
boundary. Do not block the port on a wholesale rewrite or copy a second runtime.

An agent should find an aspect's definition, constructor, behavior owner and
runtime consumers from this map and its feature bead. Changes belong in those
owners and their necessary typed interfaces, without editing unrelated families
or implementing gameplay in a client. MC2 formats, numeric selectors and default
bindings stay in the compatibility adapter. Algorithms and constants may remain
ordinary code in their domain module; use editable data where it represents
content usefully. This is an engine architecture, not a requirement to build a
separate mod-authoring product.

## Authored games and campaign compatibility

`sim_core::game_packages` routes packages for the desktop player, CLI and
native API. The strict path checks known schemas before opening a window.
The compatibility path delegates unknown manifests to the campaign validator
to preserve its existing error messages. Both reject mixed package sets.

Authoring transactions select the independent world editor or the hosted
campaign editor in `sim-definition/src/transaction.rs`. The authored backend
uses shared archer construction, projectile state, terrain sampling, building
footprints and random streams. The campaign supplies its own visual bindings,
level identifiers and placement rules. The portable checks reject direct
campaign adapter imports from the authored world definition and simulation.

Both adapters still compile in the workspace and share actor records and
the schedule primitives. The dependency check covers direct imports. It
does not establish that every transitive dependency is campaign independent.

## CPU campaign playtests

The `campaign_swarm` example runs independent Rust sessions on a bounded
worker pool. It needs the installed campaign. All policies run on CPU without
a client renderer or network sockets. The first command below builds it. Run
the remaining commands from the checkout root with fresh output directories.

```sh
cargo build --release --locked -p sim-cli --example campaign_swarm
target/release/examples/campaign_swarm --samples --out target/flights
target/release/examples/campaign_swarm --policy mission --levels 1 --ticks 9400 --seeds 0,1,2,3 --modes solo,coop2 --out target/objectives
target/release/examples/campaign_swarm --policy wingman --levels 1 --ticks 9400 --seeds 0,1,2,3 --modes coop2 --out target/wingmen
target/release/examples/campaign_swarm --replay target/objectives/01-solo-0.json
target/release/examples/campaign_swarm --levels 1,29 --ticks 410 --modes solo,coop2 --seeds 0,1,2 --workers 4 --out target/contacts
target/release/examples/campaign_swarm --arenas --modes pvp2,pvp3,pvp4 --out target/arenas
target/release/examples/campaign_swarm --replay target/contacts/01-coop2-0.json
```

Run `cargo test --release --locked -p sim-cli --example campaign_swarm -- --include-ignored`
from an installed checkout to include the real campaign tests. They check
earned exits on Night Spire and Payahandra Ruins, a trained partner replay without weights,
recording integrity and previously rejected turns on Night Spire and Beleem.
Omit `-- --include-ignored` for the content-independent checks.

By default the runner flies 200 input frames on every mission. Level numbers are
one-based in campaign flow order, with secret entries last. The runner uses
the map unlock command for direct entry without prior mission progress.
`--arenas` selects the installed multiplayer maps in original order and loads
the package for the requested player count. Each file binds the actual
level ID and roster. Use the same `--game MANIFEST` on replay if overriding
the default. The co-op and competitive modes accept two to four players.
Some campaign missions reserve too many wizard slots for a requested roster.

### Choosing a pilot

- `--policy explore` is the default. Seed 0 steers toward objectives or
  actors, 1 slows the approach and 2 explores with evasive turns.
  Competitive pilots pursue each other. Use this policy for PvP and arenas.
- `--policy mission` is a scripted, map-aware solo or co-op pilot. It follows
  live objectives, navigates cave height maps, looks for Castle pickups,
  fights, claims mana and flies to the exit. It routes to distant buildings
  and backs out of blocked approaches after sustained forward input.
  On later solo mana goals, the pilot defers unreachable pickups, saves
  for the next castle stage and returns home to cast the upgrade.
  In Jaleen it builds in an open chamber to fund Crater, then cuts
  through the ridges leading to the exit. In Ammyridia it uses a castle
  during the wyvern fight and retrieves stolen Fireball and Possession
  jars once they land. Galiphur's pilot intercepts the last wizard after
  the first duel and flies low to destroy the towers before the wizards
  can return. Hodor's pilot claims large deposits and guides mana-bearing
  creatures home with Possession. In C Lannesh the pilot raids wealthy
  rival castles to fund the siege, then dives under the outer defenses
  to destroy the remaining towers before pursuing their wizards.
  Cresidan's pilot sweeps each room for thieves, recovers stolen Fireball
  jars, and uses Teleport to approach the other side of the divider.
  In Gleph the pilot reclaims contested spheres, fights the wyvern
  and rebuilds its castle for the 60% goal before the final duel.
  In Jathnar the pilot starts collecting during the final siege.
  Castle damage scatters mana spheres that can retain a rival's claim.
  The pilot uses Possession on unprotected drops and returns home to
  expand the castle for the 65% objective.
  The team prioritizes deposits for shared mana goals. Partners escort the
  leader and check their line of fire. Seeds vary approach speed and casting
  cadence. Pilots start each mission independently with access to the map
  and actors. They do not test visibility limits, human controls or campaign
  carry-over.
  The Uluth boss waits for primary camera visibility before engaging.
  Solo mission flights render a stock indexed frame every other turn while
  that encounter is active. Replay and failure retry use the same camera
  schedule. Older recordings without `boss_camera` retain their original
  behavior.
- `--policy wingman` keeps the same scripted leader and runs the existing
  Neural Wizards co-op checkpoint for each partner's movement. It requires
  `--modes coop2`, `coop3` or `coop4`. The checkpoint learned in the
  `sim-env` skirmish arena. The experimental adapter supplies local terrain,
  nearby contacts, loadout and squad orders. Unavailable features such as
  projectile velocity are zero. Spells, recovery and portal entry stay
  scripted. This option only changes headless tests. It does not train
  models or change the browser companion.

### Interpreting a run

Seeds affect pilot commands only. Each flight records ordinary inputs, then
replays them in a fresh session without running the pilots or loading weights.
State, terrain, journal and multiplayer digests are checked at entry, every
20 input frames and at the final boundary. The mission policies advance the
30 Hz browser clock through the exit cinematic while the solo simulation
tick can stay fixed. Older exploration traces remain playable.

Use `--require-wins` for a completion check. For example, run
`target/release/examples/campaign_swarm --policy mission --levels 1,2,3,4,5,6,7,9,11,13,29,30 --seeds 0 --modes solo --ticks 12000 --require-wins --out target/mission-check`.
The runner writes the report and exits with an error if any selected level
has no verified win across all requested seeds and modes. Any failed check
still fails the sweep. The default allows clean timeouts for short smoke runs.

The short check above and the longer runs below cover all 30 solo missions.
Use a fresh output directory for each run. Allow extra frames for changes to
the pilot and the simulation. The Karakir seed 1 script presses Lightning
as personal mana recovers, including when castle funding is low. The normal
spell check decides whether that press produces a bolt. Allow at least
65,000 turns for Baraghan. A wizard can return while its tower stands,
even after the last rival disappears from the active roster.

```sh
target/release/examples/campaign_swarm --policy mission --levels 8,10,12,14,15,16,20,22,24,27,28 --seeds 0 --modes solo --ticks 60000 --workers 3 --require-wins --out target/mission-long
target/release/examples/campaign_swarm --policy mission --levels 17 --seeds 0 --modes solo --ticks 120000 --workers 1 --require-wins --out target/mission-lannesh
target/release/examples/campaign_swarm --policy mission --levels 18 --seeds 0 --modes solo --ticks 150000 --workers 1 --require-wins --out target/mission-gleph
target/release/examples/campaign_swarm --policy mission --levels 19 --seeds 0 --modes solo --ticks 80000 --workers 1 --require-wins --out target/mission-baraghan
target/release/examples/campaign_swarm --policy mission --levels 21 --seeds 0 --modes solo --ticks 130000 --workers 1 --require-wins --out target/mission-cresidan
target/release/examples/campaign_swarm --policy mission --levels 23 --seeds 0 --modes solo --ticks 181000 --workers 1 --require-wins --out target/mission-jathnar
target/release/examples/campaign_swarm --policy mission --levels 25 --seeds 0 --modes solo --ticks 105000 --workers 1 --require-wins --out target/mission-uluth
target/release/examples/campaign_swarm --policy mission --levels 26 --seeds 1 --modes solo --ticks 36000 --workers 1 --require-wins --out target/mission-karakir
```

Those sweeps unlock the mission list for independent starts. To check what
carries between portals, use a continuous campaign with a single solo seed.
Pass the manifest for the same installation used to stage the browser game.

```sh
target/release/examples/campaign_swarm --game "$INSTALL/game-manifest.json" \
  --continuous --policy mission --levels 1,2,3,4,5 --ticks 24000 --out target/portals
```

Two sessions start at the title. The first records the pilot. The second
replays each flight from disk before either can advance to the next island.
Both must earn the exit, agree on every checkpoint, and return the same
results and map selection. A timeout stops the run and preserves the
attempted flight. The input files depend on earlier results. Use the
[browser comparison](tribute/CAMPAIGN_PAGES.md#compare-the-simulation-with-the-full-game)
to replay the sequence across builds and check save restoration.

Open `index.html` or read `totals.json`. The arrays `levels_won` and
`levels_without_win` list level numbers once each. The completion rate counts
engine-confirmed exits with a matching replay over all started flights,
including timed-out attempts and failed checks. Unavailable starts are
reported separately. A completed objective list alone does not count.
`summary.json` has each outcome, stage changes as [frame, completed count],
the portal frame, completion statistics, sampled actor kinds and per-pilot
castle, mana and recovery data. Neural runs include the verified checkpoint
checksum and a count of movement choices differing from the scripted
controller in the same observed state.

After fixing a rejected turn, run
`target/release/examples/campaign_swarm --retry-failure INCOMPLETE.json`.
It submits every saved command to a new session, including the rejected turn,
without invoking the pilot. It checks the roster and input acceptance only.
Use `--replay` for strict checkpoint and terminal verification of a complete
recording. Neither command modifies the recording.

Pass `--samples` on a sweep to also save a matching `*.actors.jsonl` file.
Every 12 input frames, starting at zero, it records the pilot's view of
the actors and player poses before applying that frame's commands. Join
`frame` to the zero-based `commands` array in the flight JSON and read
`players` in the order of `slots`. The simulation `tick` may pause during
an exit. Scope actor IDs to a single flight and keep them as strings.
These observations show behavior and targets. They do not contain a
creature's internal decisions. Replay needs only the flight JSON.

Each flight keeps its JSON trace, including losses and rejected inputs.
Setup failures, rejected turns and replay mismatches give a nonzero exit
after the other flights finish. The report flags long stalls and
persistent strafing in one direction for review. A timeout
can indicate a pilot limitation or a gameplay issue. Keep local recordings
under `target/`.

## Where to change an original game attribute

Start with the value you want to change. In the table, paths starting with
`campaign/`, `native_world/`, `spells/` or `world/` are under `sim-core/src/`.
The typed definition files are under
[`sim-definition/src/level_definition/`](crates/sim-definition/src/level_definition/).

| Attribute | Where the value comes from | Where it takes effect |
|---|---|---|
| Mission name, identity and environment | The displayed name comes from the original `LevelsNames_D9204` table. [The mission catalog](crates/sim-core/src/campaign/backend/runtime_catalog.tsv) supplies each mission’s stable ID and map type. | The menu importer joins them by source index. Campaign selection and package loading use the same catalog for all 25 ordinary and five secret missions. |
| Mission layout, objectives and exits | The imported level supplies placements, groups and objective operands. [Objective IDs](crates/sim-core/src/campaign/mc2_level_objective_ids.tsv) identify the objectives and mark which ones the package must contain. [Secret portal associations](crates/sim-core/src/campaign/mc2_secret_portals.tsv) pair entries with destinations. | `campaign/mc2_level_definition.rs` translates the source records. The package resolver, objective handlers and secret-flow code consume those bindings. |
| Creature health, movement and attacks | Open its file in [the creature definitions](crates/sim-definition/src/level_definition/creatures/), for example [Archer](crates/sim-definition/src/level_definition/creatures/archer.rs) or [Spider](crates/sim-definition/src/level_definition/creatures/spider.rs). The original constructor can further specialize a particular body part, pose or placement. | The matching family in [the creature directory](crates/sim-core/src/native_world/creatures/) creates and updates the live actor. Current health, target and pose belong to that actor. |
| Spell damage, cost, timing and experience | Start in the spell’s typed definition, for example [Fireball](crates/sim-definition/src/level_definition/fireball.rs). [Spell progression](crates/sim-definition/src/level_definition/spell_progression.rs) owns the experience thresholds. | `spell_activation.rs` selects the tier and charges the holder. `spells/` and the family’s runtime module use the resulting payload. A projectile keeps the power assigned to it at launch. |
| Hitboxes, sprites and sound | Some classes supply fixed extents. Others initialize shape from the original particle record via [the collision lookup](crates/sim-core/src/native_world/particle_collision.rs). The family owns changes to geometry during play. Sprite and sound selectors identify the corresponding entries in the asset banks. | Combat reads the actor’s current geometry. The renderer and audio system resolve presentation bindings. For an implemented replacement-art example, follow [the Goat sprite binding](crates/sim-definition/src/mc2_presentation.rs). |
| Player, houses, castles and mana | `campaign/mc2_rules/player.rs` owns participant upkeep. [Houses](crates/sim-core/src/house.rs) consume building parameters and footprints. [Castle source rules](crates/sim-core/src/spells/castle/source.rs) and [mana](crates/sim-core/src/world/mana.rs) own their constructor and movement parameters. | Human and rival upkeep read the common mana rule. Construction uses the placed building’s dimensions. Reward jars and combat drops create ordinary mana spheres. |
| Items, scenery, fields and effects | Typed properties live in `items.rs`, `scenery.rs`, `fields.rs` and `effects.rs` in the definition directory. Original class, model and action selectors are translated by `campaign/mc2_level_definition.rs` and the domain’s source bindings. | [The world modules](crates/sim-core/src/world/) apply each family’s construction, scheduled behavior and cleanup. A tree can give a Ground Fire instance a randomized lifetime. |
| Terrain, switches and mission triggers | The map supplies terrain cells, switch positions, activation groups and targets. Cave feature and disaster properties live in `cave_features.rs` and `terrain_disasters.rs` in the definition directory. | `mc2_terrain.rs` samples the live terrain. `world/terrain/`, `campaign/objectives/` and the switch handlers apply changes to the current mission. |

Original campaign workspaces can set the local player's price for any catalog
spell and tier with `set_spell_mana_cost`. The live profile supplies prices to
menu previews, acquisition, spell assignment and charging. A published Castle
tier price replaces that tier's calculated Castle price. The existing uniform
Fireball edit also remains available, with an explicit tier price taking
precedence for that tier.

`set_spell_power` changes the numeric payload of supported tiers at mission
reset. The original adapter applies it to captured holders, new pickups and
their live casts, then reports the authored values in the spell observation.
A standalone game can set Fireball damage and basic Heal's percentage. Speed
uses its separate multiplier binding. Duel's tether range, Magic Mine's
lifetime and spell product selectors have their own rules.

A published original spell jar uses `create_entity` with a semantic spell
pickup kind and `spell_pickup` properties. The live class-15 pickup assigns the
actual source holder. Original jars can bind a single-frame indexed sprite at
`presentation.spell.<spell>.pickup`. Fireball has a separate projectile sprite
role. The campaign's replaceable spell audio covers Fireball and Possession
launches, Castle launch, Heal, Speed, Teleport, Morph start and expiry, the shared
Meteor and terrain-disaster launch, and ordinary spell pickup. The original
game's other sound effects can be replaced at their original bank entry with
`audio.mc2.sample_<id>`. An event-specific binding takes precedence over the bank
entry. Both routes use the original voice scheduling, position and timing.
The CLI validates the asset and semantic ID. When a native runtime has a source
sound bank, it also checks the bank's slot count before opening the selected
mission or restoring its retained definition. Original Day and Night banks
have 64 slots and Cave has 69. Standalone games have live Fireball and Heal
casting adapters.

Original campaign sprites have family roles such as `presentation.creature.spider.sprite`,
`presentation.scenery.tree.sprite` and `presentation.building.house.sprite`.
Item roles use `presentation.item.<kind>.sprite`. A named creature class may
bind its own art. To replace an individual original direction, body part or
effect, bind `presentation.mc2.tmap_<index>.sprite` in the selected environment.
A named class takes precedence on its body, followed by the exact atlas frame
and then the family default. The renderer uses the live draw clock and actor
geometry. See the [MC2 game directory guide](games/mc2/README.md) for publishing an asset across missions.

An Experience Scroll's published award applies to both captured scrolls and
scrolls born from an activation group. Reset scrolls match the authored
placement occurrences at their original tile. Both forms award experience
through the same spell progression callback and return their slot on the next
source pass after collection.

NightSpire's grouped House reads its default life/mana scalar, flags and
destruction successor from BLDGPRM. Its retained BUILD footprint governs
placement, collision, capacity and terrain writes. The published scalar and
construction-visit count apply to that specific placement.

### Building collision masks for the original campaign

The level exporter follows each placed building through its destruction stages
and copies their hit masks from the mission's original sprite bank. The environment
cache must be built against that same package. Uluth uses the Night bank for all
four fortress stages. The desktop reads both paths from its campaign manifest.

## Source-order invariants

Keep producer/constructor, dispatch identity, handler, common epilogue, next-pass
reclaim, authoritative carrier and downstream consumer together in each bead.
In particular, preserve:

- Ascending live-slot scans, later-slot same-pass births, earlier-slot deferral
  and occupant re-resolution after replacement.
- Source entity addresses survive reclamation: `sub_57F20` clears class but
  retains fields and list links; `NewEvent` overwrites the record. Frozen
  class lists follow the current `next_0` links and current record fields,
  including hidden or reclaimed rows, until a constructor replaces them.
- RNG prepasses, frozen memberships, fixed-width arithmetic and source timing.
- Multipart ownership, root/child lifetimes and actual allocation incarnation.
- Draw-consumed selector clocks and actor/definition/session resource lifetimes.
- Immutable definitions: publish a candidate, explicitly reopen to adopt it, and
  retain exact content identity in saves/replay. Do not change a live generation
  beneath its consumers.

## Delivery paths

`mc-zdo.5` remains the first opening milestone: normal startup and continuous
Levels 1–4. `mc-xa7.1` assembles all 25 ordinary and five secret missions, their
interlevels and the actual ending. Shared mechanisms are ported once; mission
content selects them. Independent family workers can proceed in parallel while
shared scheduler/ABI/client integration has one writer at a time.

`mc-bc0` is complete Rust-to-Rust multiplayer. Final multiplayer assembly follows
single-player release; its foundation tasks depend on actual required capabilities.
Legacy interoperability is a separate deferred outcome. A TCP implementation in
remc2 is source evidence, not evidence that its experimental multiplayer path was
played successfully in this inspection.

`mc-hkm` and `mc-b9s` are shared engine outcomes. The `mc-b9s` observation/control
contracts help agents inspect and exercise the real game. The `mc-hkm` workspace,
variant-authoring and standalone-game tools remain later capabilities; they do
not block the complete MC2 single-player release. Domain ownership and typed
content still belong to each ordinary gameplay feature, not to a later rewrite.
The standalone authored game runs from its own packages. `BindAsset` selects
retained content. `sim-definition/src/authored_game.rs` owns the published
mission order and the exact definition selected for each mission.
`sim-core/src/authored_world/resolver.rs` binds that publication to installed
packages for the desktop and CLI. A flight or map save carries the publication
identity, so its next mission resolves from the same revision. Authored flight
saves capture live state in `authored_world/world_state.rs`. The shared campaign
restore in `game_runtime/world_save.rs` admits the exact retained package before
publishing the restored mission. `campaign/backend/map_save.rs` owns original
map and Results saves, including the selected mission revision, carried spells,
completed missions and played cutscenes. The desktop, CLI and browser use
world saves for flights. Input recordings remain available for development.

An authored `secret_portals` map binds each portal placement ID to a secret
mission in the published flow. The portal can appear at mission entry or through
an activation group. The runtime uses the shared exit sequence and retains the
originating mission for completion or abandon. The portal reads
`presentation.scenery.secret_portal.sprite` and the optional
`audio.portal.secret.enter` and `audio.portal.secret.accelerate` bindings.

New authored creature class and property revisions resolve explicit placement
fields before class and family defaults. The `placement_overrides_classes`
manifest field enables the same rule for a new package. Retained publications
keep their original behavior. Explicit health edits record where the value came
from, and `LevelDefinition` remains the health value's owner. The standalone
runtime admits seven creature families, including the Cave creature. Original
missions admit the full original class catalog. Original Archer, Skeleton,
Firefly and Dragon class sprites are
single-frame indexed assets on the root actor. MC2 placement creation and
removal use the existing hosted placement operations (`mc-hkm.6`). Deferred
creatures count toward family objectives until they spawn. Earlier snapshots
and input recordings preserve their recorded Firefly and Dragon census rules.

`authored_world/loadout.rs` owns spell slots, hand selection and the menu by
`SpellKind`. It can equip Fireball and Heal in separate hands. Heal uses
`spells/support.rs` for its callback, the shared support tier table for costs
and requirements, and `authored_world/support.rs` for the live holder and next
turn's mana charge. The menu and live holder read the same rules. Authored
Heal assets bind through `presentation.spell.heal.icon` and
`audio.spell.heal.cast`. The higher tiers require a castle treasury.

Concrete implementation splits retain their full integration outcomes:
`mc-5r5.4` preferences and `mc-5r5.5` installed language/glyph bindings feed
`mc-5r5.2`; `mc-k5k.8`–`.12` deliver Morph, Castle, Fireball, Possession and
player-status tiers before `mc-k5k.7` integrates their acquisition/rewards.
`mc-hkm.7.1` supplies an authored flyable world and `.7.2` its real combat/objective
completion; the original standalone-game outcome remains `mc-hkm.7`.
Optional human-report tooling `mc-xks` is separate from full-game completion.

Secret delivery has an explicit producer/consumer order: `mc-6qf.3` admits the
real source31 witness after its known content owners land; `mc-6qf.6` supplies
ordinary portal/return results; `mc-paj.2` consumes them to load and return from
all five secret worlds; `mc-6qf.4` retains complete entry-and-return integration.
This keeps the original outcome open without making its producer wait for its
own downstream loading consumer.

Existing authoring operations use discover → edit → validate → publish → reopen
→ play/observe through the same authority as a human client. Direct repository
code/content edits are also a normal engine workflow. The CLI runs its own runtime instance. Compiled
behavior modules plus supported typed configuration are the present extension
mechanism; arbitrary script execution is not an implemented feature. An AI player
is optional.

## remc2 source and function families

All source paths in this table are relative to
`private/remc2/remc2/`. The table covers the union of all **74 C/C++
translation units quoted in its CMakeLists.txt**, including conditional units
and the linked findfirst library. That is build-roster coverage, not a claim
that every function/branch has been ported or inspected. The family beads own
the detailed producer-to-consumer trace and runtime result.

| Source units | Function families / responsibility | Port owner or outcome |
|---|---|---|
| `remc2.cpp`<br>`sub_main.cpp`<br>`engine/CommandLineParser.cpp` | `remc2.cpp::main`<br>`sub_main.cpp::sub_main`<br>`engine/EventsFunctions.cpp::Initialize / sub_46830_main_loop`<br>Live bootstrap/session lifecycle; debug command modes separate | `mc-5r5`, `mc-paj`, `mc-zdo.1`, `mc-zdo.2` |
| `engine/Events.cpp`<br>`engine/EventsFunctions.cpp`<br>`engine/EventDispatcher.cpp`<br>`engine/LevelStructs.cpp` | `Events.cpp::ApplyEvents`<br>`EventsFunctions.cpp::UpdateEntities_57730 / PlayerEvents_51BB0 / family constructors and updates`<br>`EventDispatcher.h::EventDispatcher`<br>Live gameplay; source monolith split by actual family responsibility | `mc-1pb`, `mc-bhq`, `mc-k5k`, `mc-6qf`, `mc-1pb.18`, `mc-bc0` |
| `engine/Level.cpp`<br>`engine/LevelInit.cpp`<br>`engine/ConvertMapInfo.cpp` | `EventsFunctions.cpp::LevelDecompress_533B0 / LevelInitGame_56A30`<br>`LevelInit.cpp::LevelInit_56C00 / SetLevelId_53590`<br>`ConvertMapInfo.cpp::DecompressLevel_2FECE`<br>`Level.cpp::SaveLevel_55080 / LoadLevel_555D0`<br>Live content import, initialization and persistence; optional sprite/font patch branches separately classified | `mc-bhq.6`, `mc-6qf.3`, `mc-bc0.15`, `mc-zdo.3` |
| `engine/Terrain.cpp`<br>`engine/BasicTerrain.cpp`<br>`engine/Unk_D47E0.cpp`<br>`engine/Unk_D4A30.cpp`<br>`utilities/Maths.cpp` | `Terrain.cpp::terrain generation/height/material/cave algorithms`<br>`Unk_D47E0.cpp::unk_D47E0`<br>`Unk_D4A30.cpp::unk_D4A30`<br>`Maths.cpp::integer angle/trig helpers`<br>Live deterministic terrain and arithmetic lookup data | `mc-bhq.2`, `mc-bhq.5`, `mc-bhq.8`, `mc-bhq.12` |
| `engine/Player.cpp`<br>`engine/PlayerInput.cpp` | `Player.cpp::MoveEntity_57FA0`<br>`PlayerInput.cpp::MouseAndKeysEvents_17A00 / ComputeMousePlayerMovement_17060 / HandleButtonClick_191B0 / sub_1A7A0_fly_asistant / ChangeSettings_1A970`<br>Live human input and source command consumption | `mc-5r5.2`, `mc-oi6.5`, `mc-paj.6`, `mc-1pb.18`, `mc-bc0` |
| `engine/Spells.cpp`<br>`engine/Type_D93C0_Bldgprmbuffer.cpp`<br>`engine/Type_D94F0_Bldgprmbuffer.cpp` | `Spells.cpp::SetDefaultSpells_5C0A0`<br>`Type_D93C0_Bldgprmbuffer.cpp::str_D93C0_bldgprmbuffer`<br>`Type_D94F0_Bldgprmbuffer.cpp::str_D94F0_bldgprmbuffer`<br>`EventsFunctions.cpp::InitialiseSpells_54A50`<br>Live owner SPELLS/BLDGPRM rules and fixed source data | `mc-k5k`, `mc-bhq.10`, `mc-6qf.2`, `mc-hkm` |
| `engine/Type_WORD_D951C.cpp`<br>`engine/Type_D404C.cpp`<br>`engine/UVTable_D4350.cpp` | `Type_WORD_D951C.cpp::particlesParameters_D951C[347]`<br>`Type_D404C.cpp::str_D404C[5]`<br>`UVTable_D4350.cpp::UV table`<br>Live parameter/UV/visual binding data | `mc-oi6.1`, `mc-hkm`, `mc-1pb`, `mc-bhq`, `mc-k5k` |
| `engine/GameRenderOriginal.cpp`<br>`engine/GameRenderHD.cpp`<br>`engine/GameRenderNG.cpp`<br>`engine/GameRenderGL.cpp`<br>`engine/ProjectionPolygon.cpp`<br>`engine/RenderThread.cpp` | `GameRenderOriginal.cpp::DrawTerrainAndParticles_3C080 / DrawWorld_411A0 / DrawSorcererNameAndHealthBar_2CB30`<br>`GameRenderHD/NG/GL alternative renderer implementations`<br>Original live visual semantics; optional alternative render backends | `mc-oi6.1`, `mc-oi6.3`, `mc-oi6.4`, `mc-oi6.7` |
| `engine/ReadAndDecompress.cpp`<br>`engine/DatTabIndexes.cpp`<br>`engine/TextureMaps.cpp`<br>`utilities/DataFileIO.cpp`<br>`utilities/DataFileRNC.cpp` | `ReadAndDecompress.cpp::sub_54660_read_and_decompress_sky_and_blocks / sub_54800_read_and_decompress_tables`<br>`DatTabIndexes.cpp::CreateIndexes_6EB90`<br>`TextureMaps.cpp::sub_70A60_open_tmaps / sub_70C60_decompress_tmap / sub_721C0_initTmap / ResetAnimation_72410`<br>`DataFileIO.cpp::LoadFileArray_84250 / ReadFileAndDecompress`<br>`DataFileRNC.cpp::Decompress`<br>Live import, decode, animation resource lifetimes | `mc-bhq.6`, `mc-oi6.1`, `mc-oi6.2`, `mc-bc0.15` |
| `engine/Basic.cpp`<br>`engine/GameBitmap.cpp`<br>`engine/GameUI.cpp`<br>`engine/Graphics.cpp`<br>`engine/ViewPort.cpp`<br>`engine/ScreenBuff.cpp`<br>`engine/BasicMini.cpp`<br>`engine/MouseOnOff.cpp` | `Basic.cpp::GetFont_6FC50 / DrawText_7FB90 / DrawCursor_8C635 / sub_6F940_sub_draw_text`<br>`GameBitmap.cpp::DrawBitmap / DrawTransparentBitmap_2DE80 / DrawMenuGraphic`<br>`GameUI.cpp::DrawTopStatusBar_2D710 / DrawCurrentObjectiveTextbox_30630 / DrawMinimap_63600 / DrawTextboxText_895D0`<br>`Graphics.cpp::sub_A0D50_set_viewport`<br>Live indexed UI/text/cursor/composition; Basic.cpp also has platform wrappers | `mc-5r5.3`, `mc-oi6.5`, `mc-oi6.6`, `mc-oi6.7`, `mc-paj.4` |
| `engine/MenusAndIntros.cpp`<br>`engine/Type_MapScreenPortals_E17CC.cpp`<br>`engine/Type_SecretMapScreenPortals_E2970.cpp` | `MenusAndIntros.cpp::MainMenu_76FA0 / NewGameDialog_77350 / NewGameDraw_7EAE0 / LanguageSettingDialog_779E0 / SetKeysDialog_79610 / SetJoystickDialog_79160 / PresentLevelDescription_80C30 / ShowEndCredits_833C0`<br>`Type_MapScreenPortals_E17CC.cpp::mapScreenPortals_E17CC`<br>`Type_SecretMapScreenPortals_E2970.cpp::secretMapScreenPortals_E2970`<br>Live frontend plus mission/map/menu fixed tables | `mc-5r5`, `mc-paj`, `mc-zdo.4`, `mc-bc0`, `mc-oi6.10` |
| `engine/Animation.cpp` | `Animation.cpp::PlayInfoFmv / ReadFrame_75DB0 / DrawFrame_75E70 / PlayIntoSoundEvents_1B280 / ReadIntroPalettes_76260`<br>`MenusAndIntros.cpp::Intros_76D10 / PlayInGameFmv_82670 / ShowEndCredits_833C0`<br>Live intro/attract/CUT frame, palette, subtitle and audio sequences | `mc-5r5.1`, `mc-paj.7` |
| `engine/Sound.cpp`<br>`engine/XmiInfo.cpp`<br>`portability/port_sdl_sound.cpp`<br>`portability/xmi2mid.cpp` | `Sound.cpp::LoadSounds_84300 / PlaySample_8F100 / StartMusic_8E160 / UpdateMusic_99970 / StopMusic_8E020`<br>`XmiInfo.cpp::XMIDI duration/controller inspection`<br>`port_sdl_sound.cpp::PlayCdTrackSegment / EndPlayingCdTrackSegment / ClearCdTrackSegment`<br>`EventsFunctions.cpp::PresentObjective_59820 / PlayCDTrackSegmentNumber_86EB0`<br>Live sample/music/speech semantics plus replaceable reference audio backend | `mc-oi6.8`, `mc-oi6.9`, `mc-oi6.10`, `mc-5r5.1` |
| `engine/Network.cpp`<br>`portability/port_net.cpp` | `Network.cpp::connection/session/input exchange families`<br>`port_net.cpp::transport implementation`<br>`MenusAndIntros.cpp::MultiplayerMenu_7DE80`<br>Live multiplayer behavior plus compatibility transport | `mc-bc0`, `mc-bc0.15` |
| `engine/read_config.cpp`<br>`portability/Config.cpp`<br>`portability/fcaseopen.cpp`<br>`portability/port_filesystem.cpp`<br>`portability/port_outputs.cpp`<br>`portability/port_sdl_joystick.cpp`<br>`portability/port_sdl_vga_mouse.cpp`<br>`portability/port_show_perifery.cpp`<br>`portability/port_time.cpp`<br>`engine/PrintMessages.cpp`<br>`stdafx.cpp` | `read_config.cpp::SetConfig`<br>`Config.cpp::GetSettings / SaveControlsToDoc`<br>`port_sdl_joystick.cpp::host joystick adapter`<br>`port_sdl_vga_mouse.cpp::window/input adapter`<br>`port_time.cpp::host timing`<br>Reference platform shims and remc2 host preferences | `mc-5r5.2`, `mc-zdo.1`, `mc-zdo.2` |
| `engine/Compare.cpp`<br>`engine/CompareMaps.cpp`<br>`engine/engine_support.cpp`<br>`engine/engine_support_converts.cpp`<br>`portability/InputRecorder.cpp`<br>`utilities/RendererTests.cpp`<br>`utilities/StateMonitor.cpp`<br>`utilities/BitmapIO.cpp` | `Compare.cpp / CompareMaps.cpp::reference comparison helpers`<br>`engine_support.cpp::support_begin / support_end and regression state`<br>`engine_support_converts.cpp::legacy state conversion`<br>`InputRecorder.cpp::record/replay`<br>`RendererTests.cpp / StateMonitor.cpp::reference verification`<br>`BitmapIO.cpp::bitmap import/export`<br>Debug/regression and developer utilities, with mixed support lifecycle helpers | `mc-xks.1`, `mc-xks.2` |
| `lib/stb_impl.cpp`<br>`../findfirst/findfirst.c`<br>`../findfirst/spec.c` | `CMakeLists.txt:271 target_link_libraries`<br>`lib/stb_impl.cpp`<br>`findfirst library`<br>Third-party and compatibility libraries | Existing dependency/host adapters; no gameplay port bead |

Inside the large dispatch units, the production coverage is:

| Source family | Enabled scope and real owner |
|---|---|
| Class 5 creatures | Models 0,1,2,3,4,9,10,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28; enabled descendant action232; allocated children233/234 have disabled callback entries. `mc-1pb` and Spider `mc-bhq.3` cover ordinary construction through combat/death and reclaim. Disabled 5/6/7/8/11 remain disabled. Unverified friendly names are not invented. |
| Class 3 players/wizards | Flight, human input, rival AI, spell holders, rewards and death/revival. `mc-1pb.17`, `mc-1pb.18`, `mc-6qf.2`, `mc-bhq.10`; participant integration in `mc-bc0`. |
| Class 15 spells / class 9 projectiles | All 26 spell families 0–25; holder/pickup actions 0–78; projectile constructors 0–30/actions 0–31 as actual descendants. `mc-k5k`, Meteor `mc-bhq.4`, and creature attack owners. Source map gates and no-ops remain deliberate. |
| Class 2 scenery | Constructor range 0–8/actions 0–21; real nonempty paths belong to `mc-bhq.1`, `.5`, `.13` and their immediate producer families. Cave-null barrel constructors stay null. |
| Class 10 effects/world | Constructor range 0–91/actions 0–98, including terrain 61–64. `mc-bhq.2`, `.5`, `.8`, `.9`, `.10`, `.12`; immediate spell/creature descendants stay with their producer. No invented behavior for empty entries. |
| Class 14 controllers/items | Constructors 0–5/actions 0–10. `mc-bhq.11`, `mc-6qf.1`, `.4` and source effect owners; retain their complete lifetime. |
| Class 11 activation / objective language | Selectors 0–44, authored stageTag/DisId/group order, stage forms 0–9 and `sub_58DA0` bindings. `mc-6qf.1`, `mc-bhq.7`; forms4/6 exist in source but are absent from the decoded 40 shipped records. |
| Inactive/metadata classes | Class 0 sentinel; class 1 reset/constructors; empty classes 4/6/7/8/12; class 13 metadata with zero executable callback addresses. Import/reset adapters preserve these; display labels do not establish missing gameplay. |

The class5 offset6 actions 6,22,30,38,78,126,134,142,150,158,166,174,
182,190,206,214,222,230 have enabled table addresses but no dispatch case.
Their shipped descriptors lack the bit8 production gate, so ordinary actor
production cannot reach them. They are unsupported source routes, not empty
callbacks. Only Goat/Villager/Trader/Builder descriptors enable that branch,
and their handlers exist. Action232 is enabled; allocated233/234 are disabled.
Frozen family memberships and the subsequent live-slot callback scan are
separate: a newly allocated higher slot can still execute in the same pass.

Spell IDs, projectile models and scheduled actions are distinct. In particular,
Meteor9 launches projectile9/3 then effect10/17; CaveIn25 uses9/30 then10/89.
Effect ownership follows behavior: Tremor10/71 belongs to terrain, Army10/72
to summoning, GravityWell10/67 to fields, Alliance10/74 to its spell, and
Possession10/12 to `mc-k5k.11`. Checkpoint10/59 is a smoke cluster; jar10/91 repeatedly produces mana and
spell experience. Their actual source consumers belong to items. Terrain27
belongs to `mc-bhq.8`; slowdown65 and immobilization66 belong to `mc-bhq.12`.
Do not infer a new behavior from a numeric range containing disabled entries.

State/identity and asset-selector headers follow these same owners:
`Event.h`, `EventType.h`, `GameState.h`, `global_types.h`, `LevelStructs.h`,
`TypeConfigDat.h`, `GameBitmapIndexes.h`, `LangTextIndexes.h`,
`SoundInGameIndexes.h`, `WavIndexes.h`, `Type_DB080_CdTrack.h`,
`Type_Animations.h`, `MapColourIndexs.h` and `GameUiConstants.h`.

## Asset formats, bindings and consumers

Import tools bind owner-supplied data into immutable definitions. Assets include
later births, transformation and death effects, menu and loading media, and
sound. Keep raw game files, decoded caches and generated products local.
In consumer labels, `rust:` identifies a `sim-core/src/` responsibility unless
another crate is named. The `unity:`, `cache:`, `exporter:` and `closure:`
labels describe historical tooling. New owners
are delivery targets, not claims that those modules already exist.

| Source formats / banks | Typed binding and real consumer | Delivery |
|---|---|---|
| `GAME/NETHERW/CLEVELS/LEVELS.DAT + LEVELS.TAB, falling back to CD_Files/LEVELS/LEVELS.DAT + LEVELS.TAB`<br>`4000-byte offset table; selected DAT range RNC decoded into Type_CompressedLevel_2FECE`<br>`ordinary source 0..24; secret 30..34; multiplayer 50..59` | Semantic mission/match ID, seed, environment, placements, objectives, starts and rules; numeric rows stay adapter-private.<br>`exporter`<br>`rust:campaign/spec.rs / source_facts.rs / game_definition/mc2_owned.rs` | `mc-bhq.6`, `mc-6qf.3`, `mc-bc0.15` |
| `DATA/BLOCK16.DAT, BLOCK32.DAT; BL16N0-0/BL32N0-0, BL16F0-0/BL32F0-0, BL16C0-0/BL32C0-0.DAT`<br>`DATA/PALD-0/PALN-0/PALF-0/PALC-0.DAT; CLRD-0/CLRN-0/CLRC-0.DAT; TABLESD/TABLESN/TABLESC.DAT`<br>`DATA/SKYD0-0.DAT and SKYN0-0.DAT; source cave branch has no sky read` | Typed indexed material profile with texture, RGB6 palette, colour/blend tables, resolution and sky/no-sky.<br>`closure`<br>`cache:build_cache.py`<br>`rust:day_indexed_frame.rs`<br>`clients/desktop/src/sim.rs and gameplay.rs` | `mc-oi6.2`, `mc-oi6.3`, `mc-oi6.4` |
| `GAME/NETHERW/CDATA/TMAPS0-0/1-0/2-0.DAT with DATA fallback; DATA/TMAPS*.TAB`<br>`DATA/MSPRD0-0/MSPRN0-0/MSPRC0-0.DAT/.TAB and HSPR equivalents`<br>`DATA/MWEBD0-0/MWEBN0-0/MWEBC0-0.DAT/.TAB and HWEB equivalents`<br>`DATA/BUILD0-0.DAT/.TAB and POINTERS.DAT/.TAB` | Class/action visual slots, directional/animated frames, content identity, masks, scale and palette; actual family clocks remain authoritative.<br>`cache`<br>`rust:family tmap/raster modules`<br>`rust:semantic game-definition adapter`<br>`clients/desktop/src/gameplay.rs` | `mc-oi6.1`, `mc-oi6.5`, `mc-oi6.7`, `mc-hkm.3`, `mc-hkm.4` |
| `DATA/SPELLS.DAT`<br>`DATA/BLDGPRM.DAT`<br>`particlesParameters_D951C[347], str_D94F0_bldgprmbuffer[3][5], source spell maps, UV/terrain/integer tables` | Typed class/property/rule/asset defaults and validated ranges consumed by ordinary constructors; compiled behavior policy selection stays explicit.<br>`exporter`<br>`rust:MC2 adapter`<br>`rust:sim-definition catalog/operations`<br>`rust:actual family constructor/update owners` | `mc-hkm`, `mc-1pb`, `mc-k5k`, `mc-bhq`, `mc-6qf` |
| `LANGUAGE/L*.TXT and D*.TXT: 4773-byte bitmap data + 12-byte table, then 471 NUL-delimited text records at offset 4785`<br>`DATA/FONT0.DAT/.TAB, FONT1.DAT/.TAB, HFONT3.DAT/.TAB; HSCREEN embedded frontend glyphs`<br>`Local LANGUAGE directory contains L1.TXT and D2.TXT only` | Semantic locale/text keys and font/glyph/layout assets; source byte-glyph mapping and selectors stay adapter-private.<br>`cache`<br>`clients/desktop/src/hud.rs`<br>`rust:indexed_overlay.rs` | `mc-5r5.2`, `mc-5r5.3`, `mc-oi6.5`, `mc-oi6.6`, `mc-paj.4`, `mc-paj.7` |
| `DATA/SCREENS/HSCREEN0.DAT packed offset-addressed screens, palettes, sprites and bitmap tables`<br>`DATA/SMATITLE.DAT/.PAL and SMATITL2.DAT/.PAL`<br>`Source menu/button/portal/animation tables` | Screen/animation/hit-region/loading/portal assets; Rust state determines availability and results.<br>`cache:build_campaign_menu_cache.py`<br>`clients/desktop/src/menu.rs and media.rs`<br>`rust:game_runtime/campaign_menu.rs` | `mc-5r5.3`, `mc-paj.4`, `mc-paj.5`, `mc-zdo.4`, `mc-bc0` |
| `INTRO/INTRO.DAT, INTRO2.DAT, CUT1.DAT..CUT6.DAT`<br>`Source sound-event/subtitle tables, frame/palette chunks and HSCREEN credit assets` | Media sequence/clip/segment plus frame-timed audio/subtitles; guarded transition and generation cleanup.<br>`cache:media decoder`<br>`rust:game-runtime media owner`<br>`clients/desktop/src/media.rs` | `mc-5r5.1`, `mc-paj.7` |
| `SOUND/SOUND.DAT bank/quality/PCM records`<br>`Source priority, pitch/pan/loop and actor-lifetime selectors` | Semantic sample/loop asset keyed to generation and actor lifetime; bank numbers stay private.<br>`cache:build_cache.py`<br>`rust:family event producers / native events_audio_abi.rs`<br>`clients/desktop/src/gameplay.rs and audio.rs` | `mc-oi6.8` |
| `SOUND/MUSIC.DAT indexed XMIDI sequences`<br>`SOUND/SAMPLE.AD, SAMPLE.OPL, BULLFROG.SBK where the selected source/adaptation actually consumes them`<br>`Current xmi_convert.cpp and adl_render.cpp adaptation` | Semantic music bank/track/controller/loop with source envelope; synthesis backend explicit.<br>`rust:sim-music`<br>`cache:xmi_convert.cpp / adl_render.cpp`<br>`clients/desktop/src/gameplay.rs and audio.rs` | `mc-oi6.9`, `mc-5r5.1` |
| `speechFolder/TRACK%02d.WAV; local reference enhancedassets/sound/speech/TRACK01.wav..TRACK27.wav`<br>`Type_DB080_CdTrack.h::CdTracks_DB080[28] with ten segment rows per entry` | Semantic speech asset and bounded segment, source time conversion, presentation phase and completion/duck identity.<br>`cache:focused speech builder`<br>`rust:objective/speech owner`<br>`clients/desktop/src/gameplay.rs and audio.rs` | `mc-oi6.10`, `mc-paj.4`, `mc-oi6.6`, `mc-5r5.2` |
| `CONFIG.DAT 32-byte record, signature 0xfffffff7`<br>`SAVE/SLEV*.DAT, SMAP*.DAT, SVER*.DAT and slot metadata`<br>`remc2 config.json host preferences` | Versioned preferences and Rust campaign/session state with definition/content identity and atomic local publication.<br>`rust:game_runtime.rs / campaign/backend/replay.rs`<br>`rust:immutable workspace persistence`<br>`clients/desktop/src/save_slots.rs and menu.rs` | `mc-zdo.3`, `mc-zdo.4`, `mc-5r5.2`, `mc-hkm.1` |
| `enhancedassets graphics block128.data/bl128*.data/skyd1024.data/skyn1024.data`<br>`PNG sprite/font overrides via Level.cpp LoadFixedFonts and sprite patch paths`<br>`music-ogg and alternative/day/night/cave OGG tracks`<br>`font/16x16-font.bmp, 8x8-font.bmp, UbuntuMono-B.ttf` | Explicit optional variants through existing asset contracts; original defaults remain distinct.<br>`rust:sim-enhanced-presentation`<br>`rust:retained semantic asset variants` | `mc-hkm`, `mc-oi6.1` |
| `DATA/GTD2.DAT` | Day exit lookup/blend data: `Level.cpp::LoadSpr_47160` buffer -> `sub_5E8C0_endGameSeq` -> timed status renderer. This is a normal Day exit requirement. | `mc-oi6.7` |
| `SOUND/*.DIG, *.MDI, AILDRVR.LST`<br>`DATA/DFONT*, SFONT*, GTDEF*, FTDEF*, ETEXT/FTEXT/GTEXT/ITEXT/SPTEXT/SWTEXT.DAT, extra title/logo assets`<br>`INTRO/INTEL.DAT` | Bind source-active consumer branches; hardware drivers remain host implementation detail. File existence does not prove a live branch or completed replacement. | `mc-5r5.5`, `mc-oi6.6`, `mc-oi6.7`, `mc-oi6.8`, `mc-oi6.9` |

Mission identities are distinct domains: ordinary source 0–24 (external 1–25),
secret 30–34 and multiplayer 50–59. Reserved rows 25–29 and 35–49 are not silently
offered as playable missions. The ten multiplayer names are Thrull, Keevur,
Braak, Trapox, Hibren Zhor, Jinople, Dethrem, Canquin, Zephulum and Verune.
`mc-bc0.17` opens the first actual world, Thrull (source50, Day);
`mc-bc0.3` supplies the first synchronized turn. `mc-bc0.18` extends that same
admission path to Hibren Zhor (54, Night) and Jinople (55, Cave), while
`mc-bc0.15` completes all ten maps. Their known creature, item, effect and spell
constructors are real prerequisites. Decoding/cataloguing a map does not prove
its gameplay.

Actual final mission source24 is Night with feature byte2. Its authored
record373 is special building10/45 parameter68; destruction releases group29
and boss5/10 at record379 (`mc-1pb.3`). Ordered objectives reach (40,212) and
kill the bound boss. Switch392 releases group31: visible exit393 at (125,170) and a distinct
class11/model12 controller394 at (227,237). Controller overlap, not the visible
sprite, selects player action12 and the authoritative result consumed by
`mc-paj.7`. `mc-6qf.5` owns this real
assembly, including the boss's dynamic children and building protection tail.
This mapping comes from decoded owner data and source, not a completed playthrough.

Campaign objective speech and map briefings read the track IDs and all ten
segment intervals per track from remc2’s `Type_DB080_CdTrack.h` at build time.
`campaign/objective_speech.rs` owns selection and CD-frame timing for missions
and secret announcements. `Mc2RuntimePackageResolver::campaign_map_briefing`
applies `PresentLevelDescription_80C30` to the map frontier and the discovered
portals. The desktop receives the eligible text identity and speech interval
together. A discovered portal suppresses its parent's briefing while the map
can still focus that parent. The SDL speech bank owns clip playback, ducking
and volume restoration.

### Shipped mission inputs

The [single-player objective crosswalk](crates/sim-core/OBJECTIVE_CROSSWALK.md) identifies the shared Rust owner for each objective kind and records how the 91 retail stages bind to their targets.

This index comes from decoding all 40 actual owner records with the pinned RNC
implementation. It is an import/assembly input for `mc-bhq.6`, `mc-6qf.3`,
`mc-bc0.15` and their gameplay owners, not a playthrough result. Source row IDs
remain adapter-private. Creature IDs below are authored class5 models; the
constructors, attacks, transformations, death products and shared spell tables
supply additional runtime descendants. Use those production chains as well as
these rows when admitting a mission. Eight wizard profiles, 1200 entity rows,
eight stage rows and eleven StageVars are retained for every mission.

| Mission / source | Environment / flag | Authored objective kinds in order | Authored creature models |
|---|---|---|---|
| 1 / 0 | Night / 0 | 5,5,7,0,7 | 1,3,4,13,19 |
| 2 / 1 | Day / 0 | 5,3,7,5,9 | 1,2,3,4,9,13,14 |
| 3 / 2 | Day / 0 | 7,7,0,5,7 | 0,1,2,3,4,9 |
| 4 / 3 | Cave / 0 | 0,7 | 0,9,19,20 |
| 5 / 4 | Day / 0 | 3,3 | 0,1,2,3,4,9 |
| 6 / 5 | Cave / 0 | 1,7,5,7 | 0,3,9,18,19,20,26 |
| 7 / 6 | Night / 0 | 8 | 0,3,9,12,13,14,19,20,22 |
| 8 / 7 | Cave / 0 | 7,5,5,7,7,9 | 0,3,9,19,20,21,26 |
| 9 / 8 | Day / 0 | 1,1,3,2,7 | 0,2,3,9,17,20,21,22,26 |
| 10 / 9 | Night / 0 | 9,7,5,0 | 0,3,9,17,21,25,26 |
| 11 / 10 | Night / 0 | 5,9,7,5 | 0,9,20,21,28 |
| 12 / 11 | Cave / 0 | 5,5 | 0,4,18,19,20,21,26 |
| 13 / 12 | Day / 0 | 3,3,3,3 | 0,1,2,3,4,17,20,21,25,26 |
| 14 / 13 | Night / 0 | 0,1,7,7 | 0,1,3,13,18,19,20,21,22,23,25,26,28 |
| 15 / 14 | Cave / 0 | 7,7 | 0,3,9,17,18,19,20,21,22,24,25,26 |
| 16 / 15 | Cave / 0 | 2,1,1,9,7 | 3,9,18,19,20,21,22,24,25,26 |
| 17 / 16 | Day / 0 | 8 | 0,17,18,20,21,22,23,25,26,28 |
| 18 / 17 | Night / 0 | 0,1,0,3 | 9,16,17,18,19,20,23,25,26,28 |
| 19 / 18 | Night / 0 | 8 | 16,17,18,19,20,21,22,23,25,26,28 |
| 20 / 19 | Day / 0 | 7,1 | 4,13,16,26,27,28 |
| 21 / 20 | Cave / 0 | 7,7 | 18,20,21,24,25,26,28 |
| 22 / 21 | Night / 0 | 1,0 | 1,14,19,20,21,22,23,25,27,28 |
| 23 / 22 | Day / 4 | 2,9,2,2,9,8,0 | 2,4,9,16,18,20,21,22,23,25,26,27 |
| 24 / 23 | Cave / 0 | 5,7,5,9,7 | 0,16,18,24,25,26 |
| 25 / 24 | Night / 2 | 5,1 | 3,9,10,16,17,18,19,20,21,23,25,26,27,28 |
| Secret 1 / 30 | Cave / 0 | 0 | 0,3,4,9,19,20 |
| Secret 2 / 31 | Night / 0 | 0 | 0,3,4,9,28 |
| Secret 3 / 32 | Cave / 0 | 0 | 0,3,19,20,21,24,25,26 |
| Secret 4 / 33 | Cave / 0 | 0 | 0,9,16,18,19,20,21,22,25 |
| Secret 5 / 34 | Day / 0 | 0 | 0,2,3,16,18,20,21,25,28 |
| Thrull / 50 | Day / 1 | 8 | 2,3,16,18,20,21,22,25,27,28 |
| Keevur / 51 | Day / 1 | 8 | 2,9,16,17,18,20,23,27,28 |
| Braak / 52 | Day / 1 | 8 | 0,2,3,4,9,16,17,18,20,21,23,25,26,27 |
| Trapox / 53 | Day / 1 | 8 | 0,2,3,4,16,17,18,23,25,26,28 |
| Hibren Zhor / 54 | Night / 1 | 8 | 0,1,3,4,9,16,19,20,23,26,27,28 |
| Jinople / 55 | Cave / 1 | 8 | 0,3,9,16,17,18,20,21,24,25,26 |
| Dethrem / 56 | Night / 1 | 8,5,7,5,5,7,5 | 0,3,9,16,17,18,19,20,22,23,25,26,27,28 |
| Canquin / 57 | Day / 1 | 8 | 0,2,17,18,19,20,22,23 |
| Zephulum / 58 | Day / 1 | 8 | 2,9,16,17,18,20,21,22,23,25,26,27,28 |
| Verune / 59 | Day / 1 | 8 | 2,16,17,18,21,22,23,25,28 |

Source22 feature4 is gameplay: `sub_605E0` removes a rival’s Castle spell
holder when its last castle stage is destroyed; it is not a fire-palette flag.
Source24 feature2 selects fire-Night resources and source constructor gates.
`InitStages_58940` replaces every multiplayer authored stage list with one
type8 stage; source56’s extra authored stages therefore do not run in multiplayer.
In multiplayer, `InitialiseSpells_54A50` uses wizard profile0 for every
participant; separate participant state does not imply separate source starting
profiles. Wizard/color selection does not change this rule.
Objective kinds4/6 occur in the source language but not in these shipped records.
Secret30..34 all use kind0 with their own target, content and return association.
A shared objective kind or environment does not make two missions interchangeable.

## Multiplayer lifecycle and extension points

| Source behavior | Runtime delivery |
|---|---|
| `InitNetworkInfo`<br>`EndMyNetLib`<br>`dos_getvect`<br>`NetworkInit_74A11`<br>`NetworkAllocation_74556`<br>`sub_7BEC0`<br>`sub_56210_process_command_line`<br>Networking initialization is gated by --mode_test_network plus server/client flags; dos_getvect returns 0 without that gate and NetworkInit then fails. Menu selection checks isNetwork_216w. These are reachable experimental paths, not proof of normal-build multiplayer. | `mc-bc0.1`, `mc-bc0.14` |
| `Pack_Message`<br>`Unpack_Message`<br>`TcpSendFull`<br>`TcpRecvBuf::Poll`<br>`NetworkClass::ConnectToServer`<br>`AcceptCtrlClients`<br>`PollCtrlClients`<br>`PollCtrlSocket`<br>`AcceptPeerConnections`<br>`ConnectDataToPeer`<br>`HandleServerMsg`<br>`HandleClientMsg`<br>`UpdateClient`<br>`PollSessions`<br>`locUpdateNetworkSingleThread`<br>`simulateInterupt`<br>`NetworkSendMessage_74EF1`<br>`NetworkReceiveMessage_74D41`<br>`ReceiveSendAll_7438A`<br>TCP registration/control plus peer data sockets; four-byte big-endian frame length; body memcpy of packed host-layout message_info/shadow_myNCB, zero TCP seq/ack, message types4..20; CALL/LISTEN payload still uses raw myNCB. SEND/RECEIVE chunking uses maxSizeOfPacket. Coordinator gathers one record per slot and broadcasts fixed eight-slot array; peers are not a full all-to-all gameplay mesh. Port code has Winsock and POSIX branches. | `mc-bc0.1`, `mc-bc0.3`, `mc-bc0.13` |
| `type_BYTE_17DE68x`<br>`NetworkInitConnection_7308F`<br>`MultiplayerMenu_7DE80`<br>`sub_77680`<br>`sub_7C390`<br>`SetMultiplayerColors_7CE50`<br>`FindFreeColorIndex_7D230`<br>`DrawNetworkLevelName_7D1F0`<br>`SetMultiplayerColors_7D310`<br>`SetPaletteColor_7CDC0`<br>`MultiplayerPreviousWizard_7CBF0`<br>`MultiplayerNextWizard_7CC40`<br>`MultiplayerPreviousLevel_7CCF0`<br>`MultiplayerNextLevel_7CD30`<br>`MultiplayerPlayLevel_7CDA0`<br>`MultiplayerExit_7CCA0`<br>Eight slots, source session digit produces NETH(session+20) names. Eleven-byte lobby record carries active/update bit, eight colour entries, action and selected level. Source actions1..6 are leave, initial allocation, previous/next wizard, start and level change. Colour cycling has occupancy<7 condition; lobby start publishes local slot/player count and map before cancelling unused listeners. | `mc-bc0.2`, `mc-bc0.15` |
| `LevelsNames_D9204`<br>`LevelDecompress_533B0`<br>`LevelInitGame_56A30`<br>`GenerateLevelMap_43830`<br>`sub_49270_generate_level_features`<br>`sub_53160`<br>`InitialiseSpells_54A50`<br>`InitStages_58940`<br>Exactly ten named selectable MP source indices50..59 (Thrull,Keevur,Braak,Trapox,Hibren Zhor,Jinople,Dethrem,Canquin,Zephulum,Verune), sentinel60. Same owner LEVELS.DAT/TAB/CLEVELS loader, seed generation, environment cache and wizard settings; source prevents ordinary map player count replacing the negotiated MP count. MP humans are not AI and do not inherit ordinary SP carry. | `mc-bc0.15`, `mc-bc0.6`, `mc-bc0.4` |
| `Type_PlayerInput_0x6E3E`<br>`type_str_0x2BDE`<br>`MouseAndKeysEvents_17A00`<br>`HandleButtonClick_191B0`<br>`ProcessKeyboardPresses_17190`<br>`ChangeSettings_1A970`<br>`PlayerEvents_51BB0`<br>`sub_57B20`<br>`sub_55C60`<br>`InGameLoop_47320`<br>`UpdateEntities_57730`<br>Input is ten bytes per slot, all inputs exchange before player actions; first action1 additionally exchanges full 2124-byte player records. Stable player loop then per-player roll/pitch/target epilogue, menu service and zero input. Outer loop continues sub_848A0, entity passes, lighting, objectives, presentation, completion, sound and rendering. MP disallows pause, speed changes, ordinary saves/load and flight assistance; UI can still open locally. | `mc-bc0.3`, `mc-bc0.4`, `mc-bc0.5` |
| `sub_58630`<br>`sub_68BF0`<br>`sub_574A0`<br>`sub_575C0`<br>`sub_57640`<br>`SaveLevel_55080`<br>`LoadLevel_555D0`<br>`AddSwitch31atyp_50FF0`<br>`InitialiseSpells_54A50`<br>`UpdateScroll_59C80`<br>`sub_6D8B0`<br>`sub_6D9C0`<br>`sub_6DAD0`<br>`sub_6DB50`<br>`sub_6DBD0`<br>MP selects a player for cave/environment effects using shared RNG; skips the SP creature/mana proximity-activation pass and SP checkpoint/save path. MP scroll reward50 and xpos2 spell upgrade thresholds differ from SP. Existing shared creature/spell/economy family leaves remain dependencies, not copied implementations. | `mc-bc0.4`, `mc-bc0.5`, `mc-bc0.6`, `mc-bc0.7` |
| `sub_5E310_multiplayer_test_die`<br>`sub_5E7C0_multiplayer_test_banished`<br>`sub_5E6C0`<br>`DisableEntitesDrawing_5E660`<br>`sub_5C950`<br>`InitStages_58940`<br>`sub_58F00_game_objectives`<br>`sub_59760`<br>`PresentObjective_59820`<br>`AddSwitch0B_20_6F1C0`<br>`sub_57570`<br>`sub_5E8C0_endGameSeq`<br>`DrawSorcererScores_2D1D0`<br>`CollectLevelStats_5C530`<br>`sub_46830_main_loop`<br>Class3 lifecycle includes source drops, counter updates and castle-dependent revival/banishment; multiplayer-named handlers also serve SP. MP objective initializer uses one stage type8: all other active participant flags clear. Each participant has objective progress. Source scores show max mana and kill matrix. Type8 completion -> sub_57570 resultbit2 -> input action27/PlayerEvents0x1B -> resultword10/NetworkEvent -> outer-loop stats/cleanup/menu. Shared cinematic actions11/12 require their own actual producer and are not a mandatory MP type8 transition. No separate automatic rematch protocol established. | `mc-bc0.8`, `mc-bc0.11`, `mc-bc0.10` |
| `DrawChatMenu_2F6B0`<br>`sub_61620`<br>`sub_61810`<br>`DrawTextPauseEndOfLevel_2CE30`<br>`GetTrueWizardNumber_61790`<br>`TransformPlayerColorIndex_616D0`<br>`DrawBottomSpellsMenu_2ECC0`<br>`DrawTopStatusBar_2D710`<br>`DrawCurrentObjectiveTextbox_30630`<br>`DrawMinimapEntites_61880`<br>`PlayEntitySounds_6E150`<br>`PlayInGameFmv_82670`<br>Eight text slots and four recipient modes; geometry is distance<5376 and angle<0x100, nearest qualifying wizard helper. Remote names, status, colours, spell hands, minimap and sound differ by local viewpoint; SP objectives/FMV are gated off. Source currently has questionable sender==local routing guard. | `mc-bc0.9`, `mc-bc0.10` |
| `NetworkEvent_7373D`<br>`NetworkSomeChange_73AA1`<br>`NetworkCanceling_73669`<br>`NetworkRemoveClient_739AD`<br>`NetworkEnd_73D11`<br>`NetworkCancelAll_7449C`<br>`RemoveDeadClients`<br>`NetworkDisallocation_72D04`<br>`PollSessions`<br>`CancelNetwork`<br>`DeleteNetwork`<br>`StopNetworkThread`<br>`EndMyNetLib`<br>Graceful game coordinator departure publishes connected slots and chooses first remaining slot to listen/call. Registration server is a separate control role; no registration-server failover was established. Transport probes after1s and declares silence dead after5s; pending receive and some NCB loops otherwise lack bounded waits. Dead-client hook writes lobby action1; full abrupt midgame lifecycle is not demonstrated. | `mc-bc0.12`, `mc-bc0.13` |

The first-party Rust protocol carries typed identities/commands and explicit
bounded framing; it does not reproduce packed C++ pointers. The source has
registration/control sockets and coordinator-mediated gameplay exchange.
Graceful game-coordinator succession does not establish registration-server
failover. Abrupt loss has a bounded no-winner recovery path; reconnect, seamless
crash migration, cloud matchmaking and spectator mode are not implied.

MC2 multiplayer replaces campaign stages with last-active-participant victory,
uses multiplayer spell progression and disables in-match save/load, pause,
speed changes and flight assistance. Every participant shares the ordered world
but has its own controls, local view and notifications. Those mode rules/defaults
belong to typed bindings with actual consumers. `mc-bc0.16` publishes and plays a
matching peer content/start-state variant through the same authoring contract.

Source adaptations must be explicit within their implementing feature:
the stale-buffer fallback in `ReceiveSendAll_7438A`, dense-count assumptions
with roster holes, the chat sender/local guard, local-only reward notifications,
view-dependent RNG and unbounded wait loops cannot silently become successful
Rust outcomes. No upstream multiplayer executable was run during this planning.
Full delivery is `mc-bc0.14`; optional mixed-client compatibility is `mc-bny`.

The reusable content route is `mc-hkm.5` retained asset intake, `mc-hkm.6` real
class placement creation/removal, `mc-hkm.9` terrain/player authoring,
`mc-hkm.7` an actual independently authored mission and `mc-hkm.8` its two-mission
game flow. The standalone game must reuse the MC2 domain implementations and
work without MC2 owner resources. It is a later engine deliverable, not a new
condition for finishing the original single-player game.

Source findings also expose deliberate compatibility decisions. `mc-1pb.24`
and `mc-k5k.2` replace `sub_10C80`'s invalid cross-entity writes with typed
per-target StealMana/Duel channels and their actual consumers. Original callers
use modes0/3/4; no invented mode1/2 producer is required. Existing Invisible
holder/parent status distinctions and documented texture clock policy remain
explicit. These are not claims of literal C++ equivalence.

Multiplayer keeps source match behavior while repairing concrete transport and
locality defects: route by participant pair and generation, retain slot mapping,
apply gameplay rewards identically across peers and keep cues local, and require
an active eligible winner. Three clients with distinct traffic, including two
sharing an address, exercise routing. Those repairs belong to the existing
transport/progression/results capabilities; legacy interop remains deferred.

## Explicit limits and non-game plumbing

- Reference DOS/BIOS/VGA/AIL/MSCDEX, SDL/Winsock handles, directory enumeration
  and platform configuration are adapters. Preserve their user-visible game
  behavior through the Rust SDL desktop. Original binary-save interoperability is separate from correct Rust
  campaign saves.
- Original visual semantics are required. HD/NG/GL renderers, 128-resolution
  textures, PNG/font replacements and OGG arrangements are explicit optional
  variants, not a requirement to implement several renderer backends. Speech
  happens to ship under enhancedassets but supplies an original live consumer.
- Comparison, recorder, renderer-test, state-monitor and support tools remain
  useful reference code. Mixed utility files can contain live helpers: follow
  their real callers before excluding them. Third-party codec/audio libraries
  retain their licenses and concrete consumers.
- `AIL_stub.cpp`, `sub_main_old.cpp`, `test-engine.cpp`, `engine_memstack.cpp`
  and `portability/dirent.c` are absent from this CMake roster. This is not a
  universal dead-code claim; alternate Windows/Android manifests were not
  exhaustively inspected.
- `GTD2.DAT` is required for ordinary Day exits: `LoadSpr_47160` allocates
  its buffer, endGameSeq states5/6/8 load and activate blur mode2, and state12
  clears it. `mc-oi6.7` owns this live path. Source flat terrain, smoothing and
  Alt+H stereo/interlace have input consumers; optional alternate backends do
  not replace those requirements. Every pixel-kernel branch and installed
  language pack has not been proved equivalent. Only local L1.TXT/D2.TXT were
  observed; filenames alone do not prove distinct languages. Unresolved
  fixed-table consumers stay within their implementation owner until traced.
- Source-table ranges and asset paths provide coverage/navigation. Actual
  complete-game acceptance still requires each production chain and the normal
  end-to-end player route. Unexpected live behavior is fixed in its owning
  feature; it is not turned into a new audit project.
