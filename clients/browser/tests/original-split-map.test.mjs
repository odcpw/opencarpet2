import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';

// Exercise both actual consumers without constructing a WebGL context. The
// independent direct-coordinate reference covers wrap, rotation and cave mask.
test('Original and Tribute share source split-map pixels in outdoor and cave modes', async () => {
  const server = await createServer({ root: fileURLToPath(new URL('..', import.meta.url)), configFile: false,
    server: { middlewareMode: true }, appType: 'custom' });
  try {
    const { OriginalWorldRenderer } = await server.ssrLoadModule('/src/original-world-renderer.ts');
    const { TributeWorldRenderer } = await server.ssrLoadModule('/src/tribute/tribute-world-renderer.ts');
    const sineBytes = new ArrayBuffer(2048 * 4), sine = new DataView(sineBytes);
    for (let i = 0; i < 2048; i++) sine.setInt32(i * 4, Math.round(65536 * Math.sin(i * Math.PI / 1024)), true);
    const types = new Uint8Array(65536), shades = new Uint8Array(65536), angles = new Uint8Array(65536);
    for (let i = 0; i < 65536; i++) { types[i] = (i * 13 + (i >> 8)) & 255; shades[i] = (i + (i >> 5)) & 255; angles[i] = i % 7 === 0 ? 8 : 0; }
    const planes = {types, shades, angles, heights: new Uint8Array(65536), secondary: new Uint8Array(65536)};
    const colors = Uint8Array.from({length: 256}, (_, i) => (i * 17 + 11) & 255);
    const lut = Uint8Array.from({length: 65536}, (_, i) => ((i >> 8) * 3 + i) & 255);
    const divider = 231;
    function expected(camera, cave) {
      const sin = (408 * sine.getInt32((camera.yaw & 2047) * 4, true)) >> 16;
      const cos = (408 * sine.getInt32(((camera.yaw + 512) & 2047) * 4, true)) >> 16;
      const dx = Math.trunc(200 * cos / 191), dy = Math.trunc(200 * sin / 191);
      const originX = camera.x - Math.trunc((191 * dx - 200 * sin) / 2);
      const originY = camera.y - Math.trunc((200 * cos + 191 * dy) / 2);
      const result = new Uint8Array(64000);
      for (let y = 0; y < 200; y++) for (let x = 0; x < 193; x++) {
        const at = y * 320 + x;
        if (x >= 191) { result[at] = divider; continue; }
        const ix = ((originX - y * sin + x * dx) >> 8) & 255;
        const iy = ((originY + y * cos + x * dy) >> 8) & 255;
        const tile = iy * 256 + ix;
        if (!cave || !(angles[tile] & 8)) result[at] = lut[(shades[tile] << 8) | colors[types[tile]]];
      }
      return result;
    }
    for (const cave of [false, true]) for (const camera of [
      {x: 19840, y: 56960, yaw: 0}, {x: 100, y: 65530, yaw: 511},
      {x: 65530, y: 12, yaw: 1024}, {x: 32000, y: 17000, yaw: 1901},
    ]) {
      const common = {planes, mapSine: sine, shadeBytes: lut, mapColors: colors, mapDivider: divider};
      const original = OriginalWorldRenderer.prototype.fullMapTerrain.call({...common, cave}, camera);
      const tribute = TributeWorldRenderer.prototype.fullMapTerrain.call({...common, mapCave: cave}, camera);
      const reference = expected(camera, cave);
      assert.deepEqual(original, reference);
      assert.deepEqual(tribute, reference);
    }
  } finally { await server.close(); }
});
