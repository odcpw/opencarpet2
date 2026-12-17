import assert from 'node:assert/strict';
import test from 'node:test';
import { paintTerrain, smoothContours } from '../src/local-repaint.ts';
import { packSpriteFrames } from '../src/original-art-pack.ts';

test('local relief stays inside each source tile and preserves the original palette and indices', () => {
  const palette = new Uint8Array(768);
  palette.set([200, 40, 18], 3);
  palette.set([10, 48, 192], 6);
  const tiles = new Uint8Array(2048).fill(1);
  tiles.fill(2, 1024);
  const {tileCount, tileSize, albedoRgba, normalHeightRgba} = paintTerrain(tiles, palette);
  assert.equal(tileCount, 2);
  assert.equal(tileSize, 64);
  const edge = 4 * tileSize ** 2;
  assert.deepEqual([...albedoRgba.slice(edge - 4, edge + 4)], [200,40,18,255,10,48,192,255]);
  assert.deepEqual([...normalHeightRgba!.slice(edge, edge + 3)], [128,128,255]);
  assert.ok(tiles.every((value, i) => value === (i < 1024 ? 1 : 2)));
  tiles[100] = 2;
  const normals = paintTerrain(tiles, palette).normalHeightRgba!;
  assert.ok(normals.some((v, i) => i % 4 < 2 && v !== 128));
  assert.throws(() => paintTerrain(tiles.subarray(1), palette));
});

test('local sprite contours preserve transparency and every frame fits a small texture limit', () => {
  const pixels = new Uint8Array([0,5,0, 5,4,0, 0,0,0]);
  const data = smoothContours(pixels, 3, 3);
  assert.equal(data[0], 0);
  assert.equal(data[14], 5);
  assert.equal(data[20], 4);
  assert.equal(data[21], 0);
  assert.deepEqual(new Set(data), new Set(pixels));
  const source = {map_type: 2, terrain: {count: 0, indices: {offset: 0, length: 0}},
    tmaps: [{selector: 33, width: 3, height: 3, frames: [{}, {}]}]};
  const rows = [0,1].map(ordinal => ({selector: 33, ordinal, width: 6, height: 6, data, x: 0, y: 0}));
  const atlas = packSpriteFrames(rows, 2, source, 6);
  assert.equal(atlas.selectors['33']!.length, 2);
  assert.equal(atlas.selectors['33']![1]!.width, 3);
  assert.ok(atlas.spriteHeight <= 6);
  assert.throws(() => smoothContours(pixels, 4, 3));
});
