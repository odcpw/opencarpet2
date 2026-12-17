import { registerHooks } from 'node:module';
import test from 'node:test';
import assert from 'node:assert/strict';
import * as THREE from 'three';

// The browser resolves extensionless TS imports through Vite.
registerHooks({ resolve(specifier, context, nextResolve) {
  try { return nextResolve(specifier, context); }
  catch (error) {
    if (specifier.startsWith('.') && !/\.[a-z]+$/i.test(specifier)) return nextResolve(`${specifier}.ts`, context);
    throw error;
  }
} });
const { VoxelSprites, voxelSpriteGeometry, spriteContactShadow, SPRITE_SHADOW_LAYER } = await import('../src/tribute/voxel-sprites.ts');
const { ATMOSPHERE_PRESETS } = await import('../src/tribute/atmosphere.ts');
const { MouseCastInput } = await import('../src/original-stream.ts');

test('focus clicks, chords, off-canvas releases and visual changes clear mouse casts', () => {
  const mouse = new MouseCastInput();
  const neutral = mouse.sample();
  assert.equal(mouse.press(0, false), false, 'pointer-lock acquisition click');
  assert.deepEqual(mouse.sample(), neutral);
  assert.equal(mouse.press(0, true), true);
  assert.equal(mouse.press(2, true), true);
  assert.equal(mouse.release(0), true);
  assert.deepEqual(mouse.sample(), { left: true, right: true, leftHeld: false, rightHeld: true });
  mouse.consumePresses();
  assert.deepEqual(mouse.sample(), { ...neutral, rightHeld: true });
  assert.equal(mouse.reconcile(0), true, 'physical button state repairs a missed release');
  assert.deepEqual(mouse.sample(), neutral);
  mouse.press(2, true);
  mouse.release(2);
  assert.deepEqual(mouse.sample(), { ...neutral, right: true }, 'a quick tap keeps its press through release');
  mouse.clear();
  assert.deepEqual(mouse.sample(), neutral, 'visual change cancels a queued cast');
  mouse.press(0, true);
  mouse.clear();
  assert.deepEqual(mouse.sample(), neutral, 'blur or unlock cancels a held cast');
});

test('relief has source-colored exposed faces and leaves transparent gaps open', () => {
  const image = new Uint8Array([3, 0, 4]);
  const flat = voxelSpriteGeometry(image, 3, 1, false);
  const relief = voxelSpriteGeometry(image, 3, 1, true);
  assert.equal(flat.index!.count, 12); // Two front quads, no triangle spans the gap.
  assert.equal(relief.index!.count, 72); // Six exposed faces for each separated pixel.
  const p = flat.getAttribute('position');
  for (let i = 0; i < p.count; i += 4) assert.ok(p.getX(i + 1) <= -0.5 || p.getX(i) >= 0.5);
  assert.deepEqual(Array.from(flat.getAttribute('paletteIndex').array), [3,3,3,3,4,4,4,4]);
  flat.dispose(); relief.dispose();
});

function spriteFixture() {
  const blob = new Uint8Array(3 + 65536 * 2);
  blob.set([3, 0, 4]);
  const manifest = {
    schema: 'mc-original-world-assets/v1', bytes: blob.length, map_type: 0,
    terrain: {} as never, palette: { rgb8: {offset:0,length:0}, shade_lut: {offset:3,length:65536}, blend_lut:{offset:65539,length:65536}, clrn:{offset:0,length:0} },
    tmaps: [{ selector: 17, width: 3, height: 1, animated: true, frames: [{offset:0,length:3}] }], unavailable_selectors: [],
  };
  const palette = new Uint8Array(768); palette[9] = 241;
  const sprite = { entity: 42, source: 9, selector: 17, height: 128, mode: 0, renderParameter: 0, baseTmap: 17,
    orientation: 0, mirrored: true, x: 0, y: 64896, z: 0, yaw: 0, pixelMode: 0, ownerColor: 0, brightness: 0,
    drawOrder: 1, controlFlags: 0, depthAdjustment: 0 };
  const frame = { runtimeGeneration: 1n, sessionGeneration: 1n, tick: 1n, sequence: 1n, terrainRevision: 0n, palette, sprites: [sprite], staticPalette: false };
  return { manifest, blob, sprite, frame };
}

test('native sprites retain selector, anchor, mirroring, animated pixels and live palette', () => {
  const { manifest, blob, frame } = spriteFixture();
  const scene = new THREE.Scene(), layer = new VoxelSprites(scene, manifest, blob);
  const camera = new THREE.PerspectiveCamera(60, 1, .1, 100); camera.position.y = 1; camera.updateProjectionMatrix();
  layer.observe(frame); layer.draw(camera, 1, new Map());
  assert.equal(layer.metrics.visible, 1); assert.deepEqual([...layer.drawnSelectors], [17]);
  let mesh = scene.children[0] as THREE.InstancedMesh;
  const matrix = new THREE.Matrix4(); mesh.getMatrixAt(0, matrix);
  assert.equal(matrix.elements[12], 0); assert.equal(matrix.elements[13], 0); assert.equal(matrix.elements[14], -10);
  assert.equal(matrix.elements[0], -2); // Mirroring preserves the bottom-center anchor.
  assert.equal((mesh.material as THREE.ShaderMaterial).uniforms.palette!.value.image.data[12], 241);
  const material = mesh.material as THREE.ShaderMaterial;
  assert.deepEqual(material.uniforms.blendAnchors!.value.toArray(), [0,3]);
  const version = material.uniforms.palette!.value.version;
  layer.observe(frame);
  assert.equal(material.uniforms.palette!.value.version, version);
  assert.ok(layer.colorForNativeFace(42, .99, .5)!.r > .8); // Mirrored UV reaches source index 3.
  assert.ok(layer.colorForNativeFace(42, .5, .5)); // Gap uses nearest opaque source pixel.
  assert.equal(layer.colorForNativeFace(999, .5, .5), undefined);
  layer.draw(camera, 1, new Map(), new Set([42]));
  assert.equal(layer.metrics.visible, 0); assert.equal(mesh.visible, false);
  layer.draw(camera, 1, new Map());
  const prior = mesh.geometry;
  layer.observe({ ...frame, tick: 2n }, [{selector: 17, pixels: btoa(String.fromCharCode(0, 5, 0))}]);
  layer.draw(camera, 1, new Map()); mesh = scene.children[0] as THREE.InstancedMesh;
  assert.notEqual(mesh.geometry, prior); assert.equal(mesh.geometry.index!.count, 36);
  assert.deepEqual([...new Set(mesh.geometry.getAttribute('paletteIndex').array)], [5]);
  layer.observe({ ...frame, tick: 3n }); layer.draw(camera, 1, new Map());
  mesh = scene.children[0] as THREE.InstancedMesh; assert.equal(mesh.geometry.index!.count, 72);
  layer.dispose(); assert.equal(scene.children.length, 0);
});

test('Living World draws native actors across the terrain horizon and keeps frustum and hide flags', () => {
  const { manifest, blob, sprite, frame } = spriteFixture();
  const layer = new VoxelSprites(new THREE.Scene(), manifest, blob, { relief: false });
  const camera = new THREE.PerspectiveCamera(60, 1, .25, 900);
  camera.position.set(0, 1, 0);
  const at = (entity: number, tiles: number) => ({ ...sprite, entity, y: (-tiles * 256 + 65536) % 65536 });
  layer.observe({ ...frame, sprites: [at(1, 38), at(2, 72), at(3, 120),
    at(4, -72), { ...at(5, 68), drawOrder: 0xffffffff }] });
  layer.draw(camera, 1, new Map());
  assert.equal(layer.metrics.visible, 3);
  assert.deepEqual([...layer.drawnSelectors], [17], 'far actors still submit native animation demand');
  layer.dispose();
});

test('contact shadows widen and fade with height and scale to the sprite footprint', () => {
  const contact = { radius: 0, opacity: 0 };
  spriteContactShadow(0, 3, 2, contact);
  const grounded = { ...contact };
  spriteContactShadow(4, 3, 2, contact);
  assert.ok(contact.radius > grounded.radius && contact.opacity < grounded.opacity);
  assert.ok(contact.opacity > 0);
  spriteContactShadow(28, 3, 2, contact);
  assert.equal(contact.opacity, 0);
  spriteContactShadow(-2, 3, 2, contact);
  assert.deepEqual(contact, grounded);
  spriteContactShadow(0, 12, 4, contact);
  assert.ok(contact.radius > grounded.radius && contact.radius <= 7.5);
});

test('a tall Fire Night entity uses source art and a separate land-only shadow batch', () => {
  const { manifest, blob, sprite, frame } = spriteFixture();
  const scene = new THREE.Scene();
  const heights = new Uint8Array(65536).fill(4), plane = () => new Uint8Array(65536);
  const ground = new THREE.DataTexture(heights, 256, 256, THREE.RedFormat);
  const water = new THREE.DataTexture(plane(), 256, 256, THREE.RedFormat);
  const layer = new VoxelSprites(scene, manifest, blob, { ground, water, relief: false });
  layer.setTerrain({ heights, types: plane(), angles: plane(), shades: plane(), secondary: plane() });
  const camera = new THREE.PerspectiveCamera(60, 1, .1, 100);
  camera.position.y = 4;
  const z = 2 * 64;
  const tall = { ...sprite, height: 3 * 64, z, mirrored: false };
  layer.observe({ ...frame, sprites: [tall, { ...tall, pixelMode: 8 }] });
  layer.draw(camera, 1, new Map());
  const [shadow, billboard] = scene.children as [THREE.Mesh<THREE.InstancedBufferGeometry>, THREE.InstancedMesh];
  assert.equal(layer.metrics.visible, 1, 'published legacy shadow does not produce a second sprite');
  assert.equal(billboard.geometry.index!.count, 6, 'tall living-world entity is a texture-mapped quad');
  const material = billboard.material as THREE.ShaderMaterial;
  assert.deepEqual(Array.from(material.uniforms.spriteTex!.value.image.data), [3,0,4], 'the transparent silhouette survives');
  for (const palette of Object.values(ATMOSPHERE_PRESETS.arabian_nights.biomes)) {
    layer.updateAtmosphere(camera, palette);
    assert.deepEqual(material.uniforms.sunColor!.value.toArray(), palette.sunColor);
  }
  assert.equal(shadow.layers.mask, 1 << SPRITE_SHADOW_LAYER, 'secondary cameras skip ground contact');
  assert.equal(shadow.geometry.instanceCount, 1);
  const footprint = shadow.geometry.getAttribute('footprint');
  assert.equal(footprint.getY(0), -10, 'caster and shadow share the wrapped world point');
  const opacity = footprint.getW(0);
  layer.observe({ ...frame, sprites: [{ ...tall, z: z + 2 * 64 }] });
  layer.draw(camera, 1, new Map());
  assert.ok(footprint.getW(0) < opacity, 'live terrain height attenuates a flying caster');
  assert.equal(shadow.geometry.getAttribute('footprint'), footprint, 'buffer is reused on draw');
  layer.setShadowsEnabled(false);
  layer.draw(camera, 1, new Map());
  assert.equal(shadow.geometry.instanceCount, 0);
  camera.rotation.x = -.8;
  const airborne = { ...tall, z: 12 * 64, height: 64 };
  layer.observe({ ...frame, sprites: [airborne] });
  layer.draw(camera, 1, new Map(), undefined, .24);
  assert.equal(billboard.count, 1, 'a sprite above the main view still reflects into the lake');
  assert.equal(layer.metrics.visible, 0);
  assert.equal(layer.drawnSelectors.size, 0, 'mirror visibility does not advance native sprite feedback');
  layer.observe({ ...frame, sprites: [{ ...airborne, controlFlags: 0x20 }] });
  layer.draw(camera, 1, new Map(), undefined, .24);
  assert.equal(billboard.count, 0, 'native reflection exclusion still applies');
  layer.setReflectionPass(true);
  assert.equal(material.uniforms.reflectionPass!.value, true);
  layer.dispose(); ground.dispose(); water.dispose();
  assert.equal(scene.children.length, 0);
});

test('preparing an effect matches the first live card without submitting a sprite', () => {
  const { manifest, blob, sprite, frame } = spriteFixture();
  const scene = new THREE.Scene();
  const layer = new VoxelSprites(scene, manifest, blob, { relief: false });
  const geometry = new THREE.PlaneGeometry(1, 1);
  const preview = layer.effectProgram(geometry);
  const template = preview.material as THREE.ShaderMaterial;
  assert.ok(preview.instanceColor);
  assert.equal(scene.children.length, 0);
  assert.equal(layer.drawnSelectors.size, 0);
  assert.equal(template.uniforms.spriteTex, undefined);
  preview.dispose();
  geometry.dispose();

  layer.observe({ ...frame, sprites: [{ ...sprite, pixelMode: 2 }] });
  layer.draw(new THREE.PerspectiveCamera(60, 1, .1, 100), 1, new Map());
  const live = scene.children[0] as THREE.InstancedMesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
  assert.ok(live.instanceColor);
  assert.deepEqual(template.defines, live.material.defines);
  for (const key of ['vertexShader', 'fragmentShader', 'side', 'transparent', 'premultipliedAlpha',
    'forceSinglePass', 'toneMapped'] as const) {
    assert.equal(template[key], live.material[key], key);
  }
  layer.dispose();
});

test('repainted static billboards share the albedo upload and translucent modes retain source pixels', () => {
  const { manifest, blob, sprite, frame } = spriteFixture();
  const scene = new THREE.Scene();
  const image = { width: 64, height: 32 } as HTMLCanvasElement;
  const selectors = new Map([[17, { x: 4, y: 8, width: 12, height: 4 }]]);
  const layer = new VoxelSprites(scene, manifest, blob, { relief: false, spriteAlbedo: { image, selectors } });
  const camera = new THREE.PerspectiveCamera(60, 1, .1, 100);
  layer.observe({ ...frame, sprites: [sprite, { ...sprite, entity: 43, pixelMode: 2 }] });
  layer.draw(camera, 1, new Map());
  const [opaque, translucent] = scene.children.map(mesh => (mesh as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>).material);
  assert.equal(opaque!.defines.REPAINTED_SPRITE, 1);
  assert.equal(opaque!.uniforms.spriteAlbedo!.value.image, image);
  assert.deepEqual(opaque!.uniforms.paintRect!.value.toArray(), [.0625, .25, .1875, .125]);
  assert.equal(translucent!.uniforms.spriteAlbedo, undefined);
  assert.equal(translucent!.uniforms.spriteTex!.value, opaque!.uniforms.spriteTex!.value);
  layer.dispose();
});

test('Living World updates the relief texture when native pixels change shape and reuses it on palette changes', () => {
  const {manifest,blob,frame}=spriteFixture();
  const scene=new THREE.Scene(), layer=new VoxelSprites(scene,manifest,blob,{relief:false});
  const camera=new THREE.PerspectiveCamera(60,1,.1,100);
  layer.observe(frame);
  layer.draw(camera,1,new Map());
  const mesh=scene.children[0] as THREE.InstancedMesh;
  const shape=(mesh.material as THREE.ShaderMaterial).uniforms.shapeTexture!.value as THREE.DataTexture;
  const mask=()=>Array.from(shape.image.data).filter((_,i)=>i%4===3);
  assert.deepEqual(mask(),[255,0,255]);
  const before=shape.version;
  layer.observe({...frame,tick:2n},[{selector:17,pixels:btoa(String.fromCharCode(0,5,0))}]);
  assert.deepEqual(mask(),[0,255,0]);
  layer.observe({...frame,tick:3n},[{selector:17,pixels:btoa(String.fromCharCode(0,8,0))}]);
  assert.equal(shape.version,before+1);
  layer.observe({...frame,tick:4n});
  assert.deepEqual(mask(),[255,0,255]);
  layer.dispose();
});
