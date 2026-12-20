import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { buildRecipe, designs, marbleHash, smoothGatehouse } from './recipe';
import { DuskStage } from './stage';
import { CpuRenderer } from './cpu-renderer';
import { cellSize, VoxelGatehouse } from './voxels';
import './style.css';

let canvas = document.querySelector<HTMLCanvasElement>('#view')!;
const live = document.querySelector<HTMLOutputElement>('#stats')!;
const button = (id: string) => document.querySelector<HTMLButtonElement>(`#${id}`)!;
const abort = new AbortController();
const { signal } = abort;
const motion = matchMedia('(prefers-reduced-motion: reduce)');
const policy = new URLSearchParams(location.search).get('renderer');
let gpu = 'Canvas 2D · CPU';
let webgl: THREE.WebGLRenderer | undefined;
if (policy !== 'cpu') {
  // WebGL and 2D contexts cannot share a canvas. Only adopt this surface
  // after the context has passed the hardware check.
  const surface = canvas.cloneNode() as HTMLCanvasElement;
  const context = surface.getContext('webgl2', {
    antialias: true, alpha: false, powerPreference: 'low-power', failIfMajorPerformanceCaveat: true,
  });
  if (context) {
    const debug = context.getExtension('WEBGL_debug_renderer_info');
    const name = context.getParameter(debug?.UNMASKED_RENDERER_WEBGL ?? context.RENDERER) as string;
    if (/swiftshader|llvmpipe|software|softpipe/i.test(name)) {
      context.getExtension('WEBGL_lose_context')?.loseContext();
    } else {
      webgl = new THREE.WebGLRenderer({ canvas: surface, context });
      canvas.replaceWith(surface);
      canvas = surface;
      gpu = name;
      webgl.outputColorSpace = THREE.SRGBColorSpace;
      webgl.toneMapping = THREE.ACESFilmicToneMapping;
      webgl.toneMappingExposure = 1.28;
      webgl.shadowMap.enabled = true;
      webgl.shadowMap.type = THREE.PCFShadowMap;
      webgl.shadowMap.autoUpdate = false;
    }
  }
}
const software = webgl ? undefined : new CpuRenderer(canvas);
const renderer = webgl ?? software!;
const dirtyShadows = () => { if (webgl) webgl.shadowMap.needsUpdate = true; };
const scene = new THREE.Scene(), stage = new DuskStage(scene, Boolean(software));
void stage.artwork.then(dirtyShadows).catch(error => console.warn('Workshop art could not be loaded', error));
const camera = new THREE.PerspectiveCamera(46, 1, .12, 235);
const focus = new THREE.Vector3(0, 4.5, 0);
const orbit = new OrbitControls(camera, canvas);
orbit.target.copy(focus);
orbit.enableDamping = !motion.matches;
orbit.dampingFactor = .12;
orbit.enablePan = false;
orbit.minDistance = 7;
orbit.maxDistance = 75;
orbit.maxPolarAngle = 1.51;
orbit.minPolarAngle = .20;
const ray = new THREE.Raycaster(), pointer = new THREE.Vector2(), pointerOrigin = new THREE.Vector2();
let pressId = -1, pointerDragged = false;
const selectedButtons = [...document.querySelectorAll<HTMLButtonElement>('[data-design]')];

interface GatehouseMetrics {
  fps: number; p95: number; drawP95: number; draws: number; gpu: string; assets: number; design: string; mode: 'smooth' | 'voxel';
  width: number; height: number; calls: number; triangles: number; cells: number;
  removed: number; detached: number; fragments: number; impactMs: number; rebuiltChunks: number; flying: boolean;
}
declare global { interface Window { gatehouseMetrics?: GatehouseMetrics } }

const furniture = designs.map(design => ({ design, parts: buildRecipe(design), smooth: null as THREE.Group | null, voxel: null as VoxelGatehouse | null }));
let designIndex = 0, voxelMode = false, flying = false, takeoff = 0;
let active: THREE.Group | null = null;
let structure: VoxelGatehouse | null = null;
let time = 0, last = 0, timeBalance = 0, frameId = 0, lastReport = 0;
let resizeWidth = 0, resizeHeight = 0;
let flashTime = 30;
const frameTimes: number[] = [], drawTimes: number[] = [];
let draws = 0;

const sparks = new THREE.BufferGeometry();
const sparkPositions = new Float32Array(90 * 3);
sparks.setAttribute('position', new THREE.BufferAttribute(sparkPositions, 3));
const sparkMaterial = new THREE.PointsMaterial({ color: 0xffa049, size: .13, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false });
const sparkCloud = new THREE.Points(sparks, sparkMaterial);
sparkCloud.frustumCulled = false;
sparkCloud.visible = false;
scene.add(sparkCloud);
const flashOrigin = new THREE.Vector3();
const sparkSpeed = Array.from({ length: 90 }, (_, i) => new THREE.Vector3(
  (marbleHash(i, 4, 19) - .5) * 13, marbleHash(i, 10, 32) * 8 - 1, (marbleHash(i, 7, 8) - .35) * 10,
));

function impact(point: THREE.Vector3, radius: number): void {
  if (!voxelMode || !structure) return;
  const before = structure.stats.removed;
  structure.impact(point, radius);
  if (before === structure.stats.removed) return;
  flashOrigin.copy(point);
  stage.flash.position.copy(point);
  flashTime = 0;
  dirtyShadows();
}

function closeView(): void {
  flying = false;
  orbit.enabled = true;
  button('fly').setAttribute('aria-pressed', 'false');
  const design = designs[designIndex]!;
  const extent = design.height + (design.crown === 'spire' ? 4.65 : design.crown === 'roof' ? 3 : 1);
  const vertical = Math.max(1, extent / 11.3);
  const horizontal = Math.max(1, 1.16 / camera.aspect);
  const distance = Math.max(vertical, horizontal);
  camera.position.set(10.2 * distance, focus.y + 1 + (distance - 1) * 1.3, 21.2 * distance);
  orbit.target.copy(focus);
  const damping = orbit.enableDamping;
  orbit.enableDamping = false;
  orbit.update();
  orbit.enableDamping = damping;
}

function select(index: number, voxels: boolean): void {
  const item = furniture[index];
  if (!item) return;
  active?.removeFromParent();
  designIndex = index;
  voxelMode = voxels;
  focus.y = item.design.crown === 'crenels' ? 4.7 : item.design.crown === 'roof' ? 6.1 : 6.4;
  orbit.target.copy(focus);
  flashTime = 30;
  if (voxels) {
    structure = item.voxel ??= new VoxelGatehouse(item.parts, item.design);
    active = structure.root;
  } else {
    structure = null;
    active = item.smooth ??= smoothGatehouse(item.parts, item.design);
  }
  scene.add(active);
  dirtyShadows();
  for (const [i, control] of selectedButtons.entries()) control.setAttribute('aria-pressed', String(i === index));
  button('smooth').setAttribute('aria-pressed', String(!voxels));
  button('voxel').setAttribute('aria-pressed', String(voxels));
  button('blast').disabled = button('reset').disabled = !voxels;
  document.querySelector('#hint')!.textContent = voxels
    ? 'Click stone to break it · Drag to orbit · Scroll or pinch to zoom'
    : 'Drag to orbit · Scroll or pinch to zoom';
}

function flyPath(elapsed: number): void {
  const phase = elapsed * .43;
  const distance = 20.9 + Math.sin(phase * .78) * 4.2;
  const portrait = camera.aspect < 1 ? Math.min(2.55, 1.01 / camera.aspect) : 1;
  const azimuth = .47 - phase;
  camera.position.set(Math.sin(azimuth) * distance * portrait,
    5.7 + 11.5 * (.5 - .5 * Math.cos(phase * 1.54)) + (portrait - 1) * 4,
    Math.cos(azimuth) * distance * portrait);
  camera.lookAt(focus);
}

for (const [i, control] of selectedButtons.entries())
  control.addEventListener('click', () => { select(i, voxelMode); if (!flying) closeView(); }, { signal });
button('smooth').addEventListener('click', () => select(designIndex, false), { signal });
button('voxel').addEventListener('click', () => select(designIndex, true), { signal });
button('close').addEventListener('click', closeView, { signal });
button('fly').addEventListener('click', () => {
  if (flying) { closeView(); return; }
  flying = true;
  takeoff = time;
  orbit.enabled = false;
  button('fly').setAttribute('aria-pressed', 'true');
}, { signal });
button('blast').addEventListener('click', () => {
  impact(new THREE.Vector3(camera.position.x < 0 ? -2.62 : 2.62, 2.58, camera.position.z < 0 ? -1.26 : 1.26), 2.46);
}, { signal });
button('reset').addEventListener('click', () => {
  structure?.reset();
  flashTime = 30;
  dirtyShadows();
}, { signal });

function hideControls(): void {
  const hidden = document.body.classList.toggle('clean');
  button('hide').textContent = hidden ? 'Show controls' : 'Hide controls';
  button('hide').setAttribute('aria-expanded', String(!hidden));
}
button('hide').addEventListener('click', hideControls, { signal });
window.addEventListener('keydown', e => {
  if (e.key === 'Escape' && flying) closeView();
  if (e.key.toLowerCase() === 'h' && !e.repeat) hideControls();
}, { signal });

canvas.addEventListener('pointerdown', event => {
  if (!event.isPrimary || event.button !== 0) {
    pointerDragged = true;
    return;
  }
  pressId = event.pointerId;
  pointerDragged = false;
  pointerOrigin.set(event.clientX, event.clientY);
}, { signal });
canvas.addEventListener('pointermove', event => {
  if (event.pointerId === pressId && Math.hypot(event.clientX - pointerOrigin.x, event.clientY - pointerOrigin.y) > 5)
    pointerDragged = true;
}, { signal });
canvas.addEventListener('pointercancel', () => { pressId = -1; }, { signal });
canvas.addEventListener('pointerup', event => {
  if (event.pointerId !== pressId) return;
  pressId = -1;
  if (!voxelMode || !structure || pointerDragged) return;
  const bounds = canvas.getBoundingClientRect();
  pointer.set((event.clientX - bounds.left) / bounds.width * 2 - 1, 1 - (event.clientY - bounds.top) / bounds.height * 2);
  ray.setFromCamera(pointer, camera);
  const hit = ray.intersectObject(structure.structure, true)[0];
  if (hit) impact(hit.point, 1.53);
}, { signal });

function size(): void {
  const { clientWidth: w, clientHeight: h } = canvas;
  if (!w || !h || (w === resizeWidth && h === resizeHeight)) return;
  const first = resizeWidth === 0;
  resizeWidth = w;
  resizeHeight = h;
  webgl?.setPixelRatio(Math.min(devicePixelRatio, 1.5));
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  if (first || !flying) closeView();
}
const observer = new ResizeObserver(size);
observer.observe(canvas);

function report(now: number): void {
  if (now - lastReport < 450) return;
  lastReport = now;
  const sorted = [...frameTimes].sort((a, b) => a - b);
  const average = sorted.reduce((n, value) => n + value, 0) / Math.max(1, sorted.length);
  const fps = average > 0 ? 1000 / average : 0;
  const p95 = sorted[Math.max(0, Math.ceil(sorted.length * .95) - 1)] ?? 0;
  const orderedDraws = [...drawTimes].sort((a, b) => a - b);
  const drawP95 = orderedDraws[Math.max(0, Math.ceil(orderedDraws.length * .95) - 1)] ?? 0;
  const stats = renderer.info.render;
  const { width, height } = canvas;
  window.gatehouseMetrics = {
    fps, p95, drawP95, draws, gpu, assets: stage.assetCount, design: designs[designIndex]!.name, mode: voxelMode ? 'voxel' : 'smooth',
    width, height, calls: stats.calls, triangles: stats.triangles, cells: structure?.totalCells ?? 0,
    removed: structure?.stats.removed ?? 0, detached: structure?.stats.detached ?? 0,
    impactMs: structure?.stats.impactMs ?? 0, rebuiltChunks: structure?.stats.rebuiltChunks ?? 0,
    fragments: structure?.fragmentsInView ?? 0, flying,
  };
  live.textContent = `${software ? 'CPU · ' : ''}${fps.toFixed(0)} FPS · ${p95.toFixed(1)} ms p95${voxelMode ? ` · ${cellSize * 100} cm voxels` : ''}`;
}

function draw(now: number): void {
  frameId = requestAnimationFrame(draw);
  const elapsed = last ? now - last : 16.67;
  last = now;
  if (document.hidden) return;
  frameTimes.push(elapsed);
  if (frameTimes.length > 150) frameTimes.shift();
  const dt = Math.min(.067, elapsed / 1000);
  time += dt;
  if (flying) flyPath(time - takeoff);
  else orbit.update();
  // Fixed steps keep debris flight stable when the GPU drops a rendering frame.
  timeBalance += dt;
  while (timeBalance >= 1 / 120) {
    structure?.step(1 / 120);
    timeBalance -= 1 / 120;
  }
  structure?.uploadDebris();
  flashTime += dt;
  stage.flash.intensity = 130 * Math.max(0, 1 - flashTime / .16);
  sparkCloud.visible = flashTime < .65 && !motion.matches;
  if (sparkCloud.visible) {
    for (const [i, v] of sparkSpeed.entries()) {
      sparkPositions[3 * i] = flashOrigin.x + v.x * flashTime;
      sparkPositions[3 * i + 1] = flashOrigin.y + v.y * flashTime - 4.9 * flashTime ** 2;
      sparkPositions[3 * i + 2] = flashOrigin.z + v.z * flashTime;
    }
    sparks.getAttribute('position').needsUpdate = true;
    sparkMaterial.opacity = 1 - flashTime / .65;
  }
  const visualTime = motion.matches ? 0 : time;
  stage.update(camera, visualTime);
  const drawStart = performance.now();
  if (software) software.render(scene, camera, visualTime);
  else webgl!.render(scene, camera);
  drawTimes.push(performance.now() - drawStart);
  if (drawTimes.length > 150) drawTimes.shift();
  draws++;
  report(now);
}

select(0, false);
size();
frameId = requestAnimationFrame(draw);
window.addEventListener('pagehide', event => {
  if (event.persisted) return;
  cancelAnimationFrame(frameId);
  observer.disconnect();
  abort.abort();
  orbit.dispose();
  const geometries = new Set<THREE.BufferGeometry>(), materials = new Set<THREE.Material>(), textures = new Set<THREE.Texture>();
  for (const item of furniture) { item.voxel?.dispose(); if (item.smooth && item.smooth.parent !== scene) scene.add(item.smooth); }
  scene.traverse(object => {
    if (object instanceof THREE.Mesh || object instanceof THREE.Points) geometries.add(object.geometry);
    if (object instanceof THREE.Mesh || object instanceof THREE.Points || object instanceof THREE.Sprite) {
      for (const material of Array.isArray(object.material) ? object.material : [object.material]) {
        materials.add(material);
        const map = (material as THREE.MeshBasicMaterial).map;
        if (map) textures.add(map);
      }
    }
    if (object instanceof THREE.DirectionalLight) object.shadow.dispose();
  });
  for (const geometry of geometries) geometry.dispose();
  for (const material of materials) material.dispose();
  for (const texture of textures) texture.dispose();
  renderer.dispose();
  webgl?.forceContextLoss();
}, { signal });
