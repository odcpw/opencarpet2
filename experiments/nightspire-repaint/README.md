# NightSpire repaint and 4× restoration

Run either installed look with `./play browser --look repainted` or `./play browser --look upscaled`. Generated art lives under `private/experiments/nightspire-sprite-repaint/`.

This local-only exporter consumes the Level 1 owner cache through the browser's
`OriginalWorldAssets` decoder and the generated reference PNGs. Do not commit
owner cache data, generated images, sprite sheets, or installed packs.

Use Python with Pillow and NumPy. All commands run from the repository root,
with the ignored pack directory as the optional first argument. `build_pack.py`
creates `upscaled` and `repainted` atlases, including initial faithful terrain;
run it only in a fresh staging directory because it replaces those outputs.
`refit_family_art.py` modifies only the staging repaint sprite atlas and its
refit receipt. It does not modify the manifest or terrain. Finally run
`qa_pack.py` and `inventory.py`. The refit requires the source selector groups
and generated family reference images in the staging `references` directory.
The initial generated-reference detail transfer uses
`references/generated-paint-reference.png`.

The atlas stores palette indices in red, with source index zero transparent.
Both runtime and art remain tied to source TMAP selectors and native animation
frame order. Generated reference cells are fitted to the source masks and
quantized to the original palette; they are not independent repaint images.
The exported `inventory.json` contains every selector and original frame hash.

After `refit_family_art.py`, run `refit_remaining.py` for the additional
remaining-orbs, effects, and front-goat reference sheets; this also only
updates `repainted/sprites.png` and the refit receipt. Run `inventory.py` after
both refit steps so its per-frame provenance reflects the finished atlas.
The reference PNGs and `groups.json` are generated inputs retained in the
ignored output directory. Generating new references is not deterministic;
the exporter is deterministic for fixed references and owner data.

For the faithful 4× restoration, run `restore_upscaled.py` after the initial
build. It applies the existing owner-pack Scale2x implementation twice to each
individual indexed frame and tile, and only replaces the upscaled sprite,
terrain, and provenance files. Re-run `qa_pack.py` after restoration. The
source pixel stays represented within its own 4×4 block; Scale2x can alter
edge coverage, so the QA report counts source blocks whose majority-alpha
classification differs from the original.


For the generated terrain and night sky, run
`experiments/nightspire-repaint/build_nightspire_painted_terrain.py` after
the sprite export. Pass `--cache` the owner's `night-presentation-v6` folder,
`--sheets` the generated painting directory, `--output` the repaint pack,
`--sky-source` the owner's `sky/skyn.indices.u8` and `--upscaled` the upscale
pack. The `--references` option writes the original grouped sheets and sky for
image generation. Save the painted sheets with the corresponding `-gen.png`
suffix. Keep their layout and proportions. The assembler registers tile edges
to the original, preserves the window and shoreline shapes, and records source
painting hashes in the repaint pack. Run `qa_pack.py` on the finished pack to verify all 152
repainted interiors and their source-aligned borders.
