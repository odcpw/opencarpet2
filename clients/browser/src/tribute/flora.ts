import * as THREE from 'three';
import {
  blocksShadowMaterial, reflectiveMaterial, terrainHeight, wrappedDelta, type TerrainPlanes,
} from '../original-world-data';
import type { BiomeId, BiomePalette } from './atmosphere';
import type { WindField } from './wind';

const SIDE = 256;
const CELL = 4;
const WORLD = SIDE * CELL;
// A quarter of a TributeTerrain chunk. The active ring covers every eye
// position in this sector, so crossing a sector only swaps invisible edges.
const SECTOR = 16;
const WATER_LEVEL = 0.24;
const FOLIAGE_END = 72;
const MARGIN = Math.ceil(FOLIAGE_END / CELL);
const RING_CELLS = (SECTOR / CELL + MARGIN * 2) ** 2;
const MAX_TUFTS_PER_CELL = 3;
const TAU = Math.PI * 2;

/** Enable on the main Tribute camera. Auxiliary cameras can skip the near-field foliage. */
export const TRIBUTE_FLORA_LAYER = 2;

const GRASS = 0, SCRUB = 1, REED = 2, FLOWER = 3;

function tileIndex(x: number, z: number): number {
  return (z & 255) * SIDE + (x & 255);
}

function liquid(planes: TerrainPlanes, index: number): boolean {
  const tile = planes.types[index]!;
  return reflectiveMaterial(tile) || blocksShadowMaterial(tile) || (planes.angles[index]! & 8) !== 0;
}

function shoreWater(planes: TerrainPlanes, x: number, z: number): boolean {
  return liquid(planes, tileIndex(x, z)) ||
    (planes.heights[tileIndex(x, z)] === 0 && planes.heights[tileIndex(x + 1, z)] === 0 &&
      planes.heights[tileIndex(x, z + 1)] === 0 && planes.heights[tileIndex(x + 1, z + 1)] === 0);
}

function random(seed: number): number {
  let bits = Math.imul(seed ^ (seed >>> 16), 0x21f0aaad);
  bits = Math.imul(bits ^ (bits >>> 15), 0x735a2d97);
  return ((bits ^ (bits >>> 15)) >>> 0) / 0x100000000;
}

function grassPatch(x: number, z: number): number {
  // Interpolate a low-frequency, periodic density field so neighboring cells
  // share meadows and clearings without aligning tufts to a grid.
  const px = x >> 2, pz = z >> 2;
  const u = (x & 3) / 4, v = (z & 3) / 4;
  const corner = (dx: number, dz: number) => random((((pz + dz) & 63) * 64 + ((px + dx) & 63)) ^ 0x13abe);
  const a = THREE.MathUtils.lerp(corner(0, 0), corner(1, 0), u);
  const b = THREE.MathUtils.lerp(corner(0, 1), corner(1, 1), u);
  return THREE.MathUtils.lerp(a, b, v);
}

function foundation(heights: Uint8Array, x: number, z: number, height: number): boolean {
  // Terrain planes carry no building entities. Skip raised, level pads bounded
  // by a drop. Flat meadows and valley floors still take foliage.
  if (height < 8) return false;
  for (let offset = -1; offset <= 2; offset++) {
    if (heights[tileIndex(x - 1, z + offset)]! <= height - 3 ||
        heights[tileIndex(x + 2, z + offset)]! <= height - 3 ||
        heights[tileIndex(x + offset, z - 1)]! <= height - 3 ||
        heights[tileIndex(x + offset, z + 2)]! <= height - 3) return true;
  }
  return false;
}

function bladeGeometry(): THREE.BufferGeometry {
  const positions: number[] = [], uvs: number[] = [], indices: number[] = [];
  for (let blade = 0; blade < 3; blade++) {
    const angle = blade * Math.PI / 3;
    const x = Math.cos(angle), z = Math.sin(angle);
    const base = positions.length / 3;
    for (let row = 0; row <= 3; row++) {
      const t = row / 3;
      const lean = t * t * (0.23 + 0.06 * blade);
      for (const side of [-1, 1]) {
        const width = 0.16 + 0.07 * (1 - t);
        positions.push(x * (side * width + lean) - z * lean * 0.45,
          t * (1 - 0.15 * blade), z * (side * width + lean) + x * lean * 0.45);
        uvs.push(side * 0.5 + 0.5, t);
      }
      if (row < 3) {
        const i = base + row * 2;
        indices.push(i, i + 1, i + 2, i + 1, i + 3, i + 2);
      }
    }
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  geometry.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
  geometry.setIndex(indices);
  geometry.computeVertexNormals();
  return geometry;
}

const VERTEX_FADE = `
  uniform vec3 eye;
  varying float vFade;
  varying vec3 vWorld;
  float instanceFade(vec3 root, float start, float end) {
    return 1.0 - smoothstep(start, end, distance(eye, root));
  }
`;

const FRAGMENT_FOG = `
  uniform vec3 eye, fogColor;
  uniform float fogDensity, mistStrength;
  varying float vFade;
  varying vec3 vWorld;

  void fadeFragments() {
    if (vFade >= 1.0) return;
    // 4x4 ordered coverage keeps depth writes and needs no transparent sorting.
    vec2 pixel = floor(mod(gl_FragCoord.xy, 4.0));
    vec2 lo = mod(pixel, 2.0), hi = floor(pixel * 0.5);
    float a = 2.0 * mod(lo.x + lo.y, 2.0) + lo.y;
    float b = 2.0 * mod(hi.x + hi.y, 2.0) + hi.y;
    if (vFade <= (4.0 * a + b + 0.5) / 16.0) discard;
  }

  vec3 terrainFog(vec3 lit) {
    float dist = distance(eye, vWorld);
    float opticalDepth = dist * fogDensity;
    lit = mix(lit, fogColor, 1.0 - exp(-opticalDepth * opticalDepth));
    float lowMist = mistStrength * (1.0 - smoothstep(1.0, 18.0, vWorld.y))
      * (1.0 - exp(-dist * 0.018)) * 0.20;
    return mix(lit, fogColor, lowMist);
  }
`;

const FOLIAGE_VERTEX = `
  ${VERTEX_FADE}
  uniform vec2 windDir;
  uniform float windSpeed, windGust, windTime;
  uniform vec3 sunDir;
  attribute vec2 tuftStyle;
  varying vec2 vBladeUv, vStyle;
  varying float vLight;
  void main() {
    vec3 root = (modelMatrix * instanceMatrix[3]).xyz;
    vFade = instanceFade(root, 47.0, ${FOLIAGE_END.toFixed(1)});
    if (vFade <= 0.0) {
      gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
      return;
    }
    vec4 world = modelMatrix * (instanceMatrix * vec4(position, 1.0));
    // Integer world harmonics preserve phase when the rendered copy wraps.
    float phase = dot(root.xz, vec2(10.0, 7.0)) * ${TAU / WORLD} - windTime * 1.8;
    float ripple = 0.62 + 0.38 * sin(phase + tuftStyle.y);
    float bend = uv.y * uv.y * (0.025 * windSpeed + 0.17 * windGust * ripple);
    world.xz += windDir * bend * instanceMatrix[1].y;
    vWorld = world.xyz;
    vBladeUv = uv;
    vStyle = tuftStyle;
    vec3 cardNormal = normalize(mat3(modelMatrix) * (mat3(instanceMatrix) * normal));
    vLight = 0.27 + 0.73 * abs(dot(sunDir, cardNormal));
    gl_Position = projectionMatrix * viewMatrix * world;
  }
`;

const FOLIAGE_FRAGMENT = `
  ${FRAGMENT_FOG}
  uniform vec3 grassColor, sandColor, sunColor, sunDir;
  uniform float bloom;
  varying vec2 vBladeUv, vStyle;
  varying float vLight;
  void main() {
    fadeFragments();
    float t = vBladeUv.y;
    float edge = abs(vBladeUv.x * 2.0 - 1.0);
    bool reed = vStyle.x == 2.0;
    bool flower = vStyle.x == 3.0 && bloom > 0.0;
    float width = (0.34 + 0.58 * smoothstep(0.0, 0.32, t)) * (1.0 - smoothstep(0.40, 1.0, t));
    float dry = vStyle.x == 1.0 ? 0.76 : (reed ? 0.33 : 0.06);
    bool seedHead = reed && length(vec2(edge * 3.0, (t - 0.91) * 12.0)) < 1.0;
    vec2 petal = vec2((vBladeUv.x - 0.5) * 3.0, (t - 0.91) * 7.7);
    float petals = 1.0;
    if (flower && t > 0.79) {
      petals = min(length(petal - vec2(-0.34, 0.03)), length(petal - vec2(0.34, 0.03)));
      petals = min(petals, length(petal - vec2(0.0, 0.28)));
    }
    bool blossom = flower && petals < 0.48;
    if (reed || flower) width = reed ? 0.26 * (1.0 - t * 0.72) : min(width, 0.17 + 0.18 * (1.0 - t));
    if (edge > width && !seedHead && !blossom) discard;

    vec3 tint = mix(grassColor, sandColor * 0.82, dry);
    tint *= (0.45 + t * 0.65) * (0.77 + vStyle.y * 0.43);
    if (seedHead) tint = mix(sandColor, grassColor, 0.25) * 0.70;
    if (blossom) {
      vec3 petalColor = vStyle.y < 0.5 ? vec3(0.86, 0.53, 0.17) : vec3(0.72, 0.50, 0.68);
      tint = length(petal) < 0.23 ? vec3(0.85, 0.69, 0.32) : petalColor;
      tint *= bloom;
    }
    float transmission = max(dot(normalize(vWorld - eye), sunDir), 0.0);
    vec3 lit = tint * (0.76 + sunColor * (0.28 * vLight + 0.38 * t * transmission));
    gl_FragColor = vec4(terrainFog(lit), 1.0);
  }
`;

function batch(
  name: string, geometry: THREE.BufferGeometry, material: THREE.ShaderMaterial, capacity: number,
): THREE.InstancedMesh<THREE.BufferGeometry, THREE.ShaderMaterial> {
  const mesh = new THREE.InstancedMesh(geometry, material, capacity);
  mesh.name = name;
  mesh.layers.set(TRIBUTE_FLORA_LAYER);
  mesh.count = 0;
  mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  // Distance culling includes vertex displacement and does not need animated bounds.
  mesh.frustumCulled = false;
  return mesh;
}

function upload(attribute: THREE.InstancedBufferAttribute, count: number): void {
  if (!count) return;
  attribute.clearUpdateRanges();
  attribute.addUpdateRange(0, count * attribute.itemSize);
  attribute.needsUpdate = true;
}

export class TributeFlora {
  readonly group = new THREE.Group();

  private readonly uniforms = {
    eye: { value: new THREE.Vector3() },
    sunDir: { value: new THREE.Vector3() },
    sunColor: { value: new THREE.Vector3() },
    grassColor: { value: new THREE.Vector3() },
    sandColor: { value: new THREE.Vector3() },
    fogColor: { value: new THREE.Color() },
    fogDensity: { value: 0 },
    mistStrength: { value: 1 },
    bloom: { value: 1 },
  };

  private readonly foliageMaterial = new THREE.ShaderMaterial({
    uniforms: { ...this.uniforms },
    vertexShader: FOLIAGE_VERTEX,
    fragmentShader: FOLIAGE_FRAGMENT,
    side: THREE.DoubleSide,
  });
  private readonly foliage = batch('Tribute foliage', bladeGeometry(), this.foliageMaterial, RING_CELLS * MAX_TUFTS_PER_CELL);
  private readonly tuftStyle = new THREE.InstancedBufferAttribute(new Float32Array(RING_CELLS * MAX_TUFTS_PER_CELL * 2), 2)
    .setUsage(THREE.DynamicDrawUsage);
  private readonly transform = new THREE.Object3D();
  private planes?: TerrainPlanes;
  private mapType = -1;
  private sectorX = NaN;
  private sectorZ = NaN;
  private wind?: WindField;
  private palette?: BiomePalette;

  constructor(mistStrength = 1) {
    this.uniforms.mistStrength.value = mistStrength;
    this.foliage.geometry.setAttribute('tuftStyle', this.tuftStyle);
    this.group.name = 'Tribute flora';
    this.group.visible = false;
    this.group.add(this.foliage);
  }

  /** Pass the newly decoded planes when the terrain revision changes. */
  updateTerrain(planes: TerrainPlanes, mapType: number): void {
    if (this.planes === planes && this.mapType === mapType) return;
    this.planes = planes;
    this.mapType = mapType;
    this.sectorX = this.sectorZ = NaN;
    this.group.visible = false;
  }

  update(timeSec: number, cameraPos: THREE.Vector3, palette: BiomePalette, wind: WindField, biome: BiomeId): void {
    this.group.visible = !!this.planes && this.mapType !== 2 && biome !== 'cave' && !palette.isCave;
    if (!this.group.visible) return;

    const wx = Math.floor(cameraPos.x / SECTOR) * SECTOR;
    const wz = Math.floor(cameraPos.z / SECTOR) * SECTOR;
    const sx = wx & (WORLD - 1), sz = wz & (WORLD - 1);
    if (sx !== this.sectorX || sz !== this.sectorZ) {
      this.rebuild(this.planes!, sx, sz);
      this.sectorX = sx;
      this.sectorZ = sz;
    }
    this.group.position.set(wx + SECTOR / 2, 0, wz + SECTOR / 2);
    wind.update(timeSec, biome);
    if (this.wind !== wind) {
      Object.assign(this.foliageMaterial.uniforms, wind.uniforms);
      this.wind = wind;
    }
    const u = this.uniforms;
    u.eye.value.copy(cameraPos);
    u.bloom.value = biome === 'day' ? 1 : biome === 'night' ? 0.42 : 0;
    if (this.palette !== palette) {
      this.palette = palette;
      u.sunDir.value.set(...palette.sunDir).normalize();
      u.sunColor.value.set(...palette.sunColor);
      u.grassColor.value.set(...palette.grassColor);
      u.sandColor.value.set(...palette.sandColor);
      u.fogColor.value.setHex(palette.fogColor);
      u.fogDensity.value = palette.fogDensity;
    }
  }

  private rebuild(planes: TerrainPlanes, sx: number, sz: number): void {
    this.foliage.count = 0;
    const x0 = sx / CELL, z0 = sz / CELL, x1 = x0 + SECTOR / CELL, z1 = z0 + SECTOR / CELL;
    const centerX = sx + SECTOR / 2, centerZ = sz + SECTOR / 2;
    const heights = planes.heights;
    for (let z = z0 - MARGIN; z < z1 + MARGIN; z++) {
      const dz = CELL * Math.max(0, z0 - z - 1, z - z1);
      for (let x = x0 - MARGIN; x < x1 + MARGIN; x++) {
        const dx = CELL * Math.max(0, x0 - x - 1, x - x1);
        const distance2 = dx * dx + dz * dz;
        if (distance2 >= FOLIAGE_END * FOLIAGE_END) continue;

        const index = tileIndex(x, z);
        if (liquid(planes, index)) continue;
        const tile = planes.types[index]!;
        const a = heights[index]!, b = heights[tileIndex(x + 1, z)]!;
        const c = heights[tileIndex(x, z + 1)]!, d = heights[tileIndex(x + 1, z + 1)]!;
        if (Math.max(a, b, c, d) * 0.5 <= WATER_LEVEL) continue;
        const slope = Math.hypot(Math.max(Math.abs(a - b), Math.abs(c - d)),
          Math.max(Math.abs(a - c), Math.abs(b - d))) / (2 * CELL);
        if (slope === 0 && foundation(heights, x, z, a)) continue;

        const seed = index * 32 + 307;
        const cover = random(seed);
        const rocky = tile === 1 || tile === 2 || slope > 0.65;
        const transition = tile >= 35 && tile <= 151;
        const dry = tile === 4 || tile === 5 || transition;
        const canGrowReeds = !rocky && tile !== 6 && slope <= 0.52 && Math.min(a, b, c, d) <= 12;
        const east = canGrowReeds && shoreWater(planes, x + 1, z);
        const west = canGrowReeds && shoreWater(planes, x - 1, z);
        const south = canGrowReeds && shoreWater(planes, x, z + 1);
        const north = canGrowReeds && shoreWater(planes, x, z - 1);
        const reed = east || west || south || north;
        const clusterX = 0.5 + (random(seed + 1) - 0.5) * 0.48 + (Number(east) - Number(west)) * 0.11;
        const clusterZ = 0.5 + (random(seed + 2) - 0.5) * 0.48 + (Number(south) - Number(north)) * 0.11;
        if (rocky || tile === 6 || slope > 0.52) continue;
        const patch = tile === 3 ? grassPatch(x, z) : 0;
        const tufts = reed ? (cover < 0.63 ? MAX_TUFTS_PER_CELL : 0) :
          tile === 3 ? (cover < patch + 0.21 ? (patch > 0.66 ? MAX_TUFTS_PER_CELL : 2) : 0) :
            dry && cover < (transition ? 0.25 : 0.17) ? 1 : 0;
        for (let tuft = 0; tuft < tufts; tuft++) {
          const variation = seed + 10 + tuft * 6;
          const xOffset = clusterX + (random(variation) - 0.5) * 0.26;
          const zOffset = clusterZ + (random(variation + 1) - 0.5) * 0.26;
          const style = reed ? REED : dry ? SCRUB : random(variation + 2) < 0.09 ? FLOWER : GRASS;
          this.placeTuft(planes, (x + xOffset) * CELL, (z + zOffset) * CELL, centerX, centerZ, style, variation);
        }
      }
    }
    upload(this.foliage.instanceMatrix, this.foliage.count);
    upload(this.tuftStyle, this.foliage.count);
  }

  private placeTuft(
    planes: TerrainPlanes, x: number, z: number, centerX: number, centerZ: number, style: number, seed: number,
  ): void {
    const y = terrainHeight(planes, x, z);
    if (y <= WATER_LEVEL) return;
    const vigor = random(seed + 3);
    const height = style === REED ? 1.07 + vigor * 1.14 : style === SCRUB ? 0.22 + vigor * 0.41 : 0.42 + vigor * 0.82;
    const width = style === REED ? 0.65 + vigor * 0.35 : 0.88 + vigor * 0.64;
    const transform = this.transform;
    transform.position.set(wrappedDelta(x, centerX), y, wrappedDelta(z, centerZ));
    transform.rotation.set(0, random(seed + 4) * TAU, 0);
    transform.scale.set(width, height, width);
    transform.updateMatrix();
    const at = this.foliage.count++;
    this.foliage.setMatrixAt(at, transform.matrix);
    this.tuftStyle.setXY(at, style, random(seed + 5));
  }

  dispose(): void {
    this.foliage.dispose();
    this.foliage.geometry.dispose();
    this.foliage.material.dispose();
    this.group.clear();
    this.group.removeFromParent();
    this.planes = undefined;
    this.wind = undefined;
    this.palette = undefined;
  }
}
