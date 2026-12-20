import * as THREE from 'three';

// The canvas survives a portal or graphics change. Keep its GL state manager,
// fallback textures and copy framebuffers alive for the same lifetime. Each
// scene still owns and releases its geometry, materials and render targets.
const renderers = new WeakMap<HTMLCanvasElement, THREE.WebGLRenderer>();

export function flightRenderer(canvas: HTMLCanvasElement, context?: WebGL2RenderingContext): THREE.WebGLRenderer {
  let renderer = renderers.get(canvas);
  if (!renderer) {
    renderer = new THREE.WebGLRenderer({canvas, context, antialias: false, powerPreference: 'high-performance'});
    renderers.set(canvas, renderer);
  }
  renderer.setPixelRatio(1);
  renderer.autoClear = false;
  return renderer;
}

export function releaseFlightScene(renderer: THREE.WebGLRenderer): void {
  renderer.setRenderTarget(null);
  renderer.setScissorTest(false);
  renderer.setClearColor(0x000000, 1);
  renderer.toneMappingExposure = 1;
  renderer.info.autoReset = true;
  renderer.info.reset();
  renderer.renderLists.dispose();
  renderer.resetState();
}
