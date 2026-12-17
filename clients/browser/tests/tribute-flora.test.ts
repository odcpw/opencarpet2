import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import test from 'node:test';
import { InstancedMesh, Matrix4, Vector3 } from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes } from '../src/original-world-data.ts';
import { ATMOSPHERE_PRESETS } from '../src/tribute/atmosphere.ts';
import { WindField } from '../src/tribute/wind.ts';

// The browser's bundler resolves this source import without an extension.
const hook = registerHooks({ resolve(specifier, context, next) {
  return next(specifier === '../original-world-data' ? specifier + '.ts' : specifier, context);
} });
const { TributeFlora } = await import('../src/tribute/flora.ts');
hook.deregister();

const palette = ATMOSPHERE_PRESETS.arabian_nights.biomes.day;
const index = (x: number, z: number) => (z & 255) * 256 + (x & 255);

function meadow(): TerrainPlanes {
  return {
    heights: new Uint8Array(65536).fill(4),
    types: new Uint8Array(65536).fill(3),
    angles: new Uint8Array(65536),
    shades: new Uint8Array(65536),
    secondary: new Uint8Array(65536),
  };
}

function instances(flora: InstanceType<typeof TributeFlora>) {
  const matrix = new Matrix4();
  return flora.group.children.flatMap(mesh => {
    assert.ok(mesh instanceof InstancedMesh);
    const styles = mesh.geometry.getAttribute('tuftStyle');
    return Array.from({ length: mesh.count }, (_, i) => {
      mesh.getMatrixAt(i, matrix);
      const root = new Vector3().setFromMatrixPosition(matrix).add(flora.group.position);
      return { root, style: styles ? styles.getX(i) : 'rock', matrix: matrix.elements.slice() };
    });
  });
}

test('scatter repeats across visits, preserves seam placement, and only uploads on sector or terrain changes', () => {
  const flora = new TributeFlora();
  const wind = new WindField();
  const planes = meadow();
  const camera = new Vector3(1023, 6, 1023);
  flora.updateTerrain(planes, 0);
  flora.update(0, camera, palette, wind, 'day');
  const initial = instances(flora);
  assert.ok(initial.length > 100);
  const buffers = flora.group.children.map(child => {
    assert.ok(child instanceof InstancedMesh);
    return child.instanceMatrix;
  });
  const versions = buffers.map(buffer => buffer.version);

  flora.updateTerrain(planes, 0);
  flora.update(1, camera.clone().addScalar(-1), palette, wind, 'day');
  assert.deepEqual(buffers.map(buffer => buffer.version), versions);
  assert.deepEqual(instances(flora), initial);

  // Compare the shared near field on both axes of the torus.
  const nearSeam = (points: ReturnType<typeof instances>) => points.flatMap(({ root, style, matrix }) => {
    const x = wrappedDelta(root.x, 0), z = wrappedDelta(root.z, 0);
    return Math.hypot(x, z) < 16 ? [{ x, z, y: root.y, style, orientation: matrix.slice(0, 12) }] : [];
  });
  camera.set(1, 6, 1);
  flora.update(2, camera, palette, wind, 'day');
  const shared = nearSeam(initial);
  assert.ok(shared.length > 10);
  const moved = nearSeam(instances(flora));
  assert.equal(moved.length, shared.length);
  for (const [i, before] of shared.entries()) {
    const after = moved[i]!;
    // Translations are Float32 offsets from different sector origins.
    assert.ok(Math.hypot(before.x - after.x, before.z - after.z) < 2e-6);
    assert.equal(after.y, before.y);
    assert.equal(after.style, before.style);
    assert.deepEqual(after.orientation, before.orientation);
  }
  assert.ok(buffers.every((buffer, i) => buffer.version > versions[i]!));

  flora.update(3, camera.set(1023, 6, 1023), palette, wind, 'day');
  assert.deepEqual(instances(flora), initial);
  const raised = { ...planes, heights: new Uint8Array(65536).fill(6) };
  flora.updateTerrain(raised, 0);
  flora.update(4, camera, palette, wind, 'day');
  const revised = instances(flora);
  assert.ok(revised.length > 100 && revised.every(({ root }) => root.y === 3));
  flora.dispose();
});

test('liquid tiles, submerged ground, and raised pads and steep cliffs stay clear of scatter', () => {
  const flora = new TributeFlora();
  const planes = meadow();
  const wetTiles = new Set<number>();
  const submerged = new Set<number>();
  const cliffs = new Set<number>();
  const pads = new Set<number>();
  for (let z = 1; z < 12; z++) for (let x = 1; x < 24; x++) {
    const tile = index(x, z);
    wetTiles.add(tile);
    if (x < 6) planes.types[tile] = 0;
    else if (x < 12) planes.types[tile] = 35; // Reflective transition above the water plane.
    else if (x < 18) planes.types[tile] = 9; // Lava/water material from the source shadow table.
    else planes.angles[tile] = 8;
  }
  for (let z = 13; z <= 19; z++) for (let x = 1; x <= 11; x++) {
    planes.heights[index(x, z)] = 0;
    if (x < 11 && z < 19) submerged.add(index(x, z));
  }
  for (let z = 13; z <= 21; z++) for (let x = 13; x <= 24; x++) {
    planes.heights[index(x, z)] = x % 2 === 0 ? 18 : 4;
    if (x < 24 && z < 21) cliffs.add(index(x, z));
  }
  for (let z = 23; z < 28; z += 3) for (let x = 3; x < 24; x += 3) {
    pads.add(index(x, z));
    for (let dz = 0; dz < 2; dz++) for (let dx = 0; dx < 2; dx++) {
      planes.heights[index(x + dx, z + dz)] = 16;
    }
  }
  const camera = new Vector3(48, 10, 44), wind = new WindField();
  flora.updateTerrain(meadow(), 0);
  flora.update(0, camera, palette, wind, 'day');
  const cellOf = (root: Vector3) => index(Math.floor(root.x / 4), Math.floor(root.z / 4));
  assert.ok(instances(flora).some(({ root }) => pads.has(cellOf(root))));

  flora.updateTerrain(planes, 0);
  flora.update(1, camera, palette, wind, 'day');
  let foliage = 0;
  for (const { root, style } of instances(flora)) {
    const tile = cellOf(root);
    assert.equal(wetTiles.has(tile) || submerged.has(tile) || pads.has(tile), false);
    assert.ok(root.y > 0.24);
    assert.ok(Math.abs(root.y - terrainHeight(planes, root.x, root.z)) < 1e-5);
    assert.equal(cliffs.has(tile), false);
    assert.notEqual(style, 'rock');
    foliage++;
  }
  assert.ok(foliage > 100);
  flora.dispose();
});

test('a dry shore across the seam grows reeds, dry tiles grow scrub, and caves hide the batches', () => {
  const flora = new TributeFlora();
  const planes = meadow();
  for (let z = 0; z < 256; z++) {
    planes.types[index(255, z)] = 0;
    for (let x = 3; x < 10; x++) planes.types[index(x, z)] = x < 5 ? 4 : x < 8 ? 5 : 48;
  }
  const camera = new Vector3(1, 7, 32), wind = new WindField();
  flora.updateTerrain(planes, 1);
  flora.update(0, camera, palette, wind, 'day');
  let reeds = 0, scrub = 0, pebbles = 0, meadowTufts = 0;
  for (const { root, style } of instances(flora)) {
    const x = Math.floor(root.x / 4) & 255;
    if (style === 2) {
      assert.ok(x === 0 || x === 254);
      reeds++;
    }
    if (x >= 3 && x < 10) {
      if (style === 'rock') pebbles++;
      else {
        assert.equal(style, 1);
        scrub++;
      }
    } else if (x >= 10 && x < 17 && style !== 'rock') meadowTufts++;
  }
  assert.ok(reeds > 10 && scrub > 10 && pebbles === 0);
  assert.ok(meadowTufts > scrub * 2);
  assert.equal(flora.group.visible, true);
  flora.updateTerrain(planes, 2);
  flora.update(1, camera, palette, wind, 'day');
  assert.equal(flora.group.visible, false);
  flora.dispose();
});
