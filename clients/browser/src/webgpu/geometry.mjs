const attachment = GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING;
function depthTarget(device, width, height, sampleCount = 1) {
  return device.createTexture({ size: [width, height], format: 'depth24plus', usage: attachment, sampleCount });
}

// Mirror and main pipelines have different target formats, but often
// read identical vertex layouts. Upload each static mesh once per layout.
const layouts = new WeakMap();
function meshCache(device, buffer, attrs) {
  if (!layouts.has(device)) layouts.set(device, new Map());
  const cache = layouts.get(device);
  const key = buffer.attributes
    .map((a) => {
      const attr = attrs.find((x) => x.location === a.shaderLocation);
      return attr.name + ':' + attr.type;
    })
    .join(',');
  if (!cache.has(key)) cache.set(key, new WeakMap());
  return cache.get(key);
}
export function materialSource(material, object, shadow) {
  return {
    vertex: material.vertexShader,
    fragment: material.fragmentShader,
    defines: material.defines,
    points: !!object.isPoints,
    instanced: !!object.isInstancedMesh,
    shadow,
  };
}

// The offline compiler removes unused inputs from each stage. Recover
// visibility from its final bindings, including vertex-only texture reads.
// One dynamic uniform offset then covers every object of this material.
function materialLayout(device, spec) {
  const visibility = binding => {
    const tag = '@binding(' + binding + ')';
    return (spec.v.includes(tag) ? GPUShaderStage.VERTEX : 0) |
      (spec.f?.includes(tag) ? GPUShaderStage.FRAGMENT : 0);
  };
  const entries = [{
    binding: 0, visibility: visibility(0),
    buffer: { hasDynamicOffset: true, minBindingSize: spec.slots * 16 },
  }];
  for (const { binding, type, sampled } of spec.textures) {
    entries.push({
      binding, visibility: visibility(binding),
      texture: {
        viewDimension: type.endsWith('Array') ? '2d-array' : '2d',
        sampleType: type.startsWith('u') ? 'uint' : 'float',
      },
    });
    if (sampled) entries.push({ binding: binding + 1, visibility: visibility(binding + 1), sampler: {} });
  }
  return device.createBindGroupLayout({ entries });
}

async function pipeline(device, material, shadow, object, samples, format, compile = globalThis.compileFlight) {
  const spec = await compile(materialSource(material, object, shadow));
  const buffers = [];
  for (const stepMode of ['vertex', 'instance']) {
    const attrs = spec.attrs.filter((a) => {
      const field = object.geometry.attributes[a.name];
      const perInstance =
        /^(col\d|instanceColor)$/.test(a.name) ||
        field?.isInstancedBufferAttribute ||
        field?.data?.isInstancedInterleavedBuffer;
      return !!perInstance === (stepMode === 'instance');
    });
    if (!attrs.length) continue;
    let stride = 0;
    const attributes = attrs.map((a) => {
      const n = Number(a.type.at(-1)) || 1;
      const offset = stride;
      stride += 4 * n;
      return { shaderLocation: a.location, offset, format: n === 1 ? 'float32' : 'float32x' + n };
    });
    buffers.push({ stepMode: object.isPoints ? 'instance' : stepMode, arrayStride: stride, attributes });
  }
  async function module(code) {
    const module = device.createShaderModule({ code });
    const errors = (await module.getCompilationInfo()).messages.filter((m) => m.type === 'error');
    if (errors.length)
      throw Error(
        errors
          .map((m) => m.lineNum + ' ' + m.message)
          .join('\n')
          .slice(0, 1100),
      );
    return module;
  }
  if (material.transparent && ![1, 2].includes(material.blending)) throw Error('Unsupported material blend');
  const dstFactor = material.blending === 2 ? 'one' : 'one-minus-src-alpha';
  const blend = material.transparent
    ? {
        color: { srcFactor: material.premultipliedAlpha ? 'one' : 'src-alpha', dstFactor },
        alpha: { srcFactor: 'one', dstFactor },
      }
    : undefined;
  // Chunk revisions already supply tightly packed Float32 attributes.
  // A slot per attribute lets the light, reflection and colour pipelines
  // read the same immutable allocation despite their different layouts.
  const planar = buffers.length === 1 && spec.attrs.some(a => a.name === 'crag')
    && spec.attrs.length <= device.limits.maxVertexBuffers;
  const inputs = planar ? buffers[0].attributes.map(a => ({
    arrayStride: a.format === 'float32' ? 4 : 4 * Number(a.format.at(-1)),
    attributes: [{ ...a, offset: 0 }],
  })) : buffers.slice();
  // Standard InstancedMesh batches already store four matrix columns
  // and (optionally) RGB in two dense Float32 streams. Preserve shader
  // locations even when a depth shader reads only the matrix.
  const rigid = object.isInstancedMesh && buffers.length === 2 &&
    buffers[1].attributes.every(a => {
      const name = spec.attrs.find(x => x.location === a.shaderLocation).name;
      return (/^col[0-3]$/.test(name) && a.format === 'float32x4') ||
        (name === 'instanceColor' && a.format === 'float32x3');
    });
  if (rigid) {
    const matrix = [], color = [];
    for (const a of buffers[1].attributes) {
      const name = spec.attrs.find(x => x.location === a.shaderLocation).name;
      if (name === 'instanceColor') color.push({ ...a, offset: 0 });
      else matrix.push({ ...a, offset: 16 * Number(name.at(-1)) });
    }
    inputs[1] = { stepMode: 'instance', arrayStride: 64, attributes: matrix };
    if (color.length) inputs.push({ stepMode: 'instance', arrayStride: 12, attributes: color });
  }
  const layout = materialLayout(device, spec);
  const pipe = await device.createRenderPipelineAsync({
    layout: device.createPipelineLayout({ bindGroupLayouts: [layout] }),
    vertex: { module: await module(spec.v), buffers: inputs },
    fragment: spec.f ? { module: await module(spec.f), targets: shadow ? [] : [{ format, blend }] } : undefined,
    primitive: {
      cullMode: material.side === 2 ? 'none' : material.side === 1 ? 'front' : 'back',
      frontFace: 'cw',
    },
    depthStencil: {
      format: 'depth24plus',
      depthWriteEnabled: shadow || material.depthWrite,
      depthCompare: shadow || material.depthTest ? 'less-equal' : 'always',
      depthBias: shadow ? 2 : 0,
      depthBiasSlopeScale: shadow ? 1.3 : 0,
    },
    multisample: { count: shadow ? 1 : samples },
  });
  const slot = (name) => spec.fields.find((f) => f.name === name).slot * 4;
  return {
    spec,
    pipe,
    buffers,
    model: slot('modelMatrix'),
    modelView: slot('modelViewMatrix'),
    layout,
    geometry: meshCache(device, buffers[0], spec.attrs),
    planar, rigid,
    instances: new WeakMap(),
  };
}

const sharedMeshes = new WeakMap();
// A separate version per device is important when a view has been culled,
// is still warming, or has temporarily fallen back to the GL renderer.
export function preparePlanar(device, geometry, arena) {
  let cache = sharedMeshes.get(device);
  if (!cache) sharedMeshes.set(device, cache = new WeakMap());
  const data = cache.get(geometry);
  const version = geometry.attributes.position.version;
  if (data?.version === version) return data;

  const range = geometry.userData?.reliefRange;
  if (range && (!data || data.dynamic)) {
    const resident = data ?? allocatePlanar(device, geometry, cache, true);
    // A newly created GPU buffer is zero-filled. Later missing revisions
    // require a complete snapshot, even when this edit touched one row.
    const partial = (data?.version ?? 0) === version - 1;
    const send = (offset, values) => {
      if (!values.length) return;
      if (arena) arena.upload(resident.vertex, values, values.length, offset);
      else device.queue.writeBuffer(resident.vertex, offset, values);
    };
    for (const [name, offset] of resident.offsets) {
      const { array, itemSize } = geometry.attributes[name];
      if (name === 'rock') continue; // smooth relief always uses zero
      if (!partial) send(offset, array);
      else for (let i = 0; i < range.spans.length; i += 2) {
        const coarse = range.spans[i] === range.coarse;
        if (coarse && name === 'crag') continue;
        if (!coarse && (name === 'wallAxes' || (name === 'mapUv' && range.indices))) continue;
        const begin = range.spans[i] * itemSize;
        const end = range.spans[i + 1] * itemSize;
        send(offset + begin * 4, array.subarray(begin, end));
      }
    }
    if (range.indices) {
      const index = geometry.index.array;
      send(resident.indexOffset,
        new Float32Array(index.buffer, index.byteOffset, (range.indices + 1) >> 1));
    }
    resident.version = version;
    return resident;
  }
  return allocatePlanar(device, geometry, cache, false);
}

function allocatePlanar(device, geometry, cache, dynamic) {
  const previous = cache.get(geometry);
  const offsets = new Map();
  let size = 0;
  for (const [name, attr] of Object.entries(geometry.attributes)) {
    if (!(attr.array instanceof Float32Array) || attr.normalized || attr.isInterleavedBufferAttribute) continue;
    offsets.set(name, size);
    size += attr.array.byteLength;
  }
  const indices = geometry.index.array;
  const buffer = device.createBuffer({
    size: (size + indices.byteLength + 3) & ~3,
    usage: GPUBufferUsage.VERTEX | GPUBufferUsage.INDEX | (dynamic ? GPUBufferUsage.COPY_DST : 0),
    mappedAtCreation: !dynamic,
  });
  if (!dynamic) {
    const bytes = new Uint8Array(buffer.getMappedRange());
    for (const [name, offset] of offsets) {
      const a = geometry.attributes[name].array;
      bytes.set(new Uint8Array(a.buffer, a.byteOffset, a.byteLength), offset);
    }
    bytes.set(new Uint8Array(indices.buffer, indices.byteOffset, indices.byteLength), size);
    buffer.unmap();
  }
  if (!previous) {
    const dispose = () => {
      geometry.removeEventListener('dispose', dispose);
      const current = cache.get(geometry);
      current.retired = true;
      current.vertex.destroy();
      cache.delete(geometry);
    };
    geometry.addEventListener('dispose', dispose);
  } else {
    previous.retired = true;
    previous.vertex.destroy();
  }
  const data = { vertex: buffer, index: buffer, indexOffset: size, offsets, dynamic,
    version: geometry.attributes.position.version, format: indices instanceof Uint32Array ? 'uint32' : 'uint16' };
  cache.set(geometry, data);
  return data;
}

function planarMesh(device, geometry, attrs, arena) {
  const data = preparePlanar(device, geometry, arena);
  const slots = attrs.map(({ name, type }) => {
    if (!data.offsets.has(name) || geometry.attributes[name].itemSize !== (Number(type.at(-1)) || 1))
      throw Error('Unsupported vertex stream: ' + name);
    return data.offsets.get(name);
  });
  return { ...data, allocation: data, slots };
}

function upload(device, array, usage) {
  const buf = device.createBuffer({ size: (array.byteLength + 3) & ~3, usage, mappedAtCreation: true });
  new Uint8Array(buf.getMappedRange()).set(new Uint8Array(array.buffer, array.byteOffset, array.byteLength));
  buf.unmap();
  return buf;
}

// Writes snapshot the source immediately. Keep one scratch array for
// the view and grow live GPU allocations geometrically as debris appears.
function staging(arena, words) {
  if (arena.scratch.length < words)
    arena.scratch = new Float32Array(2 ** Math.ceil(Math.log2(words)));
  return arena.scratch.subarray(0, words);
}

function updateStream(device, arena, previous, values) {
  if (!previous || previous.size < values.byteLength) {
    const size = Math.max(256, 2 ** Math.ceil(Math.log2(values.byteLength)));
    const buffer = device.createBuffer({ size, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST });
    previous?.destroy();
    previous = buffer;
  }
  if (values.length) {
    if (arena.upload) arena.upload(previous, values);
    else device.queue.writeBuffer(previous, 0, values);
  }
  return previous;
}

function copyRigid(o, count, values) {
  values.set(o.instanceMatrix.array.subarray(0, count * 16));
  if (o.instanceColor) values.set(o.instanceColor.array.subarray(0, count * 3), count * 16);
  return values;
}

// Small animated sprite batches can otherwise submit hundreds of
// single-matrix writes per second. Give them disjoint ranges in a single
// frame upload. Larger batches and overflow use the normal resident path.
function smallBatch(batch, object, count) {
  const cached = batch.ranges.get(object);
  if (cached) return cached;
  const start = batch.used, end = start + count * (object.instanceColor ? 19 : 16);
  if (end > batch.values.length) return;
  copyRigid(object, count, batch.values.subarray(start, end));
  const entry = { buffer: batch.buffer, offset: start * 4,
    colorOffset: object.instanceColor ? (start + count * 16) * 4 : 0 };
  batch.ranges.set(object, entry);
  batch.used = end;
  return entry;
}

function stream(device, layout, attrs, geometry, object, previous, arena) {
  const instanced = layout.stepMode === 'instance' && !object.isPoints;
  const count = instanced
    ? object.isInstancedMesh
      ? object.count
      : geometry.instanceCount
    : geometry.attributes.position.count;
  const stride = layout.arrayStride / 4,
    values = arena ? staging(arena, stride * count) : new Float32Array(stride * count);
  for (const { shaderLocation, offset } of layout.attributes) {
    const { name, type } = attrs.find((a) => a.location === shaderLocation);
    const column = name.match(/^col(\d)$/);
    const a = column
      ? object.instanceMatrix
      : name === 'instanceColor'
        ? object.instanceColor
        : geometry.attributes[name];
    const size = Number(type.at(-1)) || 1;
    if (!a) throw Error('Missing attribute ' + name + ' ' + object.name);
    const base = column ? Number(column[1]) * 4 : 0;
    if (a.array instanceof Float32Array && !a.normalized) {
      const source = a.array,
        step = a.data?.stride ?? a.itemSize;
      for (let i = 0, from = (a.offset ?? 0) + base, to = offset / 4; i < count; i++, from += step, to += stride) {
        values[to] = source[from];
        if (size > 1) values[to + 1] = source[from + 1];
        if (size > 2) values[to + 2] = source[from + 2];
        if (size > 3) values[to + 3] = source[from + 3];
      }
    } else {
      for (let i = 0; i < count; i++)
        for (let j = 0; j < size; j++) values[stride * i + offset / 4 + j] = a.getComponent(i, base + j);
    }
  }
  if (arena) return updateStream(device, arena, previous, values);
  if (previous && previous.size >= values.byteLength) {
    device.queue.writeBuffer(previous, 0, values);
    return previous;
  }
  previous?.destroy();
  return upload(device, values, GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST);
}

function pack(spec, draw, array) {
  // Reuse scratch storage while keeping missing fields and padding zero.
  array.fill(0);
  const { cam, object: o, material: m } = draw;
  const matrices = {
    viewMatrix: cam.matrixWorldInverse,
    projectionMatrix: cam.projectionMatrix,
    modelViewMatrix: o.modelViewMatrix,
    modelMatrix: o.matrixWorld,
    cameraPosition: cam.position,
    reflectionPass: draw.mirror,
    viewportHeight: draw.height,
    flightSize: {
      toArray(a, i) {
        a[i] = draw.width;
        a[i + 1] = draw.height;
      },
    },
  };
  for (const { name, slot, type, count } of spec.fields) {
    const value = matrices[name] ?? m.uniforms[name]?.value;
    if (value == null) continue;
    for (let i = 0; i < count; i++) {
      if (count > 1 && type.startsWith('vec') && ArrayBuffer.isView(value)) {
        const n = Number(type.at(-1));
        array.set(value.subarray(n * i, n * (i + 1)), 4 * (slot + i));
        continue;
      }
      const v = count > 1 ? value[i] : value;
      if (v == null) continue;
      if (type === 'mat3') {
        for (let col = 0; col < 3; col++)
          for (let row = 0; row < 3; row++) array[4 * (slot + 3 * i + col) + row] = v.elements[3 * col + row];
      } else if (type === 'int') new Int32Array(array.buffer)[4 * (slot + i)] = v;
      else if (typeof v === 'number' || typeof v === 'boolean') array[4 * (slot + i)] = Number(v);
      else if (v.toArray) v.toArray(array, 4 * (slot + i));
      else throw Error('Unsupported uniform ' + name);
    }
  }
}

function mipGenerator(device, format) {
  const module = device.createShaderModule({
    code: `
    @group(0) @binding(0) var src:texture_2d<f32>;
    @group(0) @binding(1) var linear:sampler;
    @vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
      return vec4f(vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.,0.,1.);
    }
    @fragment fn fragment(@builtin(position) p:vec4f)->@location(0) vec4f {
      let size=max(vec2u(1),textureDimensions(src)/2u);
      let dims=textureDimensions(src);
      // NVIDIA GL uses area weights on an odd reduction. Its paired even
      // axis starts one source texel earlier, clamped at the left/top edge.
      // Preserve that footprint for HDR bloom, including the 45 -> 22 step.
      if (${format === 'rgba16float' && device.adapterInfo.vendor === 'nvidia'} && any(dims%2u!=vec2u(0))) {
        let odd=dims%2u!=vec2u(0);
        let n=vec2f(size);
        let i=floor(p.xy);
        let a=n-i;
        let c=select(vec2f(0),(i+1.)/vec2f(dims),odd);
        let lo=(2.*i+select(vec2f(0),.5+n/(a+n),odd))/vec2f(dims);
        let hi=(2.*i+2.5)/vec2f(dims);
        let v=textureSampleLevel(src,linear,lo,0.);
        if (!odd.x) { return mix(v,textureSampleLevel(src,linear,vec2f(lo.x,hi.y),0.),c.y); }
        let row=mix(v,textureSampleLevel(src,linear,vec2f(hi.x,lo.y),0.),c.x);
        if (!odd.y) { return row; }
        return mix(row,mix(textureSampleLevel(src,linear,vec2f(lo.x,hi.y),0.),
                           textureSampleLevel(src,linear,hi,0.),c.x),c.y);
      }
      return textureSampleLevel(src,linear,p.xy/vec2f(size),0.);
    }`,
  });
  const pipeline = device.createRenderPipeline({
    layout: 'auto',
    vertex: { module },
    fragment: { module, targets: [{ format }] },
  });
  const sampler = device.createSampler({ minFilter: 'linear', magFilter: 'linear' });
  return (texture) => {
    const levels = [];
    for (let layer = 0; layer < texture.depthOrArrayLayers; layer++) {
      const view = (i) =>
        texture.createView({
          dimension: '2d',
          baseArrayLayer: layer,
          arrayLayerCount: 1,
          baseMipLevel: i,
          mipLevelCount: 1,
        });
      for (let i = 1; i < texture.mipLevelCount; i++) {
        const group = device.createBindGroup({
          layout: pipeline.getBindGroupLayout(0),
          entries: [
            { binding: 0, resource: view(i - 1) },
            { binding: 1, resource: sampler },
          ],
        });
        levels.push({ group, view: view(i) });
      }
    }
    return (enc, stamp) => {
      for (const { group, view } of levels) {
        const pass = enc.beginRenderPass({
          colorAttachments: [{ view, loadOp: 'clear', storeOp: 'store' }],
          timestampWrites: view === levels.at(-1).view ? stamp : undefined,
        });
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, group);
        pass.draw(3);
        pass.end();
      }
    };
  };
}

function textures(device) {
  const cache = new WeakMap(),
    mips = new Map();
  const address = (x) => (x === 1000 ? 'repeat' : x === 1002 ? 'mirror-repeat' : 'clamp-to-edge');
  return (tex, array) => {
    let entry = cache.get(tex);
    if (entry?.version === tex.version) return entry;
    const { data, width, height, depth = 1 } = tex.image;
    const format = { 1023: 'rgba8unorm', 1028: 'r8unorm', 1030: 'rg8unorm', 1029: 'r32uint' }[tex.format];
    if (!format || (!data && !tex.isCanvasTexture) || tex.flipY || tex.colorSpace || tex.mipmaps?.length)
      throw Error(
        'Unknown texture ' + [tex.name, tex.format, tex.type, tex.flipY, tex.colorSpace, tex.mipmaps?.length],
      );
    const mipLevelCount = tex.generateMipmaps ? 1 + Math.floor(Math.log2(Math.max(width, height))) : 1;

    const size = [width, height, depth];
    if (!entry) {
      const texture = device.createTexture({
        size,
        mipLevelCount,
        format,
        usage: attachment | GPUTextureUsage.COPY_DST,
      });
      const sampler = device.createSampler({
        addressModeU: address(tex.wrapS),
        addressModeV: address(tex.wrapT),
        minFilter: tex.minFilter >= 1006 ? 'linear' : 'nearest',
        magFilter: tex.magFilter === 1006 ? 'linear' : 'nearest',
        mipmapFilter: tex.minFilter === 1008 ? 'linear' : 'nearest',
        maxAnisotropy: tex.anisotropy,
      });
      entry = { texture, sampler, view: texture.createView({ dimension: array ? '2d-array' : '2d' }) };
      cache.set(tex, entry);
    }
    // Illustrated sprite cards are already painted into small 2D canvases.
    // Browser external copies can synchronously wait for the graphics queue
    // on the first appearance of each pose. Upload the same premultiplied
    // texels as one write, retaining the external path for large atlases.
    const ink = tex.isCanvasTexture && tex.premultiplyAlpha && format === 'rgba8unorm'
      && width * height <= 512 * 512 && tex.image.getContext?.('2d');
    if (ink) {
      const rgba = ink.getImageData(0, 0, width, height).data;
      for (let i = 0; i < rgba.length; i += 4) {
        const alpha = rgba[i + 3];
        if (alpha === 255) continue;
        rgba[i] = Math.round(rgba[i] * alpha / 255);
        rgba[i + 1] = Math.round(rgba[i + 1] * alpha / 255);
        rgba[i + 2] = Math.round(rgba[i + 2] * alpha / 255);
      }
      device.queue.writeTexture({ texture: entry.texture }, rgba, { bytesPerRow: width * 4 }, size);
    } else if (tex.isCanvasTexture)
      device.queue.copyExternalImageToTexture(
        { source: tex.image },
        { texture: entry.texture, premultipliedAlpha: tex.premultiplyAlpha },
        size,
      );
    else
      device.queue.writeTexture(
        { texture: entry.texture },
        data,
        { bytesPerRow: data.byteLength / height / depth, rowsPerImage: height },
        size,
      );
    if (mipLevelCount > 1) {
      const enc = device.createCommandEncoder();
      if (!mips.has(format)) mips.set(format, mipGenerator(device, format));
      mips.get(format)(entry.texture)(enc);
      device.queue.submit([enc.finish()]);
    }
    entry.version = tex.version;
    return entry;
  };
}

function prepare(device, desc, draw, texture, frame, arena) {
  const { pipe, buffers, spec, geometry } = desc;
  // Draw lists are collected before any pass is encoded. Only the
  // object's own matrix/colour attributes are independent of the camera.
  const instances = desc.rigid ? arena.rigid : desc.instances;
  const { geom: g, object: o, material: m, group } = draw;
  let mesh = geometry.get(g);
  if (desc.planar) {
    if (!mesh || mesh.allocation.retired || mesh.version !== g.attributes.position.version) {
      mesh = planarMesh(device, g, spec.attrs, arena);
      geometry.set(g, mesh);
    }
  } else if (!mesh) {
    mesh = { vertex: stream(device, buffers[0], spec.attrs, g, o), version: g.attributes.position.version };
    if (g.index) {
      mesh.index = upload(device, g.index.array, GPUBufferUsage.INDEX);
      mesh.format = g.index.array instanceof Uint32Array ? 'uint32' : 'uint16';
    }
    geometry.set(g, mesh);
  } else if (mesh.version !== g.attributes.position.version) {
    mesh.vertex = stream(device, buffers[0], spec.attrs, g, o, mesh.vertex, arena);
    mesh.version = g.attributes.position.version;
  }
  const count = o.isInstancedMesh ? o.count : g.isInstancedBufferGeometry ? g.instanceCount : 1;
  const packed = desc.rigid && o.instanceMatrix.count <= 64 && count > 0
    ? smallBatch(arena.batch, o, count) : undefined;
  let instance = packed ?? instances.get(o);
  const version =
    buffers.length === 1
      ? undefined
      : (o.instanceMatrix?.version ??
        Object.values(g.attributes).find((a) => a.data?.isInstancedInterleavedBuffer)?.data.version ??
        Object.values(g.attributes).find((a) => a.isInstancedBufferAttribute)?.version);
  if (
    buffers.length > 1 && !packed &&
    (!instance ||
      instance.version !== version ||
      instance.colorVersion !== o.instanceColor?.version ||
      instance.count !== count)
  ) {
    instance = {
      buffer: desc.rigid
        ? updateStream(device, arena, instance?.buffer, copyRigid(o, count, staging(arena, count * (o.instanceColor ? 19 : 16))))
        : stream(device, buffers[1], spec.attrs, g, o, instance?.buffer, arena),
      colorOffset: desc.rigid && o.instanceColor ? count * 64 : 0,
      version,
      count,
      colorVersion: o.instanceColor?.version,
    };
    instances.set(o, instance);
  }
  const start = Math.max(g.drawRange.start, group?.start ?? 0);
  const end = Math.min(
    g.index?.count ?? g.attributes.position.count,
    g.drawRange.start + g.drawRange.count,
    group ? group.start + group.count : Infinity,
  );
  // A pipeline descriptor belongs to one material and pass. Snapshot
  // its shared uniforms once per publication. Only the object matrices
  // vary across the chunks and relief groups in that pass.
  if (desc.frame !== frame) {
    desc.frame = frame;
    desc.uniforms ??= new Float32Array(spec.slots * 4);
    pack(spec, draw, desc.uniforms);
    const entries = [];
    for (const { binding, name, type, sampled } of spec.textures) {
      const tex =
        name === 'reflectionMap' ? draw.reflection : texture(m.uniforms[name].value, type.endsWith('Array'));
      entries.push({ binding, resource: tex.view });
      if (sampled) entries.push({ binding: binding + 1, resource: tex.sampler });
    }
    if (!desc.entries || entries.some((entry, i) => entry.resource !== desc.entries[i].resource)) {
      desc.entries = entries;
      desc.group = undefined;
    }
  }
  return {
    pipe,
    mesh,
    instance,
    desc,
    object: o,
    modelView: draw.modelView ?? o.modelViewMatrix,
    start: o.isPoints ? 0 : start,
    count: o.isPoints ? 6 : end - start,
    instances: o.isPoints ? end - start : count,
  };
}

function bind(device, list, arena) {
  let offset = 0,
    previous;
  for (const item of list) {
    const { desc, object } = item;
    // Relief batches split one mesh into small draws. Their material
    // and transform remain identical across the contiguous groups.
    if (previous?.object === object && previous.desc === desc) {
      item.group = previous.group;
      item.offset = previous.offset;
      continue;
    }
    previous = item;
    const size = desc.uniforms.byteLength;
    if (offset + size > arena.buffer.size) throw Error('Flight uniform buffer too small');
    const word = offset / 4;
    arena.values.set(desc.uniforms, word);
    object.matrixWorld.toArray(arena.values, word + desc.model);
    item.modelView.toArray(arena.values, word + desc.modelView);
    if (!desc.group || desc.buffer !== arena.buffer) {
      desc.buffer = arena.buffer;
      desc.group = device.createBindGroup({
        layout: desc.layout,
        entries: [{ binding: 0, resource: { buffer: arena.buffer, size } }, ...desc.entries],
      });
    }
    item.group = desc.group;
    item.offset = offset;
    offset += Math.ceil(size / 256) * 256;
  }
  if (offset) {
    if (arena.upload) arena.upload(arena.buffer, arena.values, offset / 4);
    else device.queue.writeBuffer(arena.buffer, 0, arena.values, 0, offset / 4);
  }
  return offset;
}

function render(encoder, texture, list, timestampWrites, colorAttachments = []) {
  const pass = encoder.beginRenderPass({
    colorAttachments,
    timestampWrites,
    depthStencilAttachment: {
      view: texture.createView(),
      depthLoadOp: 'clear',
      depthClearValue: 1,
      depthStoreOp: 'store',
    },
  });
  // WebGPU bindings persist for the pass. Preserve draw order, in
  // particular for translucent cards and adjacent groups of the same mesh.
  const offset = new Uint32Array(1);
  let pipe, group, vertex, instance, index;
  for (const d of list) {
    if (!d.count || !d.instances) continue;
    if (pipe !== d.pipe) {
      pipe = d.pipe;
      pass.setPipeline(pipe);
    }
    if (group !== d.group || offset[0] !== d.offset) {
      group = d.group;
      offset[0] = d.offset;
      pass.setBindGroup(0, group, offset, 0, 1);
    }
    if (vertex !== d.mesh) {
      vertex = d.mesh;
      if (vertex.slots) {
        for (let i = 0; i < vertex.slots.length; i++) pass.setVertexBuffer(i, vertex.vertex, vertex.slots[i]);
        instance = undefined;
      } else pass.setVertexBuffer(0, vertex.vertex);
    }
    if (d.instance && instance !== d.instance) {
      instance = d.instance;
      pass.setVertexBuffer(1, instance.buffer, instance.offset ?? 0);
      if (instance.colorOffset) pass.setVertexBuffer(2, instance.buffer, instance.colorOffset);
    }
    if (d.mesh.index) {
      if (index !== d.mesh.index) {
        index = d.mesh.index;
        pass.setIndexBuffer(index, d.mesh.format, d.mesh.indexOffset ?? 0);
      }
      pass.drawIndexed(d.count, d.instances, d.start);
    } else pass.draw(d.count, d.instances, d.start);
  }
  pass.end();
}

export { attachment, depthTarget, pipeline, mipGenerator, textures, prepare, bind, render };
