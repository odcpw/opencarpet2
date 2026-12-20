import test from 'node:test';
import assert from 'node:assert/strict';
import { ATMOSPHERE_PRESETS, biomeFromMapType, caveHorizon } from '../src/tribute/atmosphere.ts';
import { registerHooks } from 'node:module';
import { DataArrayTexture, LinearMipmapLinearFilter, PerspectiveCamera, RepeatWrapping, Scene, Vector3,
  type InstancedMesh, type ShaderMaterial } from 'three';
import { sourceMinimap } from '../src/original-split-map.ts';
import type { WorldSprite } from '../src/original-world-data.ts';

// Node's TS loader needs extensions for the relative imports resolved by Vite in the game.
const hook = registerHooks({ resolve(specifier, context, next) {
  return next(/^\.{1,2}\/[\w/-]+$/.test(specifier) ? specifier + '.ts' : specifier, context);
} });
const { MAX_SPELL_LIGHTS, SpellLights, SpellTrails } = await import('../src/tribute/world-lighting.ts');
const { TributeTerrain } = await import('../src/tribute/terrain.ts');
const { createTributeSky } = await import('../src/tribute/sky.ts');
const { VoxelSprites } = await import('../src/tribute/voxel-sprites.ts');
hook.deregister();

test('biomeFromMapType maps Day, Night, and Cave biomes accurately', () => {
  assert.equal(biomeFromMapType(0), 'day');
  assert.equal(biomeFromMapType(1), 'night');
  assert.equal(biomeFromMapType(2), 'cave');
});

test('both atmosphere presets define distinct Day, Night, and Cave palettes', () => {
  for (const id of ['arabian_nights', 'storybook_gold'] as const) {
    const preset = ATMOSPHERE_PRESETS[id];
    assert.equal(preset.biomes.day.isCave, false);
    assert.equal(preset.biomes.night.isCave, false);
    assert.equal(preset.biomes.night.moonCrescent, true);
    assert.equal(preset.biomes.cave.isCave, true);
    assert.equal(preset.biomes.cave.starStrength, 0);
    const density = preset.biomes.cave.fogDensity;
    const far = caveHorizon(density);
    assert.ok(far < 900 && Math.exp(-((.62 * .9 * far * density) ** 4)) < 2e-11);
  }
  assert.equal(MAX_SPELL_LIGHTS, 8);
});

test('local and distant native Fireballs share the cave light budget across the world seam', () => {
  const lights = new SpellLights();
  const row: WorldSprite = { entity: 13, source: 13, selector: 55, height: 128, mode: 20,
    renderParameter: 42, baseTmap: 55, orientation: 0, mirrored: false, x: 64, y: 32, z: 64,
    yaw: 0, pixelMode: 0, ownerColor: 0, brightness: 0, drawOrder: 0, controlFlags: 0, depthAdjustment: 0 };
  const previous = new Map([[13, { x: 65472, y: row.y, z: row.z }]]);
  const distant = { ...row, entity: 19, renderParameter: 340, baseTmap: 463, selector: 463, drawOrder: 0xffffffff, x: 640 };
  const eye = new Vector3(1024, 2, 0);
  lights.update([distant, row], previous, .5, eye, true, 4);
  assert.equal(lights.uniforms.activeLights.value, 2);
  assert.deepEqual(lights.uniforms.spellLightPos.value[0]!.toArray(), [1024, 1.9, .5]);
  assert.deepEqual(lights.uniforms.spellLightColor.value.slice(0,2).map(color => color.toArray()), [[1,.30,.055],[1,.30,.055]]);
  assert.deepEqual(lights.trailDirections[0]!.toArray(), [1,0,0]);
  const explosion = { ...row, entity: 18, renderParameter: 41, baseTmap: 54, x: 192 };
  lights.update([distant, explosion, row], previous, .5, eye, true, 4);
  assert.deepEqual(lights.uniforms.spellLightRadius.value.slice(0,3), new Float32Array([25,18,25]));
  const shots = Array.from({ length: 10 }, (_, i) => ({ ...distant, entity: 20 + i, x: (10 - i) * 64 }));
  lights.update(shots, new Map(), 1, eye, true, 4);
  assert.equal(lights.uniforms.activeLights.value, 4);
  assert.deepEqual(lights.uniforms.spellLightPos.value.slice(0,4).map(position => position.x), [1025,1026,1027,1028]);
  lights.update([], previous, 1, eye, true, 4);
  assert.equal(lights.uniforms.activeLights.value, 0);
});

test('Living World draws only a measured moving tail and retires it on contact', () => {
  const scene = new Scene(), trails = new SpellTrails(scene, true);
  const lights = new SpellLights(), eye = new Vector3(1024, 2, 9);
  const shot = {entity: 1, source: 7, renderParameter: 42, baseTmap: 55,
    height: 64, x: 64, y: 0, z: 64, drawOrder: 1} as WorldSprite;
  const last = new Map([[1,{x:65472, y:0, z:64}]]);
  const mesh = scene.children[0] as InstancedMesh;
  try {
    lights.update([shot], new Map(), 1, eye, false, 4, true);
    trails.update(eye, lights);
    assert.equal(mesh.visible, false);
    lights.update([shot], last, 1, eye, false, 4, true);
    trails.update(eye, lights);
    assert.equal(mesh.geometry.drawRange.count, 6);
    assert.equal(lights.trailLengths[0], 2);
    assert.equal(mesh.geometry.getAttribute('position').getX(0), 1023);
    lights.update([{...shot, renderParameter:7, baseTmap:38}], last, 1, eye, false, 4, true);
    trails.update(eye, lights);
    assert.equal(mesh.visible, false);
    assert.equal(lights.uniforms.activeLights.value, 1);
    lights.update([shot], last, .5, eye, false, 4);
    trails.update(eye, lights);
    assert.equal(mesh.visible, false, 'legacy outdoors do not acquire the new effect');
  } finally { trails.dispose(); }
  assert.equal(scene.children.length, 0);
});

test('cave sky suppresses outdoor lights and cloud drift even with outdoor weather settings', () => {
  const { cave, night } = ATMOSPHERE_PRESETS.arabian_nights.biomes;
  const sky = createTributeSky(night);
  try {
    const { uniforms } = sky.mesh.material;
    sky.update(10, new Vector3(), night);
    assert.ok(uniforms.starStrength.value > 0);
    assert.ok(uniforms.cloudDensity.value > 0);
    assert.equal(uniforms.moonCrescent.value, 1);
    const offset = uniforms.cumulusOffset.value.clone();

    sky.update(20, new Vector3(), { ...cave, weather: night.weather,
      starStrength: night.starStrength, moonCrescent: true });
    assert.equal(uniforms.isCave.value, 1);
    assert.equal(uniforms.fogColor.value.b, (cave.fogColor & 255) / 255);
    assert.equal(uniforms.starStrength.value, 0);
    assert.equal(uniforms.cloudDensity.value, 0);
    assert.equal(uniforms.moonCrescent.value, 0);
    assert.equal(uniforms.sunGlow.value, 0);
    assert.ok(uniforms.cumulusOffset.value.equals(offset));

    sky.update(30, new Vector3(), night);
    assert.equal(uniforms.cloudDensity.value, night.weather.cloudDensity);
    assert.equal(uniforms.starStrength.value, night.starStrength);
    assert.ok(!uniforms.cumulusOffset.value.equals(offset));
  } finally { sky.dispose(); }
});

test('Living World uses bank-matched tile arrays and keeps source tile identity and orientation', () => {
  const count = 152, tileSize = 64, indices = count * 32 * 32;
  const blob = new Uint8Array(indices + 768 + 65536);
  blob.fill(23, 36 * 1024, 37 * 1024);
  blob[36 * 1024] = 3; // One wet texel on an otherwise dry causeway.
  const uv = [[0,1], [1,1], [0,0], [1,0]];
  const rotated = [uv[1], uv[3], uv[0], uv[2]];
  const manifest = {
    terrain: { count, width: 32, height: 32, indices: { offset: 0, length: indices },
      uv_groups: [uv, rotated, uv, uv, uv, uv, uv, uv] },
    palette: { rgb8: { offset: indices, length: 768 }, shade_lut: { offset: indices + 768, length: 65536 } },
  };
  const layer = () => new Uint8Array(tileSize * tileSize * count * 4);
  const terrainPbr = { tileCount: count, tileSize, albedoRgba: layer(), normalHeightRgba: layer(), emissiveRgba: layer() };
  const terrain = new TributeTerrain(ATMOSPHERE_PRESETS.arabian_nights.biomes.cave,
    { manifest, blob, terrainPbr, smooth: true });
  try {
    for (const [name, data] of [['albedoTiles', terrainPbr.albedoRgba], ['normalTiles', terrainPbr.normalHeightRgba],
      ['emissiveTiles', terrainPbr.emissiveRgba]] as const) {
      const tex = terrain.material.uniforms[name].value;
      assert.ok(tex instanceof DataArrayTexture);
      assert.equal(tex.image.data, data);
      assert.equal(tex.wrapS, RepeatWrapping);
      assert.equal(tex.wrapT, RepeatWrapping);
      assert.deepEqual([tex.image.width, tex.image.height, tex.image.depth], [tileSize, tileSize, count]);
      assert.equal(tex.minFilter, LinearMipmapLinearFilter);
      assert.equal(tex.generateMipmaps, true);
      assert.equal(tex.anisotropy, 8);
    }
    const plane = () => new Uint8Array(65536);
    const planes = { heights: plane(), shades: plane(), secondary: plane(), types: plane(), angles: plane() };
    planes.secondary.fill(40);
    planes.types[0] = 17;
    planes.types[1] = 36;
    planes.angles[1] = 0x10;
    terrain.updatePlanes(planes);
    const roofMeshes = terrain.group.children.slice(256, 512);
    const roofGeometry = () => roofMeshes.map(mesh => mesh.geometry);
    let previousRoof = roofGeometry();
    const expectChangedRoofs = (chunks: number[]) => {
      const current = roofGeometry();
      assert.deepEqual(current.flatMap((g, i) => g === previousRoof[i] ? [] : [i]), chunks);
      previousRoof = current;
    };
    const light = terrain.light!.texture;
    const prior = light.image.data.slice();
    const baked = light.version;
    planes.shades[0] = 127;
    terrain.updatePlanes(planes);
    assert.equal(light.version, baked, 'palette shading alone does not relight the world');
    planes.heights[0] = 14;
    terrain.updatePlanes(planes);
    assert.ok(light.image.data[255*4]! < prior[255*4]!, 'construction reaches the neighbouring chunk across the seam');
    planes.heights[0] = 0;
    terrain.updatePlanes(planes);
    assert.deepEqual(light.image.data, prior, 'reused publication buffers restore the original light on removal');
    expectChangedRoofs([]);
    planes.secondary[0] = 0;
    terrain.updatePlanes(planes);
    expectChangedRoofs([0, 15, 240, 255]);
    for (const id of [0, 15, 240, 255]) {
      const position = previousRoof[id].getAttribute('position');
      assert.ok(Array.from({ length: position.count }, (_, i) => position.getY(i)).includes(0),
        'each incident chunk contains the changed vertex, even across both seams');
    }
    assert.ok(light.image.data[255*4]! < prior[255*4]!, 'a closed cave roof also invalidates nearby light');
    planes.secondary[0] = 40;
    terrain.updatePlanes(planes);
    expectChangedRoofs([0, 15, 240, 255]);
    assert.deepEqual(light.image.data, prior);
    planes.secondary[17 * 256 + 17] = 41;
    terrain.updatePlanes(planes);
    expectChangedRoofs([17]);
    planes.secondary[17 * 256 + 17] = 40;
    terrain.updatePlanes(planes);
    expectChangedRoofs([17]);
    assert.deepEqual(Array.from(terrain.waterCells.image.data.slice(2, 4)), [36, 1]);
    assert.deepEqual(Array.from(terrain.waterCoverage.image.data.slice(36 * 1024, 36 * 1024 + 2)), [255, 0]);
    const palette = ATMOSPHERE_PRESETS.arabian_nights.biomes.cave;
    terrain.update(0, new Vector3(0, 4, 0), palette, 'laptop');
    const farChunk = 7 * 16 + 7; // Its center is 679 units from the eye.
    assert.ok(terrain.group.children[farChunk].visible);
    assert.ok(terrain.group.children[256 + farChunk].visible);
    assert.ok(terrain.group.children[farChunk].position.equals(terrain.group.children[256 + farChunk].position));
    const ceiling = terrain.group.children[256];
    assert.ok(ceiling, 'repainted Living World has a ceiling before any voxel projection');
    assert.equal(ceiling.material, terrain.material, 'ceiling uses the same repainted rock material');
    assert.equal(ceiling.geometry.getAttribute('position').getY(0), 20);
    assert.equal(ceiling.geometry.getAttribute('normal').getY(0), -1);
    assert.equal(ceiling.geometry.getAttribute('rock').getX(0), 1);
    const corner = () => terrain.group.children[0].geometry.getAttribute('tileUv');
    assert.equal(corner().getX(0), 32.5 / 512);
    planes.angles[0] = 16;
    terrain.updatePlanes(planes);
    expectChangedRoofs([0]);
    assert.equal(ceiling.geometry.getAttribute('tileUv').getX(0), 63.5 / 512);
    assert.equal(corner().getX(0), 63.5 / 512);
    assert.ok(Math.abs(corner().getY(0) - 32.5 / 320) < 1e-7);
    const faces = { positions: [0,4,0, 4,4,0, 4,4,4, 0,4,0, 4,4,4, 0,4,4], normals: Array(6).fill([0,-1,0]).flat() };
    const volume = { kind: 3, slot: 0, origin_x: 0, origin_y: 0, origin_z: 0, cell_size: 256,
      dimensions: [1,1,2], terrain_columns: [1], building_bytes: [] };
    const projection = { world_generation: '1', revision: '1', content_hash: 'a', base_hash: 'b',
      volumes: [volume], removed: [] };
    terrain.setVoxelDamage(projection);
    assert.equal(terrain.group.children[256], ceiling);
    assert.equal(terrain.group.children[256].geometry.getAttribute('rock').getX(0), 1, 'intact cave ceiling projects rock');
    assert.equal(terrain.group.children[0].geometry.getAttribute('rock').getX(0), 0, 'authored terrain retains its own UVs');
    const interior = terrain.buildNativeInterior(volume, [], faces)!;
    try {
      assert.ok(interior.geometry.getAttribute('rock').array.every((value: number) => value === 2), 'cut faces select persistent crater char');
      assert.equal(interior.material.uniforms.albedoTiles, terrain.material.uniforms.albedoTiles);
      assert.equal(interior.material.uniforms.normalTiles, terrain.material.uniforms.normalTiles);
      assert.equal(interior.material.defines.NORMAL_TILES, 1);
      assert.equal(interior.material.uniforms.damageMaskEnabled.value, false);
    } finally { interior.geometry.dispose(); }
    terrain.setVoxelDamage(null);
    assert.equal(terrain.group.children[256], ceiling, 'turning Voxel off leaves the intact roof in place');
  } finally { terrain.dispose(); }
});

test('Living World cave sprites use source artwork and 3D visibility', () => {
  const pixels = [3, 0, 4];
  const blob = new Uint8Array(pixels.length + 2 * 65536);
  blob.set(pixels);
  const manifest = {
    map_type: 2, unavailable_selectors: [],
    tmaps: [{ selector: 17, width: 3, height: 1, animated: true, frames: [{ offset: 0, length: 3 }] }],
    palette: { shade_lut: { offset: 3, length: 65536 }, blend_lut: { offset: 65539, length: 65536 } },
  };
  const row = { entity: 42, selector: 17, x: 0, y: 0, z: 320, height: 128, mirrored: false,
    drawOrder: 1, pixelMode: 0, ownerColor: 0, brightness: 0, controlFlags: 0, depthAdjustment: 0 };
  const scene = new Scene();
  const sprites = new VoxelSprites(scene, manifest, blob, {
    relief: false,
    spriteAlbedo: { image: { width: 3, height: 1 }, selectors: new Map([[17, {x: 0, y: 0, width: 3, height: 1}]]) },
  });
  try {
    const camera = new PerspectiveCamera(60, 1, .1, 100);
    // A sprite overhead has zero horizontal forward depth, but lies in the pitched view.
    camera.rotation.x = Math.PI / 2;
    const frame = { palette: new Uint8Array(768), sprites: [
      row, { ...row, pixelMode: 8 }, { ...row, drawOrder: 0xffffffff }, { ...row, x: 1024 },
    ] };
    sprites.observe(frame);
    sprites.draw(camera, 1, new Map());
    assert.equal(sprites.metrics.visible, 1);
    const mesh = scene.children[0] as InstancedMesh;
    assert.equal(mesh.geometry.index?.count, 6);
    const material = mesh.material as ShaderMaterial;
    assert.deepEqual(Array.from(material.uniforms.spriteTex.value.image.data), pixels);
    assert.equal(material.uniforms.spriteAlbedo, undefined);
    assert.deepEqual([...sprites.drawnSelectors], [17]);

    sprites.observe(frame, [{selector: 17, pixels: btoa('\x05\x06\x00')}]);
    sprites.draw(camera, 1, new Map());
    assert.deepEqual(Array.from(material.uniforms.spriteTex.value.image.data), [5, 6, 0]);
  } finally { sprites.dispose(); }
});

test('Day minimap uses the full source shade bank and rotates around the player', () => {
  const plane = () => new Uint8Array(65536);
  const planes = { heights: plane(), shades: plane(), secondary: plane(), types: plane(), angles: plane() };
  const shadeLut = plane(), colors = new Uint8Array(256);
  const landmark = 254 * 256 + 254;
  planes.shades[landmark] = 173;
  planes.types[landmark] = 6;
  colors[6] = 118;
  shadeLut[173 * 256 + 118] = 219;
  shadeLut[63 * 256 + 118] = 3;
  const camera = { x: 0, y: 0, yaw: 0 };
  const north = sourceMinimap(camera, planes, shadeLut, colors);
  const east = sourceMinimap({ ...camera, yaw: 512 }, planes, shadeLut, colors);
  assert.equal(north[31 * 64 + 31], 219);
  assert.equal(east[33 * 64 + 31], 219);
  assert.equal(east[31 * 64 + 31], 0);
  assert.equal(north[32 * 64 + 32], 0);
});
