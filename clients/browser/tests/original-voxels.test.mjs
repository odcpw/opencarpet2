import { registerHooks } from 'node:module';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import * as THREE from 'three';

registerHooks({ resolve(specifier, context, next) {
  if (specifier === './voxel-mesh' || specifier === './voxel-removal-faces') specifier += '.ts';
  return next(specifier, context);
} });
const { OriginalVoxels } = await import('../src/original-voxels.ts');
const { removedBoundaryFaces } = await import('../src/voxel-removal-faces.ts');

const ground = { kind: 0, slot: 0, origin_x: 64, origin_y: 128, origin_z: 0, cell_size: 64,
  dimensions: [3, 3, 3], terrain_columns: Array(9).fill(3), building_bytes: [] };
const house = { kind: 1, slot: 38, origin_x: 128, origin_y: 256, origin_z: 64, cell_size: 64,
  dimensions: [3, 3, 3], terrain_columns: [], building_bytes: [255, 255, 255, 7] };
const cell = (kind, slot, x, y, z) => ({ kind, slot, x, y, z });

test('only exposes faces on surviving cells next to removed occupied cells', () => {
  for (const volume of [ground, house]) {
    const center = cell(volume.kind, volume.slot, 1, 1, 1);
    const single = removedBoundaryFaces(volume, [center, center]);
    assert.equal(single.positions.length, 6 * 6 * 3);
    assert.equal(single.normals.length, single.positions.length);
    assert.equal(new Set(Array.from({ length: single.normals.length / 3 }, (_, n) =>
      single.normals.slice(n * 3, n * 3 + 3).join(','))).size, 6);
    const two = removedBoundaryFaces(volume, [center, cell(volume.kind, volume.slot, 2, 1, 1)]);
    assert.equal(two.positions.length, 9 * 6 * 3); // One removed cell touches the volume edge.
    assert.equal(removedBoundaryFaces(volume, [cell(volume.kind, volume.slot, 9, 9, 9)]).positions.length, 0);
  }
  const sparse = { ...house, building_bytes: [0, 0, 0, 0] };
  assert.equal(removedBoundaryFaces(sparse, [cell(1, 38, 1, 1, 1)]).positions.length, 0);
});

test('keeps the authored facade, reuses unchanged interiors, wraps and refreshes borrowed materials', () => {
  const borrowed = new THREE.MeshBasicMaterial(); let built = 0;
  const factory = (_volume, _removed, faces) => {
    built++;
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(faces.positions, 3));
    geometry.setAttribute('normal', new THREE.Float32BufferAttribute(faces.normals, 3));
    return { geometry, material: borrowed };
  };
  const projection = { world_generation: '1', revision: '0', content_hash: 'a', base_hash: 'b',
    volumes: [ground, house], removed: [] };
  const voxels = new OriginalVoxels(undefined, factory);
  voxels.setGroundVisible(false);
  voxels.wrapTo(new THREE.Vector3(1025, 0, -1022));
  voxels.apply(projection);
  assert.equal(voxels.group.children.length, 0);
  assert.equal(voxels.terrainBounds, null);
  assert.equal(voxels.replacedEntities.size, 0);

  const groundCell = cell(0, 0, 1, 1, 1), houseCell = cell(1, 38, 1, 1, 1);
  voxels.apply({ ...projection, revision: '1', content_hash: 'c', removed: [groundCell, houseCell] });
  assert.equal(voxels.group.children.length, 2);
  assert.equal(built, 2);
  const terrain = voxels.group.children[0];
  assert.equal(terrain.visible, false);
  for (const mesh of voxels.group.children) assert.deepEqual(mesh.position.toArray(), [1024, 0, -1024]);
  assert.equal(voxels.replacedEntities.size, 0);

  voxels.apply({ ...projection, revision: '2', content_hash: 'd',
    removed: [groundCell, houseCell, cell(1, 38, 2, 1, 1)] });
  assert.equal(voxels.group.children[0], terrain);
  assert.equal(built, 3);
  voxels.refreshTerrain();
  assert.equal(built, 5);
  assert.equal(voxels.group.children[0].visible, false);
  voxels.setGroundVisible(true);
  assert.equal(voxels.group.children[0].visible, true);
  voxels.clear();
  assert.equal(voxels.group.children.length, 0);
  voxels.dispose();
  borrowed.dispose();
});
