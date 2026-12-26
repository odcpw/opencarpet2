import { bind, prepare, render } from './geometry.mjs';
import { landscape, lighting, reflectionTargets } from './resident.mjs';

// One instance per simultaneous projection. Device pipelines, texture uploads,
// static meshes and the light map can be shared. Keep every camera-dependent
// value (including the water reflection and dynamic uniforms) local to a view.
export function outdoorView(device, { shadow, texture, atmosphere, format }) {
  const makeMirror = reflectionTargets(device);
  let mirror = makeMirror(1, 1);
  let land, post, frame = 0;
  const batch = {
    values: new Float32Array(16384),
    buffer: device.createBuffer({ size: 65536, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST }),
    ranges: new Map(),
    used: 0,
  };
  // Uncapped views can submit several frames before the browser returns
  // the first mapping. Grow on demand, with a 12.5 MiB ceiling per view.
  // A larger frame or a busy queue still has the direct write path.
  const transfers = [];
  function nextTransfer() {
    const available = transfers.find(buffer => buffer.mapState === 'mapped');
    if (available || transfers.length >= 10) return available;
    const buffer = device.createBuffer({
      size: 1280 * 1024, usage: GPUBufferUsage.MAP_WRITE | GPUBufferUsage.COPY_SRC, mappedAtCreation: true,
    });
    transfers.push(buffer);
    return buffer;
  }
  let encoder, transfer, mapped, used;
  const arena = {
    batch,
    upload(buffer, values, words = values.length, offset = 0) {
      if (!mapped || used + words > mapped.length) {
        device.queue.writeBuffer(buffer, offset, values, 0, words);
        return;
      }
      mapped.set(values.length === words ? values : values.subarray(0, words), used);
      encoder.copyBufferToBuffer(transfer, used * 4, buffer, offset, words * 4);
      used += words;
    },
    rigid: new WeakMap(),
    scratch: new Float32Array(0),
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
        state = { ...program, program, instances: new WeakMap() };
        cache.set(material, state);
      }
      draw.reflection = mirror;
      return prepare(device, state, draw, texture, frame, arena);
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
      const blast = texture(uniforms.blastMap.value, false);
      post ??= lighting(device, land, shadow, atmosphere, airSize, [0, .2, .4, .6, .8, 1], format, blast.view, arena.upload);
      frame++;
      encoder = enc;
      transfer = nextTransfer();
      mapped = transfer && new Float32Array(transfer.getMappedRange());
      used = 0;
      batch.used = 0;
      batch.ranges.clear();
      const light = casters && draws(casters, 0);
      const water = reflected && draws(reflected, 1);
      const main = draws(scene, 2);
      if (batch.used) arena.upload(batch.buffer, batch.values, batch.used);
      bind(device, [...(water ?? []), ...(light ?? []), ...main], arena);
      if (water) render(enc, mirror.depth, water, undefined, mirror.colors);
      if (light) render(enc, shadow, light);
      render(enc, land.depth, main, undefined, land.colors);
      land.mips(enc);
      post.draw(enc, uniforms, destination);
      transfer?.unmap();
      mapped = encoder = undefined;
    },
    submitted() {
      // Remap only after submission. A lost device rejects pending maps.
      transfer?.mapAsync(GPUMapMode.WRITE).catch(() => {});
    },
    dispose() {
      post?.dispose();
      land?.dispose();
      releaseMirror();
      for (const buffer of transfers) buffer.destroy();
      batch.buffer.destroy();
      arena.buffer.destroy();
    },
  };
}
