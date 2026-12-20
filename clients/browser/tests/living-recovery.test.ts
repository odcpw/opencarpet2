import { strict as assert } from 'node:assert';
import test from 'node:test';
import * as THREE from 'three';
import { releaseFlightBuffers } from '../src/tribute/living-recovery.ts';

test('lost GL buffers detach once across hidden and instanced draws without losing the current scene', () => {
  const world = new THREE.Scene(), hud = new THREE.Scene();
  const plane = new THREE.PlaneGeometry(), lookup = new THREE.DataTexture(new Uint8Array([12,24,36,255]),1,1);
  const material = new THREE.ShaderMaterial({ uniforms:{a:{value:lookup},b:{value:lookup}} });
  const fleet = new THREE.InstancedMesh(plane, material, 2);
  fleet.visible = false;
  const sprite = new THREE.Mesh(plane, [material,material]);
  world.add(fleet);
  hud.add(sprite);
  const calls = new Map();
  for (const object of [lookup, fleet, material, plane]) {
    object.addEventListener('dispose', () => calls.set(object, (calls.get(object) ?? 0)+1));
  }
  const vertices = plane.getAttribute('position').array;
  const pixels = lookup.image.data;
  releaseFlightBuffers(world,hud);
  assert.deepEqual([...calls.values()], [1,1,1,1]);
  assert.equal(world.children[0], fleet);
  assert.equal(hud.children[0], sprite);
  assert.equal(plane.getAttribute('position').array, vertices);
  assert.equal(lookup.image.data, pixels);
  assert.equal(fleet.instanceMatrix.count, 2);
});
