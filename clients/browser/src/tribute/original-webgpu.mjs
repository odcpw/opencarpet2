// Lazy entry point. The player never sends source, frames or assets to a
// compiler. Match the actual materials against the offline WGSL programs.
import { DoubleSide, Frustum, Matrix4, Vector4, WebGLCoordinateSystem } from 'three';
import air from '../webgpu/air.wgsl?raw';
import world from '../webgpu/world.wgsl?raw';
import { depthTarget, pipeline, preparePlanar, textures } from '../webgpu/geometry.mjs';
import { outdoorView } from '../webgpu/view.mjs';

let bank;
async function program(source) {
  const bytes = new TextEncoder().encode(JSON.stringify(source));
  const hash = await crypto.subtle.digest('SHA-256', bytes);
  const key = Array.from(new Uint8Array(hash), x => x.toString(16).padStart(2, '0')).join('');
  const spec = bank[key];
  if (!spec) throw Error('Uncompiled outdoor shader ' + key);
  return spec;
}

export async function createOutdoor(w) {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' });
  if (!adapter || adapter.info.isFallbackAdapter) throw Error('Hardware WebGPU unavailable');
  if (!bank) {
    const bytes = Uint8Array.from(atob(__OUTDOOR_WGSL__), c => c.charCodeAt(0));
    bank = await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))).json();
  }
  const device = await adapter.requestDevice();
  try {
    return outdoor(w, device);
  } catch (error) {
    device.destroy();
    throw error;
  }
}

// Three's WebGLRenderer uploads every visible attribute before calling
// renderBufferDirect, even when a different backend owns the draw. Collect
// the outdoor meshes into Three's own sorted list without staging GL copies.
// The regular GL renderer still handles the HUD, warm-up and fallback.
function outdoorList(renderer) {
  const clip = new Matrix4(), frustum = new Frustum(), center = new Vector4();
  function visit(node, camera, list, order) {
    if (!node.visible) return;
    if (node.layers.test(camera.layers)) {
      if (node.isGroup) order = node.renderOrder;
      if (node.isMesh || node.isPoints) {
        if (!node.frustumCulled || frustum.intersectsObject(node)) {
          const { geometry, material } = node;
          const bounds = node.boundingSphere === undefined ? geometry : node;
          if (!bounds.boundingSphere) bounds.computeBoundingSphere();
          center.copy(bounds.boundingSphere.center).applyMatrix4(node.matrixWorld).applyMatrix4(clip);
          if (Array.isArray(material)) {
            for (const group of geometry.groups) {
              const m = material[group.materialIndex];
              if (m?.visible) list.push(node, geometry, m, order, center.z, group);
            }
          } else if (material.visible) list.push(node, geometry, material, order, center.z, null);
        }
      } else if (node.isLOD || node.isSprite || node.isLine) return false;
    }
    for (const child of node.children) if (visit(child, camera, list, order) === false) return false;
  }
  return (scene, camera, emit) => {
    if (scene.overrideMaterial || camera.isArrayCamera || renderer.xr.isPresenting) return false;
    if (scene.matrixWorldAutoUpdate) scene.updateMatrixWorld();
    if (camera.parent === null && camera.matrixWorldAutoUpdate) camera.updateMatrixWorld();
    clip.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
    frustum.setFromProjectionMatrix(clip, WebGLCoordinateSystem, camera.reversedDepth);
    const list = renderer.renderLists.get(scene, 0);
    list.init();
    if (visit(scene, camera, list, 0) === false || list.transmissive.length) return false;
    // GL splits these into back/front draws. Leave them on that path.
    if (list.transparent.some(({ material: m }) => m.side === DoubleSide && !m.forceSinglePass)) return false;
    list.finish();
    if (renderer.sortObjects) list.sort(null, null, camera.reversedDepth);
    for (const items of [list.opaque, list.transparent]) {
      for (const { object, geometry, material, group } of items) {
        if (!object.layers.test(camera.layers)) continue;
        object.onBeforeRender(renderer, scene, camera, geometry, material, group);
        object.modelViewMatrix.multiplyMatrices(camera.matrixWorldInverse, object.matrixWorld);
        object.normalMatrix.getNormalMatrix(object.modelViewMatrix);
        material.onBeforeRender(renderer, scene, camera, geometry, object, group);
        emit(camera, scene, geometry, material, object, group);
        object.onAfterRender(renderer, scene, camera, geometry, material, group);
      }
    }
    return true;
  };
}

function outdoor(w, device) {
  const r = w.renderer, canvas = r.domElement;
  const project = outdoorList(r);
  const surface = document.createElement('canvas');
  surface.setAttribute('aria-hidden', 'true');
  surface.style.cssText = 'position:absolute;inset:0;pointer-events:none;image-rendering:auto;display:none';
  const context = surface.getContext('webgpu');
  const format = 'rgba8unorm';
  context.configure({ device, format, alphaMode: 'opaque' });
  const atmosphere = device.createShaderModule({ code: air + '\n' + world });
  const shadow = depthTarget(device, w.visibility.target.width, w.visibility.target.height);
  const view = outdoorView(device, { shadow, texture: textures(device), atmosphere, format });
  const programs = new Map();
  const passes = [new WeakMap(), new WeakMap(), new WeakMap()];
  let land, base, pending = 0, failed = false, disposed = false;
  const position = canvas.style.position;
  canvas.before(surface);
  canvas.style.position = 'relative';
  canvas.dataset.webgpu = 'warming';

  function refresh() {
    w.water.invalidateReflection();
    w.visibility.refresh();
  }

  function hide(state) {
    if (surface.style.display !== 'none') {
      surface.style.display = 'none';
      refresh();
    }
    canvas.dataset.webgpu = state;
  }

  function fail(error) {
    if (failed || disposed) return;
    failed = true;
    console.warn('Resuming WebGL for this mission.', error);
    w.dirty = true;
  }
  device.lost.then(info => fail(info.message));
  device.addEventListener('uncapturederror', event => fail(event.error.message));

  function resize() {
    const target = w.worldTarget;
    if (surface.width !== canvas.width || surface.height !== canvas.height) {
      surface.width = canvas.width;
      surface.height = canvas.height;
    }
    if (target === base && land.color.width === target.width && land.color.height === target.height) return;
    const changed = base !== target;
    if (changed) passes[2] = new WeakMap();
    base = target;
    land = view.resize(base);
    // Prepare off-camera materials while GL is still presenting the mission.
    // A speculative miss only matters if Three actually draws that material.
    if (changed) {
      w.scene.traverse(object => {
        if (!object.geometry || !object.material) return;
        const materials = Array.isArray(object.material) ? object.material : [object.material];
        for (const material of materials) {
          if (!material?.isShaderMaterial) continue;
          descriptor(2, material, object);
          descriptor(1, material, object);
        }
      });
      // Follow the GL warm-up for effects that allocate their first batch
      // only when a spell is cast. No atlas or visible sprite is created.
      const effect = w.sprites.effectProgram();
      try {
        descriptor(2, effect.material, effect);
        descriptor(1, effect.material, effect);
      } finally {
        effect.dispose();
        effect.geometry.dispose();
      }
      for (const { mesh, shadow } of w.visibility.casters) descriptor(0, shadow, mesh);
    }
    refresh();
  }

  function descriptor(pass, material, object) {
    const cache = passes[pass];
    let entry = cache.get(material);
    if (entry?.version !== material.version) {
      // Shared pipeline for newly visible chunks and sprite atlas pages.
      // Uniforms and resource bindings must still belong to one material.
      const { vertexShader, fragmentShader, defines, transparent, blending, side,
        premultipliedAlpha, depthTest, depthWrite } = material;
      const instances = Object.entries(object.geometry.attributes)
        .filter(([, a]) => a.isInstancedBufferAttribute || a.data?.isInstancedInterleavedBuffer)
        .map(([name]) => name);
      const samples = pass === 2 ? land.samples : 1;
      const format = pass === 2 ? land.format : 'rgba8unorm';
      const key = JSON.stringify([pass === 0, samples, format, vertexShader, fragmentShader, defines,
        !!object.isPoints, !!object.isInstancedMesh, instances, transparent, blending, side,
        premultipliedAlpha, depthTest, depthWrite]);
      let shared = programs.get(key);
      if (!shared) {
        shared = {};
        programs.set(key, shared);
        pending++;
        pipeline(device, material, pass === 0, object, samples, format, program)
          .then(value => { shared.value = value; }, error => { shared.error = error; })
          .finally(() => { pending--; });
      }
      entry = { version: material.version, shared };
      cache.set(material, entry);
    }
    return entry.shared;
  }

  // Reflection matrices are overwritten by the main traversal. Keep
  // per-draw snapshots, reusing their storage across frames of this view.
  const reflectedMatrices = [];
  function drawFrame(collect) {
    resize();
    if (pending) return false;
    if (surface.style.display === 'none') refresh();
    const original = r.render;
    const lists = [[], [], []];
    let updateShadow = false, mirrorSize;
    r.render = function (scene, camera) {
      if (scene === w.air.screen) return;
      if (camera === w.visibility.camera) updateShadow = true;
      else if (camera !== w.camera) {
        if (scene !== w.scene) throw Error('Unknown outdoor pass');
        mirrorSize = r.getRenderTarget();
      }
      if (!project(scene, camera, record)) throw Error('Unsupported outdoor scene');
    };
    const record = (cam, scene, geom, material, object, group) => {
      const pass = cam === w.visibility.camera ? 0 : cam === w.camera ? 2 : 1;
      const { value: program, error } = descriptor(pass, material, object);
      // Finish the traversal so Three restores its own render state before
      // WebGL takes over, even when the offline library lacks this program.
      if (error) return fail(error);
      if (!program) return;
      const reflected = pass === 1;
      const { width, height } = reflected ? mirrorSize : base;
      lists[pass].push({ program, cam, geom, material, object, group, width, height, mirror: reflected,
        modelView: reflected
          ? (reflectedMatrices[lists[pass].length] ??= new Matrix4()).copy(object.modelViewMatrix)
          : undefined });
    };
    try {
      collect();
    } finally {
      r.render = original;
    }
    if (pending || failed) return false;
    const enc = device.createCommandEncoder();
    view.encode(enc, {
      casters: updateShadow ? lists[0] : null,
      reflected: mirrorSize ? lists[1] : null,
      mirrorSize,
      scene: lists[2],
      uniforms: w.hudMaterial.uniforms,
      airSize: w.air.target,
      destination: context.getCurrentTexture().createView(),
    });
    device.queue.submit([enc.finish()]);
    view.submitted();
    // Publish only the prepared band, after the visible frame is queued.
    const band = w.terrain.prepareRelief();
    if (band) preparePlanar(device, band);
    return true;
  }

  return {
    draw(eligible, collect) {
      if (!eligible || failed || pending) {
        hide(failed ? 'fallback' : pending ? 'warming' : 'webgl');
        return false;
      }
      try {
        if (drawFrame(collect)) {
          if (surface.style.display === 'none') {
            surface.style.display = 'block';
            canvas.dataset.webgpu = 'active';
          }
          return true;
        }
      } catch (error) {
        fail(error);
      }
      // Incomplete frames must be drawn in full by GL, including cached passes.
      refresh();
      hide(failed ? 'fallback' : 'warming');
      return false;
    },
    dispose() {
      disposed = true;
      surface.remove();
      canvas.style.position = position;
      delete canvas.dataset.webgpu;
      view.dispose();
      context.unconfigure();
      device.destroy();
    },
  };
}
