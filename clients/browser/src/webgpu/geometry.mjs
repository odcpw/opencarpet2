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
  const pipe = await device.createRenderPipelineAsync({
    layout: 'auto',
    vertex: { module: await module(spec.v), buffers },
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
    groups: new Map(),
    layout: pipe.getBindGroupLayout(0),
    geometry: meshCache(device, buffers[0], spec.attrs),
    instances: new WeakMap(),
  };
}

function upload(device, array, usage) {
  const buf = device.createBuffer({ size: (array.byteLength + 3) & ~3, usage, mappedAtCreation: true });
  new Uint8Array(buf.getMappedRange()).set(new Uint8Array(array.buffer, array.byteOffset, array.byteLength));
  buf.unmap();
  return buf;
}

function stream(device, layout, attrs, geometry, object, previous) {
  const instanced = layout.stepMode === 'instance' && !object.isPoints;
  const count = instanced
    ? object.isInstancedMesh
      ? object.count
      : geometry.instanceCount
    : geometry.attributes.position.count;
  const stride = layout.arrayStride / 4,
    values = new Float32Array(stride * count);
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
  if (previous && previous.size >= values.byteLength) {
    device.queue.writeBuffer(previous, 0, values);
    return previous;
  }
  previous?.destroy();
  return upload(device, values, GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST);
}

function pack(spec, draw) {
  const array = new Float32Array(spec.slots * 4);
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
  return array;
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

function prepare(device, desc, draw, texture, frame) {
  const { pipe, buffers, spec, geometry, instances } = desc;
  const { geom: g, object: o, material: m, group } = draw;
  let mesh = geometry.get(g);
  if (!mesh) {
    mesh = { vertex: stream(device, buffers[0], spec.attrs, g, o), version: g.attributes.position.version };
    if (g.index) {
      mesh.index = upload(device, g.index.array, GPUBufferUsage.INDEX);
      mesh.format = g.index.array instanceof Uint32Array ? 'uint32' : 'uint16';
    }
    geometry.set(g, mesh);
  } else if (mesh.version !== g.attributes.position.version) {
    mesh.vertex = stream(device, buffers[0], spec.attrs, g, o, mesh.vertex);
    mesh.version = g.attributes.position.version;
  }
  const count = o.isInstancedMesh ? o.count : g.isInstancedBufferGeometry ? g.instanceCount : 1;
  let instance = instances.get(o);
  const version =
    buffers.length === 1
      ? undefined
      : (o.instanceMatrix?.version ??
        Object.values(g.attributes).find((a) => a.data?.isInstancedInterleavedBuffer)?.data.version ??
        Object.values(g.attributes).find((a) => a.isInstancedBufferAttribute)?.version);
  if (
    buffers.length > 1 &&
    (!instance ||
      instance.version !== version ||
      instance.colorVersion !== o.instanceColor?.version ||
      instance.count !== count)
  ) {
    instance = {
      buffer: stream(device, buffers[1], spec.attrs, g, o, instance?.buffer),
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
    desc.uniforms = pack(spec, draw);
    const entries = [];
    for (const { binding, name, type, sampled } of spec.textures) {
      const tex =
        name === 'reflectionMap' ? draw.reflection : texture(m.uniforms[name].value, type.endsWith('Array'));
      entries.push({ binding, resource: tex.view });
      if (sampled) entries.push({ binding: binding + 1, resource: tex.sampler });
    }
    if (!desc.entries || entries.some((entry, i) => entry.resource !== desc.entries[i].resource)) {
      desc.entries = entries;
      desc.groups.clear();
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
      continue;
    }
    previous = item;
    const size = desc.uniforms.byteLength;
    if (offset + size > arena.buffer.size) throw Error('Flight uniform buffer too small');
    const word = offset / 4;
    arena.values.set(desc.uniforms, word);
    object.matrixWorld.toArray(arena.values, word + desc.model);
    item.modelView.toArray(arena.values, word + desc.modelView);
    let group = desc.groups.get(offset);
    if (!group) {
      group = device.createBindGroup({
        layout: desc.layout,
        entries: [{ binding: 0, resource: { buffer: arena.buffer, offset, size } }, ...desc.entries],
      });
      desc.groups.set(offset, group);
    }
    item.group = group;
    offset += Math.ceil(size / 256) * 256;
  }
  if (offset) device.queue.writeBuffer(arena.buffer, 0, arena.values, 0, offset / 4);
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
  let pipe, group, vertex, instance, index;
  for (const d of list) {
    if (!d.count || !d.instances) continue;
    if (pipe !== d.pipe) {
      pipe = d.pipe;
      pass.setPipeline(pipe);
    }
    if (group !== d.group) {
      group = d.group;
      pass.setBindGroup(0, group);
    }
    if (vertex !== d.mesh.vertex) {
      vertex = d.mesh.vertex;
      pass.setVertexBuffer(0, vertex);
    }
    if (d.instance && instance !== d.instance.buffer) {
      instance = d.instance.buffer;
      pass.setVertexBuffer(1, instance);
    }
    if (d.mesh.index) {
      if (index !== d.mesh.index) {
        index = d.mesh.index;
        pass.setIndexBuffer(index, d.mesh.format);
      }
      pass.drawIndexed(d.count, d.instances, d.start);
    } else pass.draw(d.count, d.instances, d.start);
  }
  pass.end();
}

export { attachment, depthTarget, pipeline, mipGenerator, textures, prepare, bind, render };
