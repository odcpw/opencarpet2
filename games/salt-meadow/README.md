# Salt Meadow

Salt Meadow and Cloudwell are two original flying-carpet missions. The Python
builder draws the indexed sprites and terrain and synthesizes the spell sound.
It uses the Python standard library. Generated packages stay in the local
`.generated/` directory.

From the repository root, build the sample and play it with the installed SDL
player.

```sh
sample=games/salt-meadow
python3 "$sample/build_sample.py"
target/release/magiccarpet2-desktop --game "$sample/game-manifest.json"
```

Cast a Fireball at the Goat in Salt Meadow. In Cloudwell, fly forward to the
waypoint. The supplied input recording checks both objectives through the
normal campaign transitions.

```sh
target/release/magiccarpet2-desktop --game "$sample/game-manifest.json" --smoke-game
target/release/sim-cli --game "$sample/game-manifest.json"
```

The CLI accepts the game session's JSON-lines protocol on standard input.
The local browser player uses the same manifest and release native library
(`target/release/libsim_capi.so`):

```sh
python3 clients/browser/original_bridge.py --game "$sample/game-manifest.json"
```

Open the loopback URL printed by the command. The browser save is stored in
the manifest's save namespace and can reopen a retained game publication.

## Check the standalone engine

Run `python3 games/salt-meadow/check_engine.py` from the repository root.
It plays this sample twice from the recorded inputs, once without the
campaign sources and once with the complete engine. It checks the mission
results and compares every simulation tick. No game installation is needed.

## Edit Salt Meadow

Create a local workspace from the same level package the client opens.

```sh
sample=games/salt-meadow
target/release/sim-cli game workspace-create --package "$sample/.generated/salt_meadow" \
  --workspace "$sample/.generated/meadow-edits" --workspace-id meadow_edits
```

These two operations publish a named Goat class with default life 420 and
movement speed 17, then assign it to the sample Goat. The sample's explicit
placement values still set its life and speed. Use `set_goat_properties` to
change those placement values. Other Goat placements can select the same class
by ID and inherit its defaults. A Bee class accepts its own family's properties.
An assignment to a different creature family fails validation.

```json
[
  {"operation":"put_creature_class","id":"class.meadow_scout","class":{"family":"goat","properties":{"max_life":420,"speed":17}}},
  {"operation":"assign_creature_class","entity":"entity.meadow_goat","class":"class.meadow_scout"}
]
```

Write the array to `$sample/.generated/changes.json`. These commands stage,
validate and publish one revision.

```sh
workspace="$sample/.generated/meadow-edits"
change="$sample/.generated/class-change.json"
target/release/sim-cli game set --workspace "$workspace" --idempotency-key meadow_scout \
  --timing session_reset --changes "$sample/.generated/changes.json" | jq '.data.change_set' > "$change"
receipt=$(target/release/sim-cli game validate --workspace "$workspace" --change-set "$change" \
  | jq -er '.data.validation | select(.accepted) | .receipt_hash')
target/release/sim-cli game apply --workspace "$workspace" --change-set "$change" --validation-receipt "$receipt"
```

In a copy of `game-manifest.json` beside the original, add
`"authored_workspace_path": ".generated/meadow-edits"` to the Salt Meadow
package entry. Pass the copied manifest to either client with `--game`.
The original manifest continues to open the base level.

## Publish the whole game

Add `"authored_game_workspace_path": ".generated/published-game.json"` to the
copied manifest. Edit `world.flow` in the entry mission workspace using the
discovered `set_runtime_flow` operation, then publish that workspace's flow:

```sh
game="$sample/my-game-manifest.json"
target/release/sim-cli authored-game-publish --game "$game" --flow-from-workspace "$workspace"
```

The source workspace must be declared by a package in the manifest. The command
reads its active flow before the publisher independently captures the active
mission definitions. Avoid publishing mission edits concurrently with this
command if the flow and mission revisions must be from the same edit. To supply
a complete graph directly, use `--flow <flow.json>` instead.

Start the desktop with `--game "$game"`. Later publications take `--expect`
with the previous `publication_hash`. Existing saves still use the game
revision and mission definitions they were created with. Keep the packages
and mission workspaces that contain those revisions installed.
