import { route } from './gates';
import { flight } from './gates-flight';
import { scatter, islands, sunGate, weaveCarpet } from './gates-landscape';
import './gates-flight.css';
import { encodeCanvasScreenshot, installFeedbackHotkey } from "./feedback";
import * as THREE from 'three';
import { decodePngRgba, sliceTileGridToArray, sha256HexSync } from './original-art-pack';
import {
  ARENA_WORLD_SIZE, SET_GOD_MODE, ArenaWasm,
  type ArenaPing, type ArenaSnapshot, type ArenaWizard, type BiomeId, type Terrain, type WorldPosition,
} from './arena-wasm';
import { LockstepCoordinator, decodeChat, encodeChat } from './arena-lockstep';
import { GamepadPoller } from './gamepad';
import { SmartPingController, type PingContext, type SquadOrder } from './smart-ping';

const WORLD = ARENA_WORLD_SIZE;
const TICK_MS = 50;
const $ = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T;
const params = new URLSearchParams(location.search);
const island = Number(params.get('voyage'));
const destination = island ? route(island) : undefined;
const solo = params.get('solo') === '1';
function integerParam(name: string, fallback: number, min: number, max: number): number {
  const raw = params.get(name);
  const value = raw === null ? fallback : Number(raw);
  return Number.isInteger(value) ? THREE.MathUtils.clamp(value, min, max) : fallback;
}

const count = solo ? 1 : integerParam('players', 1, 1, 4);
const slot = solo ? 0 : integerParam('slot', 0, 0, count - 1);
const room = params.get('room') ?? '';
const coop = params.get('mode') !== 'pvp';
function reportArenaEvent(event: 'solo_launch' | 'coop_launch' | 'pvp_match', activity: string): void {
  if (destination) return;
  let player = params.get('name')?.trim() || params.get('handle')?.trim();
  if (!player) { try { player = localStorage.getItem('lobby-name')?.trim(); } catch { return; } }
  if (!player) return;
  void fetch('/api/stats/event', { method: 'POST', keepalive: true,
    headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ player, event, activity }) })
    .catch(() => {});
}

const wingmen = coop && !destination ? integerParam('wingmen', 0, 0, 3) : 0;
const defaultRivals = coop || count === 1 ? 1 : 0;
const rivals = destination ? Number(coop) : integerParam('rivals', defaultRivals, count === 1 && wingmen === 0 ? 1 : 0, Math.min(4, 8 - count - wingmen));
const tierName = (params.get('ai_tier') ?? 'classic').toLowerCase();
const tier = destination ? 0 : tierName.includes('archmage') ? 3 : tierName.includes('sorcerer') ? 2 : tierName.includes('apprentice') ? 1 : 0;
const biomeIds = new Map<string, BiomeId>([['day', 0], ['night', 1], ['firenight', 2], ['fire', 2], ['cave', 3]]);
// Legacy hub links carry an arena slot. Resolve it consistently for every peer.
const hubBiomes: readonly BiomeId[] = [0, 0, 0, 0, 1, 3, 2, 0, 0, 0];
const biome = destination?.biome ?? biomeIds.get((params.get('biome') ?? '').toLowerCase())
  ?? hubBiomes[Number(params.get('map')) - 50] ?? 0;
const biomeLabels = ['Day', 'Night', 'FireNight', 'Cave'] as const;
let seed: bigint;
try { seed = BigInt(params.get('seed') ?? '1'); } catch { seed = 1n; }

if (destination) seed=BigInt(island);
const voyageHud=destination ? flight(island,solo,coop) : undefined;

const spells = ['Fireball', 'Possess', 'Castle', 'Heal', 'Shield', 'Speed', 'Lightning', 'Meteor'];
const spellIndices = [0, 7, 6, 4, 3, 5, 1, 2];
const orderNumbers: Record<SquadOrder, number> = { escort: 1, gather_mana: 2, attack_target: 3, defend_castle: 4 };
const orderNames = new Map<string, SquadOrder>([
  ['escort', 'escort'], ['gather', 'gather_mana'], ['gather_mana', 'gather_mana'],
  ['attack', 'attack_target'], ['attack_target', 'attack_target'], ['defend', 'defend_castle'], ['defend_castle', 'defend_castle'],
]);
const message = $('message');
const canvas = $<HTMLCanvasElement>('world');
const radar = $<HTMLCanvasElement>('radar');
const radarCtx = radar.getContext('2d');
const chat = $<HTMLInputElement>('chat');
const consoleInput = $<HTMLInputElement>('console');
const consoleLog = $('console-log');
const wheel = $('wheel');
const keys = new Set<string>();
const mouseButtons = new Set<number>();
const coordinator = new LockstepCoordinator(count, slot);
const pad = new GamepadPoller();
let pendingEquip: number | null = null;
let pendingPing: ArenaPing | null = null;
let pendingGod: boolean | null = null;
let god = false;
let yawInput = 0;
let pitchInput = 0;
let snapshot: ArenaSnapshot;
let previousSnapshot: ArenaSnapshot;
let terrain: Terrain;
let socket: WebSocket | null = null;
let renderer: THREE.WebGLRenderer;

const spellButtons = spells.map((name, index) => {
  const button = document.createElement('button');
  button.innerHTML = `<small>${index + 1}</small>${name}`;
  button.onclick = () => { pendingEquip = spellIndices[index] ?? null; };
  $('spells').append(button);
  return button;
});
if (!destination) $('realm').textContent = `${biomeLabels[biome]} · ${solo ? 'SOLO' : room}`;
const aiLabel = ['Classic AI', 'Neural Wizards: Apprentice', 'Neural Wizards: Sorcerer', 'Neural Wizards: Archmage'][tier];
$('ai').textContent = aiLabel + (wingmen ? ` + ${wingmen} Wingman${wingmen === 1 ? '' : 's'}` : '');

function log(text: string): void {
  const line = document.createElement('div');
  line.textContent = text;
  const log = $('chat-log');
  log.append(line);
  while (log.children.length > 6) log.firstElementChild?.remove();
}

function viewer(state: ArenaSnapshot): ArenaWizard {
  const wizard = state.wizards.find(wizard => wizard.slot === state.viewer_slot);
  if (!wizard) throw new Error('Arena snapshot is missing its viewer');
  return wizard;
}

function wrap(value: number): number {
  return THREE.MathUtils.euclideanModulo(value, WORLD);
}

function worldDelta(delta: number): number {
  return wrap(delta + WORLD / 2) - WORLD / 2;
}

function context(): PingContext {
  const me = viewer(snapshot);
  if (!me.alive) return { kind: 'downed', targetX: me.x, targetY: me.y };
  return {
    kind: 'ground',
    targetX: wrap(Math.round(me.x + Math.cos(me.yaw) * 12)),
    targetY: wrap(Math.round(me.y + Math.sin(me.yaw) * 12)),
  };
}

const ping = new SmartPingController(
  p => { pendingPing = { order: orderNumbers[p.order], x: p.targetX, y: p.targetY }; },
  selection => {
    wheel.classList.toggle('hidden', selection === null);
    wheel.textContent = selection ? `       Attack\nGather    ◆    Defend\n       Escort\n${selection.replace('_', ' ')}` : '';
  },
);

function releasePing(input: 'keyboard' | 'mouse' | 'gamepad'): void {
  const me = viewer(snapshot);
  ping.release(input, performance.now(), context(), { targetX: me.x, targetY: me.y });
}

const scene = new THREE.Scene();
const gate=destination && coop ? sunGate() : undefined;
if(gate)scene.add(gate);
const background = [0x97c5d2, 0x111932, 0x401916, 0x252527][biome]!;
scene.background = new THREE.Color(background);
scene.fog = new THREE.Fog(background, 75, 170);
scene.add(new THREE.HemisphereLight(0xfce9b5, 0x514357, 1.8));
const sun = new THREE.DirectionalLight(0xffdfa0, 2);
sun.position.set(100, 180, 70);
scene.add(sun);

const camera = new THREE.PerspectiveCamera(70, innerWidth / innerHeight, .1, 200);
camera.rotation.order = 'YXZ';
scene.add(camera);

const entities = new THREE.Group();
scene.add(entities);
const sky = new THREE.Group();
scene.add(sky);
if (biome === 1 || biome === 2) {
  const positions: number[] = [];
  for (let i = 0; i < 260; i++) {
    const angle = i * 2.399963;
    const radius = 25 + i * 53 % 140;
    positions.push(Math.cos(angle) * radius, 55 + i * 31 % 90, Math.sin(angle) * radius);
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  sky.add(new THREE.Points(geometry, new THREE.PointsMaterial({ color: biome === 1 ? 0xdbe9ff : 0xffa44e, size: .45, fog: false })));
}

const teamColors = [0xb75343, 0x5e9bc3, 0xb67dcb, 0x9bb65a, 0xd1a545, 0x559f91, 0xc47797, 0xb6a98f];
const teamColor = (team: number): number => teamColors[team % teamColors.length]!;
const standard = (color: number): THREE.MeshStandardMaterial => new THREE.MeshStandardMaterial({ color, roughness: .75 });

const weave = destination ? weaveCarpet() : new THREE.TextureLoader().load('/assets/carpet-texture.png');
weave.colorSpace = THREE.SRGBColorSpace;
const carpetDeck = new THREE.PlaneGeometry(2.7, 3.8, 8, 12);
carpetDeck.rotateX(-Math.PI / 2);
const knots = carpetDeck.getAttribute('position');
for (let i = 0; i < knots.count; i++) {
  const z = knots.getZ(i);
  knots.setY(i, 0.05 * Math.sin(z * 2.7) + 0.16 * Math.pow(Math.abs(z) / 1.9, 5));
}
carpetDeck.computeVertexNormals();
const silk = new THREE.MeshBasicMaterial({ map: weave, side: THREE.DoubleSide });
function makeCarpet(color: number): THREE.Group {
  const rug = new THREE.Group();
  rug.add(new THREE.Mesh(carpetDeck, silk));
  const binding = new THREE.Mesh(new THREE.BoxGeometry(2.74, .055, 3.8), standard(color));
  binding.position.y = -.09;
  rug.add(binding);
  return rug;
}

const carpet = makeCarpet(0x923e36);
carpet.position.set(0, -1.25, -1.95);
if(destination)carpet.scale.set(.78,1,.36);
camera.add(carpet);

const flareHeight = 24;
const flare = new THREE.Mesh(
  new THREE.CylinderGeometry(.12, .42, flareHeight, 8),
  new THREE.MeshBasicMaterial({ color: 0xffd14a, transparent: true, opacity: .72, depthWrite: false }),
);
flare.visible = false;
scene.add(flare);

function periodicMesh(geometry: THREE.BufferGeometry, material: THREE.Material): void {
  const tiles = new THREE.InstancedMesh(geometry, material, 9);
  const transform = new THREE.Matrix4();
  let index = 0;
  for (let y = -1; y <= 1; y++) {
    for (let x = -1; x <= 1; x++) {
      tiles.setMatrixAt(index++, transform.makeTranslation(x * WORLD, 0, y * WORLD));
    }
  }
  scene.add(tiles);
}

const palettes = [
  [0x6c8848, 0xcdb375, 0xf3dfad], [0x303c68, 0x555979, 0x9faac2],
  [0x31262d, 0x60403a, 0xb75c30], [0x39434b, 0x786e60, 0xc1b49a],
] as const;
const liquidColors = [0x2c9ba3, 0x527b9e, 0xf3500e, 0xc4461f] as const;

function terrainMesh(terrain: Terrain): void {
  const n = terrain.size;
  const stride = WORLD / n;
  const geometry = new THREE.PlaneGeometry(WORLD, WORLD, n, n);
  geometry.rotateX(-Math.PI / 2).translate(WORLD / 2, 0, WORLD / 2);
  const vertices = geometry.getAttribute('position');
  const colors: number[] = [];
  const liquid: number[] = [];
  const liquidColor = new THREE.Color(liquidColors[terrain.biome]);
  const palette = palettes[terrain.biome].map(color => new THREE.Color(color));
  const color = new THREE.Color();
  for (let y = 0; y <= n; y++) {
    for (let x = 0; x <= n; x++) {
      const sample = y % n * n + x % n;
      const h = terrain.heights[sample]!;
      const haz = terrain.hazards[sample]!;
      vertices.setY(y * (n + 1) + x, h);
      color.copy(palette[h < 8 ? 0 : h < 20 ? 1 : 2]!);
      if (haz) color.lerp(liquidColor, .65);
      colors.push(color.r, color.g, color.b);

      if (haz && x < n && y < n) {
        const x0 = x * stride, x1 = x0 + stride;
        const y0 = y * stride, y1 = y0 + stride;
        const surface = h + .14;
        liquid.push(x0, surface, y0, x0, surface, y1, x1, surface, y0,
                    x1, surface, y0, x0, surface, y1, x1, surface, y1);
      }
    }
  }
  geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
  geometry.computeVertexNormals();
  periodicMesh(geometry, new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 1 }));

  const liquidGeometry = new THREE.BufferGeometry();
  liquidGeometry.setAttribute('position', new THREE.Float32BufferAttribute(liquid, 3));
  liquidGeometry.computeVertexNormals();
  const lava = terrain.biome >= 2;
  periodicMesh(liquidGeometry, new THREE.MeshStandardMaterial({
    color: liquidColor,
    emissive: lava ? liquidColor : 0x000000,
    emissiveIntensity: .9,
    roughness: lava ? .65 : .25,
    metalness: lava ? 0 : .2,
  }));
}

type MapRecord = { name: string; sha256: string; uvSha256?: string; terrainBank: string; skyBank: string | null };
type RealmMap = MapRecord & { orientations?: Uint8Array; types: Uint8Array; heights: Uint8Array; hazards: Uint8Array };
type PackFile = { path: string; sha256: string };
type TileBank = Record<'albedo' | 'normal_height' | 'emissive', PackFile> & { indexed: { tile_size: number } };
type VisualPack = { banks: { terrain: Record<string, TileBank>; sky: Record<string, { albedo: PackFile }> } };
const mapKeys = ['day', 'night', 'firenight', 'cave'] as const;
const tileCount = 152;

async function checkedBytes(url: string, sha: string): Promise<Uint8Array | undefined> {
  if (!/^[0-9a-f]{64}$/.test(sha)) throw new Error('Invalid asset fingerprint');
  const res = await fetch(url + '?v=' + sha.slice(0, 12), { signal: AbortSignal.timeout(60000) });
  if (res.status === 404) return undefined;
  if (!res.ok) throw new Error(`Could not load ${url} (${res.status})`);
  const data = await res.arrayBuffer();
  const actual = globalThis.crypto?.subtle
    ? Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', data)), b => b.toString(16).padStart(2, '0')).join('')
    : sha256HexSync(new Uint8Array(data));
  if (actual !== sha) throw new Error(`Asset fingerprint mismatch for ${url}`);
  return new Uint8Array(data);
}

async function loadMap(): Promise<RealmMap | undefined> {
  const base = '/assets/arena-maps/';
  const response = await fetch(base + 'manifest.json', { cache: 'no-cache', signal: AbortSignal.timeout(15000) });
  // A standalone static web host may return the SPA entry page for missing assets.
  if (response.status === 404 || (response.ok && response.headers.get('content-type')?.includes('text/html'))) return;
  if (!response.ok) throw new Error(`Arena map catalog unavailable (${response.status})`);
  const key = mapKeys[biome];
  const record: MapRecord | undefined = (await response.json())[key];
  if (!record) return;
  if (!record.name || !record.terrainBank || (biome !== 3 && !record.skyBank)) throw new Error('Invalid map catalog entry');
  const [bytes, orientations] = await Promise.all([
    checkedBytes(base + key + '.bin', record.sha256),
    record.uvSha256 ? checkedBytes(base + key + '.uv.bin', record.uvSha256) : undefined,
  ]);
  if (!bytes) return;
  const cells = WORLD ** 2;
  const header = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length !== 16 + 3 * cells || header.getUint32(0) !== 0x4d43324d ||
      header.getUint16(4, true) !== 1 || header.getUint16(6, true) !== WORLD ||
      bytes[8] !== biome || bytes.subarray(9, 16).some(Boolean)) throw new Error('Invalid arena map header');
  const types = bytes.subarray(16 + cells, 16 + cells * 2);
  if (types.some(id => id >= tileCount)) throw new Error('Invalid arena tile ID');
  if (record.uvSha256 && (orientations?.length !== cells || orientations.some(v => v > 7))) throw new Error('Invalid tile rotations');
  return { ...record, orientations, heights: bytes.subarray(16, 16 + cells), types, hazards: bytes.subarray(16 + 2 * cells) };
}

async function loadArtwork(map: RealmMap) {
  const base = '/assets/visual-pack/';
  const res = await fetch(base + 'pack.json', { cache: 'no-cache', signal: AbortSignal.timeout(15000) });
  if (!res.ok) throw new Error(`Visual pack unavailable (${res.status})`);
  const pack: VisualPack = await res.json();
  const bank = pack.banks.terrain[map.terrainBank];
  if (!bank) throw new Error(`Missing terrain bank ${map.terrainBank}`);
  const size = bank.indexed.tile_size;
  const anisotropy = Math.min(8, renderer.capabilities.getMaxAnisotropy());
  async function png(file?: PackFile) {
    if (!file || !/^(?:[\w-]+\/)+[\w-]+\.png$/.test(file.path)) throw new Error('Invalid visual pack layer');
    const bytes = await checkedBytes(base + file.path, file.sha256);
    if (!bytes) throw new Error(`Missing ${file.path}`);
    return decodePngRgba(bytes);
  }
  async function array(file: PackFile, color: boolean) {
    const { width, height, rgba } = await png(file);
    if (size !== 128 || width !== 16 * size || height !== Math.ceil(tileCount / 16) * size) {
      throw new Error('Unexpected arena tile atlas dimensions');
    }
    const pixels = sliceTileGridToArray(rgba, width, height, size, tileCount);
    const tex = new THREE.DataArrayTexture(pixels, size, size, tileCount);
    tex.colorSpace = color ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
    tex.magFilter = THREE.LinearFilter;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.generateMipmaps = true;
    tex.anisotropy = anisotropy;
    tex.needsUpdate = true;
    return tex;
  }
  const [albedo, normal, emissive, skyImage] = await Promise.all([
    array(bank.albedo, true), array(bank.normal_height, false), array(bank.emissive, true),
    map.skyBank ? png(pack.banks.sky[map.skyBank]?.albedo) : undefined,
  ]);
  const skyTexture = skyImage ? new THREE.DataTexture(skyImage.rgba, skyImage.width, skyImage.height) : null;
  if (skyTexture) {
    skyTexture.colorSpace = THREE.SRGBColorSpace;
    skyTexture.wrapS = skyTexture.wrapT = THREE.RepeatWrapping;
    skyTexture.minFilter = skyTexture.magFilter = THREE.LinearFilter;
    skyTexture.needsUpdate = true;
  }
  const colors = new Uint8Array(tileCount * 3);
  const pixels = albedo.image.data as Uint8Array;
  for (let id = 0; id < tileCount; id++) {
    const sums = [0, 0, 0];
    for (let y = 4; y < size; y += 8) for (let x = 4; x < size; x += 8) {
      const offset = ((id * size + y) * size + x) * 4;
      for (let c = 0; c < 3; c++) sums[c] = sums[c]! + pixels[offset + c]!;
    }
    for (let c = 0; c < 3; c++) colors[id * 3 + c] = Math.round(sums[c]! / (size / 8) ** 2);
  }
  return { albedo, normal, emissive, skyTexture, colors };
}

type Artwork = Awaited<ReturnType<typeof loadArtwork>>;
const flightTime = { value: 0 };
const skySampling = `
  uniform sampler2D skyImage;
  uniform vec3 haze;
  vec3 skyAt(vec3 d) {
    #ifdef CAVE
      return haze;
    #else
      float u = atan(d.z, d.x) * (4.0 / 6.2831853);
      float v = 0.82 - asin(clamp(d.y,-1.0,1.0)) * 0.53;
      vec3 clouds = texture(skyImage, vec2(u, clamp(v,0.01,0.98))).rgb;
      return mix(haze, clouds, smoothstep(-0.13,0.14,d.y) * 0.94);
    #endif
  }`;

// Red indexes the array layer. Green is the binary liquid mask, also sampled
// across neighbouring cell centres to measure the distance to a shoreline.
function materialMap(map: RealmMap): THREE.DataTexture {
  const data = new Uint8Array(map.types.length * 4);
  for (let i = 0; i < map.types.length; i++) {
    data[4*i] = map.types[i]!;
    data[4*i + 1] = map.hazards[i]! * 255;
    data[4*i + 2] = map.orientations?.[i] ?? 0;
  }
  const tex = new THREE.DataTexture(data, WORLD, WORLD);
  tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
  tex.magFilter = tex.minFilter = THREE.LinearFilter;
  tex.needsUpdate = true;
  return tex;
}

function realmMaterial(map: RealmMap, art: Artwork): THREE.ShaderMaterial {
  const light = biome === 0 ? [0.5, 0.85, -0.35] : [-0.57, 0.56, 0.6];
  return new THREE.ShaderMaterial({
    defines: { ...(biome === 3 ? { CAVE: 1 } : {}), ...(biome >= 2 ? { LAVA: 1 } : {}) },
    uniforms: {
      albedo: { value: art.albedo }, normalHeight: { value: art.normal }, emissive: { value: art.emissive },
      cells: { value: materialMap(map) }, skyImage: { value: art.skyTexture },
      sunDir: { value: new THREE.Vector3(...light).normalize() }, time: flightTime,
      haze: { value: new THREE.Color([0xaab6db, 0x172837, 0x452b36, 0x272432][biome]) },
    },
    vertexShader: `
      varying vec3 worldPos, surfaceNormal;
      void main() {
        vec4 world = modelMatrix * vec4(position, 1.0);
        worldPos = world.xyz; surfaceNormal = normal;
        gl_Position = projectionMatrix * viewMatrix * world;
      }`,
    fragmentShader: `
      precision highp sampler2DArray;
      uniform sampler2DArray albedo, normalHeight, emissive;
      uniform sampler2D cells;
      uniform float time;
      uniform vec3 sunDir;
      varying vec3 worldPos, surfaceNormal;
      ${skySampling}
      void main() {
        vec2 p = worldPos.xz;
        vec2 dx = dFdx(p), dy = dFdy(p);
        vec3 info = texelFetch(cells, ivec2(floor(p)) & ivec2(255), 0).rgb;
        int rotation = int(round(info.b * 255.0));
        vec2 signs = vec2((rotation & 1) != 0 ? -1.0 : 1.0, (rotation & 2) != 0 ? -1.0 : 1.0);
        bool swapAxes = (rotation & 4) != 0;
        vec2 tileUV = (swapAxes ? p.yx : p) * signs;
        dx = (swapAxes ? dx.yx : dx) * signs;
        dy = (swapAxes ? dy.yx : dy) * signs;
        vec3 uv = vec3(fract(tileUV), round(info.r * 255.0));
        vec4 detail = textureGrad(normalHeight, uv, dx, dy);
        vec3 base = textureGrad(albedo, uv, dx, dy).rgb;
        vec3 glow = textureGrad(emissive, uv, dx, dy).rgb;
        vec3 N = normalize(surfaceNormal);
        // Blend a vertical projection into cliffs so near-vertical faces retain texel density.
        vec3 face = normalize(cross(dFdx(worldPos), dFdy(worldPos)));
        float cliff = 1.0 - smoothstep(0.20,0.65,abs(face.y));
        vec2 cliffUV = abs(face.x) > abs(face.z) ? worldPos.zy : worldPos.xy;
        vec2 cliffDx = dFdx(cliffUV), cliffDy = dFdy(cliffUV);
        if (cliff > 0.0 && info.g < 0.5) {
          base = mix(base,textureGrad(albedo,vec3(cliffUV,uv.z),cliffDx,cliffDy).rgb,cliff);
        }
        vec3 T = normalize(vec3(N.y, -N.x, 0.0));
        vec3 B = normalize(cross(T, N));
        vec2 bump = (detail.rg * 2.0 - 1.0) * signs * 0.65;
        if (swapAxes) bump = bump.yx;
        N = normalize(N + T*bump.x + B*bump.y);
        vec3 V = cameraPosition - worldPos;
        float distanceToEye = length(V);
        V /= max(distanceToEye, 0.001);
        float light = max(dot(N, sunDir), 0.0);
        float grain = fract(sin(dot(floor(p*95.0), vec2(12.9898,78.233))) * 43758.5453);
        float nearDetail = 1.0 - smoothstep(0.25,1.0,max(length(dx),length(dy))*95.0);
        vec3 color = base * (0.59 + 0.64*light) * (1.0 + (grain-0.5)*0.07*nearDetail) + glow;
        #ifdef CEILING
          color = base * (0.16 + 0.20*light) + glow * 0.35;
        #else
          if (info.g > 0.5) {
            float phase = sin(dot(p,vec2(0.31,0.17))-time*0.46) * 1.8;
            vec2 waves = vec2(sin(dot(p,vec2(2.8,1.3))+phase+time*1.8), cos(dot(p,vec2(-1.7,3.4))-phase-time*1.4));
            waves *= 1.0-smoothstep(18.0,82.0,distanceToEye);
            vec3 ripples = normalize(vec3(waves.x*0.09+bump.x*0.2,1.0,waves.y*0.09+bump.y*0.2));
            vec3 reflected = reflect(-V, ripples);
            float fresnel = 0.12 + 0.82*pow(1.0-max(dot(V,ripples),0.0),4.0);
            float wet = texture(cells, p/256.0).g;
            float shore = (1.0-smoothstep(0.50,0.96,wet)) * (0.65+0.35*waves.x);
            float glint = pow(max(dot(reflected,sunDir),0.0),90.0);
            #ifdef LAVA
              float flow = 0.5+0.5*sin(p.x*3.0 + sin(p.y*2.1+time) + waves.x*2.0 - time);
              color = base*0.64 + vec3(1.0,0.17,0.012)*(0.10+0.85*pow(flow,5.0)+shore*0.60) + glow;
            #else
              vec3 reflection = skyAt(reflected);
              color = mix(base*(0.70+0.10*waves.y),reflection,fresnel) +
                      vec3(0.45,0.62,0.68)*shore*0.35 + vec3(1.0,0.89,0.72)*glint*0.50;
            #endif
          }
        #endif
        float fog = smoothstep(32.0,104.0,distanceToEye);
        gl_FragColor = vec4(mix(color,skyAt(-V),fog),1.0);
        #include <colorspace_fragment>
      }`,
  });
}

const landscapeChunks: THREE.Object3D[] = [];
function buildRealm(map: RealmMap, art: Artwork): void {
  const material = realmMaterial(map, art);
  buildChunks(material);
  if (art.skyTexture) {
    const dome = new THREE.Mesh(new THREE.SphereGeometry(150,48,24),new THREE.ShaderMaterial({
      uniforms: { skyImage: material.uniforms.skyImage!, haze: material.uniforms.haze! },
      side: THREE.BackSide, depthWrite: false,
      vertexShader: `varying vec3 dir; void main(){ dir=position; gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.0); }`,
      fragmentShader: `varying vec3 dir; ${skySampling}
        void main(){ gl_FragColor=vec4(skyAt(normalize(dir)),1.0);
        #include <colorspace_fragment>
        }`,
    }));
    dome.renderOrder = -1;
    sky.add(dome);
  } else {
    scene.background = material.uniforms.haze!.value;
  }
}

function buildChunks(material: THREE.ShaderMaterial):void {
  const roof = terrain.ceilingOffset;
  const ceiling = roof ? new THREE.ShaderMaterial({vertexShader: material.vertexShader, fragmentShader: material.fragmentShader}) : undefined;
  if (ceiling) {
    ceiling.uniforms = material.uniforms;
    ceiling.defines = { ...material.defines, CEILING: 1 };
    ceiling.side = THREE.BackSide;
  }
  const chunkSize = 32;
  const height = (x: number, y: number) => terrain.heights[(y & 255)*WORLD + (x & 255)]!;
  const normal = new THREE.Vector3();
  for (let y = 0; y < WORLD; y += chunkSize) for (let x = 0; x < WORLD; x += chunkSize) {
    const geometry = new THREE.PlaneGeometry(chunkSize,chunkSize,chunkSize,chunkSize);
    geometry.rotateX(-Math.PI/2);
    const vertices = geometry.getAttribute('position'), normals = geometry.getAttribute('normal');
    for (let row = 0; row <= chunkSize; row++) for (let col = 0; col <= chunkSize; col++) {
      const i = row*(chunkSize+1) + col, gx = x+col, gy = y+row;
      vertices.setY(i,height(gx,gy));
      normal.set(height(gx-1,gy)-height(gx+1,gy),2,height(gx,gy-1)-height(gx,gy+1)).normalize();
      normals.setXYZ(i,normal.x,normal.y,normal.z);
    }
    // Alternate the diagonals in the same checkerboard as the fixed-point surface.
    const indices = geometry.getIndex()!;
    for (let row = 0; row < chunkSize; row++) for (let col = row % 2; col < chunkSize; col += 2) {
      const nw = row * (chunkSize + 1) + col, ne = nw + 1, sw = nw + chunkSize + 1, se = sw + 1;
      indices.array.set([nw, sw, se, nw, se, ne], 6 * (row * chunkSize + col));
    }
    geometry.computeBoundingSphere();
    const tile = new THREE.Mesh(geometry,material);
    tile.position.set(x+chunkSize/2,0,y+chunkSize/2);
    if (ceiling && roof) {
      const vault = new THREE.Mesh(geometry,ceiling);
      vault.position.y = roof;
      tile.add(vault);
    }
    if(destination)scatter(tile,terrain,island,x,y);
    scene.add(tile);
    landscapeChunks.push(tile);
  }

}

function groundAt(x: number, y: number): number {
  const n = terrain.size;
  const sx = wrap(x) * n / WORLD;
  const sy = wrap(y) * n / WORLD;
  const ix = Math.floor(sx), iy = Math.floor(sy);
  const height = (dx: number, dy: number): number => terrain.heights[(iy + dy) % n * n + (ix + dx) % n]!;
  if (terrain.size === WORLD) {
    const fx = sx - ix, fy = sy - iy;
    const nw = height(0,0), ne = height(1,0), sw = height(0,1), se = height(1,1);
    if ((ix+iy) % 2 === 0) return fx > fy ? nw+(ne-nw)*fx+(se-ne)*fy : nw+(se-sw)*fx+(sw-nw)*fy;
    return fx+fy <= 1 ? nw+(ne-nw)*fx+(sw-nw)*fy : se+(sw-se)*(1-fx)+(ne-se)*(1-fy);
  }
  return THREE.MathUtils.lerp(
    THREE.MathUtils.lerp(height(0, 0), height(1, 0), sx - ix),
    THREE.MathUtils.lerp(height(0, 1), height(1, 1), sx - ix), sy - iy,
  );
}

function makeCastle(team: number): THREE.Group {
  const group = new THREE.Group();
  const base = new THREE.Mesh(new THREE.CylinderGeometry(3.3, 4.5, 3, 8), standard(0x9e9882));
  base.position.y = 1.5;
  group.add(base);
  const towerGeometry = new THREE.CylinderGeometry(.72, .9, 5.5, 6);
  const towerMaterial = standard(0xb1a994);
  for (const x of [-2.3, 2.3]) {
    for (const z of [-2.3, 2.3]) {
      const tower = new THREE.Mesh(towerGeometry, towerMaterial);
      tower.position.set(x, 2.75, z);
      group.add(tower);
    }
  }
  const crystal = new THREE.Mesh(new THREE.OctahedronGeometry(.9), new THREE.MeshBasicMaterial({ color: teamColor(team) }));
  crystal.position.y = 6;
  group.add(crystal);
  return group;
}

function makeWizard(team: number): THREE.Group {
  const group = makeCarpet(teamColor(team));
  const rider = new THREE.Mesh(new THREE.ConeGeometry(.6, 1.8, 6), standard(teamColor(team)));
  rider.position.y = .9;
  group.add(rider);
  group.rotation.order = 'YXZ';
  return group;
}

const sphereGeometry = new THREE.IcosahedronGeometry(.57, 1);
const sphereMaterial = new THREE.MeshBasicMaterial({ color: 0xffdc73 });
const haloGeometry = new THREE.IcosahedronGeometry(.85, 1);
const haloMaterial = new THREE.MeshBasicMaterial({
  color: 0xffb44a, transparent: true, opacity: .28, depthWrite: false, blending: THREE.AdditiveBlending,
});
function makeSphere(): THREE.Group {
  const orb = new THREE.Group();
  orb.add(new THREE.Mesh(sphereGeometry, sphereMaterial), new THREE.Mesh(haloGeometry, haloMaterial));
  if(destination)orb.scale.setScalar(.56);
  return orb;
}

const creatureGeometry = new THREE.SphereGeometry(.9, 8, 6);
const creatureMaterial = standard(0x799568);
function makeCreature(): THREE.Mesh {
  const body = new THREE.Mesh(creatureGeometry, creatureMaterial);
  body.scale.set(1.25, .6, 1.55);
  if(destination) {
    body.material=standard(0x582a2b);
    const shell=standard(0x9b5431), amber=new THREE.MeshBasicMaterial({color:0xff8219});
    const wings=standard(0x322342);
    for(const sign of [-1,1]){
      const wing=new THREE.Mesh(new THREE.OctahedronGeometry(1),wings);
      wing.position.set(1.15*sign,.1,0);wing.scale.set(1.25,.15,.52);wing.rotation.z=sign*.31;
      const eye=new THREE.Mesh(new THREE.SphereGeometry(.16,7,5),amber);
      eye.position.set(sign*.34,.28,.78);
      const horn=new THREE.Mesh(new THREE.ConeGeometry(.2,.93,6),shell);
      horn.position.set(sign*.48,.79,.25);horn.rotation.z=-sign*.52;
      body.add(wing,eye,horn);
    }
  }
  return body;
}

const projectileGeometry = new THREE.SphereGeometry(.36, 8, 6);
const projectileMaterial = new THREE.MeshBasicMaterial({ color: 0xff8e32 });
const wizardMeshes = new Map<number, THREE.Group>();
const castleMeshes = new Map<number, THREE.Group>();
const spheres: THREE.Object3D[] = [];
const creatures: THREE.Object3D[] = [];
const projectiles: THREE.Mesh<THREE.SphereGeometry, THREE.MeshBasicMaterial>[] = [];

function slotMesh(pool: Map<number, THREE.Group>, slot: number, create: () => THREE.Group): THREE.Group {
  let mesh = pool.get(slot);
  if (!mesh) {
    mesh = create();
    pool.set(slot, mesh);
    entities.add(mesh);
  }
  return mesh;
}

function poolMesh<T extends THREE.Object3D>(pool: T[], index: number, create: () => T): T {
  let mesh = pool[index];
  if (!mesh) {
    mesh = create();
    pool[index] = mesh;
    entities.add(mesh);
  }
  return mesh;
}

function place(mesh: THREE.Object3D, x: number, y: number, z: number): void {
  mesh.position.set(
    camera.position.x + worldDelta(x - camera.position.x),
    z,
    camera.position.z + worldDelta(y - camera.position.z),
  );
  mesh.visible = true;
}

function placeRow(mesh: THREE.Object3D, row: WorldPosition): void {
  place(mesh, row.x, row.y, row.z);
}

function cameraYaw(from: number, to: number, alpha: number): number {
  const delta = THREE.MathUtils.euclideanModulo(to - from + Math.PI, 2 * Math.PI) - Math.PI;
  // Three looks down -z, while the arena measures yaw from +x toward +y.
  return -Math.PI / 2 - (from + delta * alpha);
}

function drawFrame(alpha: number, now: number): void {
  const me = viewer(snapshot);
  const prior = viewer(previousSnapshot);
  const before = me.alive === prior.alive ? prior : me;
  camera.position.set(
    wrap(before.x + worldDelta(me.x - before.x) * alpha),
    THREE.MathUtils.lerp(before.z, me.z, alpha) + 1.25,
    wrap(before.y + worldDelta(me.y - before.y) * alpha),
  );
  camera.rotation.set(
    THREE.MathUtils.lerp(before.pitch, me.pitch, alpha),
    cameraYaw(before.yaw, me.yaw, alpha),
    -THREE.MathUtils.lerp(before.roll, me.roll, alpha),
  );
  carpet.visible = me.alive;
  carpet.position.y = (destination ? -1.57 : -1.25) + Math.sin(now / 230) * .035;
  sky.position.copy(camera.position);
  flightTime.value = now * 0.001;
  for (const chunk of landscapeChunks) {
    chunk.position.x += WORLD * Math.round((camera.position.x - chunk.position.x) / WORLD);
    chunk.position.z += WORLD * Math.round((camera.position.z - chunk.position.z) / WORLD);
  }

  for (const mesh of wizardMeshes.values()) mesh.visible = false;
  for (const wizard of snapshot.wizards) {
    if (wizard.slot === slot || !wizard.alive) continue;
    const mesh = slotMesh(wizardMeshes, wizard.slot, () => makeWizard(wizard.team));
    const old = previousSnapshot.wizards.find(row => row.slot === wizard.slot && row.alive) ?? wizard;
    place(mesh, old.x + worldDelta(wizard.x - old.x) * alpha,
      old.y + worldDelta(wizard.y - old.y) * alpha, THREE.MathUtils.lerp(old.z, wizard.z, alpha));
    mesh.rotation.set(
      THREE.MathUtils.lerp(old.pitch, wizard.pitch, alpha),
      cameraYaw(old.yaw, wizard.yaw, alpha),
      -THREE.MathUtils.lerp(old.roll, wizard.roll, alpha),
    );
  }
  for (const mesh of castleMeshes.values()) mesh.visible = false;
  for (const castle of snapshot.castles) {
    const mesh = slotMesh(castleMeshes, castle.slot, () => makeCastle(castle.team));
    placeRow(mesh, castle);
    mesh.scale.setScalar(1 + (castle.stage - 1) * .13);
  }
  for (const [index, sphere] of snapshot.spheres.entries()) {
    const mesh = poolMesh(spheres, index, makeSphere);
    placeRow(mesh, sphere);
    mesh.position.y += Math.sin(now / 270 + index) * .18;
  }
  for (const mesh of spheres.slice(snapshot.spheres.length)) mesh.visible = false;
  for (const [index, creature] of snapshot.creatures.entries()) {
    const mesh=poolMesh(creatures,index,makeCreature);
    placeRow(mesh,creature);
    if(destination){
      mesh.lookAt(camera.position);
      mesh.children[0]!.rotation.z=-.21+Math.sin(now*.015+index)*.48;
      mesh.children[3]!.rotation.z=-mesh.children[0]!.rotation.z;
    }
  }
  for (const mesh of creatures.slice(snapshot.creatures.length)) mesh.visible = false;
  for (const [index, projectile] of snapshot.projectiles.entries()) {
    const mesh = poolMesh(projectiles, index, () => new THREE.Mesh(projectileGeometry, projectileMaterial));
    placeRow(mesh, projectile);
    mesh.scale.setScalar(projectile.spell === 2 ? 2 : 1);
  }
  for (const mesh of projectiles.slice(snapshot.projectiles.length)) mesh.visible = false;

  if (gate && snapshot.voyage) {
    placeRow(gate,snapshot.voyage);
    gate.lookAt(camera.position.x,gate.position.y,camera.position.z);
    gate.rotateZ(now*.00016);
  }
  flare.visible = false;
  if (snapshot.ping.order) {
    const { x, y } = snapshot.ping;
    place(flare, x, y, groundAt(x, y) + flareHeight / 2);
    flare.material.opacity = .6 + .2 * Math.sin(now / 190);
  }
  renderer.render(scene, camera);
}

const radarTerrain = document.createElement('canvas');
function paintRadarTerrain(map?: RealmMap, art?: Artwork): void {
  const n = terrain.size;
  radarTerrain.width = radarTerrain.height = n;
  const ctx = radarTerrain.getContext('2d');
  if (!ctx) return;
  if (map && art) {
    const image = ctx.createImageData(n, n);
    for (let i = 0; i < n * n; i++) {
      const left = (i & ~255) | ((i - 1) & 255);
      const slope = terrain.heights[left]! - terrain.heights[i]! +
                    terrain.heights[(i - n + n*n) % (n*n)]! - terrain.heights[i]!;
      const shade = THREE.MathUtils.clamp(1.20 + slope * 0.19, 0.60, 1.8);
      const id = map.types[i]!;
      for (let c = 0; c < 3; c++) image.data[4*i+c] = art.colors[3*id+c]! * shade;
      image.data[4*i+3] = 255;
    }
    ctx.putImageData(image, 0, 0);
    return;
  }
  for (let i = 0; i < n * n; i++) {
    const h = terrain.heights[i]!;
    ctx.fillStyle = terrain.hazards[i] ? (biome >= 2 ? '#782e17' : '#244757') : `hsl(66 17% ${14 + h}%)`;
    ctx.fillRect(i % n, Math.floor(i / n), 1, 1);
  }
}

function drawHud(): void {
  voyageHud?.(snapshot);
  const me = viewer(snapshot);
  $('life-text').textContent = `${me.life} / ${me.max_life}`;
  $('mana-text').textContent = `${me.mana} / ${me.max_mana}`;
  $('life').style.width = `${100 * me.life / me.max_life}%`;
  $('mana').style.width = `${100 * me.mana / me.max_mana}%`;
  const stage = snapshot.castles.find(castle => castle.slot === me.slot)?.stage ?? 0;
  $('score').textContent = `Score ${me.score} · Castle ${stage}${me.shield ? ' · Shielded' : ''}`;
  for (const [index, button] of spellButtons.entries()) {
    button.classList.toggle('active', spellIndices[index] === me.selected_spell);
  }
  const ctx = radarCtx;
  if (!ctx) return;
  const { width, height } = radar;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(radarTerrain, 0, 0, width, height);
  function marker(x: number, y: number, color: string, size: number): void {
    ctx!.fillStyle = color;
    ctx!.fillRect(x / WORLD * width - size / 2, y / WORLD * height - size / 2, size, size);
  }
  for (const sphere of snapshot.spheres) marker(sphere.x, sphere.y, '#dbb67c', 2);
  for (const castle of snapshot.castles) marker(castle.x, castle.y, castle.team === me.team ? '#7adcdb' : '#ec7865', 5);
  for (const wizard of snapshot.wizards) {
    if (wizard.alive && wizard.slot !== slot) marker(wizard.x, wizard.y, wizard.team === me.team ? '#7adcdb' : '#ff795e', 4);
  }
  if (coop && snapshot.voyage) marker(snapshot.voyage.x,snapshot.voyage.y,'#ffedab',9);
  if (snapshot.ping.order) marker(snapshot.ping.x, snapshot.ping.y, '#ffe655', 6);
  if (me.alive) {
    ctx.save();
    ctx.translate(me.x / WORLD * width, me.y / WORLD * height);
    ctx.rotate(me.yaw);
    ctx.fillStyle = '#fff';
    ctx.beginPath();
    ctx.moveTo(6, 0);
    ctx.lineTo(-3, -3);
    ctx.lineTo(-3, 3);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }
}

function command(): Uint8Array {
  const cmd = new Uint8Array(10);
  if (pendingGod !== null) {
    cmd[0] = SET_GOD_MODE;
    cmd[1] = Number(pendingGod);
    pendingGod = null;
  } else if (pendingEquip !== null) {
    cmd[0] = 40;
    cmd[1] = pendingEquip;
    pendingEquip = null;
  }
  const left = keys.has('a') || pad.left[0] < -.3;
  const right = keys.has('d') || pad.left[0] > .3;
  const forward = keys.has('w') || pad.left[1] < -.3;
  const back = keys.has('s') || pad.left[1] > .3;
  cmd[5] = (forward ? 1 : back ? 2 : 0) | (left ? 4 : right ? 8 : 0) |
    (mouseButtons.has(0) || (destination && keys.has(' ')) || pad.held('rt') ? 16 : 0) | (mouseButtons.has(2) || pad.held('lt') ? 32 : 0);
  cmd[3] = axis(yawInput * 8 + pad.right[0] * 100 + (keys.has('arrowright') ? 80 : 0) - (keys.has('arrowleft') ? 80 : 0));
  cmd[4] = axis(pitchInput * 8 - pad.right[1] * 100 + (keys.has('arrowup') ? 80 : 0) - (keys.has('arrowdown') ? 80 : 0));
  yawInput *= .4;
  pitchInput *= .4;
  // Pings share the relay frame and are applied in slot order before the tick.
  if (pendingPing) {
    cmd[6] = 0x50;
    cmd[7] = pendingPing.order;
    cmd[8] = wrap(Math.floor(pendingPing.x));
    cmd[9] = wrap(Math.floor(pendingPing.y));
    pendingPing = null;
  }
  return cmd;
}

function axis(value: number): number {
  return THREE.MathUtils.clamp(Math.round(value), -128, 127) & 255;
}

function consoleCommand(input: string): string {
  const [name, arg] = input.trim().toLowerCase().split(/\s+/);
  switch (name) {
    case 'status':
      return `Tick ${snapshot.tick} · ${biomeLabels[snapshot.biome]} · ${snapshot.mode === 'coop' ? 'Co-op' : 'PvP'} · ${count}P · ${snapshot.done ? 'Finished' : coordinator.syncState} · Digest ${snapshot.digest}`;
    case 'god': {
      if (!solo) return 'God mode is available in solo arenas.';
      if (snapshot.done || !viewer(snapshot).alive) return 'God mode requires a living wizard in an active match.';
      if (arg && arg !== 'on' && arg !== 'off') return 'Usage: god [on|off]';
      god = arg ? arg === 'on' : !god;
      pendingGod = god;
      return `God mode ${god ? 'on' : 'off'}`;
    }
    case 'biome': {
      if (!arg) return `Biome: ${biomeLabels[snapshot.biome]}`;
      const next = biomeIds.get(arg);
      if (next === undefined) return 'Usage: biome [day|night|firenight|cave]';
      if (!solo) return 'Biome changes are available in solo arenas.';
      if (next === snapshot.biome) return `Biome: ${biomeLabels[next]}`;
      const url = new URL(location.href);
      url.searchParams.set('biome', biomeLabels[next].toLowerCase());
      location.assign(url);
      return `Starting ${biomeLabels[next]}`;
    }
    case 'ping': {
      if (snapshot.done) return 'The match has finished.';
      if (arg === 'clear') {
        pendingPing = { order: 0, x: 0, y: 0 };
        return 'Ping cleared';
      }
      const order = orderNames.get(arg ?? '');
      if (!order) return 'Usage: ping escort|gather|attack|defend|clear';
      ping.send(order, context());
      return `Ping: ${order.replaceAll('_', ' ')}`;
    }
    default: return 'Commands: god, biome, ping, status';
  }
}

function bindInputs(): void {
  canvas.addEventListener('click', () => {
    if (!document.pointerLockElement) void Promise.resolve(canvas.requestPointerLock()).catch(() => {});
  });
  canvas.addEventListener('contextmenu', e => e.preventDefault());
  canvas.addEventListener('mousedown', e => {
    if (destination && !document.pointerLockElement && e.button === 0) return;
    if (e.button === 1) {
      e.preventDefault();
      ping.press('mouse', performance.now());
    } else mouseButtons.add(e.button);
  });
  window.addEventListener('mouseup', e => {
    if (e.button === 1) releasePing('mouse');
    else mouseButtons.delete(e.button);
  });
  window.addEventListener('mousemove', e => {
    if (document.pointerLockElement !== canvas && e.buttons !== 1) return;
    if (ping.wheelOpen) ping.aim(e.movementX, e.movementY);
    else {
      yawInput = THREE.MathUtils.clamp(yawInput + e.movementX * .15, -16, 16);
      pitchInput = THREE.MathUtils.clamp(pitchInput - e.movementY * .15, -16, 16);
    }
  });
  function clearInput(): void {
    keys.clear();
    mouseButtons.clear();
    yawInput = pitchInput = 0;
    ping.cancel();
  }
  window.addEventListener('blur', clearInput);
  window.addEventListener('keydown', e => {
    if (e.target instanceof HTMLInputElement) return;
    const key = e.key.toLowerCase();
    if (key === 't' || key === '`' || key === 'f10') {
      e.preventDefault();
      clearInput();
      const input = key === 't' ? chat : consoleInput;
      input.classList.remove('hidden');
      if (input === consoleInput) consoleLog.classList.remove('hidden');
      input.focus();
      if (document.pointerLockElement) document.exitPointerLock();
      return;
    }
    if (key === 'f' && !e.repeat) ping.press('keyboard', performance.now());
    if (/^[1-8]$/.test(key)) pendingEquip = spellIndices[Number(key) - 1] ?? null;
    keys.add(key);
    if (key.startsWith('arrow') || key === ' ') e.preventDefault();
  });
  window.addEventListener('keyup', e => {
    const key = e.key.toLowerCase();
    keys.delete(key);
    if (key === 'f') releasePing('keyboard');
  });
  chat.addEventListener('keydown', e => {
    if (e.key === 'Enter') {
      const text = chat.value.trim();
      if (text) {
        try {
          socket?.send(new Uint8Array(encodeChat(slot, text)));
          log(`${params.get('name') ?? 'You'}: ${text}`);
        } catch { log('Chat could not be sent.'); }
      }
      chat.value = '';
    }
    if (e.key === 'Escape' || e.key === 'Enter') {
      chat.classList.add('hidden');
      chat.blur();
    }
  });
  consoleInput.addEventListener('keydown', e => {
    if (e.key === 'Escape') {
      consoleInput.classList.add('hidden');
      consoleLog.classList.add('hidden');
      consoleInput.blur();
    } else if (e.key === 'Enter') {
      consoleLog.textContent = consoleCommand(consoleInput.value);
      consoleInput.value = '';
    }
  });
  addEventListener('resize', () => {
    camera.aspect = innerWidth / innerHeight;
    camera.updateProjectionMatrix();
    renderer.setSize(innerWidth, innerHeight);
  });
}

function showMessage(text: string): void {
  message.textContent = text;
  message.classList.remove('hidden');
}

async function boot(): Promise<void> {
  if (!solo && !/^[2-9A-HJ-NP-Z]{4}$/.test(room)) throw new Error('A valid room code is required.');
  const map = destination ? undefined : await loadMap();
  const arena = await ArenaWasm.load({ seed, coop, humans: count, wingmen, rivals, biome, tier, customTerrain: map,
    voyage: destination ? island : undefined }, destination ? './sim_arena_wasm.wasm' : undefined);
  try {
    if (tier > 0) {
      for (const [personality, name] of ['duelist', 'castle_rusher', 'coop_wingman'].entries()) {
        const response = await fetch(`/mods/neural-wizards/${name}.carpetai`);
        if (!response.ok) throw new Error(`Neural Wizards policy ${name} unavailable (${response.status}).`);
        arena.loadPolicy(personality, new Uint8Array(await response.arrayBuffer()));
      }
    }
    terrain = arena.terrain();
    previousSnapshot = snapshot = arena.snapshot(slot);
    if (snapshot.biome !== terrain.biome || snapshot.biome !== biome) throw new Error('Arena biome mismatch');
    renderer = new THREE.WebGLRenderer({ canvas, antialias: false, powerPreference: 'high-performance' });
    renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    renderer.setSize(innerWidth, innerHeight);
    let art: Artwork | undefined;
    if (destination) {
      buildChunks(islands(scene,sky,terrain,island,flightTime));
    } else if (map) {
      showMessage(`Loading ${map.name} artwork…`);
      art = await loadArtwork(map);
      buildRealm(map, art);
      $('realm').textContent = `${map.name} · ${solo ? 'SOLO' : room}`;
    } else {
      terrainMesh(terrain);
    }
    paintRadarTerrain(map, art);
    drawHud();
    bindInputs();

    let ready = solo;
    if (!solo) {
      const relay = params.get('relay');
      const url = new URL(relay ?? `/ws/relay/${room}`, location.href);
      if (url.protocol === 'http:') url.protocol = 'ws:';
      if (url.protocol === 'https:') url.protocol = 'wss:';
      if (url.host !== location.host || !['ws:', 'wss:'].includes(url.protocol) || url.pathname !== `/ws/relay/${room}`) {
        throw new Error('Invalid relay URL');
      }
      showMessage('Connecting to match relay…');
      socket = new WebSocket(url);
      socket.binaryType = 'arraybuffer';
      socket.onopen = () => {
        ready = true;
        showMessage('Waiting for all players…');
      };
      socket.onmessage = e => {
        if (!(e.data instanceof ArrayBuffer)) return;
        const bytes = new Uint8Array(e.data);
        const line = decodeChat(bytes);
        if (line) log(`Wizard ${line.slot + 1}: ${line.text}`);
        else coordinator.receive(bytes);
      };
      socket.onclose = () => {
        ready = false;
        showMessage('Relay disconnected. Return to the hub to reconnect.');
      };
      socket.onerror = () => showMessage('Could not connect to the relay.');
    }

    // Peers validate the complete payload against the manifest. Bind its identity
    // to the existing pre-tick digest too, including presentation-only tile IDs.
    const mapDigest = map ? Number.parseInt(map.sha256.slice(0, 8), 16) : 0;
    let current: Uint8Array | null = null;
    let previous: Uint8Array | null = null;
    let lastSend = -Infinity;
    let stalled=false;
    let lastTick = performance.now();
    let lastFps = lastTick;
    let frames = 0;
    let animation = 0;

    function advance(now: number): void {
      current ??= coordinator.submit(command(), (snapshot.digest ^ mapDigest) >>> 0, now);
      if (socket?.readyState === WebSocket.OPEN && now - lastSend >= TICK_MS) {
        if (previous) socket.send(new Uint8Array(previous));
        socket.send(new Uint8Array(current));
        lastSend = now;
      }
      // Missing relay input pauses the arena so peers never simulate substituted commands.
      if (!coordinator.ready()) {
        if(destination && !solo && now-lastTick>4000){
          stalled=true;
          showMessage('Waiting for a pilot. If they left, return to Islands and start a new room.');
        }
        return;
      }
      if(stalled){message.classList.add('hidden');stalled=false;}
      const commands = coordinator.advance(now);
      if (!commands || coordinator.syncState === 'desync') return;
      for (const [index, wire] of commands.entries()) {
        const cmd = wire.slice();
        if (cmd[6] === 0x50 && cmd[7]! <= 4) arena.ping(cmd[7]!, cmd[8]!, cmd[9]!);
        cmd.fill(0, 6);
        if (!solo && cmd[0] === SET_GOD_MODE) cmd[0] = cmd[1] = 0;
        arena.setCommand(index, cmd);
      }
      const digest = arena.step();
      previousSnapshot = snapshot;
      snapshot = arena.snapshot(slot);
      if (digest !== snapshot.digest || snapshot.tick !== coordinator.tick) throw new Error('Arena tick or digest mismatch');
      if (previousSnapshot.tick === 0) reportArenaEvent(coop && !solo ? 'coop_launch' : 'solo_launch',
        coop ? (solo ? 'Solo Arena' : 'Co-op Arena') : 'PvP Arena');
      if (snapshot.done && !coop) reportArenaEvent('pvp_match', 'PvP Arena finished');
      previous = current;
      current = null;
      lastTick = now;
      drawHud();
      if (snapshot.done && !destination) showMessage(`Match finished · Tick ${snapshot.tick}`);
      else message.classList.add('hidden');
    }

    function update(now: number): void {
      try {
        pad.poll();
        ping.update(now);
        if (pad.pressed('right')) ping.press('gamepad', now);
        if (pad.released('right')) releasePing('gamepad');
        if (ping.wheelOpen) ping.aim(...pad.rightAim);
        if (ready && !snapshot.done && coordinator.syncState === 'ok' && now - lastTick >= TICK_MS) advance(now);
        const desync = coordinator.syncState === 'desync';
        if (desync && ready) showMessage('Players lost sync. Return to the hub to start a new match.');
        $('sync').textContent = solo ? 'SOLO' : `${desync ? 'DESYNC' : !ready || !snapshot.tick ? 'WAITING FOR PLAYERS' : 'LOCKSTEP OK'} · ${count}P`;
        frames++;
        if (now - lastFps >= 1000) {
          $('fps').textContent = `${Math.round(frames * 1000 / (now - lastFps))} FPS · Tick ${snapshot.tick}`;
          lastFps = now;
          frames = 0;
        }
        drawFrame(THREE.MathUtils.clamp((now - lastTick) / TICK_MS, 0, 1), now);
        animation = requestAnimationFrame(update);
      } catch (error) {
        if (socket) socket.onclose = null;
        socket?.close();
        arena.destroy();
        showMessage(`Arena stopped: ${String(error)}`);
      }
    }
    animation = requestAnimationFrame(update);
    window.addEventListener('pagehide', event => {
      if (event.persisted) return;
      cancelAnimationFrame(animation);
      socket?.close();
      arena.destroy();
      renderer.dispose();
    });
  } catch (error) {
    arena.destroy();
    throw error;
  }
}

void boot().catch(error => showMessage(`Unable to start arena: ${error instanceof Error ? error.message : String(error)}`));

if (!destination) installFeedbackHotkey(
  () => ({ surface: "wasm-arena", room: new URLSearchParams(location.search).get("room") || "solo", mode: new URLSearchParams(location.search).get("mode") || "coop", biome: new URLSearchParams(location.search).get("biome") || "0", ai_tier: new URLSearchParams(location.search).get("ai_tier") || "", wingmen: new URLSearchParams(location.search).get("wingmen") || "0", ua: navigator.userAgent }),
  {
    captureScreenshot: () => {
      if (!renderer || !canvas.width || !canvas.height) return null;
      renderer.render(scene, camera);
      return encodeCanvasScreenshot(canvas);
    },
  },
);
