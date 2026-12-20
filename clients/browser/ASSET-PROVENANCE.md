# Browser vignette asset provenance

The browser vignette contains project-generated art and procedural effects.

## Generated presentation assets

| File | Origin | Intended use |
| --- | --- | --- |
| `public/assets/carpet-texture.png` | OpenAI image generation, 2026-07-24 | Newly generated carpet surface used by the browser prototype |

The generation brief asked for an original golden-hour fantasy archipelago,
an erupting volcano, an ornate flying carpet, and a sparse brass-and-glass HUD.
It did not request or ingest any original Magic Carpet 2 image asset.

All terrain geometry, beacons, vegetation, clouds, smoke, water, particles,
HUD elements, and audio in the runnable scene are generated procedurally by
project code. No owned MC2 DAT/TAB art or original audio is packaged by the
browser build.

## Gatehouse workshop

The gatehouse geometry comes from the workshop recipes. The scenery also loads
a local display pack built from the Modern Level 1 goat, tree, fern, shrub,
rock, and spell jar exports. The pack contains reduced meshes with baked
colors. It is shared by the WebGL and Canvas 2D paths, and stays in the ignored
generated directory.

From this web directory, build the workshop and bake its local art:

```sh
pnpm exec vite build --config gatehouse.vite.config.mjs --outDir ../../private/generated/gatehouse-workshop
uv run --script export-gatehouse-art.py ../../private/generated/browser-level1-assets ../../private/generated/gatehouse-workshop/workshop-art.glb
```

Serve that directory and open `gatehouse.html`. The page selects Canvas 2D
when hardware WebGL is unavailable. Add `?renderer=cpu` to select it explicitly.
