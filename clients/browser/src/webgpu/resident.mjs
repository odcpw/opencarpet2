import { attachment, depthTarget, mipGenerator } from './geometry.mjs';

export function reflectionTargets(device) {
  const mirrorSampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear' });
  return function reflectionTarget(width, height) {
    const texture = device.createTexture({
      size: [width, height],
      format: 'rgba8unorm',
      usage: attachment | GPUTextureUsage.COPY_SRC,
    });
    const view = texture.createView();
    return {
      texture,
      view,
      sampler: mirrorSampler,
      depth: depthTarget(device, width, height),
      colors: [{ view, loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 0] }],
    };
  };
}

export function landscape(device, base) {
  const { width, height } = base;
  const samples = base.samples || 1;
  const format = base.texture.type === 1016 ? 'rgba16float' : 'rgba8unorm';
  const mipLevelCount = 1 + Math.floor(Math.log2(Math.max(width, height)));
  const color = device.createTexture({
    size: [width, height],
    format,
    mipLevelCount,
    usage: attachment | GPUTextureUsage.COPY_SRC,
  });
  const view = color.createView({ baseMipLevel: 0, mipLevelCount: 1 });
  const msaa =
    samples > 1 &&
    device.createTexture({
      size: [width, height],
      format,
      sampleCount: samples,
      usage: GPUTextureUsage.RENDER_ATTACHMENT,
    });
  const colors = [
    {
      view: msaa ? msaa.createView() : view,
      resolveTarget: msaa ? view : undefined,
      loadOp: 'clear',
      storeOp: msaa ? 'discard' : 'store',
      clearValue: [0, 0, 0, 0],
    },
  ];
  return {
    format,
    samples,
    color,
    colors,
    depth: depthTarget(device, width, height, samples),
    dispose() {
      if (msaa) msaa.destroy();
      color.destroy();
      this.depth.destroy();
    },
    mips: mipGenerator(device, format)(color),
  };
}

// Run the existing atmosphere and visibility shaders directly on the new
// depth attachments and the terrain pyramid. No frame textures cross APIs.
// Each view owns its camera, depth resolve, atmosphere and colour output.
// Share the immutable shader module and light map between views. A caller
// presenting directly supplies a fresh texture view for every draw.
export function lighting(device, land, shadow, module, airSize, steps, presentationFormat, blastView,
  upload = (buffer, values) => device.queue.writeBuffer(buffer, 0, values)) {
  const format = 'rgba8unorm';
  function stage(vertex, fragment, width, height, resources) {
    const present = vertex === 'worldPlane' && !!presentationFormat;
    const pipe = device.createRenderPipeline({
      layout: 'auto',
      vertex: { module, entryPoint: vertex, constants: present ? { present: true } : {} },
      fragment: { module, entryPoint: fragment, targets: [{ format: present ? presentationFormat : format }] },
    });
    const group = device.createBindGroup({
      layout: pipe.getBindGroupLayout(0),
      entries: Object.entries(resources).map(([binding, resource]) => ({ binding: Number(binding), resource })),
    });
    const output = present ? null : device.createTexture({
      size: [width, height],
      format,
      usage: attachment | GPUTextureUsage.COPY_SRC,
    });
    const offscreen = output?.createView();
    return {
      output,
      draw(enc, timestampWrites, destination) {
        const view = offscreen ?? destination;
        const pass = enc.beginRenderPass({
          colorAttachments: [{ view, loadOp: 'clear', storeOp: 'store' }],
          timestampWrites,
        });
        pass.setPipeline(pipe);
        pass.setBindGroup(0, group);
        pass.draw(6);
        pass.end();
      },
    };
  }
  const { width, height } = land.color;
  const camera = device.createBuffer({ size: 128, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const optics = new Float32Array(68);
  const settings = device.createBuffer({ size: optics.byteLength, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const matrices = new Float32Array(32);
  optics.set(steps, 20);
  const common = {
    0: { buffer: camera },
    1: shadow.createView(),
    2: device.createSampler({ compare: 'less-equal', minFilter: 'linear', magFilter: 'linear' }),
  };
  const air = stage('plane', 'atmosphere', airSize.width, airSize.height, common);
  let depth = land.depth,
    resolve;
  if (land.samples > 1) {
    depth = depthTarget(device, width, height);
    const shader = device.createShaderModule({
      code: `
      @group(0) @binding(0) var src:texture_depth_multisampled_2d;
      @vertex fn fullscreen(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
        return vec4f(vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.,0.,1.);
      }
      @fragment fn sampleDepth(@builtin(position) p:vec4f)->@builtin(frag_depth) f32{
        return textureLoad(src,vec2i(p.xy),0);
      }`,
    });
    const pipe = device.createRenderPipeline({
      layout: 'auto',
      vertex: { module: shader },
      fragment: { module: shader, targets: [] },
      depthStencil: { format: 'depth24plus', depthWriteEnabled: true, depthCompare: 'always' },
    });
    const group = device.createBindGroup({
      layout: pipe.getBindGroupLayout(0),
      entries: [{ binding: 0, resource: land.depth.createView() }],
    });
    const view = depth.createView();
    resolve = (enc) => {
      const pass = enc.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: { view, depthLoadOp: 'clear', depthClearValue: 1, depthStoreOp: 'store' },
      });
      pass.setPipeline(pipe);
      pass.setBindGroup(0, group);
      pass.draw(3);
      pass.end();
    };
  }
  const world = stage('worldPlane', 'composite', width, height, {
    ...common,
    4: { buffer: settings },
    5: land.color.createView(),
    6: depth.createView(),
    7: air.output.createView(),
    8: device.createSampler({ minFilter: 'linear', magFilter: 'linear', mipmapFilter: 'linear' }),
    9: device.createSampler(),
    ...(blastView && { 10: blastView }),
  });
  return {
    world,
    air,
    steps,
    dispose() {
      if (depth !== land.depth) depth.destroy();
      camera.destroy();
      settings.destroy();
      air.output.destroy();
      world.output?.destroy();
    },
    draw(enc, u, destination, stamp) {
      // The inverse projection can be asymmetric. Keep the actual lens and
      // light transform for this view rather than deriving them from an FOV.
      matrices.set(u.lensInverse.value.elements);
      matrices.set(u.eyeToLight.value.elements, 16);
      u.depthRect.value.toArray(optics, 0);
      u.airUp.value.toArray(optics, 4);
      u.airSun.value.toArray(optics, 8);
      optics[11] = u.airDensity.value;
      u.airFill.value.toArray(optics, 12);
      optics[15] = u.shadowStrength.value;
      u.airDirect.value.toArray(optics, 16);
      optics[19] = u.sceneGain.value;
      u.spellLens?.value.toArray(optics, 28);
      optics[32] = u.spellPressure?.value ?? 0;
      u.blastEast?.value.toArray(optics, 36);
      u.blastSouth?.value.toArray(optics, 40);
      upload(camera, matrices);
      const paths = u.arcPath?.value;
      if (paths) for (let i=0;i<4;i++) paths[i].toArray(optics,44+4*i);
      else optics.fill(0,44);
      const funnel=u.funnel?.value;
      if(funnel){funnel[0].toArray(optics,60);funnel[1].toArray(optics,64);}
      else optics.fill(0,60);
      upload(settings, optics);
      resolve?.(enc);
      air.draw(enc);
      world.draw(enc, stamp, destination);
    },
  };
}
