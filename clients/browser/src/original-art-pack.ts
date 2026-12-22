/** Private palette-index artwork, arranged by original terrain tile and TMAP selector. */
export interface ArtRect { x: number; y: number; width: number; height: number }
interface Manifest {
  version: number;
  terrain: { image: string; tileSize: number; tilesPerRow: number; count: number };
  sprites: { image: string; selectors: Record<string, ArtRect[]> };
  sky?: { image: string; size: number };
}
export interface TerrainPbrLayers {
  tileSize: number;
  tileCount: number;
  albedoRgba: Uint8Array;
  normalHeightRgba?: Uint8Array;
  emissiveRgba?: Uint8Array;
}
export interface SkyPbrLayer {
  size: number;
  albedoRgba: Uint8Array;
}
export interface SpriteAlbedoAtlas {
  image: HTMLCanvasElement | ImageBitmap;
  selectors: ReadonlyMap<number, ArtRect>;
}
export interface ArtPack {
  tileSize: number; terrain: Uint8Array;
  sprites: Uint8Array; spriteWidth: number; spriteHeight: number;
  selectors: Record<string, ArtRect[]>;
  sky?: { pixels: Uint8Array; size: number };
  terrainPbr?: TerrainPbrLayers;
  skyPbr?: SkyPbrLayer;
  fireNightSky?: boolean;
  spriteAlbedo?: SpriteAlbedoAtlas;
}
async function indexedImage(url: string, transparent: boolean): Promise<{pixels: Uint8Array; width: number; height: number}> {
  const response = await fetch(url, { signal: AbortSignal.timeout(30000) });
  if (!response.ok) throw new Error(`Artwork unavailable: ${url}`);
  const bitmap = await createImageBitmap(await response.blob(), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });
  const { width, height } = bitmap;
  const canvas = document.createElement('canvas'); canvas.width = width; canvas.height = height;
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context) throw new Error('Cannot decode artwork');
  context.drawImage(bitmap, 0, 0); bitmap.close();
  const rgba = context.getImageData(0, 0, width, height).data, pixels = new Uint8Array(width * height);
  for (let i = 0; i < pixels.length; i++) {
    const alpha = rgba[i * 4 + 3]!, index = rgba[i * 4]!;
    if (alpha !== 255 && (!transparent || alpha !== 0)) throw new Error('Artwork must use binary alpha');
    if (alpha === 0 && index !== 0) throw new Error('Transparent artwork must use palette index zero');
    if (transparent && alpha === 255 && index === 0) throw new Error('Palette index zero must be transparent');
    pixels[i] = alpha === 0 ? 0 : index;
  }
  return {pixels, width, height};
}
export async function loadArtPack(mode: 'upscaled' | 'repainted'): Promise<ArtPack> {
  const base = `/assets/review/nightspire-art/${mode}/`;
  const response = await fetch(base + 'manifest.json', { signal: AbortSignal.timeout(15000) });
  if (!response.ok) throw new Error(`Missing ${mode} NightSpire artwork`);
  const manifest = await response.json() as Manifest;
  const t = manifest.terrain, s = manifest.sprites;
  const safeName = (name: unknown): name is string => typeof name === 'string' && /^[a-zA-Z0-9._-]+\.png$/.test(name);
  if (manifest.version !== 1 || !t || !s || !safeName(t.image) || !safeName(s.image) ||
      !Number.isSafeInteger(t.tileSize) || t.tileSize < 32 || t.tileSize > 256 || t.tilesPerRow !== 16 || t.count !== 152 || !s.selectors)
    throw new Error('Unsupported NightSpire artwork manifest');
  const sky = manifest.sky;
  if (sky && (!safeName(sky.image) || !Number.isSafeInteger(sky.size) || sky.size < 256 || sky.size > 2048 || sky.size % 256 !== 0))
    throw new Error('Invalid NightSpire sky manifest');
  const [terrain, sprites, skyImage] = await Promise.all([indexedImage(base + t.image, false), indexedImage(base + s.image, true),
    sky ? indexedImage(base + sky.image, false) : Promise.resolve(undefined)]);
  if (sky && (skyImage?.width !== sky.size || skyImage.height !== sky.size)) throw new Error('Invalid NightSpire sky dimensions');
  if (terrain.width !== t.tileSize * t.tilesPerRow || terrain.height !== t.tileSize * Math.ceil(t.count / t.tilesPerRow))
    throw new Error('Invalid NightSpire terrain atlas dimensions');
  const tiles = new Uint8Array(t.count * t.tileSize * t.tileSize);
  for (let tile = 0; tile < t.count; tile++) for (let y = 0; y < t.tileSize; y++) {
    const from = (Math.floor(tile / t.tilesPerRow) * t.tileSize + y) * terrain.width + tile % t.tilesPerRow * t.tileSize;
    tiles.set(terrain.pixels.subarray(from, from + t.tileSize), (tile * t.tileSize + y) * t.tileSize);
  }
  for (const [selector, frames] of Object.entries(s.selectors)) {
    if (!/^(0|[1-9][0-9]*)$/.test(selector) || !Array.isArray(frames) || !frames.length) throw new Error('Invalid artwork selector');
    for (const r of frames) if (![r.x,r.y,r.width,r.height].every(Number.isSafeInteger) || r.x < 0 || r.y < 0 || r.width <= 0 || r.height <= 0 || r.x + r.width > sprites.width || r.y + r.height > sprites.height)
      throw new Error('Invalid artwork sprite rectangle');
  }
  return {tileSize: t.tileSize, terrain: tiles, sprites: sprites.pixels, spriteWidth: sprites.width, spriteHeight: sprites.height, selectors: s.selectors,
    sky: sky && skyImage ? { pixels: skyImage.pixels, size: sky.size } : undefined};
}

interface V2File { path: string; sha256: string; tile_size?: number }
interface V2LayerSet { indexed?: V2File; albedo?: V2File; normal_height?: V2File; emissive?: V2File }
interface V2Pack { schema: string; banks: { terrain?: Record<string, V2LayerSet>; sky?: Record<string, V2LayerSet>; tmap?: Record<string, V2LayerSet> } }
interface SourceWorld { map_type: number; sky?: { offset: number; length: number } | null; terrain: { indices: { offset: number; length: number }; count: number }; tmaps: { selector: number; width: number; height: number; animated?: boolean; frames: unknown[] }[] }
const visualBase = '/assets/visual-pack/';
const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);
/** Pure-JS SHA-256 fallback for non-secure HTTP origins (LAN/Tailnet) where crypto.subtle is unavailable. */
export function sha256HexSync(bytes: Uint8Array): string {
  const bitLen = bytes.length * 8;
  const paddedLen = (((bytes.length + 9 + 63) >> 6) << 6);
  const msg = new Uint8Array(paddedLen);
  msg.set(bytes);
  msg[bytes.length] = 0x80;
  const view = new DataView(msg.buffer);
  view.setUint32(paddedLen - 8, Math.floor(bitLen / 0x100000000), false);
  view.setUint32(paddedLen - 4, bitLen >>> 0, false);
  let h0 = 0x6a09e667, h1 = 0xbb67ae85, h2 = 0x3c6ef372, h3 = 0xa54ff53a;
  let h4 = 0x510e527f, h5 = 0x9b05688c, h6 = 0x1f83d9ab, h7 = 0x5be0cd19;
  const w = new Uint32Array(64);
  for (let off = 0; off < paddedLen; off += 64) {
    for (let i = 0; i < 16; i++) w[i] = view.getUint32(off + i * 4, false);
    for (let i = 16; i < 64; i++) {
      const s0 = ((w[i - 15]! >>> 7) | (w[i - 15]! << 25)) ^ ((w[i - 15]! >>> 18) | (w[i - 15]! << 14)) ^ (w[i - 15]! >>> 3);
      const s1 = ((w[i - 2]! >>> 17) | (w[i - 2]! << 15)) ^ ((w[i - 2]! >>> 19) | (w[i - 2]! << 13)) ^ (w[i - 2]! >>> 10);
      w[i] = (w[i - 16]! + s0 + w[i - 7]! + s1) >>> 0;
    }
    let a = h0, b = h1, c = h2, d = h3, e = h4, f = h5, g = h6, h = h7;
    for (let i = 0; i < 64; i++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const t1 = (h + S1 + ch + SHA256_K[i]! + w[i]!) >>> 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) >>> 0;
      h = g; g = f; f = e; e = (d + t1) >>> 0;
      d = c; c = b; b = a; a = (t1 + t2) >>> 0;
    }
    h0 = (h0 + a) >>> 0; h1 = (h1 + b) >>> 0; h2 = (h2 + c) >>> 0; h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0; h5 = (h5 + f) >>> 0; h6 = (h6 + g) >>> 0; h7 = (h7 + h) >>> 0;
  }
  return [h0, h1, h2, h3, h4, h5, h6, h7].map(v => v.toString(16).padStart(8, '0')).join('');
}
async function digest(bytes: Uint8Array): Promise<string> {
  if (globalThis.crypto?.subtle) {
    const hash = new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', bytes as BufferSource));
    return Array.from(hash, b => b.toString(16).padStart(2, '0')).join('');
  }
  return sha256HexSync(bytes);
}
export interface AssetProgressSnapshot {
  stage: string;
  loadedBytes: number;
  totalBytes: number;
  wireBytes: number;
}

export class AssetProgressTracker {
  private stage = 'Downloading assets…';
  private readonly items = new Map<number, { loaded: number; total: number; wire: number }>();
  private nextId = 1;
  private readonly onUpdate: (snapshot: AssetProgressSnapshot) => void;
  constructor(onUpdate: (snapshot: AssetProgressSnapshot) => void) {
    this.onUpdate = onUpdate;
  }
  setStage(stage: string): void {
    this.stage = stage;
    this.emit();
  }
  register(total = 0, wire = 0): number {
    const id = this.nextId++;
    this.items.set(id, { loaded: 0, total, wire });
    this.emit();
    return id;
  }
  update(id: number, loaded: number, total: number, wire: number): void {
    const entry = this.items.get(id);
    if (!entry) return;
    entry.loaded = loaded;
    entry.total = Math.max(total, loaded);
    entry.wire = wire;
    this.emit();
  }
  private emit(): void {
    let loadedBytes = 0, totalBytes = 0, wireBytes = 0;
    for (const item of this.items.values()) {
      loadedBytes += item.loaded;
      totalBytes += item.total;
      wireBytes += item.wire;
    }
    this.onUpdate({ stage: this.stage, loadedBytes, totalBytes, wireBytes });
  }
}

export async function fetchBytesTracked(url: string, signal: AbortSignal, tracker?: AssetProgressTracker): Promise<Uint8Array> {
  const response = await fetch(url, { signal });
  if (!response.ok) throw new Error(`Missing asset (${response.status})`);
  const wireLen = Number(response.headers.get('Content-Length') || 0);
  const rawLen = Number(response.headers.get('X-Uncompressed-Length') || 0) || wireLen;
  if (!tracker || !response.body) {
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (tracker) {
      const id = tracker.register(bytes.length, wireLen || bytes.length);
      tracker.update(id, bytes.length, bytes.length, wireLen || bytes.length);
    }
    return bytes;
  }
  const id = tracker.register(rawLen, wireLen || rawLen);
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (value && value.byteLength) {
      chunks.push(value);
      loaded += value.byteLength;
      tracker.update(id, loaded, Math.max(rawLen, loaded), wireLen || Math.max(rawLen, loaded));
    }
  }
  tracker.update(id, loaded, loaded, wireLen || loaded);
  if (chunks.length === 1) return chunks[0]!;
  const out = new Uint8Array(loaded);
  let offset = 0;
  for (const chunk of chunks) { out.set(chunk, offset); offset += chunk.byteLength; }
  return out;
}

function nextAnimationFrame(): Promise<void> {
  return typeof requestAnimationFrame === 'function'
    ? new Promise(resolve => requestAnimationFrame(() => resolve()))
    : Promise.resolve();
}

/** Decodes a PNG byte buffer into unpremultiplied RGBA8888 pixels without color-space conversion. */
export async function decodePngRgba(bytes: Uint8Array): Promise<{ width: number; height: number; rgba: Uint8Array }> {
  const blobBytes = bytes.buffer instanceof ArrayBuffer ? (bytes as Uint8Array<ArrayBuffer>) : new Uint8Array(bytes);
  const bitmap = await createImageBitmap(new Blob([blobBytes], { type: 'image/png' }), {
    colorSpaceConversion: 'none',
    premultiplyAlpha: 'none',
  });
  try {
    const { width, height } = bitmap;
    const canvas = typeof OffscreenCanvas !== 'undefined'
      ? new OffscreenCanvas(width, height)
      : Object.assign(document.createElement('canvas'), { width, height });
    const context = canvas.getContext('2d', { willReadFrequently: true }) as
      | OffscreenCanvasRenderingContext2D
      | CanvasRenderingContext2D
      | null;
    if (!context) throw new Error('Cannot decode PNG artwork');
    context.globalCompositeOperation = 'copy';
    context.drawImage(bitmap, 0, 0);
    const { data } = context.getImageData(0, 0, width, height);
    return { width, height, rgba: new Uint8Array(data.buffer, data.byteOffset, data.byteLength) };
  } finally {
    bitmap.close();
  }
}

/**
 * Extracts `tileCount` square tiles from a row-major sprite sheet into slice-contiguous
 * RGBA bytes (`tile * tileSize * tileSize * 4`) with top-down row order matching `indexed.u8`.
 */
export function sliceTileGridToArray(
  rgba: Uint8Array,
  sheetWidth: number,
  sheetHeight: number,
  tileSize: number,
  tileCount: number,
): Uint8Array {
  if (!Number.isSafeInteger(sheetWidth) || sheetWidth <= 0 ||
      !Number.isSafeInteger(sheetHeight) || sheetHeight <= 0 ||
      !Number.isSafeInteger(tileSize) || tileSize <= 0 ||
      !Number.isSafeInteger(tileCount) || tileCount <= 0) {
    throw new Error('Invalid tile grid parameters');
  }
  if (sheetWidth % tileSize !== 0 || sheetHeight % tileSize !== 0) {
    throw new Error('Tile grid dimensions must be multiples of tileSize');
  }
  if (rgba.length !== sheetWidth * sheetHeight * 4) {
    throw new Error('Invalid RGBA buffer size for tile grid');
  }
  const cols = sheetWidth / tileSize;
  const rows = sheetHeight / tileSize;
  if (tileCount > cols * rows) {
    throw new Error(`Tile grid (${cols}x${rows}) cannot hold ${tileCount} tiles`);
  }
  const rowBytes = tileSize * 4;
  const sheetRowStride = sheetWidth * 4;
  const tileByteSize = tileSize * rowBytes;
  const out = new Uint8Array(tileCount * tileByteSize);
  for (let tile = 0; tile < tileCount; tile++) {
    const col = tile % cols;
    const row = Math.floor(tile / cols);
    const dstBase = tile * tileByteSize;
    const srcBase = row * tileSize * sheetRowStride + col * rowBytes;
    for (let y = 0; y < tileSize; y++) {
      const srcOff = srcBase + y * sheetRowStride;
      out.set(rgba.subarray(srcOff, srcOff + rowBytes), dstBase + y * rowBytes);
    }
  }
  return out;
}

async function v2Bytes(file: V2File, tracker?: AssetProgressTracker, requireTileSize = false): Promise<Uint8Array> {
  if (!file || !/^[a-zA-Z0-9._-]+(?:\/[a-zA-Z0-9._-]+)*$/.test(file.path) || file.path.split('/').some(p => p === '.' || p === '..') ||
      !/^[0-9a-f]{64}$/.test(file.sha256) || (requireTileSize && file.tile_size === undefined) ||
      (file.tile_size !== undefined && ![64, 128, 256].includes(file.tile_size))) {
    throw new Error('Invalid visual pack layer');
  }
  const bytes = await fetchBytesTracked(`${visualBase}${file.path}?v=${encodeURIComponent(file.sha256.slice(0, 12))}`, AbortSignal.timeout(60000), tracker);
  tracker?.setStage('Verifying HD textures…');
  await nextAnimationFrame();
  if (await digest(bytes) !== file.sha256) throw new Error('Visual pack hash mismatch');
  return bytes;
}
interface SpriteFrame extends ArtRect { selector: number; ordinal: number; data: Uint8Array }

/** V2 sprite records are selector/ordinal keyed and carry four-times pixels. */
function spriteAtlas(bytes: Uint8Array, scale: number, source: SourceWorld, maxTextureSize: number): Pick<ArtPack, 'sprites'|'spriteWidth'|'spriteHeight'|'selectors'> {
  if (bytes.length < 12 || String.fromCharCode(...bytes.subarray(0, 8)) !== 'MC2HDW2\0') throw new Error('Invalid visual sprite records');
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength), count = view.getUint32(8, true);
  const rows: SpriteFrame[] = [];
  let offset = 12;
  for (let i = 0; i < count; i++) {
    if (offset + 8 > bytes.length) throw new Error('Truncated sprite record');
    const selector = view.getUint16(offset, true), ordinal = view.getUint16(offset+2, true), width = view.getUint16(offset+4, true)*scale, height = view.getUint16(offset+6, true)*scale;
    offset += 8; const size = width*height;
    if (!width || !height || size > bytes.length-offset) throw new Error('Invalid sprite extent');
    rows.push({selector, ordinal, width, height, data: bytes.subarray(offset, offset+size), x: 0, y: 0}); offset += size;
  }
  if (offset !== bytes.length) throw new Error('Trailing sprite data');
  return packSpriteFrames(rows, scale, source, maxTextureSize);
}

export function packSpriteFrames(rows: SpriteFrame[], scale: number, source: SourceWorld, maxTextureSize: number):
    Pick<ArtPack, 'sprites'|'spriteWidth'|'spriteHeight'|'selectors'> {
  const allowed = new Map(source.tmaps.map(r => [r.selector, r]));
  const used = rows.filter(r => { const s = allowed.get(r.selector); return s && r.ordinal < s.frames.length && r.width === s.width*scale && r.height === s.height*scale; });
  used.sort((a,b) => b.height-a.height);
  // Retain every frame on smaller GPUs by reducing all sprite frames uniformly.
  const width = Math.min(8192, maxTextureSize); let divisor = 1, height = 0;
  while (divisor <= scale) {
    let x = 0, y = 0, rowHeight = 0, tooWide = false;
    for (const r of used) {
      const w = r.width/divisor, h = r.height/divisor;
      if (w > width) { tooWide = true; break; }
      if (x+w > width) { x=0; y+=rowHeight; rowHeight=0; }
      r.x=x; r.y=y; x+=w; rowHeight=Math.max(rowHeight,h);
    }
    height = Math.max(1, y+rowHeight);
    if (!tooWide && height <= maxTextureSize) break;
    divisor *= 2;
  }
  if (divisor > scale) throw new Error('Visual sprite bank exceeds GPU texture capacity');
  const pixels = new Uint8Array(width*height), selectors: Record<string, ArtRect[]> = {};
  for (const r of used) {
    const frames = selectors[String(r.selector)] ?? (selectors[String(r.selector)] = []);
    if (frames[r.ordinal]) throw new Error('Duplicate sprite frame');
    const w = r.width/divisor, h = r.height/divisor;
    frames[r.ordinal] = { x:r.x, y:r.y, width:w, height:h };
    for (let row=0; row<h; row++) for (let col=0; col<w; col++)
      pixels[(r.y+row)*width+r.x+col] = r.data[row*divisor*r.width+col*divisor]!;
  }
  for (const [key, frames] of Object.entries(selectors)) {
    const s = allowed.get(Number(key));
    if (!s || frames.length !== s.frames.length || Array.from({length: frames.length}, (_,i) => frames[i]).some(r => !r)) delete selectors[key];
  }
  return {sprites:pixels, spriteWidth:width, spriteHeight:height, selectors};
}
type FlightAtlas = V2File & { source: string; layout: string };
type SpriteAlbedoRect = ArtRect & { selector: number; ordinal: number };

/** Keep the four-times art for static frames and pack it into a single bounded GPU upload. */
async function spriteAlbedoAtlas(layer: V2File, mapping: SpriteAlbedoRect[], world: SourceWorld,
  maxTextureSize: number, tracker?: AssetProgressTracker, packed?: FlightAtlas): Promise<SpriteAlbedoAtlas | undefined> {
  // Legacy packs fetch and verify their source layer even for a bank without static frames.
  const original = packed ? undefined : await v2Bytes(layer, tracker);
  const source = new Map(world.tmaps.filter(row => !row.animated && row.frames.length === 1)
    .map(row => [row.selector, row]));
  const rows = mapping.filter(row => {
    const sprite = source.get(row.selector);
    return sprite && row.ordinal === 0 && row.width === sprite.width * 4 && row.height === sprite.height * 4 &&
      Number.isSafeInteger(row.x) && row.x >= 0 && Number.isSafeInteger(row.y) && row.y >= 0;
  }).sort((a, b) => b.height - a.height);
  if (!rows.length) return undefined;
  const width = Math.min(4096, maxTextureSize);
  const maxHeight = Math.min(maxTextureSize, Math.floor(20 * 1024 ** 2 / width));
  const placements = new Map<number, ArtRect>();
  let height = 0;
  for (const divisor of [1, 2, 4]) {
    let x = 0, y = 0, shelf = 0;
    placements.clear();
    for (const row of rows) {
      const w = row.width / divisor, h = row.height / divisor;
      if (w + 2 > width) break;
      if (x + w + 2 > width) { x = 0; y += shelf; shelf = 0; }
      if (y + h + 2 > maxHeight || placements.has(row.selector)) break;
      placements.set(row.selector, { x: x + 1, y: y + 1, width: w, height: h });
      x += w + 2; shelf = Math.max(shelf, h + 2);
    }
    if (placements.size === rows.length) { height = y + shelf; break; }
  }
  if (!height) return undefined;

  // Reuse the same selector layout on both paths. A different device limit, bank,
  // or source mapping must never silently point sprites at the wrong texels.
  if (packed && packed.source === layer.sha256) {
    const layout = rows.map(row => {
      const rect = placements.get(row.selector)!;
      return [row.selector, row.x, row.y, rect.width, rect.height, rect.x, rect.y];
    });
    if (packed.layout === await digest(new TextEncoder().encode(JSON.stringify(layout)))) {
      try {
        const bytes = await v2Bytes(packed, tracker);
        const image = await createImageBitmap(new Blob([bytes as BlobPart], { type: 'image/png' }),
          { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
        if (image.width === width && image.height === height) return { image, selectors: placements };
        image.close();
      } catch (error) {
        console.warn('Building the sprite atlas from the original layer.', error);
      }
    }
  }
  const bytes = original ?? await v2Bytes(layer, tracker);
  const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)], { type: 'image/png' }),
    { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
  try {
    const image = document.createElement('canvas');
    image.width = width; image.height = height;
    const context = image.getContext('2d');
    if (!context) return undefined;
    context.imageSmoothingEnabled = false;
    for (const row of rows) {
      if (row.x + row.width > bitmap.width || row.y + row.height > bitmap.height) throw new Error('Invalid sprite albedo rectangle');
      const rect = placements.get(row.selector)!;
      context.drawImage(bitmap, row.x, row.y, row.width, row.height, rect.x, rect.y, rect.width, rect.height);
    }
    return { image, selectors: placements };
  } finally { bitmap.close(); }
}

/** Returns undefined when no v2 pack is configured, allowing the legacy loader. */
export async function loadVisualPack(world: SourceWorld, blob: Uint8Array, maxTextureSize: number, tracker?: AssetProgressTracker,
  options?: { livingWorld: boolean; sourceBillboards?: boolean; onTerrain?: (layers: TerrainPbrLayers) => void }): Promise<ArtPack | undefined> {
  const response = await fetch(visualBase + 'pack.json', { signal: AbortSignal.timeout(15000) });
  if (response.status === 404) return undefined;
  if (!response.ok) throw new Error('Visual pack unavailable');
  const pack = await response.json() as V2Pack;
  if (pack.schema !== 'carpet-visual-pack/v2' || !pack.banks) throw new Error('Unsupported visual pack');
  const metaResponse = await fetch(visualBase + 'provenance.json', { signal: AbortSignal.timeout(15000) });
  if (!metaResponse.ok) throw new Error('Visual pack bank identification unavailable');
  const meta = await metaResponse.json() as { terrain_source_sha256: Record<string, string>; sprite_atlas?: Record<string, SpriteAlbedoRect[]>; flight_atlas?: Record<string, FlightAtlas>; unbound_sky_study?: V2File };
  const raw = blob.subarray(world.terrain.indices.offset, world.terrain.indices.offset+world.terrain.indices.length);
  const hash = await digest(raw), bank = Object.keys(meta.terrain_source_sha256 ?? {}).find(name => meta.terrain_source_sha256[name] === hash);
  const terrainBank = bank ? pack.banks.terrain?.[bank] : undefined;
  // Living World uses the simulation's indexed tiles and procedural sky.
  // Its optional pack contributes only material layers and billboard paint.
  const terrainLayer = options?.livingWorld ? undefined : terrainBank?.indexed;
  const terrainAlbedoLayer = terrainBank?.albedo;
  const terrainNormalHeightLayer = terrainAlbedoLayer ? terrainBank?.normal_height : undefined;
  const terrainEmissiveLayer = terrainAlbedoLayer ? terrainBank?.emissive : undefined;
  const tmapBank = world.map_type === 0 ? 'TMAPS0-0' : world.map_type === 2 ? 'TMAPS2-0' : 'TMAPS1-0';
  const spriteLayers = pack.banks.tmap?.[tmapBank];
  const tmapLayer = options?.livingWorld ? undefined : spriteLayers?.indexed;
  const volcanicSky = bank === 'BL32F0-0'
    ? pack.banks.sky?.['SKYF0-0'] ?? (meta.unbound_sky_study ? { albedo: meta.unbound_sky_study } : undefined)
    : undefined;
  const skyBank = world.sky ? volcanicSky ?? pack.banks.sky?.[world.map_type === 0 ? 'SKYD0-0' : 'SKYN0-0'] : undefined;
  const skyLayer = options?.livingWorld ? undefined : skyBank?.indexed;
  const skyAlbedoLayer = options?.livingWorld ? undefined : skyBank?.albedo;
  tracker?.setStage('Downloading HD repainted pack…');
  const [terrain, sprite, sky, terrainAlbedoBytes, terrainNormalHeightBytes, terrainEmissiveBytes, skyAlbedoBytes] = await Promise.all([
    terrainLayer ? v2Bytes(terrainLayer, tracker, true) : Promise.resolve(raw),
    tmapLayer ? v2Bytes(tmapLayer, tracker, true) : Promise.resolve(undefined),
    world.sky && skyLayer ? v2Bytes(skyLayer, tracker, true) : Promise.resolve(undefined),
    terrainAlbedoLayer ? v2Bytes(terrainAlbedoLayer, tracker) : Promise.resolve(undefined),
    terrainNormalHeightLayer ? v2Bytes(terrainNormalHeightLayer, tracker) : Promise.resolve(undefined),
    terrainEmissiveLayer ? v2Bytes(terrainEmissiveLayer, tracker) : Promise.resolve(undefined),
    world.sky && skyAlbedoLayer ? v2Bytes(skyAlbedoLayer, tracker) : Promise.resolve(undefined),
  ]);
  const tileSize = terrainLayer?.tile_size ?? 32;
  if (terrain.length !== world.terrain.count*tileSize*tileSize) throw new Error('Invalid terrain layer size');
  tracker?.setStage('Building GPU sprite atlas…');
  await nextAnimationFrame();
  const spriteData = sprite && tmapLayer?.tile_size ? spriteAtlas(sprite, tmapLayer.tile_size/32, world, maxTextureSize) : {sprites:new Uint8Array(1), spriteWidth:1, spriteHeight:1, selectors:{}};
  const skySize = sky ? Math.sqrt(sky.length) : 0;
  if (sky && (!Number.isSafeInteger(skySize) || skySize < 256 || skySize % 256)) throw new Error('Invalid sky layer size');

  let terrainPbr: TerrainPbrLayers | undefined;
  let skyPbr: SkyPbrLayer | undefined;
  if (terrainAlbedoBytes || skyAlbedoBytes) {
    tracker?.setStage('Decoding HD PBR textures…');
    const [terrainAlbedoPng, terrainNormalHeightPng, terrainEmissivePng, skyAlbedoPng] = await Promise.all([
      terrainAlbedoBytes ? decodePngRgba(terrainAlbedoBytes) : Promise.resolve(undefined),
      terrainNormalHeightBytes ? decodePngRgba(terrainNormalHeightBytes) : Promise.resolve(undefined),
      terrainEmissiveBytes ? decodePngRgba(terrainEmissiveBytes) : Promise.resolve(undefined),
      skyAlbedoBytes ? decodePngRgba(skyAlbedoBytes) : Promise.resolve(undefined),
    ]);
    if (terrainAlbedoPng) {
      const pbrTileSize = terrainAlbedoLayer?.tile_size ?? terrainAlbedoPng.width / 16;
      if (!Number.isSafeInteger(pbrTileSize) || pbrTileSize <= 0 ||
          terrainAlbedoPng.width !== pbrTileSize * 16 ||
          terrainAlbedoPng.height !== pbrTileSize * Math.ceil(world.terrain.count / 16)) {
        throw new Error('Invalid terrain albedo atlas dimensions');
      }
      const sliceLayer = (png: { width: number; height: number; rgba: Uint8Array } | undefined, label: string): Uint8Array | undefined => {
        if (!png) return undefined;
        if (png.width !== terrainAlbedoPng.width || png.height !== terrainAlbedoPng.height) {
          throw new Error(`Invalid terrain ${label} atlas dimensions`);
        }
        return sliceTileGridToArray(png.rgba, png.width, png.height, pbrTileSize, world.terrain.count);
      };
      terrainPbr = {
        tileSize: pbrTileSize,
        tileCount: world.terrain.count,
        albedoRgba: sliceTileGridToArray(terrainAlbedoPng.rgba, terrainAlbedoPng.width, terrainAlbedoPng.height, pbrTileSize, world.terrain.count),
        normalHeightRgba: sliceLayer(terrainNormalHeightPng, 'normal_height'),
        emissiveRgba: sliceLayer(terrainEmissivePng, 'emissive'),
      };
    }
    if (skyAlbedoPng) {
      if (skyAlbedoPng.width !== skyAlbedoPng.height || !Number.isSafeInteger(skyAlbedoPng.width) ||
          skyAlbedoPng.width < 256 || skyAlbedoPng.width % 256 !== 0 ||
          skyAlbedoPng.rgba.length !== skyAlbedoPng.width * skyAlbedoPng.height * 4) {
        throw new Error('Invalid sky albedo layer dimensions');
      }
      skyPbr = { size: skyAlbedoPng.width, albedoRgba: skyAlbedoPng.rgba };
    }
  }
  if (terrainPbr) options?.onTerrain?.(terrainPbr);
  let spriteAlbedo: SpriteAlbedoAtlas | undefined;
  const mapping = meta.sprite_atlas?.[tmapBank];
  if (options?.livingWorld && !options.sourceBillboards && spriteLayers?.albedo && Array.isArray(mapping)) {
    try {
      tracker?.setStage('Preparing HD billboard art…');
      spriteAlbedo = await spriteAlbedoAtlas(spriteLayers.albedo, mapping, world, maxTextureSize, tracker, meta.flight_atlas?.[tmapBank]);
    } catch (error) {
      console.warn('Using source billboards because the repainted sprite atlas could not load.', error);
    }
  }
  return {tileSize, terrain, ...spriteData, sky: sky ? {pixels:sky, size:skySize} : undefined, terrainPbr, skyPbr, fireNightSky: !!volcanicSky, spriteAlbedo};
}
