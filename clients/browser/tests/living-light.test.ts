import test from 'node:test';
import assert from 'node:assert/strict';
import { LivingExposure, LivingLight } from '../src/tribute/living-light.ts';

const indices = new Uint8Array(32*1024).fill(1, 25*1024, 26*1024);
const palette = new Uint8Array([96,80,70,255,160,35]);
function scene() {
  const grid = () => new Uint8Array(65536);
  const planes = {heights:grid(), types:grid(), angles:grid(), shades:grid(), secondary:grid().fill(80)};
  return {planes, water:grid()};
}

for (const cave of [false,true]) test('local rebuild matches a full bake across both seams, cave=' + cave, () => {
  const {planes, water} = scene();
  const light = new LivingLight(cave, indices, palette);
  assert.equal(light.update(planes, water), 65536);
  const pixels = light.texture.image.data;
  const first = pixels.slice();
  const revision = light.texture.version;
  assert.equal(light.update(planes, water), 0);
  assert.equal(light.texture.version, revision);
  // Simulate Three's first upload before entering the partial upload path.
  light.texture.onUpdate!(light.texture);
  planes.types[0] = 25;
  planes.heights[0] = 6;
  water[2] = 255;
  if (cave) planes.secondary[1] = 0;
  for (const i of [0,1,2]) light.invalidate(i);
  assert.equal(light.update(planes, water), 384);
  assert.ok(light.texture.updateRanges.length > 0);
  assert.ok(pixels[255*4]! < 255, 'a newly raised wall blocks the sky across the seam');
  assert.ok(pixels[65535*4+1]! > 0, 'the wall bounces light at the opposite corner');
  assert.ok(pixels[255*4+3]! > 0, 'lit windows spill onto the neighbouring ground');
  assert.equal(pixels[2]! > 0, !cave, 'a closed cave column blocks the molten channel');
  const full = new LivingLight(cave, indices, palette);
  full.update(planes, water);
  assert.deepEqual(pixels, full.texture.image.data);
  planes.types[0] = planes.heights[0] = water[2] = 0;
  planes.secondary[1] = 80;
  for (const i of [0,1,2]) light.invalidate(i);
  light.update(planes, water);
  assert.deepEqual(pixels, first, 'removed structures leave no light or shadow');
});

test('indirect window light reaches an off-axis cell by reflection and cannot cross a sealed column', () => {
  const {planes, water} = scene();
  const light = new LivingLight(true,indices,new Uint8Array([240,232,218,255,160,35]));
  planes.types[0]=25;
  light.update(planes,water);
  const pixels=light.texture.image.data;
  const offAxis=258*4+3;
  assert.ok(pixels[offAxis]!>0,'no direct sampling ray joins (0,0) and (2,1)');
  for (const p of [257,259,2,514]) {
    planes.secondary[p]=0;
    light.invalidate(p);
  }
  light.update(planes,water);
  assert.equal(pixels[offAxis],0);
  const full = new LivingLight(true,indices,new Uint8Array([240,232,218,255,160,35]));
  full.update(planes,water);
  assert.deepEqual(pixels,full.texture.image.data);
});

test('view adaptation wraps, freezes on pause and is independent of frame cadence', () => {
  const gain=new LivingExposure(), field=new Uint8Array(256*256*4).fill(255);
  const step=(dt: number) => gain.update(field,0,0,0,[0,0,-1],'day',dt);
  const sun=step(0);
  for (const z of [255,252,249]) field[z*1024]=0;
  assert.equal(step(0),sun);
  const shadow=step(1);
  assert.ok(shadow>sun && shadow<sun+.18);
  gain.reset();
  field.fill(255);
  step(0); field.fill(0);
  for (let i=0;i<60;i++) step(1/60);
  assert.ok(Math.abs(step(0)-shadow)<1e-8);
  gain.reset();
  assert.ok(step(0)>shadow);
});
