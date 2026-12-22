# Carpet visual pack v2 builder

This experiment reads the installed MC2 environment caches and creates local,
owner-only presentation data. It uses Python 3, NumPy, and Pillow. Keep MC2
outputs in `private/` or another untracked location; they contain retail art.
The source must have all requested environment caches under
`private/installed/mc2/campaign/*/environment/` (or pass `--cache`).

```sh
python3 experiments/carpetpack-v2/build_carpetpack_v2.py --mode upscaled \
  --output private/experiments/mc2-upscaled.carpetpack
./play browser --pack private/experiments/mc2-upscaled.carpetpack

python3 experiments/carpetpack-v2/build_carpetpack_v2.py --mode references \
  --bank all --output private/experiments/mc2-references
# Paint each *-ref.png into a same-layout *-gen.png in the sheets directory.
python3 experiments/carpetpack-v2/build_carpetpack_v2.py --mode repainted \
  --bank all --sheets private/experiments/mc2-references \
  --output private/experiments/mc2-repainted.carpetpack

python3 experiments/carpetpack-v2/build_carpetpack_v2.py --mode upscaled \
  --game salt-meadow --output /tmp/salt-meadow.carpetpack
python3 -m unittest discover -s experiments/carpetpack-v2/tests -v
```

`--bank` accepts `day`, `night`, `fire_night`, `cave`, or `all` and can
create partial packs. Terrain sheets have fixed tile grids; sprite sheets
contain successive groups of 16 selector/frame records in a 4-by-4 grid. Keep
the grid and frame order unchanged. Shared sky and sprite banks are generated
from the first selected terrain bank that uses them; with `--bank all`, that is
`night` for the Night/Fire-Night shared banks. A single-bank Fire-Night build
uses the `fire_night` sheets instead. Terrain and sky painted outputs include
indexed, albedo, normal-height, and emissive layers. Sprite paintings preserve
the source silhouette and are stored as indexed selector/ordinal records and
true-color material atlases; their rectangles are in `provenance.json`.
Repainted packs include browser-ready day and night sprite sheets in
`tmap/<bank>/flight.png`. To upgrade an existing local repainted pack in place,
run `python3 experiments/carpetpack-v2/build_carpetpack_v2.py --mode flight --output private/experiments/mc2-repainted.carpetpack`.
Ship the new files with the updated `provenance.json` and retain the original
layers. The browser checks the source hash, selector layout, file hash and
dimensions before using each sheet. It can rebuild from the original layer
for older packs and devices with smaller texture limits.

The synthesized emissive layer is black, and the normal/height is derived
from image luminance; both are starting points for artists, not authored PBR.

`pack.json` follows the exact `VisualPack` Rust schema. It does not permit
`targets`, `capabilities`, or `provenance` fields; these and terrain source
hashes are in `provenance.json`. `qa.json` records coverage and output hashes.
Indexed terrain is tile-major, 152 tiles of 128×128. Sky is 1024×1024.
TMAP files use the selector/ordinal record structure with 4× pixels and
`tile_size: 128`. The current Rust sprite compositor only supports 2× records;
the 4× TMAPs are intended for the browser loader. The browser verifies each
loaded layer hash and chooses a terrain bank by the source terrain hash. Its
sprite atlas is uniformly reduced if a full 4× bank exceeds the GPU texture
limit. Partial packs fall back to source assets for missing layers.

The Salt Meadow output contains redistributable semantic PNG bindings generated
from its original source art. The existing authored-game runtime does not yet
consume these v2 bindings. Browser v2 support here targets the MC2 world
renderer; the older NightSpire v1 manifests remain supported.
