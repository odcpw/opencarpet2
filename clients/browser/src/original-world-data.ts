import type { PerspectiveCamera } from 'three';
/** Native geometry publications. No simulation or source selector rules live here. */
export interface WorldSprite {
  entity: number; source: number; selector: number; height: number; mode: number;
  renderParameter: number; baseTmap: number;
  orientation: number; mirrored: boolean; x: number; y: number; z: number; yaw: number;
  pixelMode: number; ownerColor: number; brightness: number; drawOrder: number;
  controlFlags: number; depthAdjustment: number;
}
export interface WorldFrame {
  spellVisuals?: readonly number[];
  /** Six words per confirmed contact: age in ticks, flyer, owner, x, y, rank. */
  recentMeteorHits?: readonly number[];
  spellViewer?: number;
  viewerMana?: number;
  windHands?: readonly {model?:number; tier?:number; holder_entity_index?:number}[];
  visibleWizards?: readonly {entity:number}[];
  runtimeGeneration: bigint; sessionGeneration: bigint; tick: bigint; sequence: bigint;
  terrainRevision: bigint; palette: Uint8Array; sprites: WorldSprite[]; staticPalette: boolean;
}
export interface TmapPixels { selector: number; pixels: string }
export interface TmapDraw { sequence: bigint; runtimeGeneration: bigint; sessionGeneration: bigint; tick: bigint; yaw: number; selectors: number[] }

interface ResidentTmap { encoded: string; pixels: Uint8Array }

/** Current native selector pixels, retaining the owner base for reset/unresident rows. */
export class TmapPixelState {
  private readonly base = new Map<number, Uint8Array>();
  private current = new Map<number, ResidentTmap>();
  constructor(rows: readonly { selector: number; pixels: Uint8Array }[]) {
    for (const row of rows) {
      if (!Number.isSafeInteger(row.selector) || row.selector < 0 || this.base.has(row.selector)) throw new Error('Invalid source TMAP selector');
      this.base.set(row.selector, row.pixels.slice());
    }
  }
  apply(rows: readonly TmapPixels[] | undefined, upload: (selector: number, pixels: Uint8Array) => void): void {
    const next = new Map<number, ResidentTmap>();
    for (const row of rows ?? []) {
      const base = this.base.get(row.selector);
      if (!base || next.has(row.selector) || typeof row.pixels !== 'string' || row.pixels.length !== 4 * Math.ceil(base.length / 3))
        throw new Error('Invalid native TMAP pixels');
      // A publication repeats every resident image, even when only one
      // animation advanced. Reuse only a previously validated exact match.
      const prior = this.current.get(row.selector);
      if (prior && prior.encoded === row.pixels) {
        next.set(row.selector, prior);
        continue;
      }
      let decoded: string;
      try { decoded = atob(row.pixels); } catch { throw new Error('Invalid native TMAP pixels'); }
      const encoded = btoa(decoded);
      if (decoded.length !== base.length || encoded !== row.pixels) throw new Error('Invalid native TMAP pixels');
      const pixels = new Uint8Array(decoded.length);
      for (let i = 0; i < pixels.length; i++) pixels[i] = decoded.charCodeAt(i);
      next.set(row.selector, { encoded, pixels });
    }
    const touched = new Set([...this.current.keys(), ...next.keys()]);
    for (const selector of touched) {
      const base = this.base.get(selector)!;
      const previous = this.current.get(selector)?.pixels ?? base, current = next.get(selector)?.pixels ?? base;
      if (current !== previous && current.some((byte, i) => byte !== previous[i])) upload(selector, current);
    }
    this.current = next;
  }
}

/** Acknowledge each frame, then report newly submitted selectors on redraws. */
export class TmapDrawGate {
  private last = '';
  private readonly seen = new Set<number>();
  publish(frame: Pick<WorldFrame, 'runtimeGeneration' | 'sessionGeneration' | 'tick' | 'sequence'>, yaw: number,
    selectors: ReadonlySet<number>, emit: (draw: TmapDraw) => void): void {
    const identity = `${frame.runtimeGeneration}:${frame.sessionGeneration}:${frame.tick}`;
    const first = identity !== this.last;
    if (first) { this.last = identity; this.seen.clear(); }
    const fresh = [...selectors].filter(selector => !this.seen.has(selector)).sort((a, b) => a - b);
    if (!first && !fresh.length) return;
    for (const selector of fresh) this.seen.add(selector);
    // Exit cinematics publish different views at one frozen simulation tick.
    // Deduplicate by tick, but acknowledge the actual image submitted.
    emit({ sequence: frame.sequence, runtimeGeneration: frame.runtimeGeneration, sessionGeneration: frame.sessionGeneration,
      tick: frame.tick, yaw, selectors: fresh });
  }
}
export interface TerrainPlanes {
  types: Uint8Array; heights: Uint8Array; shades: Uint8Array; angles: Uint8Array; secondary: Uint8Array;
}
export interface ByteRange { offset: number; length: number }
export interface WorldAssetManifest {
  schema: string; bytes: number; map_type: number;
  key_color_1?: number;
  sky?: ByteRange | null;
  terrain: { width: number; height: number; count: number; indices: ByteRange; map_colors: ByteRange; sine: ByteRange; uv_groups: number[][][] };
  palette: { rgb8: ByteRange; shade_lut: ByteRange; blend_lut: ByteRange; clrn: ByteRange };
  tmaps: { selector: number; width: number; height: number; animated: boolean; frames: ByteRange[] }[];
  unavailable_selectors: number[];
}
export function decodeWorldFrame(input: ArrayBuffer | Uint8Array): WorldFrame {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (bytes.length < 832 || bytes.length > 832 + 4096 * 64) throw new Error('Invalid native world packet length');
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const count = v.getUint32(48, true), rowSize = v.getUint32(52, true), flags = v.getUint32(56, true);
  if (v.getUint32(0, true) !== 0x3157434d || v.getUint16(4, true) !== 1 || v.getUint16(6, true) !== 64 ||
    rowSize !== 64 || count > 4096 || bytes.length !== 832 + count * 64 || (flags & ~1) || v.getUint32(60, true))
    throw new Error('Unsupported native world packet contract');
  const runtimeGeneration = v.getBigUint64(8, true), sessionGeneration = v.getBigUint64(16, true);
  const tick = v.getBigUint64(24, true), sequence = v.getBigUint64(32, true), terrainRevision = v.getBigUint64(40, true);
  const sprites: WorldSprite[] = [];
  for (let i = 0; i < count; i++) {
    const at = 832 + i * 64;
    if (v.getUint32(at, true) !== 2 || v.getUint32(at + 4, true) !== 64 ||
      v.getBigUint64(at + 8, true) !== sessionGeneration || v.getBigUint64(at + 16, true) !== tick || v.getUint8(at + 38) > 1)
      throw new Error('Stale or invalid native sprite row');
    sprites.push({ entity: v.getUint16(at + 24, true), source: v.getUint16(at + 26, true),
      renderParameter: v.getUint16(at + 28, true), baseTmap: v.getUint16(at + 30, true),
      selector: v.getUint16(at + 32, true), height: v.getUint16(at + 34, true), mode: v.getUint8(at + 36),
      orientation: v.getUint8(at + 37), mirrored: v.getUint8(at + 38) === 1,
      x: v.getUint16(at + 40, true), y: v.getUint16(at + 42, true), z: v.getInt16(at + 44, true), yaw: v.getInt16(at + 46, true),
      pixelMode: v.getUint8(at + 48), ownerColor: v.getUint8(at + 49), brightness: v.getUint16(at + 50, true),
      drawOrder: v.getUint32(at + 52, true), controlFlags: v.getUint32(at + 56, true),
      depthAdjustment: v.getInt16(at + 60, true) });
  }
  return { runtimeGeneration, sessionGeneration, tick, sequence, terrainRevision,
    palette: bytes.slice(64, 832), sprites, staticPalette: (flags & 1) !== 0 };
}
/** One HTTP response containing three views of the same published world. */
export function splitWorldPublication(input: ArrayBuffer): {
  frame: Uint8Array; state: Uint8Array; observation: Uint8Array;
} {
  const headerBytes = 16;
  if (input.byteLength < headerBytes) throw new Error('Incomplete world publication');
  const header = new DataView(input);
  const frameBytes = header.getUint32(4, true);
  const stateBytes = header.getUint32(8, true);
  const observationBytes = header.getUint32(12, true);
  const stateStart = headerBytes + frameBytes;
  const observationStart = stateStart + stateBytes;
  if (header.getUint32(0, true) !== 0x3142434d || !frameBytes || !stateBytes || !observationBytes ||
      observationStart + observationBytes !== input.byteLength)
    throw new Error('Invalid world publication extent');
  return {
    frame: new Uint8Array(input, headerBytes, frameBytes),
    state: new Uint8Array(input, stateStart, stateBytes),
    observation: new Uint8Array(input, observationStart, observationBytes),
  };
}

export function decodeTerrain(input: ArrayBuffer | Uint8Array): TerrainPlanes {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (bytes.length !== 5 * 65536) throw new Error('Incomplete native terrain planes');
  return { types: bytes.slice(0, 65536), heights: bytes.slice(65536, 131072), shades: bytes.slice(131072, 196608),
    angles: bytes.slice(196608, 262144), secondary: bytes.slice(262144, 327680) };
}
export function assetBytes(blob: Uint8Array, range: ByteRange, expected?: number): Uint8Array {
  if (!Number.isSafeInteger(range.offset) || !Number.isSafeInteger(range.length) || range.offset < 0 || range.length < 0 ||
    range.offset > blob.length || range.length > blob.length - range.offset || (expected !== undefined && range.length !== expected))
    throw new Error('Source world asset byte range is invalid');
  return blob.subarray(range.offset, range.offset + range.length);
}
/** Shortest displacement in the original toroidal map, in renderer units. */
export function wrappedDelta(value: number, origin: number, width = 1024): number {
  return ((value - origin + width / 2) % width + width) % width - width / 2;
}
export function signedSourceAngle(value: number): number { return ((value + 1024) & 2047) - 1024; }

export interface SourceViewportRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Source screen-size setting 16..=40 mapped into the target canvas (or right 40% pane during split map). */
export function sourceViewportRect(
  canvasWidth: number,
  canvasHeight: number,
  viewportSize: number,
  mapOpen: boolean,
): SourceViewportRect {
  if (mapOpen) {
    const hudWidth = canvasWidth * 3 > canvasHeight * 4 ? Math.round((canvasHeight * 4) / 3) : canvasWidth;
    const hudLeft = Math.floor((canvasWidth - hudWidth) / 2);
    const x = hudLeft + Math.floor(hudWidth * 0.6);
    return { x, y: 0, width: Math.max(1, hudLeft + hudWidth - x), height: Math.max(1, canvasHeight) };
  }
  const size = Number.isFinite(viewportSize) ? Math.max(16, Math.min(40, Math.trunc(viewportSize))) : 40;
  if (size === 40) return { x: 0, y: 0, width: Math.max(1, canvasWidth), height: Math.max(1, canvasHeight) };
  const width = Math.max(1, Math.round((canvasWidth * size) / 40));
  const height = Math.max(1, Math.round((canvasHeight * size) / 40));
  const x = Math.floor((canvasWidth - width) / 2);
  const y = Math.floor((canvasHeight - height) / 2);
  return { x, y, width, height };
}

/** Source projects pitch as a screen offset, independently of perspective.
 *  When viewportAspect is provided, scales horizontal FOV (Hor+) relative to
 *  authentic 4:3 CRT proportions so widescreen viewports never stretch. */
export function sourceProjection(fov: number, pitch: number, roll: number, mapOpen: boolean, viewportSize = 40, viewportAspect?: number, smoothPitch = false):
  { x: number; y: number; offsetX: number; offsetY: number } {
  const size = Number.isFinite(viewportSize) ? Math.max(16, Math.min(40, Math.trunc(viewportSize))) : 40;
  const width = mapOpen ? 128 : Math.trunc((320 * size) / 40);
  const height = mapOpen ? 200 : Math.trunc((200 * size) / 40);
  const diagonal = Math.floor(Math.hypot(width, height));
  const scale = Math.max(1, (7 * diagonal * fov) >> 11);
  const offset = smoothPitch ? pitch * width / 256 : (Math.trunc(pitch) * width) >> 8;
  const angle = roll * Math.PI / 1024;
  const refAspect = mapOpen ? (4 / 3) * 0.4 : 4 / 3;
  const aspectFix = viewportAspect && Number.isFinite(viewportAspect) && viewportAspect > 0 ? refAspect / viewportAspect : 1;
  return { x: (2 * scale / width) * aspectFix, y: 2 * scale / height,
    offsetX: (2 * Math.sin(angle) * offset / width) * aspectFix, offsetY: -2 * Math.cos(angle) * offset / height };
}

/** The DOS renderer offsets the vanishing point in screen space. Both
 * widescreen views preserve the height and scale of its central 4:3 image. */
export function applySourceProjection(camera: PerspectiveCamera, fov: number, yaw: number, pitch: number,
  roll: number, mapOpen: boolean, viewportSize: number, aspect: number, smoothPitch = false): void {
  camera.aspect = aspect;
  camera.rotation.set(0, -yaw * Math.PI / 1024, -roll * Math.PI / 1024, 'YXZ');
  camera.updateProjectionMatrix();
  const lens = sourceProjection(fov, pitch, roll, mapOpen, viewportSize, aspect, smoothPitch);
  const matrix = camera.projectionMatrix.elements;
  matrix[0] = lens.x;
  matrix[5] = lens.y;
  matrix[8] = lens.offsetX;
  matrix[9] = lens.offsetY;
  camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();
  camera.updateMatrixWorld();
}

/** Map client pointer coordinates into the unstretched 640×480 HUD space.
 *  On widescreen viewports (> 4:3), the HUD is centered in a 4:3 box at full height. */
export function mapScreenToHudPoint(clientX: number, clientY: number, rect: Pick<DOMRectReadOnly, 'left' | 'top' | 'width' | 'height'>, mapOpen: boolean): [number, number] {
  if (rect.width <= 0 || rect.height <= 0) return [-1, -1];
  if (rect.width * 3 > rect.height * 4) {
    const hudWidth = (rect.height * 4) / 3;
    const hudLeft = rect.left + (rect.width - hudWidth) / 2;
    const px = ((clientX - hudLeft) * 640) / hudWidth;
    if (px < 0 || px >= 640) return [-1, -1];
    return [px, ((clientY - rect.top) * 480) / rect.height];
  }
  const h = (rect.height * 640) / rect.width;
  if (mapOpen || h <= 480) return [((clientX - rect.left) * 640) / rect.width, ((clientY - rect.top) * 480) / rect.height];
  let py = ((clientY - rect.top) * 640) / rect.width;
  if (py >= h - 120) py += 480 - h;
  else if (py >= 360) return [-1, -1];
  return [((clientX - rect.left) * 640) / rect.width, py];
}

/** Source outdoor lattice admission. Alpha marks primary quads, including water.
 *  RGB and actor ranks retain the ground and actor order for reflections. */
export function outdoorPainterRanks(camera: { x: number; y: number; yaw: number }, sine: DataView,
  types: Uint8Array, terrain = new Uint8Array(65536 * 4), actors = new Uint32Array(65536),
): { terrain: Uint8Array; actors: Uint32Array } {
  terrain.fill(0);
  actors.fill(0);
  const x = Math.trunc(camera.x) & 65535, y = Math.trunc(camera.y) & 65535;
  const yaw = Math.trunc(camera.yaw) & 2047, quadrant = ((yaw + 256) >> 9) & 3;
  const residual = (((yaw + 256) & 511) - 256) & 2047;
  const sin = sine.getInt32(residual * 4, true), cos = sine.getInt32(((residual + 512) & 2047) * 4, true);
  const xl = x & 255, yl = y & 255, xh = x >> 8, yh = y >> 8;
  const a1 = [-xl - 4864, -yl - 4864, xl - 4864, yl - 4864][quadrant]!;
  const a2 = [yl - 256, -xl, -yl, xl - 256][quadrant]!;
  const eligible = new Uint8Array(840);
  for (let row = 0; row < 21; row++) for (let col = 0; col < 40; col++) {
    const u = a1 + col * 256, v = a2 + row * 256;
    const vx = (Math.imul(u, cos) >> 16) - (Math.imul(v, sin) >> 16);
    const depth = (Math.imul(u, sin) >> 16) + (Math.imul(v, cos) >> 16);
    const distance = (Math.imul(vx, vx) + Math.imul(depth, depth)) >>> 0;
    eligible[row * 40 + col] = depth > -256 && distance < 26214400 ? 1 : 0;
  }
  const split = Math.max(0, Math.min(39, Math.ceil(-a1 / 256) - 1));
  let order = 0;
  for (let row = 20; row >= 1; row--) {
    const columns: number[] = [];
    for (let col = 0; col < split; col++) columns.push(col);
    for (let col = 38; col >= split; col--) columns.push(col);
    for (const col of columns) {
      const index = row * 40 + col, rank = ++order * 1024;
      const tx = [xh - 19 + col, xh + row, xh + 19 - col, xh + 1 - row][quadrant]!;
      const ty = [yh + 1 - row, yh - 19 + col, yh + row, yh + 19 - col][quadrant]!;
      const actorX = tx + [0, 0, -1, -1][quadrant]!, actorY = ty + [-1, 0, 0, -1][quadrant]!;
      if (eligible[index]) actors[((actorY & 255) << 8) | (actorX & 255)] = rank + 2;
      const terrainX = tx + [0, -1, -1, 0][quadrant]!, terrainY = ty + [0, 0, -1, -1][quadrant]!;
      const cell = ((terrainY & 255) << 8) | (terrainX & 255);
      if (!(eligible[index] && eligible[index + 1] && eligible[index - 39] && eligible[index - 40])) continue;
      terrain[cell * 4 + 3] = 255;
      if (types[cell] === 0) continue;
      terrain[cell * 4] = (rank + 1) & 255; terrain[cell * 4 + 1] = ((rank + 1) >> 8) & 255;
      terrain[cell * 4 + 2] = (rank + 1) >> 16;
    }
  }
  return { terrain, actors };
}

/** Project a visible world sprite's top-center into 640×480 HUD coordinates for F8 labels. */
export function projectWorldLabelAnchor(
  row: WorldSprite,
  camera: { x: number; y: number; z: number; yaw: number; pitch: number; roll: number },
  fov: number,
  mapOpen: boolean,
  viewportSize = 40,
): { x: number; y: number } | null {
  if (!admitsSprite(row, camera)) return null;
  const dx = wrappedDelta(row.x, camera.x, 65536) / 64;
  const dz = wrappedDelta(row.y, camera.y, 65536) / 64;
  const dy = (row.z + row.height - camera.z) / 64;
  const yaw = camera.yaw * Math.PI / 1024;
  const sy = Math.sin(yaw), cy = Math.cos(yaw);
  // World-to-camera horizontal rotation matching OriginalWorldRenderer (rotation.y = -yaw).
  const vx = dx * cy + dz * sy;
  const depth = dx * sy - dz * cy;
  if (depth <= 1) return null;
  const roll = camera.roll * Math.PI / 1024;
  const sr = Math.sin(roll), cr = Math.cos(roll);
  const rx = vx * cr - dy * sr;
  const ry = vx * sr + dy * cr;
  const proj = sourceProjection(fov, camera.pitch, camera.roll, mapOpen, viewportSize);
  const ndcX = (rx * proj.x) / depth - proj.offsetX;
  const ndcY = (ry * proj.y) / depth - proj.offsetY;
  const vp = sourceViewportRect(640, 480, viewportSize, mapOpen);
  return {
    x: vp.x + (ndcX * 0.5 + 0.5) * vp.width,
    y: vp.y + (0.5 - ndcY * 0.5) * vp.height,
  };
}

/** Source primary-sprite admission, before the GPU's tighter viewport cull. */
export function admitsSprite(row: WorldSprite, camera: { x: number; y: number; yaw: number }, x = row.x, y = row.y): boolean {
  if (row.drawOrder === 0xffffffff) return false;
  const dx = wrappedDelta(x, camera.x, 65536), dy = wrappedDelta(y, camera.y, 65536);
  const yaw = camera.yaw * Math.PI / 1024;
  return dx * dx + dy * dy < 26214400 && dx * Math.sin(yaw) - dy * Math.cos(yaw) + row.depthAdjustment > 64;
}

export const REPAINTED_FOG_START = 120;
export const REPAINTED_SPRITE_RANGE = 168;
// The smooth Living World terrain draws the full wrapped 1024-unit map.
export const LIVING_WORLD_SPRITE_RANGE = Infinity;

/** Enhanced terrain and actors use the same wrapped world space. The GPU
 * frustum supplies the near and side planes, including pitch and roll. */
export function admitsLandscapeSprite(row: WorldSprite, camera: { x: number; y: number },
  range: number, x = row.x, y = row.y): boolean {
  if (row.drawOrder === 0xffffffff || row.height <= 0) return false;
  const dx = wrappedDelta(x, camera.x, 65536), dy = wrappedDelta(y, camera.y, 65536);
  return dx * dx + dy * dy < (range * 64) ** 2;
}

/** Strip the DOS distance shade operations before applying landscape fog.
 * Preserve the two blend directions and native owner-color transfers. */
export function landscapeSpritePixelMode(mode: number): number {
  if (mode === 1) return 0;
  if (mode === 6 || mode === 7) return mode - 4;
  return mode;
}

/** Source reflected world walk excludes synthetic slots and the no-reflection bit. */
export function admitsReflection(row: WorldSprite, camera: { x: number; y: number; z: number; yaw: number }, enabled: boolean): boolean {
  return enabled && camera.z < 4096 && row.entity > 0 && row.entity < 1000 && (row.controlFlags & 0x20) === 0 &&
    admitsSprite({ ...row, depthAdjustment: 0 }, camera);
}

/** The source's second material table selects indexed mode 26. */
export function reflectiveMaterial(tile: number): boolean {
  return tile === 0 || (tile >= 35 && tile <= 39) || (tile >= 44 && tile <= 47) ||
    (tile >= 80 && tile <= 83) || (tile >= 102 && tile <= 119) || tile === 126 || tile === 127;
}

/** Source terrain_material_blocks_shadow: water/lava materials do not receive dark shadows. */
export function blocksShadowMaterial(tile: number): boolean {
  return (tile >= 8 && tile <= 12) || (tile >= 21 && tile <= 27);
}

/** Build a source-shaded ground shadow sprite (pixelMode 8, 1/4 height) for a flying opaque sprite. */
export function buildShadowSprite(row: WorldSprite, planes: TerrainPlanes, mapType: number): WorldSprite | null {
  if (row.pixelMode > 1 || row.entity <= 0 || row.entity >= 1000 || row.height < 4) return null;
  if (((row.controlFlags >>> 16) & 0x0808) !== 0) return null;
  const tileIndex = (((row.y >> 8) & 255) << 8) | ((row.x >> 8) & 255);
  if (blocksShadowMaterial(planes.types[tileIndex]!)) return null;
  const groundZ = terrainHeight(planes, row.x / 64, row.y / 64) * 64;
  if (row.z <= groundZ + 16) return null;
  const quarterBrightness = row.brightness >> 2;
  const shadowBrightness = mapType !== 0 ? (0x2000 - quarterBrightness) : (0x2000 + quarterBrightness);
  return {
    ...row,
    z: Math.round(groundZ) + 2,
    pixelMode: 8,
    brightness: shadowBrightness & 0xffff,
    depthAdjustment: 0,
  };
}

/** Keep each source cell's live chain intact while ordering cells back to front. */
export function orderReflectionRows(rows: readonly WorldSprite[], camera: { x: number; y: number; yaw: number }): WorldSprite[] {
  const angle = camera.yaw * Math.PI / 1024, sin = Math.sin(angle), cos = Math.cos(angle);
  const tile = (row: WorldSprite) => ((row.y >> 8) << 8) | (row.x >> 8);
  const depth = (row: WorldSprite) => wrappedDelta((row.x & 0xff00) + 128, camera.x, 65536) * sin -
    wrappedDelta((row.y & 0xff00) + 128, camera.y, 65536) * cos;
  return [...rows].sort((a, b) => depth(b) - depth(a) || tile(a) - tile(b) || a.drawOrder - b.drawOrder || a.entity - b.entity);
}

/** Alternating source-cell diagonals, independently usable for visual grounding. */
export function terrainHeight(planes: TerrainPlanes, x: number, y: number): number {
  const gx = ((x / 4) % 256 + 256) % 256, gy = ((y / 4) % 256 + 256) % 256;
  const ix = Math.floor(gx), iy = Math.floor(gy), fx = gx - ix, fy = gy - iy;
  const nextX = (ix + 1) & 255, nextY = ((iy + 1) & 255) * 256, y0 = iy * 256;
  const a = planes.heights[y0 + ix]! * .5, b = planes.heights[y0 + nextX]! * .5;
  const c = planes.heights[nextY + ix]! * .5, d = planes.heights[nextY + nextX]! * .5;
  if (((ix + iy) & 1) === 0) return fx <= fy ? a + fy * (c - a) + fx * (d - c) : a + fy * (d - b) + fx * (b - a);
  return fx + fy <= 1 ? a + fx * (b - a) + fy * (c - a) : d + (1 - fx) * (c - d) + (1 - fy) * (b - d);
}

type Position = { x: number; y: number; z: number };
type CameraPose = Position & { yaw: number; pitch: number; roll: number };
type SpriteAnchor = Position & Pick<WorldSprite, 'source' | 'renderParameter'>;
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
const lerpWrapped = (a: number, b: number, t: number) => (a + wrappedDelta(b, a, 65536) * t + 65536) % 65536;

export function interpolateWorldSprite(row: WorldSprite, prev: Position | undefined, t: number): Position {
  if (!prev || t >= 1 || row.pixelMode === 8 ||
      Math.abs(wrappedDelta(row.x, prev.x, 65536)) >= 2048 || Math.abs(wrappedDelta(row.y, prev.y, 65536)) >= 2048) return row;
  return { x: lerpWrapped(prev.x, row.x, t), y: lerpWrapped(prev.y, row.y, t), z: lerp(prev.z, row.z, t) };
}

/** Retarget from the on-screen pose when packets arrive early or skip ticks.
 * The server pose already includes its flight accumulators and input ACK.
 * Interpolating only confirmed angles avoids applying that turn a second time. */
export class WorldFrameMotion {
  readonly previousSprites = new Map<number, SpriteAnchor>();
  private frame?: WorldFrame;
  private from?: CameraPose;
  private to?: CameraPose;
  private arrival = 0;
  private duration = 1000 / 30;

  fraction(now: number): number { return Math.max(0, Math.min(1, (now - this.arrival) / this.duration)); }

  camera(now: number): CameraPose {
    const to = this.to!, from = this.from ?? to;
    const t = this.fraction(now);
    return { x: lerpWrapped(from.x, to.x, t), y: lerpWrapped(from.y, to.y, t), z: lerp(from.z, to.z, t),
      yaw: from.yaw + wrappedDelta(to.yaw, from.yaw, 2048) * t,
      pitch: lerp(from.pitch, to.pitch, t), roll: lerp(from.roll, to.roll, t) };
  }

  observe(frame: WorldFrame, camera: CameraPose, now: number, interpolate: boolean): void {
    const prev = this.frame, to = this.to;
    const sameEpoch = prev?.runtimeGeneration === frame.runtimeGeneration && prev.sessionGeneration === frame.sessionGeneration;
    if (!interpolate || !sameEpoch || !to) {
      this.from = this.to = camera;
      this.previousSprites.clear();
      this.duration = 1000 / 30;
      this.arrival = now;
    } else if (frame.tick !== prev.tick || camera.x !== to.x || camera.y !== to.y || camera.z !== to.z ||
      camera.yaw !== to.yaw || camera.pitch !== to.pitch || camera.roll !== to.roll) {
      const t = this.fraction(now);
      this.from = this.camera(now);
      this.to = camera;
      const anchors = new Map<number, SpriteAnchor>();
      for (const row of prev.sprites) {
        const { x, y, z } = interpolateWorldSprite(row, this.previousSprites.get(row.entity), t);
        anchors.set(row.entity, { x, y, z, source: row.source, renderParameter: row.renderParameter });
      }
      this.previousSprites.clear();
      for (const row of frame.sprites) {
        const anchor = anchors.get(row.entity);
        if (anchor && anchor.source === row.source && anchor.renderParameter === row.renderParameter) this.previousSprites.set(row.entity, anchor);
      }
      // A burst of early frames should not jump to the previous target. A
      // longer gap needs more time to cover the larger authoritative step.
      const elapsed = now - this.arrival;
      this.duration = .75 * this.duration + .25 * Math.min(67, Math.max(25, elapsed));
      this.arrival = now;
    }
    this.frame = frame;
  }
}
