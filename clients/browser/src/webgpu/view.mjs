import { bind, prepare, render } from './geometry.mjs';
import { landscape, lighting, reflectionTargets } from './resident.mjs';

// One instance per simultaneous projection. Device pipelines, texture uploads,
// static meshes and the light map can be shared. Keep every camera-dependent
// value (including the water reflection and dynamic uniforms) local to a view.
export function outdoorView(device, { shadow, texture, atmosphere, format }) {
  const makeMirror = reflectionTargets(device);
  let mirror = makeMirror(1, 1);
  let land, post, frame = 0;
  const arena = {
    values: new Float32Array(1 << 20),
    buffer: device.createBuffer({ size: 1 << 22, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST }),
  };
  const passes = [new WeakMap(), new WeakMap(), new WeakMap()];

  function draws(list, pass) {
    const cache = passes[pass];
    return list.map(draw => {
      const { material, program } = draw;
      let state = cache.get(material);
      if (state?.program !== program) {
        state = { ...program, program, groups: new Map(), instances: new WeakMap() };
        cache.set(material, state);
      }
      draw.reflection = mirror;
      return prepare(device, state, draw, texture, frame);
    });
  }

  function releaseMirror() {
    mirror.texture.destroy();
    mirror.depth.destroy();
  }

  return {
    resize(target) {
      post?.dispose();
      land?.dispose();
      post = undefined;
      land = landscape(device, target);
      return land;
    },
    // Encode before the next camera updates shared Three transforms. A null
    // pass reuses its previous contents, an empty list deliberately clears it.
    encode(enc, { casters, reflected, mirrorSize, scene, uniforms, airSize, destination }) {
      if (!scene.length) throw Error('Empty outdoor scene');
      if (reflected && (mirrorSize.width !== mirror.texture.width || mirrorSize.height !== mirror.texture.height)) {
        releaseMirror();
        mirror = makeMirror(mirrorSize.width, mirrorSize.height);
      }
      post ??= lighting(device, land, shadow, atmosphere, airSize, [0, .2, .4, .6, .8, 1], format);
      frame++;
      const light = casters && draws(casters, 0);
      const water = reflected && draws(reflected, 1);
      const main = draws(scene, 2);
      bind(device, [...(water ?? []), ...(light ?? []), ...main], arena);
      if (water) render(enc, mirror.depth, water, undefined, mirror.colors);
      if (light) render(enc, shadow, light);
      render(enc, land.depth, main, undefined, land.colors);
      land.mips(enc);
      post.draw(enc, uniforms, destination);
    },
    dispose() {
      post?.dispose();
      land?.dispose();
      releaseMirror();
      arena.buffer.destroy();
    },
  };
}
