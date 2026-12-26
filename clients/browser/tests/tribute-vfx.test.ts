import { registerHooks } from 'node:module';
import test from 'node:test';
import assert from 'node:assert/strict';
import * as THREE from 'three';
import { ATMOSPHERE_PRESETS, type BiomeId } from '../src/tribute/atmosphere.ts';
import { WindField } from '../src/tribute/wind.ts';
import { terrainHeight, type TerrainPlanes, type WorldFrame, type WorldSprite } from '../src/original-world-data.ts';

// Match Vite's extensionless resolution when loading the browser module directly in Node.
const hook = registerHooks({ resolve(specifier, context, next) {
  return next(/^\.{1,2}\/[\w/-]+$/.test(specifier) ? specifier + '.ts' : specifier, context);
} });
const { BlastField } = await import('../src/tribute/blast-field.ts');
const { TributeVfx } = await import('../src/tribute/vfx.ts');
const { TributeTerrain } = await import('../src/tribute/terrain.ts');
const { SpellEffects } = await import('../src/tribute/spell-effects.ts');
const { SpellLights } = await import('../src/tribute/world-lighting.ts');
hook.deregister();

function sprite(entity: number, renderParameter: number, baseTmap: number, x: number, y: number, z: number): WorldSprite {
  return { entity, source: entity, renderParameter, baseTmap, selector: baseTmap, x: x * 64, y: z * 64, z: y * 64,
    mode: 21, orientation: 0, yaw: 0, height: 100, pixelMode: 2, mirrored: false, controlFlags: 0,
    ownerColor: 0, brightness: 0xffff, drawOrder: 1, depthAdjustment: 0 };
}

function world(tile: number, biome: BiomeId = 'day', liquid?: Uint8Array) {
  const fx = new TributeVfx(true, liquid), wind = new WindField(), eye = new THREE.Vector3(8, 12, 8);
  const plane = () => new Uint8Array(256 * 256);
  const planes: TerrainPlanes = { types: plane().fill(tile), heights: plane(), shades: plane(), secondary: plane(), angles: plane() };
  const mesh = fx.group.children[0] as THREE.Mesh<THREE.InstancedBufferGeometry>;
  const geometry = mesh.geometry, style = geometry.getAttribute('style'), center = geometry.getAttribute('center');
  let time = 0;
  let frame: WorldFrame = { runtimeGeneration: 1n, sessionGeneration: 1n, tick: 0n, sequence: 0n, terrainRevision: 1n,
    sprites: [], staticPalette: true, palette: new Uint8Array(768) };
  function step(dt: number, sprites?: WorldSprite[], session = frame.sessionGeneration) {
    if (sprites) frame = { ...frame, sessionGeneration: session, tick: frame.tick + 1n, sequence: frame.sequence + 1n, sprites };
    time += dt;
    fx.update(dt, time, frame, planes, eye, ATMOSPHERE_PRESETS.arabian_nights.biomes[biome], wind, biome);
  }
  function counts() {
    const kinds = [0, 0, 0, 0];
    for (let i = 0; i < geometry.instanceCount; i++) kinds[style.getX(i)]!++;
    return kinds;
  }
  return { fx, planes, eye, geometry, center, style, step, counts };
}

test('raising castle masonry leaves no scorch and a blast on the lowered terrain does', () => {
  const w = world(4);
  const count = 152, indices = count * 32 * 32;
  const uv = [[0, 1], [1, 1], [0, 0], [1, 0]];
  const manifest = {
    terrain: { count, width: 32, height: 32, indices: { offset: 0, length: indices }, uv_groups: Array(8).fill(uv) },
    palette: { rgb8: { offset: indices, length: 768 }, shade_lut: { offset: indices + 768, length: 65536 } },
  };
  const terrain = new TributeTerrain(ATMOSPHERE_PRESETS.arabian_nights.biomes.day,
    { manifest, blob: new Uint8Array(indices + 768 + 65536) });
  const shore = new THREE.DataTexture();
  try {
    terrain.bindWorldLayers(shore, w.fx.getScorchUniforms());
    const uniforms = terrain.material.uniforms;
    const falloff = uniforms.scorchFalloff.value as THREE.DataTexture;
    const falloffVersion = falloff.version;
    terrain.updatePlanes(w.planes);
    w.step(.03, []);

    const cell = 2 * 256 + 2;
    w.planes.heights.fill(24, cell, cell + 2);
    w.planes.types.fill(8, cell, cell + 2);
    terrain.updatePlanes(w.planes);
    w.step(.03, []);
    assert.equal(terrain.heightTexture.image.data[cell], 24);
    assert.equal(uniforms.scorchCount.value, 0);
    assert.equal(falloff.version, falloffVersion, 'construction leaves the impact texture untouched');
    assert.equal(uniforms.scorchMap, undefined, 'terrain has no tile heat layer');

    w.planes.heights.fill(0, cell, cell + 2);
    w.planes.types.fill(4, cell, cell + 2);
    terrain.updatePlanes(w.planes);
    w.step(.03, []);
    assert.equal(terrain.heightTexture.image.data[cell], 0);
    assert.equal(uniforms.scorchCount.value, 0, 'a height change alone is not evidence of a blast');

    w.step(.03, [sprite(40, 7, 38, 9, 0, 9)]);
    assert.equal(uniforms.scorchCount.value, 1);
    assert.deepEqual([...uniforms.scorchCenters.value.slice(0, 2)], [9, 9]);

    const { data, width, height } = falloff.image;
    assert.equal(falloff.minFilter, THREE.LinearFilter);
    assert.equal(falloff.magFilter, THREE.LinearFilter);
    const middle = width / 2;
    const at = (x: number, z: number) => data[z * width + x];
    assert.equal(at(middle, middle), 255);
    let previous = 255;
    for (let x = middle + 1; x < width; x++) {
      const alpha = at(x, middle);
      assert.ok(alpha <= previous && previous - alpha < 16, 'smooth falloff from the core to the edge');
      assert.equal(at(middle, x), alpha);
      previous = alpha;
    }
    assert.equal(previous, 0);
    // 15.5 and sqrt(2)*10.5 texels from the center should have nearly the same opacity.
    assert.ok(Math.abs(at(middle + 15, middle - 1) - at(middle + 10, middle + 10)) < 10);
    for (const x of [4, width - 5]) for (const z of [4, height - 5]) assert.equal(at(x, z), 0);
    const tone = (uniforms.scorchTone.value as THREE.Color).toArray();
    assert.ok(Math.max(...tone) < .35 && Math.max(...tone) - Math.min(...tone) < .05, 'charcoal is dark and nearly neutral');
  } finally {
    terrain.dispose();
    shore.dispose();
    w.fx.dispose();
  }
});

test('travelling local and distant fireballs leave only tiny short-lived embers', () => {
  for (const [renderParameter, baseTmap] of [[42, 55], [340, 463]]) {
    const w = world(4);
    try {
      const shot = sprite(97, renderParameter!, baseTmap!, 8, 15, 8);
      let sparks = 0;
      for (let i = 0; i < 25; i++) {
        const x = 8 + i * 2;
        w.step(.03, [{ ...shot, x: x * 64 }]);
        const [steam, spray, smoke, embers] = w.counts();
        assert.deepEqual([steam, spray, smoke], [0, 0, 0]);
        sparks += embers!;
        for (let j = 0; j < w.geometry.instanceCount; j++) {
          assert.ok(w.style.getZ(j) < .07, 'a flight ember stays smaller than an impact ember');
          assert.ok(Math.abs(w.center.getX(j) - x) < 5, 'a fast shot leaves no detached plume');
        }
      }
      assert.ok(sparks > 0);
      w.step(.1, []);
      assert.deepEqual(w.counts(), [0, 0, 0, 0]);
      assert.equal(w.fx.getScorchUniforms().scorchCount.value, 0);
    } finally {
      w.fx.dispose();
    }
  }
});

test('fireballs from one caster emit separate trails on consecutive and alternate ticks', () => {
  const w = world(4);
  const shot = (entity: number, x: number) => ({ ...sprite(entity, 42, 55, x, 15, 8), source: 27 });
  try {
    w.step(.02, [shot(100, 24)]);
    w.step(.02, [shot(100, 26), shot(101, 8)]);
    w.step(.02, [shot(100, 28), shot(101, 10)]);
    w.step(.02, [shot(100, 30), shot(101, 12), shot(102, 4)]);
    const emberXs = Array.from({length: w.geometry.instanceCount}, (_, i) => w.center.getX(i));
    for (const birthX of [24, 8, 4]) {
      assert.ok(emberXs.some(x => Math.abs(x - birthX) < 1), `shot at ${birthX} emits its own trail`);
    }
    assert.equal(w.fx.getScorchUniforms().scorchCount.value, 0);
  } finally {
    w.fx.dispose();
  }
});

test('a travelling crest can bend around a damaged wall across the seam but cannot cross it', () => {
  const w = world(4);
  const trace = (r: number) => {
    const arc: number[][] = [];
    new BlastField(w.planes, 1018, 18, 30).trace(r, (x, z, u, v, energy) => {
      arc.push([(x+u)/2, (z+v)/2, energy]);
    });
    return arc;
  };
  const behind = ([x,z]: number[]) => x > 10 && Math.abs(z) < 1;
  assert.ok(trace(14).some(behind));
  for (const t of [26, 11]) {
    for (let j=3; j<=5; j++) w.planes.types[256*j] = t;
    const front = trace(14);
    assert.ok(!front.some(behind));
    assert.ok(front.some(([x,z]) => x < -13 && Math.abs(z)<1));
    assert.ok(trace(24).some(p => behind(p) && p[2] > 0 && p[2] < .5));
  }
  w.planes.types.fill(4);
  for (let j=0; j<256; j++) w.planes.heights[256*j] = 15;
  assert.ok(!trace(14).some(behind), 'an uphill ridge delays the wave');
  w.fx.dispose();
});

test('a paired Lightning cast charges the two actual splashes across skipped flight ticks', () => {
  const w = world(0, 'night', new Uint8Array(65536).fill(1));
  const spells = new SpellEffects(w.fx), camera = new THREE.PerspectiveCamera(), lights = new SpellLights();
  camera.position.set(624, 6, 104);
  camera.updateMatrixWorld();
  const draw = (tick: bigint, spellVisuals: number[], sprites: WorldSprite[]) => {
    spells.update({ runtimeGeneration: 1n, sessionGeneration: 1n, tick, sequence: tick, terrainRevision: 1n,
      spellViewer: 152, spellVisuals, sprites, staticPalette: true, palette: new Uint8Array(768) },
    w.planes, camera, 1, 1 / 30, lights, false);
  };
  const { currentA, currentB } = w.fx.sea.uniforms;
  try {
    // Recorded Level III approach. The next presented packet had
    // already retired both shots and advanced the splash animation.
    draw(1727n, [585,152,7,1,39556,6315,194,0, 807,152,7,1,39803,6315,194,0], []);
    const pool = (id: number, source: number, x: number) =>
      ({ ...sprite(id, 244, 186, x / 64, 0, 5639 / 64), source, selector: 188 });
    draw(1730n, [], [pool(31,152,39311), pool(32,152,40046), pool(33,93,39678)]);
    const patches = [currentA.value, currentB.value].filter(p => p.w > 0);
    assert.deepEqual(patches.map(p => [p.x * 64, p.y * 64]).sort(), [[39311,5639],[40046,5639]]);
    w.fx.sea.update(2);
    assert.ok(!currentA.value.w && !currentB.value.w);
  } finally {
    spells.dispose();
    w.fx.dispose();
  }
});

test('a fireball lifts water beyond the splash, leaves a dry bank undisturbed and settles', () => {
  const liquid = new Uint8Array(256 * 256).fill(1);
  for (let j=0; j<256; j++) liquid[j*256+4] = 0;
  const w = world(0, 'day', liquid);
  w.step(.03, [sprite(6, 340, 463, 8, 2, 8)]);
  w.step(.03, [sprite(6, 340, 463, 8, .3, 8)]);
  const u = w.fx.sea.uniforms;
  const { data, width } = u.impactMap.value.image;
  const height = (dx: number) => data![4 * (width/2 * (width+1) + dx)]!;
  const still = height(-14);
  let crest = still;
  for (let i=0; i<30; i++) {
    w.step(.03);
    crest = Math.max(crest, height(-14));
    assert.equal(height(14), still, 'wave cannot appear across dry land');
  }
  assert.ok(crest > still);
  w.step(3);
  assert.equal(u.impactA.value.z, 0);
  w.fx.dispose();
});

test('a disappearing local fireball over a reflective shore emits one steam and droplet burst', () => {
  const w = world(35);
  const shot = sprite(97, 42, 55, 8, 1.5, 8);
  w.step(.03, [shot]);
  w.step(.03, [{ ...shot, drawOrder: 0xffffffff }]);
  assert.deepEqual(w.counts(), [0, 0, 0, 0]);
  w.step(.03, []);
  const [steam, spray, smoke, embers] = w.counts();
  assert.ok(steam! >= 14 && steam! <= 22 && spray! >= 12 && spray! <= 18);
  assert.equal(smoke! + embers!, 0);
  assert.equal(w.fx.getScorchUniforms().scorchCount.value, 0);
  const burst = w.counts();
  w.step(.03, [sprite(105, 7, 38, 8.5, .5, 8)]);
  w.step(.03);
  assert.deepEqual(w.counts(), burst, 'the native explosion and subsequent redraw describe the same contact');

  const flyover = world(0);
  flyover.step(.03, [sprite(98, 340, 463, 8, 15, 8)]);
  flyover.step(.03, [sprite(99, 244, 186, 8, .3, 8)]);
  assert.deepEqual(flyover.counts(), [0, 0, 0, 0], 'an airborne expiry and an unrelated splash produce no steam');
});

test('descending contact splashes before despawn and droplets follow a gravity arc back to the water', () => {
  const w = world(0);
  w.step(.03, [sprite(6, 340, 463, 8, 2, 8)]);
  w.step(.03, [sprite(6, 340, 463, 8, .3, 8)]);
  const droplet = w.counts()[0]!;
  assert.ok(droplet > 0 && w.style.getX(droplet) === 1);
  const start = w.center.getY(droplet), count = w.geometry.instanceCount;
  w.step(.1, []);
  const rising = w.center.getY(droplet);
  w.step(.1);
  assert.equal(w.geometry.instanceCount, count);
  assert.ok(rising > start);
  assert.ok(Math.abs(w.center.getY(droplet) - 2 * rising + start + .098) < .00001);
  w.step(1.45);
  assert.equal(w.counts()[1], 0);
  assert.ok(w.counts()[0]! > 0);
});

test('a published splash anchors the burst across the shoreline and torus', () => {
  const w = world(14);
  w.planes.types[2 * 256] = 0;
  w.eye.set(1023, 16, 8);
  w.step(.03, [sprite(8, 340, 463, 1022, 5, 8)]);
  w.step(.03, [sprite(9, 244, 186, 1.5, .25, 8)]);
  assert.ok(w.counts()[0]! >= 14);
  for (let i = 0; i < w.geometry.instanceCount; i++) {
    if (w.style.getX(i) <= 1) assert.ok(Math.abs(w.center.getX(i) - 1025.5) < 1);
  }
  assert.equal(w.fx.getScorchUniforms().scorchCount.value, 0);
});

test('an animated land explosion scorches the sloped surface once and building fire keeps smoking', () => {
  const w = world(4);
  w.planes.heights.fill(16);
  w.planes.heights[2 * 256 + 2] = 32;
  const y = terrainHeight(w.planes, 9, 10);
  const impact = sprite(40, 7, 38, 9, y, 10);
  const fire = sprite(45, 228, 77, 9, y + 2, 10);
  w.step(.03, [impact, fire]);
  const uniforms = w.fx.getScorchUniforms();
  assert.equal(uniforms.scorchCount.value, 1);
  assert.deepEqual([...uniforms.scorchCenters.value.slice(0, 2)], [9, 10]);
  assert.ok(uniforms.scorchRadii.value[0]! > 0);
  assert.ok(w.center.getY(0) > y && w.center.getY(0) < y + .5);
  assert.ok(Math.abs(uniforms.scorchHeights.value[0]! - y) < .001);
  const initial = w.counts(), alpha = uniforms.scorchAlpha.value[0]!;
  assert.ok(initial[2]! > 0 && initial[3]! > 0);
  for (let i = 0; i < 60; i++) w.step(1 / 60, [{ ...impact, selector: 38 + i % 8 }, { ...fire, renderParameter: 228 + i % 8 }]);
  const [steam, spray, smoke, embers] = w.counts();
  assert.equal(steam! + spray!, 0);
  assert.ok(smoke! > initial[2]! && smoke! < initial[2]! + 8);
  assert.ok(embers! > initial[3]!);
  assert.equal(uniforms.scorchCount.value, 1);
  assert.ok(uniforms.scorchAlpha.value[0]! < alpha);
  w.step(18, []);
  assert.equal(uniforms.scorchCount.value, 0);
  assert.equal(w.geometry.instanceCount, 0);
});

test('smoke and embers follow opposing biome winds continuously across both world seams', () => {
  const finalX: number[] = [];
  for (const biome of ['day', 'night'] as const) {
    const w = world(4, biome);
    w.eye.set(1023.5, 14, 1023.5);
    w.step(.03, [sprite(24, 7, 38, 1023.5, .5, 1023.5)]);
    const count = w.geometry.instanceCount;
    const before = Array.from({ length: count }, (_, i) => [w.center.getX(i), w.center.getY(i), w.center.getZ(i)]);
    w.eye.set(.25, 14, .25);
    w.step(0, []);
    for (let i = 0; i < count; i++) {
      assert.ok(Math.abs(w.center.getX(i) + 1024 - before[i]![0]!) < .0001);
      assert.ok(Math.abs(w.center.getZ(i) + 1024 - before[i]![2]!) < .0001);
    }
    for (let i = 0; i < 50; i++) w.step(.02);
    let smokeX = 0, emberX = 0;
    for (let i = 0; i < count; i++) {
      const dx = w.center.getX(i) + 1024 - before[i]![0]!;
      assert.ok(w.center.getY(i) > before[i]![1]!);
      if (w.style.getX(i) === 2) smokeX += dx; else emberX += dx;
    }
    const sign = biome === 'day' ? 1 : -1;
    assert.ok(sign * smokeX > w.counts()[2]! * .7 && sign * emberX > w.counts()[3]! * .7);
    finalX.push(w.center.getX(0));
  }
  assert.ok(finalX[0]! - finalX[1]! > 2);
});

test('a moving carpet raises a small wake behind it only while skimming water', () => {
  for (const [tile, altitude, expected] of [[0, 1, true], [3, 1, false], [35, 12, false]] as const) {
    const w = world(tile);
    w.eye.set(1023, altitude, 8);
    w.step(.2, []);
    w.step(.2);
    assert.equal(w.geometry.instanceCount, 0);
    w.eye.x = .5;
    w.step(.2);
    assert.equal(w.geometry.instanceCount > 0, expected);
    if (expected) {
      assert.deepEqual(w.counts(), [1, 1, 0, 0]);
      assert.ok(w.center.getX(0) < w.eye.x && w.center.getY(0) < altitude);
    }
  }
});

test('a crowded village leaves room for bursts, bounded pools recycle, and a new session clears history', () => {
  const w = world(4);
  const village = Array.from({ length: 500 }, (_, i) => sprite(i + 1, 41, 54, 8 + i % 20, 0, 8));
  w.step(.03, village);
  assert.ok(w.counts()[2]! >= 250 && w.geometry.instanceCount < 1024 - 32);
  const hits = Array.from({ length: 96 }, (_, i) => sprite(i + 502, 7, 38, 8 + i, 0, 8));
  w.step(.03, hits);
  assert.equal(w.geometry.instanceCount, 1024);
  assert.equal(w.fx.getScorchUniforms().scorchCount.value, 32);
  assert.equal(w.fx.getScorchUniforms().scorchCenters.value[0], 8 + 64, 'keep the most recent 32 impacts');
  const buffer = w.center.array;
  w.step(18, []);
  w.step(.03, [hits[0]!]);
  assert.equal(w.geometry.getAttribute('center').array, buffer);
  assert.ok(w.counts()[2]! > 0 && w.geometry.instanceCount < 1024);
  w.step(.03, [sprite(1, 42, 55, 9, 1, 8)]);
  w.step(.03, [], 2n);
  assert.equal(w.geometry.instanceCount, 0, 'a projectile from the old session cannot create an impact');
  assert.equal(w.fx.getScorchUniforms().scorchCount.value, 0);
});

test('a cave column is solid even with angle bit 3, molten contacts shed cinders instead of spray', () => {
  const mask = new Uint8Array(256*256);
  const w = world(4, 'cave', mask);
  try {
    w.planes.angles.fill(8);
    w.step(.03, [sprite(27, 7, 38, 8, 0, 8)]);
    assert.equal(w.fx.getScorchUniforms().scorchCount.value, 1);
    assert.equal(w.counts()[1], 0);
    w.fx.reset();
    mask.fill(255);
    w.step(.03, [sprite(28, 7, 38, 8, 0, 8)]);
    assert.equal(w.fx.getScorchUniforms().scorchCount.value, 0);
    assert.deepEqual(w.counts(), [0,0,0,17]);
    w.step(.07, []);
    assert.ok(w.counts()[3]! > 17);
    w.fx.reset();
    mask.fill(0);
    w.step(.08, []);
    assert.equal(w.geometry.instanceCount, 0);
  } finally { w.fx.dispose(); }
});
