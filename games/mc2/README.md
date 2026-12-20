# Magic Carpet II tribute

The [Linux installer](../../tools/launcher/PLAY.md) prepares all 25 ordinary
and five secret missions from your own English GOG or matching retail CD
files. It stores the campaign, reports and saves under the user's data
directory. [Build the archive](../../tools/launcher/README.md) from the
public source or use a prebuilt archive. After adding it to applications,
run `./play launcher` to open the installed player.

The development players can also open a prepared local campaign. `game-manifest.json` covers the 25 ordinary and five secret missions
and selects the local installation at `private/installed/mc2`.

Run the default campaign after providing a compatible installation, or select
another prepared game by its manifest.

```sh
./play desktop
./play desktop --game /path/to/game-manifest.json
```

The public checkout includes the clean-room level-record exporter
(`python3 tools/import/clean_level_exporter.py --help`) and asset decoders.
The installer uses a bounded Rust interpreter for the level constructors in
your DOS executable. [Salt Meadow](../salt-meadow/)
runs with the public engine and the sample builder alone.

Run `python3 tools/import/publish-game-assets.py --help` to publish asset
replacements in a separate game directory.
