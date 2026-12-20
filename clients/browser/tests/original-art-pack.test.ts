import assert from 'node:assert/strict';
import test from 'node:test';
import {
  AssetProgressTracker,
  decodePngRgba,
  loadVisualPack,
  sha256HexSync,
  sliceTileGridToArray,
  type AssetProgressSnapshot,
} from '../src/original-art-pack.ts';

function buildSheetRgba(cols: number, rows: number, tileSize: number, tileCount: number): Uint8Array {
  const sheetWidth = cols * tileSize;
  const sheetHeight = rows * tileSize;
  const rgba = new Uint8Array(sheetWidth * sheetHeight * 4);
  for (let tile = 0; tile < tileCount; tile++) {
    const col = tile % cols;
    const row = Math.floor(tile / cols);
    for (let y = 0; y < tileSize; y++) {
      for (let x = 0; x < tileSize; x++) {
        const off = ((row * tileSize + y) * sheetWidth + (col * tileSize + x)) * 4;
        rgba[off] = tile;          // R encodes tile index
        rgba[off + 1] = x;         // G encodes X within tile (left=0)
        rgba[off + 2] = y;         // B encodes Y within tile (top=0, bottom=tileSize-1)
        rgba[off + 3] = 200 + (y & 1) * 55; // A encodes non-255 alpha to verify unpremultiplied preservation
      }
    }
  }
  // Poison unused trailing slots (tileCount .. cols*rows - 1) to ensure they are ignored.
  for (let tile = tileCount; tile < cols * rows; tile++) {
    const col = tile % cols;
    const row = Math.floor(tile / cols);
    const off = (row * tileSize * sheetWidth + col * tileSize) * 4;
    rgba[off] = 0xff;
    rgba[off + 3] = 0xff;
  }
  return rgba;
}

function encodeTestImage(width: number, height: number, rgba: Uint8Array): Uint8Array {
  const out = new Uint8Array(8 + rgba.length);
  const view = new DataView(out.buffer);
  view.setUint32(0, width, true);
  view.setUint32(4, height, true);
  out.set(rgba, 8);
  return out;
}

function withMockBrowserDecoders(
  fn: (calls: { bitmapOptions: ImageBitmapOptions[]; closed: number; usedFallbackCanvas: boolean }) => Promise<void>,
  useFallbackCanvas = false,
): Promise<void> {
  const prevFetch = globalThis.fetch;
  const prevCreateImageBitmap = globalThis.createImageBitmap;
  const prevOffscreenCanvas = globalThis.OffscreenCanvas;
  const prevDocument = (globalThis as { document?: unknown }).document;
  const calls = { bitmapOptions: [] as ImageBitmapOptions[], closed: 0, usedFallbackCanvas: false };

  (globalThis as { createImageBitmap: unknown }).createImageBitmap = async (
    blob: Blob,
    options?: ImageBitmapOptions,
  ) => {
    calls.bitmapOptions.push(options ?? {});
    const buf = new Uint8Array(await blob.arrayBuffer());
    const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
    const width = view.getUint32(0, true);
    const height = view.getUint32(4, true);
    const rgba = buf.slice(8);
    return {
      width,
      height,
      _rgba: rgba,
      close() {
        calls.closed++;
      },
    };
  };

  const makeContext = (w: number, h: number) => {
    let buffer = new Uint8ClampedArray(w * h * 4);
    return {
      globalCompositeOperation: 'source-over',
      drawImage(bitmap: { _rgba: Uint8Array }) {
        buffer = new Uint8ClampedArray(bitmap._rgba);
      },
      getImageData(sx: number, sy: number, sw: number, sh: number) {
        assert.equal(sx, 0);
        assert.equal(sy, 0);
        assert.equal(sw, w);
        assert.equal(sh, h);
        return { data: buffer };
      },
    };
  };

  if (useFallbackCanvas) {
    (globalThis as { OffscreenCanvas?: unknown }).OffscreenCanvas = undefined;
    (globalThis as { document?: unknown }).document = {
      createElement(tag: string) {
        assert.equal(tag, 'canvas');
        calls.usedFallbackCanvas = true;
        const canvas = {
          width: 0,
          height: 0,
          getContext(kind: string) {
            assert.equal(kind, '2d');
            return makeContext(canvas.width, canvas.height);
          },
        };
        return canvas;
      },
    };
  } else {
    (globalThis as { OffscreenCanvas: unknown }).OffscreenCanvas = class {
      width: number;
      height: number;
      constructor(width: number, height: number) {
        this.width = width;
        this.height = height;
      }
      getContext(kind: string) {
        assert.equal(kind, '2d');
        return makeContext(this.width, this.height);
      }
    };
  }

  return fn(calls).finally(() => {
    globalThis.fetch = prevFetch;
    (globalThis as { createImageBitmap: unknown }).createImageBitmap = prevCreateImageBitmap;
    (globalThis as { OffscreenCanvas: unknown }).OffscreenCanvas = prevOffscreenCanvas;
    (globalThis as { document?: unknown }).document = prevDocument;
  });
}

test('sliceTileGridToArray extracts 152 tiles from 16x10 grid in top-down slice-contiguous layout', () => {
  const tileSize = 4;
  const cols = 16;
  const rows = 10;
  const tileCount = 152;
  const sheet = buildSheetRgba(cols, rows, tileSize, tileCount);

  const sliced = sliceTileGridToArray(sheet, cols * tileSize, rows * tileSize, tileSize, tileCount);
  assert.equal(sliced.length, tileCount * tileSize * tileSize * 4);

  const tileStride = tileSize * tileSize * 4;
  for (const tile of [0, 1, 15, 16, 31, 148, 151]) {
    // Top-left pixel of tile (y=0, x=0) matches top row of indexed.u8
    const topLeft = tile * tileStride;
    assert.deepEqual([...sliced.subarray(topLeft, topLeft + 4)], [tile, 0, 0, 200]);

    // Top-right pixel (y=0, x=tileSize-1)
    const topRight = tile * tileStride + (tileSize - 1) * 4;
    assert.deepEqual([...sliced.subarray(topRight, topRight + 4)], [tile, tileSize - 1, 0, 200]);

    // Bottom-right pixel (y=tileSize-1, x=tileSize-1) verifies top-down Y orientation (no flip)
    const bottomRight = tile * tileStride + ((tileSize - 1) * tileSize + (tileSize - 1)) * 4;
    assert.deepEqual(
      [...sliced.subarray(bottomRight, bottomRight + 4)],
      [tile, tileSize - 1, tileSize - 1, 255],
    );
  }
});

test('sliceTileGridToArray validates dimensions, buffer length, and capacity', () => {
  const valid = new Uint8Array(64 * 40 * 4);
  assert.throws(() => sliceTileGridToArray(valid, 63, 40, 4, 152), /multiples of tileSize/);
  assert.throws(() => sliceTileGridToArray(valid, 64, 41, 4, 152), /multiples of tileSize/);
  assert.throws(() => sliceTileGridToArray(valid.subarray(0, 100), 64, 40, 4, 152), /RGBA buffer size/);
  assert.throws(() => sliceTileGridToArray(valid, 64, 40, 4, 161), /cannot hold 161 tiles/);
  assert.throws(() => sliceTileGridToArray(valid, 64, 40, 0, 1), /Invalid tile grid parameters/);
  assert.throws(() => sliceTileGridToArray(valid, 64, 40, 4, 0), /Invalid tile grid parameters/);
});

test('decodePngRgba decodes unpremultiplied RGBA via OffscreenCanvas and document canvas fallback', async () => {
  const pixels = new Uint8Array([
    128, 255, 0, 0,   // normal with height=0 must stay unpremultiplied
    64, 128, 255, 77,
  ]);
  const encoded = encodeTestImage(2, 1, pixels);

  await withMockBrowserDecoders(async calls => {
    const decoded = await decodePngRgba(encoded);
    assert.equal(decoded.width, 2);
    assert.equal(decoded.height, 1);
    assert.deepEqual([...decoded.rgba], [...pixels]);
    assert.equal(calls.closed, 1);
    assert.deepEqual(calls.bitmapOptions[0], { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });
  }, false);

  await withMockBrowserDecoders(async calls => {
    const decoded = await decodePngRgba(encoded);
    assert.equal(calls.usedFallbackCanvas, true);
    assert.equal(calls.closed, 1);
    assert.deepEqual([...decoded.rgba], [...pixels]);
  }, true);
});

function createVisualPackFixture(options: {
  mapType?: number;
  includeSky?: boolean;
  includeNormalHeight?: boolean;
  includeEmissive?: boolean;
  includeSkyAlbedo?: boolean;
  includeTerrainPbr?: boolean;
  tamperAlbedoHash?: boolean;
}) {
  const tileCount = 152;
  const rawTerrain = new Uint8Array(tileCount * 32 * 32);
  for (let i = 0; i < rawTerrain.length; i++) rawTerrain[i] = i & 0xff;
  const rawTerrainHash = sha256HexSync(rawTerrain);

  const hdIndexed = new Uint8Array(tileCount * 64 * 64);
  for (let i = 0; i < tileCount; i++) hdIndexed[i * 64 * 64] = i;

  const tmapHeader = new Uint8Array(12);
  tmapHeader.set([0x4d, 0x43, 0x32, 0x48, 0x44, 0x57, 0x32, 0x00]); // MC2HDW2\0

  const skyIndexed = new Uint8Array(256 * 256).fill(42);
  const pbrTileSize = 4; // 16x10 grid of 4x4 = 64x40 (lightweight unit fixture)
  const albedoSheet = buildSheetRgba(16, 10, pbrTileSize, tileCount);
  const normalSheet = buildSheetRgba(16, 10, pbrTileSize, tileCount).map((v, idx) => (idx % 4 === 3 ? (v ^ 0x55) : v));
  const emissiveSheet = buildSheetRgba(16, 10, pbrTileSize, tileCount).map((v, idx) => (idx % 4 === 0 ? (v ^ 0x0f) : v));
  const skyAlbedoRgba = new Uint8Array(256 * 256 * 4);
  skyAlbedoRgba.set([10, 20, 30, 255], 0);
  skyAlbedoRgba.set([40, 50, 60, 255], (256 * 256 - 1) * 4);

  const albedoPng = encodeTestImage(64, 40, albedoSheet);
  const normalPng = encodeTestImage(64, 40, normalSheet);
  const emissivePng = encodeTestImage(64, 40, emissiveSheet);
  const skyAlbedoPng = encodeTestImage(256, 256, skyAlbedoRgba);

  const mapType = options.mapType ?? 0;
  const terrainBankName = mapType === 2 ? 'BL32C0-0' : mapType === 1 ? 'BL32N0-0' : 'BLOCK32';
  const tmapBankName = mapType === 2 ? 'TMAPS2-0' : mapType === 1 ? 'TMAPS1-0' : 'TMAPS0-0';
  const skyBankName = mapType === 0 ? 'SKYD0-0' : 'SKYN0-0';

  const terrainBank: Record<string, unknown> = {
    indexed: { path: `terrain/${terrainBankName}/indexed.u8`, sha256: sha256HexSync(hdIndexed), tile_size: 64 },
  };
  if (options.includeTerrainPbr !== false) {
    const albedoHash = sha256HexSync(albedoPng);
    terrainBank.albedo = {
      path: `terrain/${terrainBankName}/albedo.png`,
      sha256: options.tamperAlbedoHash ? '0'.repeat(64) : albedoHash,
    };
    if (options.includeNormalHeight !== false) {
      terrainBank.normal_height = { path: `terrain/${terrainBankName}/normal_height.png`, sha256: sha256HexSync(normalPng) };
    }
    if (options.includeEmissive !== false) {
      terrainBank.emissive = { path: `terrain/${terrainBankName}/emissive.png`, sha256: sha256HexSync(emissivePng) };
    }
  }

  const skyBank: Record<string, unknown> = {
    indexed: { path: `sky/${skyBankName}/indexed.u8`, sha256: sha256HexSync(skyIndexed), tile_size: 128 },
  };
  if (options.includeSkyAlbedo !== false) {
    skyBank.albedo = { path: `sky/${skyBankName}/albedo.png`, sha256: sha256HexSync(skyAlbedoPng) };
  }

  const packJson = {
    schema: 'carpet-visual-pack/v2',
    banks: {
      terrain: { [terrainBankName]: terrainBank },
      tmap: { [tmapBankName]: { indexed: { path: `tmap/${tmapBankName}/indexed.bin`, sha256: sha256HexSync(tmapHeader), tile_size: 128 } } },
      sky: { [skyBankName]: skyBank },
    },
  };
  const provenanceJson = {
    terrain_source_sha256: { [terrainBankName]: rawTerrainHash },
  };

  const files = new Map<string, Uint8Array>([
    [`terrain/${terrainBankName}/indexed.u8`, hdIndexed],
    [`terrain/${terrainBankName}/albedo.png`, albedoPng],
    [`terrain/${terrainBankName}/normal_height.png`, normalPng],
    [`terrain/${terrainBankName}/emissive.png`, emissivePng],
    [`tmap/${tmapBankName}/indexed.bin`, tmapHeader],
    [`sky/${skyBankName}/indexed.u8`, skyIndexed],
    [`sky/${skyBankName}/albedo.png`, skyAlbedoPng],
  ]);

  const world = {
    map_type: mapType,
    sky: options.includeSky === false ? null : { offset: 0, length: 65536 },
    terrain: { indices: { offset: 0, length: rawTerrain.length }, count: tileCount },
    tmaps: [],
  };

  return { world, rawTerrain, packJson, provenanceJson, files, albedoSheet, normalSheet, emissiveSheet, skyAlbedoRgba };
}

test('loadVisualPack loads terrain PBR layers and sky albedo with SHA-256 verification and progress tracking', async () => {
  const fixture = createVisualPackFixture({});
  const requestedUrls: string[] = [];
  const snapshots: AssetProgressSnapshot[] = [];
  const tracker = new AssetProgressTracker(snap => snapshots.push(snap));

  await withMockBrowserDecoders(async () => {
    globalThis.fetch = async input => {
      const url = String(input);
      requestedUrls.push(url);
      if (url === '/assets/visual-pack/pack.json') {
        return new Response(JSON.stringify(fixture.packJson), { status: 200 });
      }
      if (url === '/assets/visual-pack/provenance.json') {
        return new Response(JSON.stringify(fixture.provenanceJson), { status: 200 });
      }
      const cleanPath = url.replace('/assets/visual-pack/', '').split('?')[0]!;
      const bytes = fixture.files.get(cleanPath);
      if (!bytes) return new Response(null, { status: 404 });
      return new Response(bytes as Uint8Array<ArrayBuffer>, {
        status: 200,
        headers: { 'Content-Length': String(bytes.length) },
      });
    };

    const art = await loadVisualPack(fixture.world, fixture.rawTerrain, 4096, tracker);
    assert.ok(art);
    assert.equal(art.tileSize, 64);
    assert.ok(art.terrainPbr);
    assert.equal(art.terrainPbr.tileSize, 4);
    assert.equal(art.terrainPbr.tileCount, 152);
    assert.equal(art.terrainPbr.albedoRgba.length, 152 * 4 * 4 * 4);
    assert.ok(art.terrainPbr.normalHeightRgba);
    assert.equal(art.terrainPbr.normalHeightRgba.length, 152 * 4 * 4 * 4);
    assert.ok(art.terrainPbr.emissiveRgba);
    assert.equal(art.terrainPbr.emissiveRgba.length, 152 * 4 * 4 * 4);

    // Verify tile 151 bottom-right pixel matches sheet top-down orientation
    const stride = 4 * 4 * 4;
    const p151 = 151 * stride + (3 * 4 + 3) * 4;
    assert.deepEqual([...art.terrainPbr.albedoRgba.subarray(p151, p151 + 4)], [151, 3, 3, 255]);
    assert.equal(art.terrainPbr.normalHeightRgba[p151 + 3], 255 ^ 0x55);
    assert.equal(art.terrainPbr.emissiveRgba[p151], 151 ^ 0x0f);

    assert.ok(art.skyPbr);
    assert.equal(art.skyPbr.size, 256);
    assert.deepEqual([...art.skyPbr.albedoRgba.subarray(0, 4)], [10, 20, 30, 255]);

    // Verify ?v=<sha256-prefix> cache-busting query string on PBR PNG fetches
    assert.ok(requestedUrls.some(u => u.includes('terrain/BLOCK32/albedo.png?v=')));
    assert.ok(requestedUrls.some(u => u.includes('terrain/BLOCK32/normal_height.png?v=')));
    assert.ok(requestedUrls.some(u => u.includes('terrain/BLOCK32/emissive.png?v=')));
    assert.ok(requestedUrls.some(u => u.includes('sky/SKYD0-0/albedo.png?v=')));

    // Verify progress tracker reported non-zero loaded/total bytes
    const last = snapshots.at(-1);
    assert.ok(last && last.loadedBytes > 0 && last.totalBytes >= last.loadedBytes);
  });
});

test('loadVisualPack leaves missing optional PBR layers undefined and supports legacy indexed-only packs', async () => {
  const partial = createVisualPackFixture({
    includeNormalHeight: false,
    includeEmissive: false,
    includeSkyAlbedo: false,
  });

  await withMockBrowserDecoders(async () => {
    globalThis.fetch = async input => {
      const url = String(input);
      if (url === '/assets/visual-pack/pack.json') return new Response(JSON.stringify(partial.packJson), { status: 200 });
      if (url === '/assets/visual-pack/provenance.json') return new Response(JSON.stringify(partial.provenanceJson), { status: 200 });
      const cleanPath = url.replace('/assets/visual-pack/', '').split('?')[0]!;
      const bytes = partial.files.get(cleanPath);
      return bytes ? new Response(bytes as Uint8Array<ArrayBuffer>, { status: 200 }) : new Response(null, { status: 404 });
    };

    const art = await loadVisualPack(partial.world, partial.rawTerrain, 4096);
    assert.ok(art);
    assert.ok(art.terrainPbr);
    assert.equal(art.terrainPbr.normalHeightRgba, undefined);
    assert.equal(art.terrainPbr.emissiveRgba, undefined);
    assert.equal(art.skyPbr, undefined);
  });

  const indexedOnly = createVisualPackFixture({ includeTerrainPbr: false, includeSkyAlbedo: false });
  await withMockBrowserDecoders(async () => {
    globalThis.fetch = async input => {
      const url = String(input);
      if (url === '/assets/visual-pack/pack.json') return new Response(JSON.stringify(indexedOnly.packJson), { status: 200 });
      if (url === '/assets/visual-pack/provenance.json') return new Response(JSON.stringify(indexedOnly.provenanceJson), { status: 200 });
      const cleanPath = url.replace('/assets/visual-pack/', '').split('?')[0]!;
      const bytes = indexedOnly.files.get(cleanPath);
      return bytes ? new Response(bytes as Uint8Array<ArrayBuffer>, { status: 200 }) : new Response(null, { status: 404 });
    };

    const art = await loadVisualPack(indexedOnly.world, indexedOnly.rawTerrain, 4096);
    assert.ok(art);
    assert.equal(art.terrainPbr, undefined);
    assert.equal(art.skyPbr, undefined);
  });
});

test('loadVisualPack rejects SHA-256 mismatch on PBR layers, handles cave worlds, and returns undefined on 404', async () => {
  const tampered = createVisualPackFixture({ tamperAlbedoHash: true });
  await withMockBrowserDecoders(async () => {
    globalThis.fetch = async input => {
      const url = String(input);
      if (url === '/assets/visual-pack/pack.json') return new Response(JSON.stringify(tampered.packJson), { status: 200 });
      if (url === '/assets/visual-pack/provenance.json') return new Response(JSON.stringify(tampered.provenanceJson), { status: 200 });
      const cleanPath = url.replace('/assets/visual-pack/', '').split('?')[0]!;
      const bytes = tampered.files.get(cleanPath);
      return bytes ? new Response(bytes as Uint8Array<ArrayBuffer>, { status: 200 }) : new Response(null, { status: 404 });
    };

    await assert.rejects(() => loadVisualPack(tampered.world, tampered.rawTerrain, 4096), /hash mismatch/);
  });

  const cave = createVisualPackFixture({ mapType: 2, includeSky: false });
  const bank = 'TMAPS2-0';
  const albedo = cave.files.get('terrain/BL32C0-0/albedo.png')!;
  const path = 'tmap/' + bank + '/albedo.png';
  cave.files.set(path, albedo);
  Object.assign(cave.packJson.banks.tmap[bank]!, { albedo: { path, sha256: sha256HexSync(albedo) } });
  Object.assign(cave.provenanceJson, { sprite_atlas: { [bank]: [] } });
  await withMockBrowserDecoders(async () => {
    const requested: string[] = [];
    globalThis.fetch = async input => {
      const url = String(input);
      requested.push(url);
      if (url === '/assets/visual-pack/pack.json') return new Response(JSON.stringify(cave.packJson), { status: 200 });
      if (url === '/assets/visual-pack/provenance.json') return new Response(JSON.stringify(cave.provenanceJson), { status: 200 });
      const cleanPath = url.replace('/assets/visual-pack/', '').split('?')[0]!;
      const bytes = cave.files.get(cleanPath);
      return bytes ? new Response(bytes as Uint8Array<ArrayBuffer>, { status: 200 }) : new Response(null, { status: 404 });
    };

    const art = await loadVisualPack(cave.world, cave.rawTerrain, 4096);
    assert.ok(art);
    assert.ok(art.terrainPbr);
    assert.equal(art.sky, undefined);
    assert.equal(art.skyPbr, undefined);

    requested.length = 0;
    const living = await loadVisualPack(cave.world, cave.rawTerrain, 4096, undefined,
      { livingWorld: true, sourceBillboards: true });
    assert.ok(living?.terrainPbr);
    assert.equal(requested.some(url => url.includes('/tmap/')), false);
    await loadVisualPack(cave.world, cave.rawTerrain, 4096, undefined, { livingWorld: true });
    assert.ok(requested.some(url => url.includes(path)));
  });

  await withMockBrowserDecoders(async () => {
    globalThis.fetch = async () => new Response(null, { status: 404 });
    const art = await loadVisualPack(cave.world, cave.rawTerrain, 4096);
    assert.equal(art, undefined);
  });
});
