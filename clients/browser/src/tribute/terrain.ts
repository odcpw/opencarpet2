import { caveStoneGlsl } from './cave-floor';
import { colonyLightGlsl } from './cave-colonies';
import { LivingRunoff } from './living-runoff';
import { frozenBankGlsl } from './frozen-bank';
import { beachGlsl } from './beach-sediment';
import { realmGround, realmGroundGlsl } from './realm-ground';
import { pastureGlsl } from './living-habitat';
import { bedrockGlsl, openTerrain } from './living-bedrock';
import { ScorchGrid, scorchGridGlsl } from './living-scorch';
import { cragGeometry, ReliefBuffer, reliefGlsl, type RockRelief } from './living-relief';
import { cloudShadow } from './cloud-volume';
import { shoreLightGlsl } from './shore-light';
import * as THREE from 'three';
import { CaveTalus } from './cave-talus';
import { LivingArchitecture } from './living-architecture';
import { buildingMaterials, wallDamage } from './building-materials';
import { LivingLight } from './living-light';
import { landscapeField, surfaceField } from './surface-field';
import { assetBytes, wrappedDelta, type TerrainPlanes, type WorldAssetManifest } from '../original-world-data';
import { sourceWaterAt, sourceWaterTypes } from '../modern-terrain';
import { EXCAVATED_ROCK, PROJECTED_ROCK, inTerrainPatch, smoothChunk, sourceChunkData, voxelChunkData, type TerrainPatchBounds } from './voxel-terrain';
import { sourceMaterialAtlas, tributeStudyParameters, type TributeStudyParameter } from './source-material';
import { nativeTerrainData } from './native-terrain';
import { CEILING_MASK_OFFSET, DAMAGE_GRID, craterCharGlsl, voxelDamageMasks, type VoxelDamageMask } from './voxel-damage';
import { SHORE_DISTANCE_STEPS_PER_TILE } from './shore-distance';
import type { TributeVfx } from './vfx';
import type { TerrainPbrLayers } from '../original-art-pack';
import type { VoxelProjection } from '../original-voxels';
import type { Cell, Volume } from '../voxel-mesh';
import type { BiomePalette, QualityTier } from './atmosphere';
import { windowLightingGlsl, type WindowLights } from './window-lights';
import { caveLightingGlsl, MAX_SPELL_LIGHTS, SpellLights, spellLightUniformsGlsl, type CaveLightField } from './world-lighting';

const SIDE = 256;
const CELL = 4; // 1024 x 1024 toroidal world units (matches OriginalWorldRenderer UNIT=64, 4 units/tile)
const CHUNK = 16;
const CHUNKS_PER_SIDE = SIDE / CHUNK;

function chunkAt(x: number, z: number): number {
  return ((z & 255) >> 4) * CHUNKS_PER_SIDE + ((x & 255) >> 4);
}

function scorchFalloffTexture(): THREE.DataTexture {
  const side = 64;
  const pixels = new Uint8Array(side * side);
  for (let z = 0; z < side; z++) for (let x = 0; x < side; x++) {
    const radius = Math.hypot(2 * (x + .5) / side - 1, 2 * (z + .5) / side - 1);
    pixels[z * side + x] = Math.round(255 * (1 - THREE.MathUtils.smoothstep(radius, .08, .98)));
  }
  const texture = new THREE.DataTexture(pixels, side, side, THREE.RedFormat);
  texture.minFilter = texture.magFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return texture;
}

interface TerrainAssets {
  prepared?: import('./flight-materials').FlightMaterials;
  manifest: WorldAssetManifest;
  blob: Uint8Array;
  terrainPbr?: TerrainPbrLayers;
  anisotropy?: number;
  smooth?: boolean;
  caveLighting?: CaveLightField;
  spellLights?: SpellLights;
  windowLights?: WindowLights;
}

function tileArray(bytes: Uint8Array, pbr: TerrainPbrLayers, anisotropy: number): THREE.DataArrayTexture {
  const texture = new THREE.DataArrayTexture(bytes, pbr.tileSize, pbr.tileSize, pbr.tileCount);
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.magFilter = THREE.LinearFilter;
  texture.generateMipmaps = true;
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.anisotropy = anisotropy;
  texture.needsUpdate = true;
  return texture;
}

/** The same texture arrays and shader work with the native 32px art
 * and the optional high-resolution layers. No second scene or shader
 * compilation is required when a bank arrives during flight. */
export function flightTiles(world: WorldAssetManifest, blob: Uint8Array): TerrainPbrLayers {
  const tileCount = world.terrain.count;
  const indices = assetBytes(blob, world.terrain.indices, tileCount * 1024);
  const palette = assetBytes(blob, world.palette.rgb8, 768);
  const albedoRgba = new Uint8Array(indices.length * 4);
  const normalHeightRgba = new Uint8Array(albedoRgba.length);
  for (let i = 0; i < indices.length; i++) {
    const color = indices[i]! * 3, pixel = i * 4;
    albedoRgba[pixel] = palette[color]!;
    albedoRgba[pixel + 1] = palette[color + 1]!;
    albedoRgba[pixel + 2] = palette[color + 2]!;
    albedoRgba[pixel + 3] = 255;
    normalHeightRgba[pixel] = normalHeightRgba[pixel + 1] = normalHeightRgba[pixel + 3] = 128;
    normalHeightRgba[pixel + 2] = 255;
  }
  return { tileCount, tileSize: 32, albedoRgba, normalHeightRgba, emissiveRgba: new Uint8Array(albedoRgba.length) };
}

interface TerrainChunk {
  mesh: THREE.Mesh;
  cx: number;
  cz: number;
  nearGeometry?: THREE.BufferGeometry;
  farGeometry?: THREE.BufferGeometry;
  reliefReady?: boolean;
  retained?: ReliefBuffer;
  hasRoof?: boolean;
  edited?: boolean;
  reliefFocus?: {x:number;z:number};
  surface?: THREE.Material;
  groups?: THREE.Material[];
  near?: boolean;
  ceiling?: THREE.Mesh;
}

export class TributeTerrain {
  readonly group = new THREE.Group();
  readonly erosion = surfaceField();
  readonly talus?: CaveTalus;
  readonly architecture?: LivingArchitecture;
  readonly light?: LivingLight;
  readonly runoff?: LivingRunoff;
  readonly heightTexture: THREE.DataTexture;
  readonly waterMask: THREE.DataTexture;
  readonly material: THREE.ShaderMaterial;
  private seamsEnabled = true;
  private readonly cave: boolean;
  private readonly rockRelief?: RockRelief;

  setStudyParameter(name: TributeStudyParameter, value: number): void {
    if (name === 'seams') {
      const enabled = value > 0;
      if (enabled !== this.seamsEnabled) {
        this.seamsEnabled = enabled;
        if (this.lastPlanes && this.patch) this.updateChunks(this.lastPlanes);
      }
      return;
    }
    if (this.cave && (name === 'mist' || name === 'shafts')) return;
    const key = `${name}Strength`;
    if (this.material.uniforms[key]) this.material.uniforms[key]!.value = value;
  }

  private openMaterial?: THREE.ShaderMaterial;
  get groundMaterials(): THREE.ShaderMaterial[] {
    return this.openMaterial ? [this.material, this.openMaterial] : [this.material];
  }
  private readonly chunks: TerrainChunk[] = [];
  private readonly sourceTerrain: WorldAssetManifest['terrain'];
  private readonly cellData = new Uint8Array(SIDE * SIDE * 2);
  readonly waterCells = new THREE.DataTexture(this.cellData, SIDE, SIDE, THREE.RGFormat);
  readonly waterCoverage: THREE.DataArrayTexture;
  readonly waterOrientation: THREE.Matrix3[];
  private readonly waterTypes: Uint8Array;
  private patch: TerrainPatchBounds | null = null;
  private lastPlanes: TerrainPlanes | null = null;
  private damageProjection: VoxelProjection | null = null;
  private damageIdentity = '';
  private readonly noDamage = new THREE.DataTexture(new Uint8Array(1), 1, 1, THREE.RedFormat);
  private readonly damageMasks = new Map<number, { mask: VoxelDamageMask; texture: THREE.DataTexture }>();
  private interiorMaterial?: THREE.ShaderMaterial;
  private readonly heightData = new Uint8Array(SIDE * SIDE);
  readonly waterData = new Uint8Array(SIDE * SIDE);
  private readonly shadeData = new Uint8Array(SIDE * SIDE);
  private readonly shadeTexture = new THREE.DataTexture(this.shadeData, SIDE, SIDE, THREE.RedFormat);
  private sourcePalette?: THREE.DataTexture;
  private readonly normals?: Float32Array;
  onDeform?: (old:TerrainPlanes,next:TerrainPlanes,indices:Uint16Array,count:number)=>void;
  private readonly changedCells = new Uint16Array(SIDE * SIDE);

  constructor(initial: BiomePalette, assets: TerrainAssets) {
    const { manifest, blob, terrainPbr: pbr, anisotropy = 8, smooth = false, caveLighting, spellLights = new SpellLights(), windowLights } = assets;
    this.sourceTerrain = manifest.terrain;
    if (smooth) this.normals = new Float32Array(SIDE * SIDE * 3);
    this.cave = initial.isCave;
    this.rockRelief = assets.prepared?.landscape?.relief;
    const query = new URLSearchParams(typeof window === 'undefined' ? '' : window.location.search);
    const study = tributeStudyParameters(query);
    this.shadeTexture.minFilter = this.shadeTexture.magFilter = THREE.NearestFilter;
    this.shadeTexture.wrapS = this.shadeTexture.wrapT = THREE.RepeatWrapping;
    this.waterTypes = this.buildWaterTypes(manifest, blob);
    const terrain = manifest.terrain;
    const indices = assetBytes(blob, terrain.indices, terrain.count * 1024);
    if (smooth && !this.cave) {
      const outdoor = initial.biome === 'day' || initial.biome === 'night';
      this.runoff = new LivingRunoff(outdoor && query.get('flora') !== 'meadow' ? realmGround(indices) : undefined);
    }
    if (smooth) this.light = new LivingLight(this.cave, indices, assetBytes(blob, manifest.palette.rgb8, 256*3));
    const masks = indices.map((index, i) => {
      const tile = Math.floor(i / 1024);
      return tile === 0 || (this.waterTypes[tile] && index < 12) ? 255 : 0;
    });
    this.waterCoverage = new THREE.DataArrayTexture(masks, 32, 32, terrain.count);
    this.waterCoverage.format = THREE.RedFormat;
    this.waterCoverage.minFilter = THREE.LinearMipmapLinearFilter;
    this.waterCoverage.magFilter = THREE.LinearFilter;
    this.waterCoverage.generateMipmaps = this.waterCoverage.needsUpdate = true;
    this.waterCells.wrapS = this.waterCells.wrapT = THREE.RepeatWrapping;
    this.waterOrientation = terrain.uv_groups.map(([origin, east, south]) => new THREE.Matrix3().set(
      east![0]! - origin![0]!, south![0]! - origin![0]!, origin![0]!,
      origin![1]! - east![1]!, origin![1]! - south![1]!, 1 - origin![1]!, 0, 0, 1,
    ));
    this.heightTexture = new THREE.DataTexture(this.heightData, SIDE, SIDE, THREE.RedFormat);
    this.heightTexture.minFilter = this.heightTexture.magFilter = THREE.LinearFilter;
    this.heightTexture.wrapS = this.heightTexture.wrapT = THREE.RepeatWrapping;

    this.waterMask = new THREE.DataTexture(this.waterData, SIDE, SIDE, THREE.RedFormat);
    this.waterMask.minFilter = this.waterMask.magFilter = THREE.LinearFilter;
    this.waterMask.wrapS = this.waterMask.wrapT = THREE.RepeatWrapping;

    const tileTextures = this.buildTileAtlas(manifest, blob, !pbr);
    const defines: Record<string, number> = {};
    if (caveLighting) defines.CAVE_LIGHTING = 1;
    if (smooth) defines.LIVING_WORLD = 1;
    if (this.runoff?.ground) defines.REALM_GROUND = 1;
    if (smooth && initial.biome === 'day') defines.DAYLIGHT = 1;
    if (initial.biome === 'night') defines.MOONLIT = 1;
    if (windowLights) defines.WINDOW_LIGHTS = 1;
    if (initial.biome === 'fire_night') defines.VOLCANIC_NIGHT = 1;
    if (pbr) {
      if (pbr.tileCount !== manifest.terrain.count) throw new Error('Visual pack terrain tile count differs from mission');
      defines.PBR_TILES = 1;
      if (pbr.normalHeightRgba) defines.NORMAL_TILES = 1;
      if (pbr.emissiveRgba) defines.EMISSIVE_TILES = 1;
    }
    const buildings = smooth ? buildingMaterials(initial.biome, assets.prepared?.buildings) : undefined;
    const uniforms = {
      contacts: { value: null as THREE.DataTexture | null },
      landscape: { value: smooth ? landscapeField(initial.biome, this.runoff?.ground, assets.prepared?.landscape) : null },
      facadePaint: { value: buildings?.paint },
      facadeRelief: { value: buildings?.relief },
      albedoTiles: { value: pbr ? tileArray(pbr.albedoRgba, pbr, anisotropy) : null },
      normalTiles: { value: pbr?.normalHeightRgba ? tileArray(pbr.normalHeightRgba, pbr, anisotropy) : null },
      emissiveTiles: { value: pbr?.emissiveRgba ? tileArray(pbr.emissiveRgba, pbr, anisotropy) : null },
      neutralIndex: { value: tileTextures.neutralIndex },
      erosion: { value: this.erosion },
      weatherTime: { value: 0 },
      lightField: { value: this.light?.texture ?? null },
      runoff: { value: this.runoff?.texture ?? null },
      elevation: { value: this.heightTexture },
      shoreMap: { value: null as THREE.DataTexture | null },
      scorchFalloff: { value: scorchFalloffTexture() },
      scorchTone: { value: new THREE.Color(.25, .24, .23) },
      tileAtlas: { value: tileTextures.color },
      surfaceAtlas: { value: tileTextures.surface },
      shadeMap: { value: this.shadeTexture },
      sourceLut: { value: tileTextures.lut },
      sourcePalette: { value: tileTextures.palette },
      basePalette: { value: tileTextures.basePalette },
      atlasGrid: { value: new THREE.Vector2(16, Math.ceil(manifest.terrain.count / 16)) },
      reliefStrength: { value: study.relief }, parallaxStrength: { value: study.parallax },
      sourceShadeStrength: { value: study.sourceShade }, contactStrength: { value: study.contact },
      mistStrength: { value: this.cave ? 0 : study.mist }, shaftStrength: { value: this.cave ? 0 : study.shafts },
      flatShading: { value: false },
      damageMap: { value: this.noDamage },
      damagePresent: { value: false },
      damageCenter: { value: new THREE.Vector2() },
      damageWorldSize: { value: 64 },
      damageMaskEnabled: { value: true },
      sunDir: { value: new THREE.Vector3(...initial.sunDir).normalize() },
      sunColor: { value: new THREE.Vector3(...initial.sunColor) },
      hemiSky: { value: new THREE.Color(initial.hemiSky) },
      hemiGround: { value: new THREE.Color(initial.hemiGround) },
      fogColor: { value: new THREE.Color().setHex(initial.fogColor, this.cave ? THREE.LinearSRGBColorSpace : THREE.SRGBColorSpace) },
      fogDensity: { value: initial.fogDensity },
      eye: { value: new THREE.Vector3() },
      isCave: { value: initial.isCave ? 1 : 0 },
      highQuality: { value: 1 },
      ...spellLights.uniforms, ...caveLighting?.uniforms, ...windowLights?.uniforms,
    };

    if (smooth && this.cave) this.talus = new CaveTalus(uniforms);
    if (smooth) this.architecture = new LivingArchitecture(initial.biome,terrain.uv_groups,uniforms);
    this.material = new THREE.ShaderMaterial({
      uniforms, defines,
      vertexShader: `
        uniform vec2 atlasGrid;
        #ifdef LIVING_WORLD
          uniform sampler2D lightField;
          ${reliefGlsl}
          varying vec4 indirect;
        #endif
        #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
          uniform sampler2D elevation, runoff;
          uniform vec3 sunDir;
          varying float sunlight;
          varying vec4 basin;
          ${cloudShadow}
          varying float cloudShade;
          // Trace the raised skyline at mesh vertices, including the live
          // building heights, without a second shadow-map render.
          float skylight(vec3 world) {
            float access = 1.;
            for (int i=0; i<5; ++i) {
              float d = 4. * exp2(float(i));
              vec3 ray = world + sunDir*d;
              float roof = texture2D(elevation,ray.xz/1024.+.5/256.).r*127.5;
              access = min(access,1.-smoothstep(.2,1.+.16*d,roof-ray.y));
            }
            return access;
          }
        #endif
        flat out float tileId, rockProjection;
        #if defined(LIVING_WORLD) && !defined(OPEN_TERRAIN) && !defined(CAVE_LIGHTING)
          attribute vec4 wallAxes;
          flat out vec4 stoneAxes;
        #endif
        #ifdef PBR_TILES
          uniform sampler2D shadeMap, sourceLut, sourcePalette, basePalette;
          uniform float neutralIndex;
          varying vec3 nativeShade;
        #endif
        attribute vec2 mapUv;
        attribute vec2 tileUv;
        attribute float rock;
        varying vec2 vTileUv;
        varying vec3 vWorldPos;
        varying vec3 vNormal;
        varying vec2 vMapUv;
        void main() {
          #ifdef LIVING_WORLD
            vec4 world=raisedPoint();
          #else
            vec4 world=modelMatrix*vec4(position,1.);
          #endif
          vWorldPos = world.xyz;
          #ifdef LIVING_WORLD
            indirect = texture2D(lightField,world.xz/1024.+.5/256.);
          #endif
          #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
            sunlight = skylight(world.xyz);
            basin=texture2D(runoff,world.xz/1024.+.5/256.);
            cloudShade=bankShadow(sunDir,world.xz);
            #ifdef DAYLIGHT
              sunlight*=1.-.49*cloudShade;
            #else
              sunlight*=1.-.19*cloudShade;
            #endif
          #endif
          vNormal = normalize(mat3(modelMatrix) * normal);
          vMapUv = mapUv;
          rockProjection = rock;
          #if defined(LIVING_WORLD) && !defined(OPEN_TERRAIN) && !defined(CAVE_LIGHTING)
            stoneAxes = wallAxes;
          #endif
          vec2 atlasCell = tileUv * atlasGrid;
          tileId = floor(atlasCell.x) + 16.0 * floor(atlasCell.y);
          #ifdef PBR_TILES
            // Source mesh UVs address the centers of the first/last 32px atlas texels.
            vTileUv = (fract(atlasCell) * 32.0 - 0.5) / 31.0;
            float shade = floor(texture2D(shadeMap, mapUv).r * 255.0 + 0.5);
            float index = texture2D(sourceLut, vec2(neutralIndex, (shade + 0.5) / 256.0)).r;
            nativeShade = texture2D(sourcePalette, vec2(index, 0.5)).rgb /
              max(texture2D(basePalette, vec2(neutralIndex, 0.5)).rgb, vec3(0.01));
          #else
            vTileUv = tileUv;
          #endif
          gl_Position = projectionMatrix * viewMatrix * world;
        }`,
      fragmentShader: `precision highp float;
        uniform sampler2D erosion, shoreMap, tileAtlas, damageMap, surfaceAtlas, shadeMap, sourceLut, sourcePalette, basePalette;
        #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
          uniform float weatherTime;
          varying float cloudShade;
        #endif
        uniform vec2 atlasGrid;
        uniform float reliefStrength, parallaxStrength, sourceShadeStrength, contactStrength, mistStrength, shaftStrength;
        #ifdef LIVING_WORLD
          varying vec4 indirect;
        #endif
        uniform bool flatShading;
        uniform bool damagePresent, damageMaskEnabled;
        uniform vec2 damageCenter;
        uniform float damageWorldSize;
        #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
          varying float sunlight;
          varying vec4 basin;
        #endif
        flat in float tileId, rockProjection;
        #ifdef PBR_TILES
          uniform highp sampler2DArray albedoTiles, normalTiles, emissiveTiles;
          varying vec3 nativeShade;
        #endif
        #ifdef SCORCH_CAPACITY
          #ifdef LIVING_WORLD
            ${scorchGridGlsl}
          #else
            uniform sampler2D scorchFalloff;
          #endif
          uniform vec3 scorchTone;
          uniform int scorchCount;
          uniform vec2 scorchCenters[SCORCH_CAPACITY];
          uniform float scorchRadii[SCORCH_CAPACITY], scorchAlpha[SCORCH_CAPACITY];
          #ifdef LIVING_WORLD
            uniform float scorchHeights[SCORCH_CAPACITY];
          #endif
        #endif
        varying vec2 vTileUv;
        uniform vec4 stormShadow;
        uniform vec3 sunDir, sunColor, hemiSky, hemiGround;
        uniform vec3 fogColor, eye;
        uniform float fogDensity, isCave, highQuality;
        ${spellLightUniformsGlsl}
        #ifdef CAVE_LIGHTING
          #define COLONY_FLOOR
          ${caveLightingGlsl}
        #endif
        #if defined(LIVING_WORLD) && !defined(OPEN_TERRAIN) && !defined(CAVE_LIGHTING)
          flat in vec4 stoneAxes;
        #endif
        varying vec3 vWorldPos;
        varying vec3 vNormal;
        varying vec2 vMapUv;
        #ifdef WINDOW_LIGHTS
          ${windowLightingGlsl}
        #endif

        // Periodic value noise and its gradient share four lattice samples.
        vec3 grain(vec2 p) {
          uvec2 i = uvec2(ivec2(floor(p)));
          uvec4 x = uvec4(i.x, i.x+1u, i.x, i.x+1u) & 32767u;
          uvec4 y = uvec4(i.y, i.y, i.y+1u, i.y+1u) & 32767u;
          uvec4 h = x*1597334677u ^ y*3812015801u;
          h = (h ^ (h >> 16u))*2246822519u;
          vec4 v = vec4(h >> 16u)*(2.0/65535.0)-1.0;
          vec2 f = fract(p), t = f*f*(3.0-2.0*f);
          float a = mix(v.x,v.y,t.x), b = mix(v.z,v.w,t.x);
          return vec3(mix(a,b,t.y), 6.0*f*(1.0-f)*vec2(mix(v.y-v.x,v.w-v.z,t.y),b-a));
        }

        ${craterCharGlsl}

        void rockPlane(vec2 uv, vec2 dx, vec2 dy, vec3 tangent, vec3 bitangent, float layer, float weight,
          inout vec3 albedo, inout vec3 perturbation) {
          // Explicit gradients keep repeat seams and axis branches from corrupting mip selection.
          if (weight < .001) return;
          #ifdef PBR_TILES
            vec3 coord = vec3(uv, layer);
            vec3 color = textureGrad(albedoTiles, coord, dx, dy).rgb;
            #ifdef NORMAL_TILES
              vec4 nh = textureGrad(normalTiles, coord, dx, dy);
              vec2 slope = (nh.rg * 2.0 - 1.0) / max(.35, nh.b * 2.0 - 1.0);
              perturbation += weight * (tangent * slope.x + bitangent * slope.y);
              color *= 1.0 - contactStrength * .14 * (1.0 - nh.a);
            #endif
            albedo += color * weight;
          #else
            vec2 coords = (vec2(mod(layer, 16.), floor(layer / 16.)) + (.5 + fract(uv)*63.)/64.) / atlasGrid;
            albedo += textureGrad(tileAtlas, coords, dx / atlasGrid, dy / atlasGrid).rgb * weight;
          #endif
        }

        void triplanarRock(vec3 world, vec3 dx, vec3 dy, vec3 normal, float layer, out vec3 albedo, out vec3 relief) {
          const vec3 scale = vec3(.25, .375, .25);
          vec3 p = world * scale;
          dx *= scale; dy *= scale;
          vec3 w = abs(normal);
          w *= w; w *= w;
          w /= w.x + w.y + w.z;
          vec3 side = mix(vec3(-1.), vec3(1.), step(vec3(0.), normal));
          vec3 ax = vec3(1., 1., side.x), ay = vec3(1., 1., side.y), az = vec3(-side.z, 1., 1.);
          albedo = vec3(0.);
          vec3 bump = vec3(0.);
          rockPlane((p*ax).zy, (dx*ax).zy, (dy*ax).zy, vec3(0,0,side.x), vec3(0,1,0), layer, w.x, albedo, bump);
          rockPlane((p*ay).xz, (dx*ay).xz, (dy*ay).xz, vec3(1,0,0), vec3(0,0,side.y), layer, w.y, albedo, bump);
          rockPlane((p*az).xy, (dx*az).xy, (dy*az).xy, vec3(-side.z,0,0), vec3(0,1,0), layer, w.z, albedo, bump);
          relief = normalize(normal + reliefStrength * (bump - normal * dot(normal, bump)));
        }

        #ifdef LIVING_WORLD
          uniform sampler2D contacts, lightField;
          uniform highp sampler2DArray landscape;
          uniform highp sampler2DArray facadePaint, facadeRelief;
          ${bedrockGlsl}
          #ifndef CAVE_LIGHTING
            ${shoreLightGlsl}
          #endif
          #ifdef CAVE_LIGHTING
            ${colonyLightGlsl}
            ${caveStoneGlsl}
          #endif
          #ifdef VOLCANIC_NIGHT
            ${frozenBankGlsl}
          #elif !defined(CAVE_LIGHTING)
            ${beachGlsl}
          #endif
          #ifdef DAYLIGHT
            ${pastureGlsl}
            #ifdef REALM_GROUND
              ${realmGroundGlsl}
            #endif
          #endif

          // Relief cut into existing raised stone faces. Unit height follows
          // the two edges of the actual ramp, including uneven foundations.
          vec3 rampart(vec3 p, vec3 face, vec2 cellCenter, vec3 rock, vec4 wear, vec4 fleck, inout vec3 normal) {
            bool acrossX = abs(face.z) > abs(face.x);
            vec2 local = (fract((p.xz - cellCenter) / 1024. + .5) - .5)*256.;
            float u = acrossX ? p.x : p.z;
            float height = .5 - (acrossX ? sign(face.z)*local.y : sign(face.x)*local.x);
            float slope = 1.-smoothstep(.28,.6,abs(face.y));
            float grit = dot(rock,vec3(.30,.56,.14));
            float mottling = .85 + .27*wear.b + .12*(fleck.a-.5);
            vec3 lime = vec3(.83,.64,.435) * mottling * (.78+.49*grit);
            vec3 base = mix(lime,rock*.91,.45);
            if (slope<.01) return base;
            float side = u/16.;
            float width = max(.001,fwidth(side));
            float near = 1.-smoothstep(.016,.095,width);
            float y = height + (fleck.a-.5)*.009;
            float facing = fract(side)-.5;
            float q = abs(facing);
            // Broad limewash broken by staggered, chipped foundation stones.
            float chip = (1.-smoothstep(.018,.115,fleck.r)) * smoothstep(.28,.67,wear.a);
            float course = p.y*.76 + .074*(fleck.a-.5) + chip*.042;
            float damp = (1.-smoothstep(.03,.34,y+.19*(fleck.b-.5)+.07*(wear.a-.5)))
                         *(.54+.46*(1.-indirect.r));
            vec2 cut = vec2(u*.3125+mod(floor(course),2.)*.5,course);
            vec2 edge = abs(fract(cut)-.5);
            float chipWidth = chip*.052;
            float joint = smoothstep(.449-chipWidth,.498,max(edge.x,edge.y));
            vec2 bevel = sign(fract(cut)-.5) * smoothstep(vec2(.40-chipWidth),vec2(.49),edge);
            float ashlar = 1.-smoothstep(.19,.52,y+.28*(wear.b-.5));
            float dirt = (1.-smoothstep(.0,.21,y))*mix(.25,.65,fleck.b);
            vec3 plaster = mix(lime,base*.84,ashlar)*(1.-dirt);
            plaster *= 1.-joint*.46*near*(.14+.86*ashlar);
            float damage = near * chip * (.12+.74*ashlar);
            plaster *= 1. + near*.19*(fleck.g-.5) - damage*.27;
            // A dark capillary line climbs unevenly from the foot of the wall.
            plaster *= mix(vec3(1.),vec3(.51,.63,.55),damp);
            float wearOffset = (wear.b-.5)*.02 + chip*.012;
            float drip = smoothstep(.53,.77,fleck.b)*smoothstep(.28,.56,y)*(1.-smoothstep(.82,.9,y));
            plaster *= 1.-.17*drip;
            // The two intersecting arcs form a shallow, closed recess.
            float arch = length(vec2(q+.145,max(0.,y-.46)*1.35))-.469;
            arch=max(arch,(.15-y)*1.35) + wearOffset;
            vec3 across = acrossX ? vec3(1.,0.,0.) : vec3(0.,0.,1.);
            vec3 vertical = normalize(cross(face,across))* (acrossX ? sign(face.z) : -sign(face.x));
            vec3 relief = (across*bevel.x+vertical*bevel.y)*(.057+.21*ashlar);
            // Recess moulding catches light only on its facing edge.
            relief -= (across*sign(facing)*.19+vertical*.24*step(.46,y))*
                      (1.-smoothstep(.0,.028,abs(arch)))*sign(arch);
            normal = normalize(normal+relief*near*slope);
            // Narrow stone piers have solid faces, never a partial recess.
            if (tileId == 9.) arch = 1.;
            float soft = .005+width*.85;
            float inset = 1.-smoothstep(-soft,soft,arch);
            float edgeLight = 1.-smoothstep(.011,.014+soft,abs(arch-.026));
            float shade = .75-.25*smoothstep(-.14,.0,arch);
            vec3 interior = plaster*vec3(.81,.89,1.)*shade;
            plaster = mix(plaster,interior,inset);
            // Alternating cut stones turn around the arch. Keep the joints
            // broad on the piers, then fan out into the spring of the vault.
            float blocks = y<.46 ? (y-.46)*13. : atan((y-.46)*1.35,q+.145)*4.85;
            float jointLine = 1.-smoothstep(.014,.043+width*2.,abs(fract(blocks+.5)-.5));
            float frame = (1.-smoothstep(.016,.022+soft,abs(arch-.023)))*near;
            vec3 trim = mix(vec3(.96,.785,.56),vec3(.68,.37,.22),mod(floor(blocks),2.));
            plaster = mix(plaster,trim*mottling*(1.-.54*jointLine),frame*.83);
            plaster += vec3(.12,.098,.062)*edgeLight*near;
            float groove = 1.-smoothstep(.003,.006+soft,abs(arch+.026));
            plaster *= 1.-.39*groove*near;
            plaster *= 1.+near*.26*(texture2D(erosion,vec2(u,p.y)/4.).a-.5);
            if (width<.002) {
              vec4 pores=texture2D(erosion,vec2(u,p.y));
              float limePit=(1.-smoothstep(.004,.09,pores.r))*smoothstep(.45,.77,pores.a);
              plaster *= 1.+.25*(pores.a-.5)-.19*limePit;
              normal = normalize(normal+.15*(across*(pores.g-.5)+vertical*(pores.a-.5)));
            }
            vec4 patina=texture(landscape,vec3(vec2(u,p.y)*.125,2.));
            vec4 fossil=texture(landscape,vec3(vec2(u,p.y)*.0625,1.));
            float chipped=smoothstep(.45,.76,wear.a+.33*(fleck.b-.5))*(1.-.65*frame);
            plaster*=1.+near*(.85*(patina.b-.52)+.37*(patina.a-.84)+chipped*(fossil.b-.51));
            normal=normalize(normal+near*.56*(across*(patina.r-.5)+vertical*(patina.g-.5)));
            float band = 1.-smoothstep(.036,.037+soft,abs(y-.876));
            float lozenge = abs(fract(side*5.)-.5)+abs(y-.876)*10.;
            float enamel = 1.-smoothstep(.27,.305+width*5.,lozenge);
            vec3 lapis = mix(vec3(.082,.213,.24),vec3(.25,.52,.51),enamel);
            lapis = mix(lapis,vec3(.99,.68,.28),near*(1.-smoothstep(.08,.12,lozenge)));
            plaster = mix(plaster,lapis*mottling,band*.93);
            float metal = 1.-smoothstep(.006,.007+soft,abs(abs(y-.876)-.044));
            plaster = mix(plaster,vec3(.98,.72,.37),metal*near);
            plaster *= 1.-.40*(1.-smoothstep(.002,.021+soft,abs(y-.936)));
            plaster += vec3(.19,.155,.1)*smoothstep(.948,.963,y);
            return mix(base,plaster,slope);
          }

        #endif
        // Near clipped MSAA edges the bounded gradients can be parallel,
        // including in UV space. Keep the interpolated surface normal
        // when the face collapses and omit only undefined relief slopes.
        vec3 gradientDirection(vec3 v, vec3 fallback) {
          return dot(v,v)>1e-20 ? normalize(v) : fallback;
        }
        void main() {
          // Compute explicit gradients before the damage cutout.
          vec3 dp1 = dFdx(vWorldPos), dp2 = dFdy(vWorldPos);
          vec2 du1 = dFdx(vTileUv), du2 = dFdy(vTileUv);
          #ifdef LIVING_WORLD
            // A primitive crossing the near plane can send helper lanes
            // beyond infinity. Mip footprints wider than the whole material
            // already choose the coarsest mip. Keep all gradients finite.
            dp1=clamp(dp1,vec3(-64.),vec3(64.));
            dp2=clamp(dp2,vec3(-64.),vec3(64.));
            du1=clamp(du1,vec2(-1.),vec2(1.));
            du2=clamp(du2,vec2(-1.),vec2(1.));
          #endif
          // Only the voxel renderer cuts holes through the terrain. Keep
          // the opaque Living World surfaces eligible for early depth tests.
          #ifndef LIVING_WORLD
          if (damagePresent && damageMaskEnabled) {
            vec2 delta = mod(vWorldPos.xz - damageCenter + 512.0, 1024.0) - 512.0;
            vec2 damageUv = delta / damageWorldSize + 0.5;
            if (all(greaterThanEqual(damageUv, vec2(0.0))) && all(lessThan(damageUv, vec2(1.0))) &&
                texture2D(damageMap, damageUv).r > 0.5) discard;
          }
          #endif
          vec3 n = normalize(vNormal);
          if (flatShading) {
            vec3 face = gradientDirection(cross(dp1,dp2),n);
            n = dot(face,n) < 0.0 ? -face : face;
          }
          vec2 wp = vWorldPos.xz;
          float h = vWorldPos.y;
          vec3 toEye = eye - vWorldPos;
          float dist = length(toEye);
          vec3 view = toEye / max(0.001, dist);
          // The perimeter wall and its raised stone pillars have tall
          // height steps. Keep the source texture at world scale on both.
          #ifdef OPEN_TERRAIN
            const bool masonry=false, building=false, natural=true;
          #else
            bool masonry = tileId == 8.;
            #ifdef LIVING_WORLD
              masonry = masonry || tileId == 9.;
              bool building = ((tileId >= 21. && tileId <= 27.) || (tileId >= 10. && tileId <= 12.)) && rockProjection < 1.;
              bool natural = (tileId < 7. || tileId >= 35.) && rockProjection < 1.;
              #ifdef CAVE_LIGHTING
                natural = natural || rockProjection==${PROJECTED_ROCK}.;
              #endif
            #endif
          #endif
          #ifdef LIVING_WORLD
            float glaze = 0., mica = 0., film = 0., dew = 0.;
          #endif
          if (masonry
            #ifdef LIVING_WORLD
              || building
            #endif
          ) {
            vec3 face = gradientDirection(cross(dp1,dp2),n);
            n = dot(face,n) < 0. ? -face : face;
          }
          float cliff = (masonry || tileId < 7.0 || tileId >= 35.0) ? 1.0 - smoothstep(0.42, 0.82, abs(n.y)) : 0.0;
          cliff = max(cliff, min(1.0, rockProjection));
          #ifdef LIVING_WORLD
            // The landscape field already projects stone onto all three
            // axes. Keep the source pigment but avoid projecting the whole
            // source atlas on top of it a second time.
            if (natural) cliff=0.;
          #endif
          vec3 surfaceNormal = n;
          float closeFade = 1.0 - smoothstep(8.0, 35.0, dist);
          vec3 albedo = vec3(0.0), emission = vec3(0.0);
          float lamp = 0.0;
          // Fully projected, axis-aligned faces need one pair of array fetches.
          if (cliff < 1.0) {
            float handed = sign(du1.x * du2.y - du1.y * du2.x);
            vec3 tangent = (dp1 * du2.y - dp2 * du1.y) * handed;
            vec3 bitangent = (dp2 * du1.x - dp1 * du2.x) * handed;
            tangent *= inversesqrt(max(dot(tangent,tangent), 1e-20));
            bitangent *= inversesqrt(max(dot(bitangent,bitangent), 1e-20));
            #ifdef PBR_TILES
              vec2 halfPixel = .5 / vec2(textureSize(albedoTiles, 0).xy);
              vec3 coord = vec3(clamp(vTileUv, halfPixel, 1.0 - halfPixel), tileId);
              #ifdef NORMAL_TILES
                vec4 normalHeight = textureGrad(normalTiles, coord, du1, du2);
                coord.xy = clamp(coord.xy - vec2(dot(view,tangent), dot(view,bitangent)) *
                  ((normalHeight.a - 0.5) * 0.012 * closeFade * parallaxStrength), halfPixel, 1.0 - halfPixel);
                vec3 mapped = normalHeight.rgb * 2.0 - 1.0;
                vec3 relief = normalize(n * max(0.05, mapped.z) + tangent * mapped.x + bitangent * mapped.y);
                n = normalize(mix(n, relief, reliefStrength));
              #endif
              albedo = textureGrad(albedoTiles, coord, du1, du2).rgb;
              #ifdef NORMAL_TILES
                albedo *= 1.0 - contactStrength * 0.12 * (1.0 - normalHeight.a);
              #endif
              albedo *= mix(vec3(1.0), clamp(nativeShade, 0.35, 1.65), 0.45 * sourceShadeStrength);
              #ifdef EMISSIVE_TILES
                emission = textureGrad(emissiveTiles, coord, du1, du2).rgb;
                #ifdef MOONLIT
                  vec3 blur = textureLod(emissiveTiles, coord, 4.).rgb;
                  lamp = smoothstep(.007,.14,blur.r);
                #endif
              #endif
            #else
              vec2 atlasTexel = 1.0 / (atlasGrid * 64.0);
              vec2 lo = floor(vTileUv * atlasGrid) / atlasGrid + atlasTexel * 0.5;
              vec2 hi = (floor(vTileUv * atlasGrid) + 1.0) / atlasGrid - atlasTexel * 0.5;
              vec2 uv = clamp(vTileUv, lo, hi);
              vec4 source = textureGrad(surfaceAtlas, uv, du1, du2);
              vec2 shift = vec2(dot(view,tangent),dot(view,bitangent)) * (source.r - .5) * atlasTexel * .6 * closeFade * parallaxStrength;
              uv = clamp(uv - shift, lo, hi);
              source = textureGrad(surfaceAtlas, uv, du1, du2);
              float hx = texture2D(surfaceAtlas, clamp(uv + vec2(atlasTexel.x,0.),lo,hi)).r - texture2D(surfaceAtlas,clamp(uv - vec2(atlasTexel.x,0.),lo,hi)).r;
              float hy = texture2D(surfaceAtlas, clamp(uv + vec2(0.,atlasTexel.y),lo,hi)).r - texture2D(surfaceAtlas,clamp(uv - vec2(0.,atlasTexel.y),lo,hi)).r;
              n = normalize(n - (tangent * hx + bitangent * hy) * .36 * reliefStrength);
              vec4 surface = textureGrad(tileAtlas, uv, du1, du2);
              albedo = surface.rgb; lamp = surface.a;
              float index = floor(source.b * 255.0 + .5);
              vec2 paletteUv = vec2((index + .5) / 256.0, .5);
              vec3 baseColor = texture2D(basePalette, paletteUv).rgb;
              vec3 liveColor = texture2D(sourcePalette, paletteUv).rgb;
              // Retain the atlas's baked bevel while following the published palette.
              albedo *= liveColor / max(baseColor, vec3(1.0 / 255.0));
              float shade = floor(texture2D(shadeMap, fract(vMapUv)).r * 255.0 + .5);
              float shadedIndex = texture2D(sourceLut, (vec2(index, shade) + .5) / 256.0).r;
              vec3 shaded = texture2D(sourcePalette, vec2(shadedIndex, .5)).rgb;
              albedo = mix(albedo, shaded, sourceShadeStrength * .28 * (1.0 - smoothstep(.25,.9,lamp)));
              albedo *= 1.0 - contactStrength * min(.12, (abs(hx) + abs(hy)) * .14);
              float roughness = source.g;
              albedo += vec3(.025) * (1.0 - roughness) * pow(max(dot(reflect(-sunDir,n),view),0.0), 24.0);
            #endif
          }
          if (cliff > 0.0) {
            vec3 rock, rockNormal;
            // Use the bank's sand on intact dune faces and rock on cuts and overhangs.
            float layer = rockProjection < ${EXCAVATED_ROCK}.0 && isCave < .5 && tileId >= 4. && tileId <= 5. ? tileId : 1.;
            triplanarRock(vWorldPos, dp1, dp2, surfaceNormal, masonry ? tileId : layer, rock, rockNormal);
            float strata = sin(h * 2.0 + dot(wp, vec2(0.0613592315, 0.0306796158)));
            rock *= 1.0 + 0.10 * strata;
            if (rockProjection == ${EXCAVATED_ROCK}.0) rock = craterChar(rock, strata, grain((wp + h) * .5).x);
            albedo = mix(albedo, rock, cliff);
            n = normalize(mix(n, rockNormal, cliff));
            emission *= 1.0 - cliff;
            lamp *= 1.0 - cliff;
          }

          vec2 gritUv = (wp + h * vec2(0.375, 0.625)) * 32.0;
          vec2 footprint = fwidth(gritUv);
          float detail = closeFade * (1.0 - smoothstep(0.35, 1.0, max(footprint.x, footprint.y)));
          if (detail > 0.0) {
            vec3 grit = grain(gritUv);
            albedo *= 1.0 + 0.08 * detail * grit.x;
            n = normalize(n + 0.025 * detail * vec3(grit.y, 0., grit.z));
          }

          #if defined(LIVING_WORLD) && defined(VOLCANIC_NIGHT)
            float sourceIce=0., clearIce=0.;
          #endif
          #ifdef LIVING_WORLD
            // World-space variation breaks up repeating banks. Use integer repeats
            // across the torus and keep authored masonry, panes and cuts separate.
            vec2 strataUv = (wp + h * vec2(.39,.81)) / 64.;
            vec4 strataField = texture2D(erosion, strataUv);
            vec4 mineral = texture2D(erosion, strataUv * 4. + .17);
            float exposure = dot(surfaceNormal, normalize(vec3(sunDir.x, .52, sunDir.z)));
            if (masonry && rockProjection < 1.) {
              n = normalize(mix(surfaceNormal,n,.35));
              albedo = rampart(vWorldPos,surfaceNormal,vMapUv*1024.,albedo,strataField,mineral,n);
            }
            if (natural) {
              #ifdef VOLCANIC_NIGHT
                // Read the pigment at the scale of a patch of ice. Offset
                // the edge into the grain and stay inside the same tile.
                vec2 offset=.083*(mineral.ba-.5)+.032*(strataField.rg-.5);
                #ifdef PBR_TILES
                  vec3 deposit=textureLod(albedoTiles,vec3(clamp(vTileUv+offset,.0,1.),tileId),3.).rgb;
                #else
                  vec2 localIce=clamp(fract(vTileUv*atlasGrid)+offset,vec2(.064),vec2(.936));
                  vec3 deposit=textureLod(tileAtlas,(floor(vTileUv*atlasGrid)+localIce)/atlasGrid,2.51).rgb;
                #endif
                sourceIce=smoothstep(.033,.183,deposit.b-deposit.r+.073*(mineral.a-.5));
              #endif
              vec3 reliefFace=gradientDirection(cross(dp1,dp2),surfaceNormal);
              if(dot(reliefFace,surfaceNormal)<0.) reliefFace=-reliefFace;
              // Smoothed vertex normals can point straight up at a sharp
              // edge. Keep steep facets on the wall projection at any LOD.
              float wallFace=1.-smoothstep(.26,.73,abs(reliefFace.y));
              #ifdef VOLCANIC_NIGHT
                // Raking light catches the fused skin in broad bands.
                // Keep more of the facet angle where bare rock protrudes.
                reliefFace=normalize(mix(reliefFace,surfaceNormal,.57+.31*sourceIce));
              #endif
              surfaceNormal=normalize(mix(surfaceNormal,reliefFace,.67*wallFace));
              float exposed=(1.-smoothstep(.49,.95,abs(surfaceNormal.y)))*(1.-smoothstep(35.,52.,dist));
              n=normalize(mix(n,reliefFace,.66*exposed));
              float wear = strataField.b - .5 + .34 * (mineral.a - .5);
              float seam = (1. - smoothstep(.025,.17,mineral.r)) * (1.-smoothstep(25.,110.,dist));
              albedo *= 1. + .48 * wear + .11 * (mineral.g - .5) - .085 * seam;
              #ifdef DAYLIGHT
                float moisture=soilMoisture(h,surfaceNormal,sunDir,indirect,strataField.b,basin);
                #ifdef REALM_GROUND
                  vec4 paint=groundPaint(du1,du2,mineral);
                  float snow=paint.g, sand=paint.b, slate=paint.a;
                  float green=smoothstep(.08,.94,.53*basin.a+.47*paint.r+.31*wear-.29*basin.g);
                  green*=.59+.40*moisture;
                #else
                  float green=smoothstep(.18,.78,.56*basin.a+.59*moisture+.13*wear-.37*basin.g);
                #endif
                green*=smoothstep(.49,.87,surfaceNormal.y+wear*.28);
                if (tileId==6.) green*=.16;
                vec3 tint = mix(vec3(1.08,.95,.74), vec3(.53,.84,.34), green);
                albedo = mix(albedo, tint * dot(albedo,vec3(.36,.5,.14)), .69);
                vec4 strokes = textureGrad(landscape,vec3(wp/16.,0.),dp1.xz/16.,dp2.xz/16.);
                vec4 swale = textureGrad(erosion,wp/32.,dp1.xz/32.,dp2.xz/32.);
                vec3 blade=pasture(moisture+.25*(swale.b-.5)+.16*(strokes.a-.5));
                blade *= .58+.91*strokes.b+.23*(swale.a-.5);
                float turf = green*smoothstep(.52,.88,surfaceNormal.y);
                vec4 thatch=textureGrad(landscape,vec3(wp/4.,0.),dp1.xz/4.,dp2.xz/4.);
                blade*=.31+1.34*thatch.b+.72*(strokes.a-.5);
                blade=mix(blade,vec3(.54,.38,.19)*(.33+thatch.b),smoothstep(.65,.85,swale.a));
                albedo = mix(albedo, blade, .87*turf);
                n = normalize(n + vec3(strokes.r-.5,0.,strokes.g-.5)*(.18+.57*turf));
              #endif
              vec3 bump;
              vec4 detail;
              float stain;
              vec4 rock=bedrock(vWorldPos,dp1,dp2,surfaceNormal,view,wear,bump,detail,stain);
              float granite=(.41+1.19*rock.b)*(.42+.68*rock.a)*(.66+.64*detail.b+.19*wear);
              float ridge=smoothstep(.22,.89,rock.b+.29*wear);
              #ifdef CAVE_LIGHTING
                vec3 basalt=caveStone(vWorldPos,dp1,dp2,surfaceNormal,indirect,strataField,mineral,
                  rock,granite,stain,dist,bump,mica,film);
                albedo=mix(albedo,basalt,.945);
                float stone=1.;
              #else
                float stone=1.-smoothstep(.43,.91,surfaceNormal.y+.31*wear);
                #ifdef DAYLIGHT
                  stone=max(stone,(1.-.86*turf)*smoothstep(.23,.77,swale.a+.33*(strokes.a-.5)));
                  vec3 shale=mix(vec3(.28,.228,.206),vec3(.59,.525,.417),ridge);
                  float oxide=smoothstep(.39,.83,stain+.21*wear);
                  shale=mix(shale,vec3(.472,.278,.178)*(.79+.48*ridge),oxide);
                  float varnish=smoothstep(.56,.82,stain+.09*(strataField.g-.5));
                  shale=mix(shale,vec3(.218,.165,.144),varnish);
                  vec4 gravel=textureGrad(landscape,vec3(wp*.25,3.),dp1.xz*.25,dp2.xz*.25);
                  float silt=smoothstep(.37,.83,basin.r+.27*basin.b+.29*(swale.b-.5));
                  // Fine dark crust between stones on the exposed ground.
                  // Use the pebble coverage, even where its normal is flat.
                  float pavement=smoothstep(.32,.67,swale.a+.39*(strataField.b-.5)+.51*basin.g);
                  float chips=smoothstep(.12,.61,gravel.a)*pavement;
                  float crust=smoothstep(.4,.79,swale.b+.36*(mineral.a-.5)+.28*wear);
                  vec3 oxideDust=mix(vec3(.427,.316,.219),vec3(.187,.158,.142),crust);
                  vec3 shard=mix(vec3(.265,.221,.241),vec3(.63,.594,.553),gravel.a);
                  vec3 soil=mix(oxideDust,shard,chips);
                  soil=mix(soil,vec3(.263,.208,.119),silt*.73);
                  soil*=.84+(.84*detail.b-.35)*(1.-pavement)+pavement*1.29*(gravel.b-.45)+.41*wear;
                  float bare=clamp(.58+.54*swale.a+.46*basin.g+.21*wear,0.,1.)*(1.-.97*turf);
                  stone*=1.-(.19+.61*pavement)*bare*smoothstep(.62,.93,surfaceNormal.y);
                  #ifdef REALM_GROUND
                    vec3 ochre=mix(vec3(.524,.323,.166),vec3(.823,.665,.439),.43+.51*wear+.22*swale.a);
                    soil=mix(soil,ochre*(.79+.38*gravel.b),sand*(1.-.51*chips));
                    stone=max(stone,slate*(1.-turf)*.82);
                    shale=mix(shale,vec3(.226,.185,.166)*(.58+.72*ridge),slate*.81);
                    bare*=1.-.68*sand;
                    albedo=mix(albedo,soil,.42*sand);
                  #endif
                  albedo=mix(albedo,soil,bare);
                  albedo*=1.-.19*silt;
                  n=normalize(mix(n,surfaceNormal,bare*.74)+vec3(gravel.r-.5,0.,gravel.g-.5)*bare*(.34+.92*pavement));
                #else
                  stone=max(stone,.46);
                  vec3 shale=mix(vec3(.134,.145,.18),vec3(.352,.372,.46),ridge);
                  shale*=1.-.47*smoothstep(.35,.78,stain);
                  #ifdef VOLCANIC_NIGHT
                    clearIce=frozenBank(vWorldPos,dp1,dp2,surfaceNormal,view,strataField,mineral,
                      sourceIce,shale,bump);
                    stone=max(stone,.88);
                  #endif
                  #ifdef MOONLIT
                    float wetStone=smoothstep(.12,.74,basin.r+.27*(basin.b-.5));
                    vec4 thatch=textureGrad(landscape,vec3(wp*.125,0.),dp1.xz*.125,dp2.xz*.125);
                    float meadow=smoothstep(.23,.64,basin.a-.61*basin.g+.36*wear+.13*wetStone);
                    #ifdef REALM_GROUND
                      meadow*=.28+.47*wetStone;
                    #endif
                    meadow*=smoothstep(.57,.91,surfaceNormal.y);
                    float bog=wetStone*(.54+.46*basin.b);
                    vec3 heath=mix(vec3(.385,.343,.279),vec3(.141,.284,.206),smoothstep(.08,.51,wetStone+.42*wear));
                    heath*=.31+1.35*thatch.b+.54*(thatch.a-.5);
                    albedo=mix(albedo,heath,meadow*.83);
                    albedo*=1.-.26*bog;
                    n=normalize(n+meadow*vec3(thatch.r-.5,0.,thatch.g-.5)*.62);
                    stone*=1.-.85*meadow;
                    shale=mix(shale,vec3(.147,.204,.185),bog*surfaceNormal.y*.66);
                    dew=smoothstep(.35,.86,bog+.41*mineral.a)*(.4+.6*surfaceNormal.y);
                  #endif
                #endif
                #if defined(DAYLIGHT) || defined(MOONLIT)
                  // Crustose patches break up exposed faces. Keep their
                  // lobed edge local to the rock and clear of standing water.
                  float colonies=.36*mineral.a+.36*strataField.g+.22*detail.b+.18*rock.b;
                  float scale=smoothstep(.714,.776,colonies)*smoothstep(.66,3.2,h);
                  vec3 lichens=mix(vec3(.422,.484,.338),vec3(.62,.471,.226),smoothstep(.37,.69,mineral.g));
                  shale=mix(shale,lichens*(.46+.73*detail.b),scale*.8);
                #endif
                albedo=mix(albedo,shale*granite,stone*.89);
                #if defined(DAYLIGHT) && defined(REALM_GROUND)
                  windblownSand(vWorldPos,dp1,dp2,surfaceNormal,sand,swale,detail,wear,basin.g,albedo,n,stone);
                  // Wind-packed snow lies on the light painted ledges.
                  // Break the margin with the same rock grain as the cliff.
                  float cap=smoothstep(.18,.77,snow+.28*wear+.21*(detail.b-.5));
                  cap*=smoothstep(.26,.81,surfaceNormal.y+.27*wear);
                  vec3 drift=mix(vec3(.52,.605,.733),vec3(.946,.953,.966),.29+.50*swale.b+.21*detail.b);
                  albedo=mix(albedo,drift,cap);
                  stone*=1.-.94*cap;
                #endif
              #endif
              albedo*=.78+.43*detail.b;
              bump+=.32*vec3(detail.r-.5,detail.g-.5,detail.r-.5);
              n=normalize(n+stone*1.31*(bump-surfaceNormal*dot(bump,surfaceNormal)));
            }
            if (building) {
              #ifdef PBR_TILES
                vec2 panel = vTileUv;
                vec2 dx=du1, dy=du2;
              #else
                vec2 panel = (fract(vTileUv * atlasGrid) * 32. - .5) / 31.;
                vec2 dx=du1*atlasGrid*32./31., dy=du2*atlasGrid*32./31.;
              #endif
              // The corner bank folds over a diagonal. Its upper triangle
              // has horizontal courses running along the *other* axis. Use
              // the blank plaster bank there, retaining the one actual pane.
              float sheet=tileId<13. ? tileId-4. : clamp(tileId-22.,0.,5.);
              bool folded=tileId==27. && panel.x>panel.y;
              if(folded) {
                panel=panel.yx;dx=dx.yx;dy=dy.yx;
                #ifndef CAVE_LIGHTING
                  sheet=4.;
                #endif
              }
              vec3 coord = vec3(panel,sheet);
              vec4 paint = textureGrad(facadePaint,coord,dx,dy);
              vec4 relief = textureGrad(facadeRelief,coord,dx,dy);
              float hand = sign(dx.x*dy.y-dx.y*dy.x);
              vec3 across = gradientDirection((dp1*dy.y-dp2*dx.y)*hand,vec3(0.));
              vec3 down = gradientDirection((dp2*dx.x-dp1*dy.x)*hand,vec3(0.));
              vec2 slope = (relief.rg-.5)*reliefStrength;
              n = normalize(surfaceNormal + (slope.x*across+slope.y*down)*.87);
              glaze = relief.b;
              float pigment = mix(.88,1.08,strataField.b) + .21*(mineral.a-.5);
              // Weathering spans tile boundaries. Protect enamel and panes.
              float damp = (1.-indirect.r)*smoothstep(.25,.83,panel.y)*smoothstep(.21,.65,mineral.b);
              float flakes = (1.-smoothstep(.02,.14,mineral.r))*smoothstep(.31,.68,strataField.a);
              vec4 plaster = texture2D(erosion, strataUv*11.+.47);
              pigment += .35*(plaster.a-.5)+.34*(plaster.b-.5);
              // Even a tiny derivative error is visible when multiplied by
              // a world coordinate. Use the original triangle's UV axes.
              vec2 axis=across.xz;
              #if !defined(OPEN_TERRAIN) && !defined(CAVE_LIGHTING)
                if (dot(stoneAxes,stoneAxes)>0.) axis=folded ? stoneAxes.zw : stoneAxes.xy;
              #endif
              vec2 stoneUv=vec2(dot(wp,axis),h)+vMapUv*32.;
              vec4 pits=texture(landscape,vec3(stoneUv*.125,2.));
              vec4 worn=texture(landscape,vec3(stoneUv*.5,2.));
              float mortar=(1.-glaze)*closeFade;
              pigment+=mortar*(.67*(pits.b-.52)+.39*(pits.a-.81)+.48*(worn.b-.52));
              // Occlude the recessed side of chipped masonry in grazing light.
              float lip=max(0.,dot(vec2(dot(across,sunDir),dot(down,sunDir)),pits.rg-.5));
              float pit=(1.-smoothstep(.26,.59,pits.b))*min(1.,.31+lip*2.);
              pigment=max(.12,pigment*(1.-.26*pit*mortar*contactStrength));
              n=normalize(n+mortar*(across*(worn.r-.5)+down*(worn.g-.5))*.36);
              n=normalize(n+mortar*(across*(pits.r-.5)+down*(pits.g-.5))*.72);
              if (tileId>=23. || tileId<13.) {
                pigment *= .74+.26*smoothstep(.077,.141,panel.y);
                if (panel.y>.45) pigment *= .73+.27*smoothstep(.45,.507,panel.y);
              }
              vec3 finish = paint.rgb * mix(vec3(pigment)*(1.-.068*flakes)*mix(vec3(1.),vec3(.59,.74,.71),damp),
                                             vec3(1.),glaze);
              // Lime leached out by rain leaves cool lichen at the foot.
              float moss=smoothstep(.76,1.,panel.y+.094*(mineral.r-.5))*
                smoothstep(.39,.78,plaster.a+.31*damp)*mortar;
              finish=mix(finish,vec3(.24,.31,.14)*(.61+.72*worn.b),.68*moss);
              // Retain pigment from the source bank and its painted ridge caps.
              float seam = tileId==21. || tileId==27. ? 1.-smoothstep(.015,.064,abs(panel.x-panel.y)) : 0.;
              albedo = tileId<13. ? finish : mix(finish,albedo,.09+.37*seam);
              lamp = paint.a;
              emission = vec3(1.26,.45,.04)*lamp + vec3(.22,.36,.15)*lamp*lamp;
            }

          #endif
          float wet = 0.0, charAmount = 0.0, smoulder = 0.;
          // Lava bounce already reads this shoreline. Reuse that binding
          // so the root lookup fits within 16 fragment texture units.
          #if defined(CAVE_LIGHTING) && defined(LIVING_WORLD)
            float inland=texture2D(lavaShore,wp/1024.).g * ${255 / SHORE_DISTANCE_STEPS_PER_TILE};
          #else
            float inland=texture2D(shoreMap,wp/1024.).g * ${255 / SHORE_DISTANCE_STEPS_PER_TILE};
          #endif
          #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING) && !defined(VOLCANIC_NIGHT)
            if (natural) beach(vWorldPos,dp1,dp2,surfaceNormal,view,inland,indirect.b,mineral,albedo,n);
          #endif
          #ifdef SCORCH_CAPACITY
            wet = (1.0 - smoothstep(0.1, 2.0, inland)) * (1.0 - smoothstep(0.3, 2.5, h));
            #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING) && !defined(VOLCANIC_NIGHT)
              if(natural && wet>.001) {
                float surge=swash(wp,weatherTime);
                float trace=max(surge,.84*swash(wp,weatherTime-.77));
                float film=1.-smoothstep(.03,.56,h+.44*inland-.27-.59*trace+.24*(mineral.a-.5));
                wet*=.77+.23*film;
                albedo*=mix(vec3(1.),vec3(.81,.92,.98),film*wet);
              }
            #endif
            albedo *= 1.0 - 0.39 * wet;
            #ifdef LIVING_WORLD
              highp uint marks=scorchCount>0 ? scorchNear(wp) : 0u;
              if (marks!=0u) for (int stepIndex=0;stepIndex<SCORCH_CAPACITY;stepIndex++) {
                if (marks==0u) break;
                int i=nextScorch(marks);
            #else
              for (int i = 0; i < scorchCount; i++) {
            #endif
              vec2 delta = mod(wp - scorchCenters[i] + 512.0, 1024.0) - 512.0;
              vec2 stamp = delta / scorchRadii[i];
              if (dot(stamp, stamp) < 1.0) {
                #ifndef LIVING_WORLD
                  float falloff = texture2D(scorchFalloff, stamp * 0.5 + 0.5).r;
                #else
                  float falloff=1.-smoothstep(.08,.98,length(stamp));
                  // The afterglow follows the struck surface, never the roof,
                  // a ceiling or a new castle raised above this contact.
                  float lift = abs(h-scorchHeights[i])/scorchRadii[i];
                  float contact = 1.-smoothstep(.48,1.23,lift);
                  falloff = clamp(falloff*(.51+.78*mineral.a+.42*mineral.g),0.,1.)*contact;
                  float age = max(0.,.88-scorchAlpha[i])*16.;
                  float front = 1.-smoothstep(.01,.23,abs(length(stamp)-min(.85,age*2.6)));
                  float coal = 1.-smoothstep(.0,.15,mineral.r);
                  float flash = front*(1.-smoothstep(.06,.45,age));
                  smoulder = max(smoulder,falloff*(flash*1.8+(.09+coal)*exp(-1.9*age)));
                #endif
                charAmount = max(charAmount, scorchAlpha[i] * falloff);
              }
            }
            float brightness = dot(albedo, vec3(.2126, .7152, .0722));
            albedo = mix(albedo, brightness * scorchTone, charAmount);
            emission *= 1.0 - charAmount;
            lamp *= 1.0 - charAmount;
          #endif

          // Hemisphere + directional sun/moon lighting
          float ndotl = max(dot(n, sunDir), 0.0);
          vec3 hemi = mix(hemiGround, hemiSky, n.y * 0.5 + 0.5) * 0.58;
          #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
            ndotl *= mix(.12,1.,sunlight);
            hemi *= mix(vec3(.53,.69,.87),vec3(1.),sunlight);
          #endif
          vec3 irradiance = hemi + sunColor * ndotl * 0.85;
          // Source albedo is display-referred; retain readable stone in moonlit shadow.
          vec3 lit = albedo * sqrt(max(irradiance,vec3(.042,.054,.083))) + emission;
          lit += wet * sunColor * 0.20 * pow(max(dot(reflect(-sunDir,n),view),0.0), 26.0);
          // The source artist painted the light into the glass. Let that paint
          // emit at its own brightness, with a little reflected light on the jamb.
          #ifndef PBR_TILES
            // The original dark roof palette is nearly black; a small cool
            // ambient bounce keeps its painted ribs visible in moonlight.
            float sourceLight = dot(albedo, vec3(.299,.587,.114));
            float darkMaterial = smoothstep(.004,.035,sourceLight) * (1.0-smoothstep(.10,.25,sourceLight));
            lit += sqrt(max(albedo,vec3(0.0))) * vec3(.20,.25,.35) * darkMaterial * sourceShadeStrength;
            float pane = smoothstep(0.25, 0.9, lamp);
            lit = mix(lit, albedo, pane);
            float spill = min(1.0, lamp * 4.0) * (1.0 - pane);
            float stone = 1.0 - smoothstep(.055, .20, albedo.r - albedo.b);
            lit += (vec3(.15, .058, .009) + albedo * vec3(.56, .30, .12)) * spill * stone;
          #endif

          #ifdef DAYLIGHT
            if (natural) {
              float slopeLight = max(0., exposure+dot(n-surfaceNormal,sunDir)*.53) * .75 * sunlight + .25 * ndotl;
              vec3 shade = vec3(.039,.067,.078) + albedo * vec3(.38,.44,.49);
              vec3 sandstone = albedo * vec3(1.38,1.10,.74);
              lit = mix(lit, shade + sandstone * slopeLight, .73);
              lit *= 1. - .38 * charAmount;
            }
            if (masonry && rockProjection < 1.) {
              float raking = max(dot(n, normalize(vec3(sunDir.x,.52,sunDir.z))),0.);
              lit = albedo*(vec3(.70,.76,.85)+vec3(.54,.31,.12)*raking*sunlight);
              lit *= 1. + .36*dot(n-surfaceNormal,vec3(.45,.86,.25));
              lit *= 1. - .33*charAmount;
            }
            if (building) {
              float key = max(0.,dot(n, normalize(vec3(sunDir.x,.55,sunDir.z))))*sunlight;
              vec3 ambient = vec3(.858,.851,.92)*(.92+.08*indirect.r)+vec3(.137,.076,.027)*indirect.g;
              // Soft raking light still catches the sunward edges of
              // stepped facades where the vertex horizon is occluded.
              float side = max(dot(surfaceNormal,normalize(vec3(sunDir.x,.12,sunDir.z))),0.);
              ambient += vec3(.66,.36,.091)*side*side*(.4+.6*sunlight);
              // Low amber light wraps around the sunward edge, picking out
              // the grit in the limewash even under a projecting cornice.
              float skim=pow(1.-min(1.,abs(dot(view,surfaceNormal))),2.);
              float forward=smoothstep(.36,.94,dot(-view,sunDir));
              ambient+=vec3(.83,.41,.106)*forward*skim*(.58+.59*indirect.r);
              lit = albedo*(ambient+vec3(.97,.55,.21)*key);
              lit *= 1.+.57*dot(n-surfaceNormal,vec3(.35,.88,.31))-.48*charAmount;
              float sheen = pow(max(0.,dot(n,normalize(view+sunDir))),28.);
              lit += glaze*(vec3(.053,.11,.13)*max(0.,reflect(-view,n).y)+sunColor*sheen*sunlight*.62);
            }
          #endif
          #ifdef MOONLIT
            lit += albedo * vec3(.12,.17,.34) * pow(ndotl, 3.0) + lamp * vec3(.12,.048,.010);
            #ifdef LIVING_WORLD
              // A cool key and warm bounce preserve the hue of the glass.
              float fill = dot(lit,vec3(.24,.56,.2));
              vec3 slate = vec3(.7,.97,1.14)*fill + vec3(.018,.027,.042);
              lit = mix(lit,slate,.49*(1.-smoothstep(.025,.22,lamp)));
              if(natural) {
                float edge=pow(1.-clamp(dot(n,view),0.,1.),3.);
                float glint=pow(max(0.,dot(n,normalize(view+sunDir))),42.);
                lit+=vec3(.097,.143,.224)*dew*sunlight*(.54*edge+glint);
              }
              if (building) {
                lit = albedo*(vec3(.16,.24,.4)+vec3(.23,.29,.32)*ndotl)+emission;
                lit *= 1.+.46*dot(n-surfaceNormal,vec3(.35,.88,.31))-.37*charAmount;
                lit += glaze*vec3(.05,.14,.22)*pow(max(0.,dot(n,normalize(view+sunDir))),19.);
                lit += lamp*vec3(.28,.12,.023);
                lit += albedo*vec3(.07,.16,.2)*pow(max(surfaceNormal.y,0.),3.);
              }
            #endif
          #endif
          #ifdef WINDOW_LIGHTS
            lit += albedo * windowSpill(vWorldPos,n,view,wet);
          #endif
          #ifdef VOLCANIC_NIGHT
            // Uluth's blue ice is painted onto elevated rock and the waterline.
            // Retain its bright ridges in the same charcoal light as the sea.
            float ice = smoothstep(.02, .13, albedo.b - albedo.r);
            vec3 obsidian = dot(lit, vec3(.2126,.7152,.0722)) * vec3(.43,.48,.56);
            lit = mix(lit, obsidian, ice * .92);
            lit = mix(vec3(dot(lit, vec3(.2126,.7152,.0722))) * vec3(.79,.84,.94), lit, .32);
            lit *= .68;
            lit += albedo * vec3(.045,.068,.102) * (.65 + .35 * n.y * n.y);
            lit += emission * .65 + sunColor * (.08 + .18*wet) * pow(max(dot(n,normalize(view+sunDir)),0.),mix(30.,78.,wet));
            #ifdef LIVING_WORLD
              if(natural) {
                float skim=1.-clamp(dot(n,view),0.,1.);
                float film=clearIce*(.08+.92*skim*skim);
                vec3 sky=mix(vec3(.126,.179,.271),vec3(.659,.244,.143),
                  smoothstep(.23,.965,dot(reflect(-view,n),sunDir)));
                lit+=sky*film;
                lit+=albedo*vec3(.081,.227,.321)*sourceIce*(.5+.55*indirect.r);
              }
            #endif
          #endif

          #ifdef CAVE_LIGHTING
            lit = caveAmbientLight(albedo) + emission;
            #ifdef LIVING_WORLD
              lit *= .64 + .36*indirect.r;
              // Low frequency heat survives in ceiling crevices between
              // direct highlights. The moving key below still tests visibility.
              float heat = indirect.b * (1.-smoothstep(3.,34.,h));
              lit += (.19+albedo)*vec3(.53,.115,.031)*heat*(1.-.42*n.y);
              float collar = 1.-smoothstep(.3,3.6,h+1.7*(mineral.a-.5)+1.2*(strataField.b-.5));
              float crust = (1.-smoothstep(.015,.16,mineral.r)) * (1.-smoothstep(16.,61.,dist));
              float varnish = caveWetness(4.*inland,h) * (.4+.6*strataField.b);
              lit *= 1.-.43*collar-.17*crust-.13*varnish;
              float grazing = 1.-clamp(dot(n,view),0.,1.);
              vec3 glint = mix(vec3(.048,.10,.18),vec3(.52,.123,.032),heat);
              lit += glint * grazing*grazing * varnish * (.24+.85*mineral.g) * (1.-crust);
              if (natural) {
                float gleam = pow(max(0.,dot(n,normalize(view+vec3(.24,.84,.38)))),14.);
                float nearby=1.-smoothstep(3.,26.,dist);
                float pearls=smoothstep(.59,.74,mineral.a+.18*(mineral.g-.5));
                float sparkle=nearby*film*pearls*pow(max(0.,dot(n,view)),5.);
                lit+=vec3(.92,.798,.539)*sparkle*.31;
                lit+=vec3(.16,.225,.26)*mica*(.46*gleam+.15*grazing);
                lit*=.87+.24*mica+.54*dot(n-surfaceNormal,vec3(.36,.8,.22));
              }
            #endif
            lit += carpetGlow(eye-vWorldPos, n, albedo);
            lit += lavaBounce(vWorldPos, n, surfaceNormal, albedo, 4.0 * inland);
            #ifdef LIVING_WORLD
              vec3 colonies=colonyLight(vWorldPos,n,surfaceNormal,albedo,dp1,dp2,lit);
              lit+=colonies;
              // Trace hyphae only where the living colony actually reaches
              // damp stone. Light goes out along with the parent mushroom.
              float veins=1.-smoothstep(.013,.093,abs(mineral.g+.26*strataField.b-.68));
              float filament=veins*varnish*(1.-smoothstep(11.,36.,dist));
              lit+=colonies*vec3(.51,.83,.72)*filament;
              lit+=vec3(.057,.18,.23)*filament*min(1.,length(colonies)*3.);
            #endif
            lit += caveSpells(vWorldPos, n, surfaceNormal, view, albedo, caveWetness(4.0 * inland, h));
          #else
          #ifdef LIVING_WORLD
            float receive = 1.-smoothstep(.08,.52,lamp);
            vec3 reflectedFill = vec3(.24,.15,.079)*indirect.g + vec3(.039,.133,.17)*indirect.b;
            #ifdef MOONLIT
              reflectedFill *= vec3(.22,.38,.58);
              reflectedFill += vec3(.65,.235,.046)*indirect.a;
            #endif
            lit *= 1.-vec3(.58,.50,.39)*(1.-indirect.r)*receive*(1.-.55*ndotl);
            lit += (.18+albedo)*reflectedFill*receive;
            #ifdef DAYLIGHT
              // Project the same caustics a short distance up the actual
              // shore, strongest beneath an overhang and broken by rock.
              float shoreGlow = (1.-smoothstep(0.,4.8,h)) * (1.-smoothstep(.0,1.9,inland)) *
                                (1.-smoothstep(28.,94.,dist));
              if (shoreGlow>.01) {
                float wave=causticLace(wp+h*vec2(.62,.35),dp1.xz,dp2.xz,weatherTime);
                lit+=vec3(.17,.34,.27)*wave*shoreGlow*(.74-.4*surfaceNormal.y)*(.55+.45*indirect.r);
                if (natural && h<1.2) {
                  // The last sheet of water drains through the shingle.
                  // Modulate the damp sheen without expanding the water mask.
                  float line=.26+.31*swash(wp,weatherTime);
                  float film=1.-smoothstep(.05,.46,h-line+inland*.61+.23*(mineral.a-.5));
                  float graze=1.-smoothstep(.22,.89,dot(view,surfaceNormal));
                  lit=mix(lit,lit*vec3(.55,.89,.84)+vec3(.029,.087,.083),film);
                  lit+=film*(vec3(.14,.19,.22)*graze+wave*vec3(.13,.23,.18));
                }
              }
            #endif
          #endif
          // Dynamic spell point lights
          int count = min(activeLights, highQuality > 0.5 ? ${MAX_SPELL_LIGHTS} : 4);
          for (int i = 0; i < ${MAX_SPELL_LIGHTS}; i++) {
            if (i >= count) break;
            vec3 lc = spellLightColor[i];
            vec3 toLight = spellLightPos[i] - vWorldPos;
            float d2 = dot(toLight, toLight) + 1.5;
            float atten = 1.0 / (1.0 + d2 * 0.005);
            float diff = max(dot(n, normalize(toLight)), 0.0);
            lit += albedo * lc * diff * atten * 1.45;
          }

          #endif
          #ifdef LIVING_WORLD
            #ifndef CAVE_LIGHTING
              vec4 root = texture2D(contacts,vMapUv);
              if(root.a>.99 && natural) {
                int lane=int(floor(root.r*255.+.5));
                vec2 q=fract(wp*.25)*4.-2.;
                float x=clamp(q.x,(lane&2)!=0 ? -2. : 0.,(lane&1)!=0 ? 2. : 0.);
                float z=clamp(q.y,(lane&8)!=0 ? -2. : 0.,(lane&4)!=0 ? 2. : 0.);
                float d=min(length(q-vec2(x,0.)),length(q-vec2(0.,z)));
                float worn=1.-smoothstep(.26,.94,d+.45*(mineral.a-.5)+.24*(mineral.r-.5));
                vec3 clay=vec3(1.28,1.04,.78)*dot(lit,vec3(.28,.59,.13));
                lit=mix(lit,clay*(.94+.47*mineral.b),worn*(1.-smoothstep(37.,59.,dist)));
              }
              vec2 offset = (fract(wp*.25)-root.rg)*4.;
              float size = root.b * (1.-smoothstep(61.,99.,dist));
              float shade = 1.-smoothstep(.01,.04+size*size*3.6,dot(offset,offset));
              float core=shade*shade;
              float skirt=(1.-smoothstep(.0,.02+3.96*size*size,dot(offset,offset)))*.22;
              lit *= 1.-root.a*(.75*shade+.37*core+skirt)*min(1.,size*9.)*contactStrength;
            #endif
            // Newly fractured stone and ground retain heat in the pits.
            lit += vec3(1.,.227,.028)*smoulder;
            lit += vec3(.36,.091,.012)*smoulder*smoulder*
                   (1.-smoothstep(.07,.41,mineral.b))*charAmount;
          #endif
          #ifdef CAVE_LIGHTING
            float fog = 1.0 - caveTransmittance(dist * fogDensity);
          #else
            float fog = 1.0 - exp(-pow(dist * fogDensity, 2.0));
          #endif
          #ifdef DAYLIGHT
            // Cool distant ridges with warm haze along the solar bearing.
            float facingSun = smoothstep(.35,.97,dot(-view,sunDir));
            lit = mix(lit, vec3(.115,.206,.266) + lit*.43, smoothstep(64.,255.,dist)*.81);
            lit = mix(lit, mix(fogColor, vec3(.97,.635,.365), facingSun), fog * .91);
          #else
            lit = mix(lit, fogColor, clamp(fog, 0.0, 1.0));
          #endif
          float lowMist = mistStrength * (1.0 - smoothstep(1.0, 18.0, h)) * (1.0 - exp(-dist * .018)) * .20;
          #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
            if (lowMist>.001) {
              float veil = driftingMist(wp,weatherTime);
              float hollow=smoothstep(.34,.83,basin.b+.31*basin.r+.24*(1.-indirect.r));
              float layer=1.-smoothstep(2.,13.,h+4.*(veil-.5));
              lowMist *= .51 + veil*(1.26+.83*indirect.b);
              lowMist += mistStrength*layer*hollow*veil*(.075+.11*cloudShade)*smoothstep(6.,49.,dist);
              // The lit rim of a moving bank picks out damp valley air.
              lit+=sunColor*lowMist*cloudShade*(1.-cloudShade)*.43*sunlight;
            }
          #endif
          lit = mix(lit, fogColor, lowMist);
          float shaft = pow(max(dot(normalize(vWorldPos-eye), sunDir),0.0), 32.0) * (1.0-exp(-dist*.01));
          lit += sunColor * shaft * shaftStrength * .045;
          if(stormShadow.w>0.){
            vec2 d=mod(vWorldPos.xz-stormShadow.xz+512.,1024.)-512.;
            vec2 lean=1.9*sunDir.xz;
            lit*=1.-.31*stormShadow.w*(1.-smoothstep(1.,7.5,length(d+lean)));
          }
          gl_FragColor = vec4(lit, 1.0);
        }`,
    });

    for (let cz = 0; cz < CHUNKS_PER_SIDE; cz++) {
      for (let cx = 0; cx < CHUNKS_PER_SIDE; cx++) {
        const mesh = new THREE.Mesh(new THREE.BufferGeometry(), this.material);
        mesh.frustumCulled = true;
        this.bindDamageMask(mesh, cz * CHUNKS_PER_SIDE + cx);
        this.group.add(mesh);
        this.chunks.push({ mesh, cx, cz });
      }
    }
  }

  private scorchGrid?: ScorchGrid;
  private scorch?: ReturnType<TributeVfx['getScorchUniforms']>;

  bindWorldLayers(shore: THREE.DataTexture, scorch: ReturnType<TributeVfx['getScorchUniforms']>): void {
    this.material.uniforms.shoreMap!.value = shore;
    Object.assign(this.material.uniforms, scorch);
    if (this.material.defines.LIVING_WORLD) {
      this.scorchGrid ??= new ScorchGrid();
      this.scorch=scorch;
      this.material.uniforms.scorchGrid={value:this.scorchGrid.texture};
    }
    this.material.defines.SCORCH_CAPACITY = scorch.scorchRadii.value.length;
    if (this.material.defines.LIVING_WORLD && !this.openMaterial) {
      this.openMaterial=new THREE.ShaderMaterial({
        uniforms:this.material.uniforms,
        defines:{...this.material.defines,OPEN_TERRAIN:1},
        side:this.material.side,vertexShader:this.material.vertexShader,fragmentShader:this.material.fragmentShader,
      });
    }
    this.material.needsUpdate = true;
  }

  clearScorch(): void {
    const count = this.material.uniforms.scorchCount;
    if (count) count.value = 0;
  }

  // Keep the hot scan independent of the occasional expensive edit. A
  // 16-bit address covers the whole torus, including the wrapped corner.
  private changes(p: TerrainPlanes, old: TerrainPlanes): number {
    let count = 0;
    // Published planes are generally aligned. Reject four unchanged samples
    // per load, still accepting unaligned subviews from custom worlds.
    const word = (a: Uint8Array) => a.byteOffset % 4 ? null :
      new Uint32Array(a.buffer, a.byteOffset, SIDE * SIDE / 4);
    const h=word(p.heights), t=word(p.types), a=word(p.angles), r=word(p.secondary);
    const oh=word(old.heights)!, ot=word(old.types)!, oa=word(old.angles)!, or=word(old.secondary)!;
    for (let k=0;k<SIDE*SIDE/4;k++) {
      if (h && t && a && r && h[k]===oh[k] && t[k]===ot[k] && a[k]===oa[k] && r[k]===or[k]) continue;
      for (let i=k*4;i<k*4+4;i++) {
        if (p.heights[i]!==old.heights[i] || p.types[i]!==old.types[i] ||
            p.angles[i]!==old.angles[i] || p.secondary[i]!==old.secondary[i]) this.changedCells[count++]=i;
      }
    }
    return count;
  }

  updatePlanes(planes: TerrainPlanes): void {
    // Terrain revisions include construction. Scorch comes from world impact effects.
    const old = this.lastPlanes;
    const firstLoad = !old;
    const count = old ? this.changes(planes, old) : SIDE * SIDE;
    let cellsDirty = firstLoad, heightDirty = firstLoad, waterDirty = firstLoad, shadeDirty = firstLoad;
    let ceilingDirty = firstLoad;
    const ceilings = this.cave ? new Uint8Array(this.chunks.length) : undefined;
    const cells = this.cellData;
    const dirty = new Uint8Array(this.chunks.length);
    if (firstLoad) dirty.fill(1);
    for (let i = 0; !shadeDirty && i < SIDE * SIDE; i++) {
      shadeDirty = this.shadeData[i] !== planes.shades[i];
    }
    if (shadeDirty) this.shadeData.set(planes.shades);
    for (let j = 0; j < count; j++) {
      const i = firstLoad ? j : this.changedCells[j]!;
      const h = planes.heights[i]!;
      const roofChanged = !firstLoad && old.secondary[i] !== planes.secondary[i];
      const moved = this.heightData[i] !== h;
      const repainted = firstLoad || old.types[i] !== planes.types[i] || old.angles[i] !== planes.angles[i];
      if (moved) {
        heightDirty = true;
        this.heightData[i] = h;
        if (!firstLoad) {
          // Four surrounding cells plus their column walls, including wrap.
          const x = i & 255, z = i >> 8;
          for (let dz = -2; dz <= 1; dz++) for (let dx = -2; dx <= 1; dx++) dirty[chunkAt(x+dx, z+dz)] = 1;
          // Central differences use only the four axial neighbours.
          if (this.normals) {
            this.normalAt(planes.heights, this.normals, x-1, z);
            this.normalAt(planes.heights, this.normals, x+1, z);
            this.normalAt(planes.heights, this.normals, x, z-1);
            this.normalAt(planes.heights, this.normals, x, z+1);
          }
        }
      } else if (repainted) dirty[chunkAt(i & 255, i >> 8)] = 1;
      // In a cavern angle bit 3 marks solid floor-to-roof cells. Lava
      // channels occupy the low, liquid-painted parts of the floor.
      const isWater = this.cave ? h === 0 && !!this.waterTypes[planes.types[i]!] :
        sourceWaterAt(planes, i, this.waterTypes);
      const water = isWater ? 255 : 0;
      const tile = planes.types[i]!, orientation = (planes.angles[i]! >> 4) & 7;
      if (cells[2 * i] !== tile || cells[2 * i + 1] !== orientation) {
        cellsDirty = true;
        // Tile and orientation belong to a single cell, including its roof UVs.
        if (ceilings) ceilings[chunkAt(i & 255, i >> 8)] = 1;
      }
      if (roofChanged) {
        ceilingDirty = true;
        if (ceilings) {
          // A roof vertex belongs to four cells. Their triangle normals are
          // local to each face, so no other chunks need to be regenerated.
          const x = i & 255, z = i >> 8;
          ceilings[chunkAt(x, z)] = ceilings[chunkAt(x - 1, z)] = 1;
          ceilings[chunkAt(x, z - 1)] = ceilings[chunkAt(x - 1, z - 1)] = 1;
        }
      }
      cells[2 * i] = tile;
      cells[2 * i + 1] = orientation;
      if (this.architecture && !firstLoad && (old.heights[i] !== h || old.types[i] !== tile ||
          ((old.angles[i]! >> 4) & 7) !== orientation)) this.architecture.change(i, old, planes);
      if (this.light && !firstLoad && (old.heights[i] !== h || old.types[i] !== tile ||
          this.waterData[i] !== water || (this.cave && roofChanged))) {
        this.light.invalidate(i);
        this.runoff?.invalidate(i);
      }
      if (this.waterData[i] !== water) waterDirty = true;
      this.waterData[i] = water;
    }
    if(old && heightDirty)this.onDeform?.(old,planes,this.changedCells,count);
    this.light?.update(planes, this.waterData);
    this.runoff?.update(planes,this.waterData);
    if (heightDirty) this.heightTexture.needsUpdate = true;
    if (shadeDirty) this.shadeTexture.needsUpdate = true;
    if (cellsDirty) this.waterCells.needsUpdate = true;
    if (waterDirty) this.waterMask.needsUpdate = true;

    if (this.normals && firstLoad) {
      for (let i = 0; i < SIDE * SIDE; i++) this.normalAt(planes.heights, this.normals, i & 255, i >> 8);
    }
    this.updateChunks(planes, dirty);
    // Snapshot mutable publication buffers only after all consumers have
    // compared old and new. Reuse their storage on subsequent revisions.
    if (old) {
      old.heights.set(planes.heights);
      old.types.set(planes.types);
      old.angles.set(planes.angles);
      if (ceilingDirty) old.secondary.set(planes.secondary);
      old.shades = planes.shades;
    } else {
      this.lastPlanes = { ...planes, heights: planes.heights.slice(), types: planes.types.slice(),
        angles: planes.angles.slice(), secondary: planes.secondary.slice() };
    }
    if ((heightDirty || ceilingDirty) && this.damageProjection) this.refreshVoxelDamage();
    if(count || ceilingDirty) this.talus?.invalidate();
    if (ceilings && (ceilingDirty || cellsDirty)) this.updateCaveCeilings(ceilings);
  }

  private buildWaterTypes(manifest: WorldAssetManifest, blob: Uint8Array): Uint8Array {
    const { count, width, height, indices } = manifest.terrain;
    if (width !== 32 || height !== 32 || count !== 152) throw new Error('Unsupported source terrain atlas');
    const tiles = assetBytes(blob, indices, count * 1024), atlas = new Uint8Array(256 * 608);
    for (let tile = 0; tile < count; tile++) for (let row = 0; row < 32; row++)
      atlas.set(tiles.subarray(tile * 1024 + row * 32, tile * 1024 + row * 32 + 32),
        (Math.floor(tile / 8) * 32 + row) * 256 + (tile % 8) * 32);
    return sourceWaterTypes(atlas, count);
  }

  setMaterials(pbr: TerrainPbrLayers): void {
    if (pbr.tileCount !== this.sourceTerrain.count) throw new Error('Terrain bank does not match the mission');
    const replace = (key: string, bytes?: Uint8Array) => {
      if (!bytes) return;
      const uniform = this.material.uniforms[key]!;
      const previous: THREE.DataArrayTexture = uniform.value;
      uniform.value = tileArray(bytes, pbr, previous.anisotropy);
      previous.dispose();
    };
    replace('albedoTiles', pbr.albedoRgba);
    replace('normalTiles', pbr.normalHeightRgba);
    replace('emissiveTiles', pbr.emissiveRgba);
  }

  private buildTileAtlas(manifest: WorldAssetManifest, blob: Uint8Array, buildSourceAtlas: boolean) {
    const terrain = manifest.terrain;
    if (terrain.width !== 32 || terrain.height !== 32 || terrain.count < 1 || terrain.uv_groups.length !== 8)
      throw new Error('Unsupported source terrain atlas');
    const tiles = assetBytes(blob, terrain.indices, terrain.count * 32 * 32);
    const palette = assetBytes(blob, manifest.palette.rgb8, 256 * 3);
    let texture: THREE.DataTexture | null = null, properties: THREE.DataTexture | null = null;
    if (buildSourceAtlas) {
      const { data, surface, width, height } = sourceMaterialAtlas(tiles, palette, terrain.count);
      texture = new THREE.DataTexture(data, width, height, THREE.RGBAFormat);
      texture.minFilter = THREE.LinearMipmapLinearFilter; texture.magFilter = THREE.LinearFilter;
      texture.generateMipmaps = true;
      texture.needsUpdate = true;
      properties = new THREE.DataTexture(surface, width, height, THREE.RGBAFormat);
      properties.minFilter = properties.magFilter = THREE.NearestFilter; properties.needsUpdate = true;
    }
    const lut = new THREE.DataTexture(assetBytes(blob, manifest.palette.shade_lut, 65536), 256, 256, THREE.RedFormat);
    lut.minFilter = lut.magFilter = THREE.NearestFilter; lut.needsUpdate = true;
    const rgba = new Uint8Array(1024);
    for (let i = 0; i < 256; i++) { rgba.set(palette.subarray(i * 3, i * 3 + 3), i * 4); rgba[i * 4 + 3] = 255; }
    const colors = new THREE.DataTexture(rgba, 256, 1, THREE.RGBAFormat);
    colors.minFilter = colors.magFilter = THREE.NearestFilter; colors.needsUpdate = true;
    const basePalette = new THREE.DataTexture(rgba.slice(), 256, 1, THREE.RGBAFormat);
    basePalette.minFilter = basePalette.magFilter = THREE.NearestFilter; basePalette.needsUpdate = true;
    this.sourcePalette = colors;
    let neutral = 0, best = Infinity;
    for (let i = 0; i < 256; i++) {
      const distance = (palette[i*3]! - 128)**2 + (palette[i*3+1]! - 128)**2 + (palette[i*3+2]! - 128)**2;
      if (distance < best) { best = distance; neutral = i; }
    }
    return { color: texture, surface: properties, lut, palette: colors, basePalette, neutralIndex: (neutral + 0.5) / 256 };
  }

  /** Follow the same live palette publication as the original world renderer. */
  setSourcePalette(palette: Uint8Array): void {
    if (!this.sourcePalette) return;
    if (palette.length !== 256 * 3) throw new Error('Invalid native terrain palette');
    const rgba = this.sourcePalette.image.data as Uint8Array;
    let changed = false;
    for (let i = 0; i < 256; i++) for (let c = 0; c < 3; c++) {
      const value = palette[i * 3 + c]!;
      if (rgba[i * 4 + c] !== value) { rgba[i * 4 + c] = value; changed = true; }
    }
    if (changed) this.sourcePalette.needsUpdate = true;
  }

  private updateChunks(planes: TerrainPlanes, dirty?: Uint8Array): void {
    for (let i = 0; i < this.chunks.length; i++) if (!dirty || dirty[i]) this.rebuildChunk(i, planes);
  }

  /** Keep the authored shell; mask only actual removed cells near its surface. */
  setVoxelDamage(projection: VoxelProjection | null): void {
    const identity = projection ? `${projection.world_generation}:${projection.revision}:${projection.content_hash}` : '';
    if (identity === this.damageIdentity && (!!this.damageProjection === !!projection)) return;
    this.damageIdentity = identity;
    this.damageProjection = projection;
    this.refreshVoxelDamage();
  }

  private refreshVoxelDamage(): void {
    const masks = this.lastPlanes ? voxelDamageMasks(this.damageProjection, this.lastPlanes) : new Map<number, VoxelDamageMask>();
    for (const [id, entry] of this.damageMasks) {
      if (masks.has(id)) continue;
      entry.texture.dispose();
      this.damageMasks.delete(id);
    }
    for (const [id, mask] of masks) {
      const existing = this.damageMasks.get(id);
      if (existing) {
        if (mask.data.some((value, i) => value !== existing.mask.data[i])) {
          existing.mask.data.set(mask.data);
          existing.texture.needsUpdate = true;
        }
      } else {
        const texture = new THREE.DataTexture(mask.data, DAMAGE_GRID, DAMAGE_GRID, THREE.RedFormat);
        texture.minFilter = texture.magFilter = THREE.NearestFilter;
        texture.needsUpdate = true;
        this.damageMasks.set(id, { mask, texture });
      }
    }
    this.selectDamageMask(this.damageMasks.keys().next().value);
  }

  private bindDamageMask(mesh: THREE.Mesh, id: number): void {
    mesh.onBeforeRender = () => this.selectDamageMask(id);
  }

  private selectDamageMask(id?: number): void {
    const entry = id === undefined ? undefined : this.damageMasks.get(id);
    if (this.material.uniforms.damageMap!.value === (entry?.texture ?? this.noDamage)) return;
    this.material.uniforms.damageMap!.value = entry?.texture ?? this.noDamage;
    this.material.uniforms.damagePresent!.value = !!entry;
    if (entry) this.material.uniforms.damageCenter!.value.set(entry.mask.centerX, entry.mask.centerZ);
    this.material.uniformsNeedUpdate = true;
    if(this.openMaterial) this.openMaterial.uniformsNeedUpdate=true;
  }

  private updateCaveCeilings(dirty: Uint8Array): void {
    if (!this.cave || !this.lastPlanes) return;
    // The published cave shell supplies the rock roof in every visual mode.
    const planes = { ...this.lastPlanes, heights: this.lastPlanes.secondary };
    for (const chunk of this.chunks) {
      const index = chunk.cz * CHUNKS_PER_SIDE + chunk.cx;
      if (chunk.ceiling && !dirty[index]) continue;
      const data = sourceChunkData(chunk.cx, chunk.cz, planes, this.sourceTerrain, null, PROJECTED_ROCK);
      for (let i = 0; i < data.normals.length; i++) data.normals[i] = -data.normals[i]!;
      for (let i = 0; i < data.indices.length; i += 3) {
        [data.indices[i + 1], data.indices[i + 2]] = [data.indices[i + 2]!, data.indices[i + 1]!];
      }
      const geometry = this.nativeGeometry(data);
      if (chunk.ceiling) {
        chunk.ceiling.geometry.dispose();
        chunk.ceiling.geometry = geometry;
      } else {
        const ceiling = new THREE.Mesh(geometry, this.material);
        this.bindDamageMask(ceiling, CEILING_MASK_OFFSET + index);
        this.group.add(ceiling);
        chunk.ceiling = ceiling;
      }
    }
  }

  /** Render exposed native cavity walls with the source terrain material. */
  buildNativeInterior(volume: Volume, removed: Cell[], faces: { positions: number[]; normals: number[] }):
    { geometry: THREE.BufferGeometry; material: THREE.Material } | null {
    if (!this.lastPlanes) return null;
    const ceiling = volume.kind === 3;
    const planes = ceiling ? { ...this.lastPlanes, heights: this.lastPlanes.secondary } : this.lastPlanes;
    const kind = volume.kind === 0 || volume.kind === 2 || ceiling ? 0 : 1;
    const data = nativeTerrainData({ ...volume, kind }, removed, planes, this.sourceTerrain, faces, true);
    if (!data) return null;
    const geometry = this.nativeGeometry(data);
    if (!this.interiorMaterial) this.interiorMaterial = new THREE.ShaderMaterial({
      defines: this.material.defines,
      uniforms: { ...this.material.uniforms, damageMaskEnabled: { value: false } },
      vertexShader: this.material.vertexShader, fragmentShader: this.material.fragmentShader,
    });
    return { geometry, material: this.interiorMaterial };
  }

  // Building tiles retain their source triangles even in the relief mesh.
  // Each triangle has separate vertices. Its two UV axes follow the two
  // perpendicular cell edges, including rotated and mirrored atlas tiles.
  private bindWallAxes(geometry: THREE.BufferGeometry): void {
    if (this.cave || !this.normals || geometry.hasAttribute('wallAxes')) return;
    const position = geometry.getAttribute('position'), uv = geometry.getAttribute('tileUv');
    const index = geometry.getIndex()!;
    const axes = new Float32Array(position.count * 4);
    const rows = Math.ceil(this.sourceTerrain.count / 16);
    for (let i = 0; i < index.count; i += 3) {
      const a = index.getX(i);
      const tile = Math.floor(uv.getX(a) * 16) + Math.floor(uv.getY(a) * rows) * 16;
      if ((tile < 21 || tile > 27) && !wallDamage(tile)) continue;
      for (let edge = 0; edge < 3; edge++) {
        const b = index.getX(i + edge), c = index.getX(i + (edge + 1) % 3);
        const u = uv.getX(c) - uv.getX(b), v = uv.getY(c) - uv.getY(b);
        if ((u === 0) === (v === 0)) continue;
        const x = position.getX(c) - position.getX(b), z = position.getZ(c) - position.getZ(b);
        const length = Math.hypot(x, position.getY(c) - position.getY(b), z);
        if (!length) continue;
        const scale = Math.sign(u || v) / length;
        for (let j = 0; j < 3; j++) {
          const at = index.getX(i + j) * 4 + (u ? 0 : 2);
          axes[at] = x * scale;
          axes[at + 1] = z * scale;
        }
      }
    }
    geometry.setAttribute('wallAxes', new THREE.BufferAttribute(axes, 4));
  }

  private nativeGeometry(data: ReturnType<typeof voxelChunkData | typeof smoothChunk>, walls = true): THREE.BufferGeometry {
    const geometry = new THREE.BufferGeometry();
    const attribute=(values:number[]|Float32Array,size:number)=>new THREE.BufferAttribute(
      values instanceof Float32Array ? values : new Float32Array(values),size);
    geometry.setAttribute('position', attribute(data.positions, 3));
    geometry.setAttribute('normal', attribute(data.normals, 3));
    geometry.setAttribute('mapUv', attribute(data.mapUvs, 2));
    geometry.setAttribute('tileUv', attribute(data.tileUvs, 2));
    geometry.setAttribute('rock', attribute(data.rock, 1));
    if(this.normals) geometry.setAttribute('crag',new THREE.BufferAttribute(new Float32Array(data.rock.length),1));
    geometry.setIndex(data.indices instanceof Uint16Array ? new THREE.BufferAttribute(data.indices,1) : data.indices);
    if (walls) this.bindWallAxes(geometry);
    geometry.computeBoundingSphere();
    return geometry;
  }

  /** The material is shared with this terrain and remains owned by TributeTerrain. */
  buildNativePatch(volume: Volume, removed: Cell[]): { geometry: THREE.BufferGeometry; material: THREE.Material } | null {
    if (!this.lastPlanes) return null;
    const data = nativeTerrainData(volume, removed, this.lastPlanes, this.sourceTerrain);
    if (!data) return null;
    return { geometry: this.nativeGeometry(data), material: this.material };
  }

  /** Expose the native destructible patch in place of the decorative surface. */
  setPatch(bounds: TerrainPatchBounds | null): void {
    if (bounds && (![bounds.minX, bounds.maxX, bounds.minZ, bounds.maxZ].every(Number.isFinite) ||
      bounds.maxX <= bounds.minX || bounds.maxZ <= bounds.minZ || bounds.maxX - bounds.minX > 1024 ||
      bounds.maxZ - bounds.minZ > 1024 || [bounds.minX, bounds.maxX, bounds.minZ, bounds.maxZ].some(n => n % 2 !== 0)))
      throw new Error('Terrain patch bounds must align to two-unit columns and fit the world');
    const old = this.patch;
    if ((!old && !bounds) || (old && bounds && old.minX === bounds.minX && old.maxX === bounds.maxX &&
      old.minZ === bounds.minZ && old.maxZ === bounds.maxZ)) return;
    this.patch = bounds ? { ...bounds } : null;
    if (!this.lastPlanes) return;
    const dirty = new Uint8Array(this.chunks.length);
    for (let z = 0; z < 512; z++) for (let x = 0; x < 512; x++) {
      const wx = x * 2 + 1, wz = z * 2 + 1;
      if (inTerrainPatch(wx, wz, old) === inTerrainPatch(wx, wz, this.patch)) continue;
      for (const [dx, dz] of [[0,0],[-1,0],[1,0],[0,-1],[0,1]]) {
        const cx = ((x + dx! + 512) % 512) >> 5, cz = ((z + dz! + 512) % 512) >> 5;
        dirty[cz * CHUNKS_PER_SIDE + cx] = 1;
      }
    }
    for (let i = 0; i < this.chunks.length; i++) if (dirty[i]) this.rebuildChunk(i, this.lastPlanes);
  }

  // Keep at most four nearby chunks ready for abrupt masonry loss. A
  // prepared buffer is not displayed until an edit actually needs it.
  private retainedCount=0;
  private revised=false;
  private candidate?:TerrainChunk;

  // The outdoor renderer calls this after submitting the visible frame.
  // WebGL keeps using its compact path, including on an early impact.
  prepareRelief():THREE.BufferGeometry|undefined {
    const chunk=this.candidate;
    this.candidate=undefined;
    if(!chunk||!this.lastPlanes)return;
    if(!chunk.retained){
      chunk.retained=new ReliefBuffer();
      this.retainedCount++;
    }
    cragGeometry(chunk.farGeometry!,chunk.cx,chunk.cz,this.lastPlanes,false,this.rockRelief,
      chunk.reliefFocus,chunk.retained);
    return chunk.retained.geometry;
  }

  private retireRelief(chunk:TerrainChunk){
    if(!chunk.retained)return;
    chunk.retained.geometry.dispose();
    chunk.retained=undefined;
    this.retainedCount--;
  }

  private rebuildChunk(i: number, planes: TerrainPlanes): void {
    const chunk = this.chunks[i]!, terrain = this.sourceTerrain;
    this.revised=true;
    const keep=!!this.normals&&!this.patch&&!this.cave;
    const spare=chunk.retained?.geometry;
    if(chunk.retained&&(!keep||!chunk.retained.ready))this.retireRelief(chunk);
    chunk.hasRoof=false;
    if(keep)for(let row=0;row<16&&!chunk.hasRoof;row++){
      const start=(chunk.cz*16+row)*SIDE+chunk.cx*16;
      for(let at=start;at<start+16;at++)if(planes.types[at]===21||planes.types[at]===22){
        chunk.hasRoof=true;break;
      }
    }
    // A full smooth chunk always has exactly six vertices per cell.
    const source = this.normals && !this.patch ? smoothChunk(chunk.cx,chunk.cz,planes,terrain,this.normals) :
      sourceChunkData(chunk.cx, chunk.cz, planes, terrain, this.patch, 0, this.normals);
    chunk.surface=this.openMaterial && !this.patch && openTerrain(planes.types,chunk.cx,chunk.cz)
      ? this.openMaterial : this.material;
    chunk.mesh.material=chunk.surface;
    chunk.groups=undefined;
    const far = this.nativeGeometry(source, chunk.surface !== this.openMaterial);
    // Only a patch cutout needs a distinct close-range column mesh.
    const near = this.patch ? this.nativeGeometry(voxelChunkData(chunk.cx, chunk.cz, planes, terrain,
      this.patch, this.seamsEnabled)) : far;
    const oldNear = chunk.nearGeometry, oldFar = chunk.farGeometry, oldDisplayed = chunk.mesh.geometry;
    chunk.edited=!!oldFar;
    chunk.reliefFocus=undefined;
    chunk.nearGeometry = near; chunk.farGeometry = far; chunk.reliefReady=false;
    chunk.mesh.geometry = chunk.near === false ? far : near;
    if (oldNear && oldNear!==spare) oldNear.dispose();
    if (oldFar && oldFar !== oldNear) oldFar.dispose();
    if (!oldNear && !oldFar) oldDisplayed.dispose();
  }

  private normalAt(heights: Uint8Array, normals: Float32Array, x: number, z: number): void {
    const row = (z & 255) * SIDE, col = x & 255;
    const dx = (heights[row + ((x+1) & 255)]! - heights[row + ((x-1) & 255)]!) * .5;
    const dz = (heights[((z+1) & 255) * SIDE + col]! - heights[((z-1) & 255) * SIDE + col]!) * .5;
    const inv = 1 / Math.hypot(dx, CELL * 2, dz);
    const out = (row + col) * 3;
    normals[out] = -dx * inv;
    normals[out + 1] = CELL * 2 * inv;
    normals[out + 2] = -dz * inv;
  }

  releaseChunkBuffers(): void {
    this.candidate=undefined;
    for (const chunk of this.chunks) {
      if (chunk.nearGeometry!==chunk.retained?.geometry) chunk.nearGeometry?.dispose();
      this.retireRelief(chunk);
      if (chunk.farGeometry !== chunk.nearGeometry) chunk.farGeometry?.dispose();
      if (!chunk.nearGeometry && !chunk.farGeometry) chunk.mesh.geometry.dispose();
      chunk.ceiling?.geometry.dispose();
    }
  }

  dispose(): void {
    this.releaseChunkBuffers();
    this.material.uniforms.albedoTiles?.value?.dispose();
    this.material.uniforms.normalTiles?.value?.dispose();
    this.material.uniforms.emissiveTiles?.value?.dispose();
    this.material.uniforms.tileAtlas?.value?.dispose();
    this.material.uniforms.surfaceAtlas?.value?.dispose();
    this.material.uniforms.sourceLut?.value?.dispose();
    this.material.uniforms.sourcePalette?.value?.dispose();
    this.material.uniforms.basePalette?.value?.dispose();
    this.material.uniforms.landscape?.value?.dispose();
    this.material.uniforms.facadePaint?.value?.dispose();
    this.material.uniforms.facadeRelief?.value?.dispose();
    this.talus?.dispose();
    this.architecture?.dispose();
    this.erosion.dispose();
    this.shadeTexture.dispose();
    this.material.dispose();
    this.openMaterial?.dispose();
    this.interiorMaterial?.dispose();
    for (const { texture } of this.damageMasks.values()) texture.dispose();
    this.noDamage.dispose();
    this.light?.texture.dispose();
    this.runoff?.dispose();
    this.heightTexture.dispose();
    this.waterMask.dispose();
    this.waterCells.dispose();
    this.waterCoverage.dispose();
    this.material.uniforms.scorchFalloff!.value.dispose();
    this.scorchGrid?.texture.dispose();
  }

  update(
    dt: number,
    eye: THREE.Vector3,
    palette: BiomePalette,
    quality: QualityTier,
    seconds = 0,
  ): void {
    if (this.lastPlanes) {
      this.talus?.update(this.lastPlanes,this.waterData,eye);
      this.architecture?.update(dt,eye,this.lastPlanes);
    }
    if (this.scorchGrid && this.scorch) {
      const s=this.scorch;
      this.scorchGrid.update(s.scorchCount.value,s.scorchCenters.value,s.scorchRadii.value);
    }
    this.material.uniforms.weatherTime!.value = seconds;
    let prepare:TerrainChunk|undefined,closest=Infinity;
    const quiet=!this.revised&&dt>0&&dt<.026;
    this.revised=false;
    for (const chunk of this.chunks) {
      const wx = chunk.cx * CHUNK * CELL;
      const wz = chunk.cz * CHUNK * CELL;
      const halfSpan = (CHUNK * CELL) * 0.5;
      const dx = wrappedDelta(wx + halfSpan, eye.x), dz = wrappedDelta(wz + halfSpan, eye.z);
      chunk.mesh.position.set(eye.x + dx - halfSpan, 0, eye.z + dz - halfSpan);
      if (chunk.ceiling) {
        chunk.ceiling.position.copy(chunk.mesh.position);
        chunk.ceiling.visible = true;
      }
      if (chunk.nearGeometry && chunk.farGeometry) {
        const distance = Math.hypot(dx, dz);
        chunk.mesh.visible = this.cave || !!this.normals || distance < 430;
        const relief=!!this.normals && !this.patch;
        // The relief shader fades completely at 52. Use the nearest
        // point of this chunk, including a margin for displaced vertices.
        const near=relief ? Math.hypot(Math.max(0,Math.abs(dx)-halfSpan),
          Math.max(0,Math.abs(dz)-halfSpan))<54 : distance<(quality==='laptop'?60:128);
        // At the switching distance the closest corner is already beyond
        // the fade. Cache a small extra ring so turns don't churn buffers.
        const focus=chunk.reliefFocus;
        // Promote an edited chunk to full cached relief once the eye
        // leaves its guard band. No repeated rebuilds on normal flight.
        if(near && focus && (halfSpan-dx-focus.x)**2+(halfSpan-dz-focus.z)**2>11*11) {
          if(chunk.nearGeometry!==chunk.farGeometry&&chunk.nearGeometry!==chunk.retained?.geometry) chunk.nearGeometry.dispose();
          if(chunk.retained&&!chunk.retained.ready)this.retireRelief(chunk);
          chunk.nearGeometry=chunk.farGeometry;
          chunk.reliefReady=false;
          chunk.reliefFocus=undefined;
        }
        if(relief && near && !chunk.reliefReady && this.lastPlanes) {
          chunk.reliefFocus=chunk.edited ? {x:halfSpan-dx,z:halfSpan-dz} : undefined;
          chunk.edited=false;
          chunk.nearGeometry=cragGeometry(chunk.farGeometry,chunk.cx,chunk.cz,this.lastPlanes,this.cave,this.rockRelief,
            chunk.reliefFocus,chunk.retained?.ready?chunk.retained:undefined);
          if (chunk.surface !== this.openMaterial) this.bindWallAxes(chunk.nearGeometry);
          chunk.reliefReady=true;
          chunk.near=undefined;
        } else if(relief && distance>138 && chunk.reliefReady) {
          if(chunk.nearGeometry!==chunk.farGeometry&&chunk.nearGeometry!==chunk.retained?.geometry) chunk.nearGeometry.dispose();
          chunk.nearGeometry=chunk.farGeometry;
          chunk.reliefReady=false;
          chunk.reliefFocus=undefined;
        }
        if(!near&&chunk.retained&&chunk.nearGeometry!==chunk.retained.geometry)
          this.retireRelief(chunk);
        if(quiet&&near&&chunk.hasRoof&&chunk.reliefReady&&!chunk.retained?.ready&&
           (chunk.retained||this.retainedCount<4)&&distance<closest){
          prepare=chunk;closest=distance;
        }
        if (chunk.near !== near) {
          chunk.near = near;
          chunk.mesh.geometry = near ? chunk.nearGeometry : chunk.farGeometry;
          const surface=chunk.surface ?? this.material;
          chunk.mesh.material=chunk.mesh.geometry.groups.length ? (chunk.groups ??= [surface]) : surface;
        }
      }
    }

    this.candidate=prepare;

    const u = this.material.uniforms;
    u.eye!.value.copy(eye);
    u.sunDir!.value.set(...palette.sunDir).normalize();
    u.sunColor!.value.set(...palette.sunColor);
    u.hemiSky!.value.setHex(palette.hemiSky);
    u.hemiGround!.value.setHex(palette.hemiGround);
    u.fogColor!.value.setHex(palette.fogColor, this.cave ? THREE.LinearSRGBColorSpace : THREE.SRGBColorSpace);
    u.fogDensity!.value = palette.fogDensity;
    u.isCave!.value = palette.isCave ? 1 : 0;
    u.highQuality!.value = quality === 'ultra' ? 1 : 0;
  }
}
