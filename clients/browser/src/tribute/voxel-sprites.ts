import { finish, finishGlsl, surfaceFor } from './living-finishes';
import { figureSurface, ornamentSurface, stepOffset } from './living-figures';
import { craftSurface } from './living-craft';
import type { LivingWorms } from './living-worms';
import { type BreakerFoam, breakerGlsl, isBreaker } from './living-breaker';
import { SilhouetteField, SilhouetteFrames } from './living-silhouette';
import { checkpointSmoke, combustionGlsl, standingFire, explosion } from './living-combustion';
import * as THREE from 'three';
import type { LivingMushrooms } from './living-mushrooms';
import type { LivingBees } from './living-bees';
import type { LivingScenery } from './living-scenery';
import { windowLightingGlsl, type WindowLights } from './window-lights';
import { MAX_SPELL_LIGHTS, caveLightingGlsl, isCaveMushroom, isLivingMushroom, isDemonPortal, isFireball, isSpellEmitter, spellLightUniformsGlsl,
  type CaveLightField, type SpellLights } from './world-lighting';
import { tributeStudyParameters, type TributeStudyParameter } from './source-material';
import type { BiomePalette } from './atmosphere';
import type { SpriteAlbedoAtlas } from '../original-art-pack';
import { LIVING_WORLD_SPRITE_RANGE, admitsLandscapeSprite, admitsSprite, assetBytes, interpolateWorldSprite, landscapeSpritePixelMode, terrainHeight, TmapPixelState, wrappedDelta, type TerrainPlanes, type TmapPixels, type WorldAssetManifest, type WorldFrame, type WorldSprite } from '../original-world-data';

const UNIT = 64;
const FAR_RELIEF = 20;
const MAX_CONTACT_SHADOWS = 512;
export const SPRITE_SHADOW_LAYER = 3;

// A single Meteor can spawn hundreds of equal-sized blasts in a widening
// ring. Break those into small jets with a few larger flares. Match the
// caster and the local impact, and keep each jet stable across sprite frames.
function meteorJet(row: WorldSprite, frame: WorldFrame): THREE.Vector3 | undefined {
  const cues = frame.spellVisuals;
  if (!cues) return;
  for (let i = 0; i < cues.length; i += 8) {
    if (cues[i + 2] !== 9 || cues[i + 3] !== 2 || cues[i + 1] !== row.source) continue;
    const dx = wrappedDelta(cues[i + 4]!, row.x, 65536), dz = wrappedDelta(cues[i + 5]!, row.y, 65536);
    const dy = ((cues[i + 6]! << 16) >> 16) - row.z;
    if (dx * dx + dy * dy + dz * dz < (48 * UNIT) ** 2)
      return new THREE.Vector3(dx, dy, dz).divideScalar(UNIT);
  }
}

export function castsContactShadow(row: WorldSprite): boolean {
  return row.entity > 0 && row.entity < 1000 && row.height >= 4 &&
    (row.pixelMode <= 1 || row.pixelMode === 4 || row.pixelMode === 5) &&
    ((row.controlFlags >>> 16) & 0x0808) === 0 && !isSpellEmitter(row);
}

export function spriteContactShadow(heightAboveGround: number, width: number, height: number,
  result: { radius: number; opacity: number }): void {
  const altitude = Math.max(0, heightAboveGround);
  const base = Math.max(.45, Math.min(4.2, Math.max(width * .53, height * .28)));
  result.radius = Math.min(7.5, base + altitude * .10);
  result.opacity = .36 * Math.max(0, 1 - altitude / 28) ** 2 / (1 + altitude * .18);
}

/** The shadow grid uses the terrain's vertices and alternating diagonals. */
function contactShadows(ground: THREE.DataTexture, water: THREE.DataTexture): THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial> {
  const geometry = new THREE.InstancedBufferGeometry();
  const grid = 6, vertices = [], indices = [];
  for (let z = 0; z <= grid; z++) for (let x = 0; x <= grid; x++) vertices.push(x - 2, 0, z - 2);
  for (let z = 0; z < grid; z++) for (let x = 0; x < grid; x++) {
    const a = z * (grid + 1) + x, b = a + 1, c = a + grid + 1, d = c + 1;
    indices.push(...((x + z) & 1 ? [a,c,b,b,c,d] : [a,c,d,a,d,b]));
  }
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(vertices, 3));
  geometry.setAttribute('footprint', new THREE.InstancedBufferAttribute(new Float32Array(MAX_CONTACT_SHADOWS * 4), 4)
    .setUsage(THREE.DynamicDrawUsage));
  geometry.setAttribute('canopy', new THREE.InstancedBufferAttribute(new Float32Array(MAX_CONTACT_SHADOWS),1)
    .setUsage(THREE.DynamicDrawUsage));
  geometry.setIndex(indices);
  geometry.instanceCount = 0;
  const material = new THREE.ShaderMaterial({
    uniforms: { ground: { value: ground }, water: { value: water }, sunDir: { value: new THREE.Vector3() } },
    vertexShader: `
      attribute vec4 footprint;
      attribute float canopy;
      uniform vec3 sunDir;
      uniform sampler2D ground;
      varying vec2 radial, mapUv;
      varying float alpha, leaves;
      void main() {
        vec2 center = footprint.xy-sunDir.xz*canopy*.61;
        vec2 cell = floor(center / 4.);
        // Snap even on both axes so the mesh follows the native diagonal parity.
        cell -= mod(cell, 2.);
        vec2 vertex = cell + position.xz;
        vec2 world = vertex * 4.;
        float height = texture2D(ground, (vertex + .5) / 256.).r * 127.5;
        leaves = canopy;
        radial = (world - center) / footprint.z;
        mapUv = world / 1024.; alpha = footprint.w;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(world.x, height, world.y, 1.);
      }`,
    fragmentShader: `
      uniform sampler2D water;
      varying vec2 radial, mapUv;
      varying float alpha, leaves;
      void main() {
        float r2 = dot(radial, radial);
        if (r2 >= 1.) discard;
        float land = 1. - smoothstep(.15, .70, texture2D(water, mapUv).r);
        float shadow=(1.-r2)*(1.-r2);
        if (leaves>0.) {
          vec2 p=mapUv*6433.98175;
          float gaps=sin(p.x*1.2+.71*sin(p.y))*sin(p.y*.83+sin(p.x*2.));
          shadow = (.66+.23*gaps)*(1.-smoothstep(.16,1.,r2+.105*gaps));
        }
        gl_FragColor = vec4(.021, .017, .025, alpha * land * shadow);
      }`,
    transparent: true, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -2,
    toneMapped: false,
  });
  const mesh = new THREE.Mesh(geometry, material);
  mesh.name = 'Sprite ground contact';
  mesh.layers.set(SPRITE_SHADOW_LAYER);
  mesh.frustumCulled = false;
  mesh.renderOrder = 1;
  return mesh;
}

interface SpritePresentation {
  breakers?: BreakerFoam;
  billows?: THREE.DataTexture;
  caveLighting?: CaveLightField;
  spellLights?: SpellLights;
  windowLights?: WindowLights;
  lightField?: THREE.DataTexture;
  ground?: THREE.DataTexture;
  water?: THREE.DataTexture;
  relief?: boolean;
  spriteAlbedo?: SpriteAlbedoAtlas;
}

type Position = { x: number; y: number; z: number };
type Image = { width: number; height: number; animated: boolean; pixels: Uint8Array };
type Batch = { mesh: THREE.InstancedMesh; capacity: number; used: number; touched: number };

/** An indexed sprite extruded one shallow layer; zero remains empty all the way through. */
export function voxelSpriteGeometry(pixels: Uint8Array, width: number, height: number, relief: boolean): THREE.BufferGeometry {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width <= 0 || height <= 0 || pixels.length !== width * height)
    throw new Error('Invalid source sprite extent');
  const positions: number[] = [], normals: number[] = [], colors: number[] = [], indices: number[] = [];
  const depth = Math.max(.04, Math.min(.2, 2 / height));
  const quad = (vertices: number[], normal: [number, number, number], color: number) => {
    const base = positions.length / 3;
    positions.push(...vertices);
    for (let i = 0; i < 4; i++) { normals.push(...normal); colors.push(color); }
    indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
  };
  const pixel = (x: number, y: number) => x < 0 || y < 0 || x >= width || y >= height ? 0 : pixels[y * width + x]!;
  const xx = (x: number) => (x - width / 2) / height;
  const yy = (y: number) => 1 - y / height;
  const front = depth / 2, back = -front;
  // Merge same-colour horizontal runs: artwork remains exact, with fewer triangles.
  for (let y = 0; y < height; y++) for (let x = 0; x < width;) {
    const color = pixel(x, y); if (!color) { x++; continue; }
    let end = x + 1; while (end < width && pixel(end, y) === color) end++;
    const l = xx(x), r = xx(end), top = yy(y), bottom = yy(y + 1);
    quad([l,bottom,front, r,bottom,front, r,top,front, l,top,front], [0,0,1], color);
    if (relief) quad([r,bottom,back, l,bottom,back, l,top,back, r,top,back], [0,0,-1], color);
    x = end;
  }
  if (relief) for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const color = pixel(x, y); if (!color) continue;
    const l = xx(x), r = xx(x + 1), top = yy(y), bottom = yy(y + 1);
    if (!pixel(x-1,y)) quad([l,bottom,back, l,bottom,front, l,top,front, l,top,back], [-1,0,0], color);
    if (!pixel(x+1,y)) quad([r,bottom,front, r,bottom,back, r,top,back, r,top,front], [1,0,0], color);
    if (!pixel(x,y-1)) quad([l,top,front, r,top,front, r,top,back, l,top,back], [0,1,0], color);
    if (!pixel(x,y+1)) quad([l,bottom,back, r,bottom,back, r,bottom,front, l,bottom,front], [0,-1,0], color);
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  geometry.setAttribute('normal', new THREE.Float32BufferAttribute(normals, 3));
  geometry.setAttribute('paletteIndex', new THREE.Float32BufferAttribute(colors, 1));
  geometry.setIndex(indices); geometry.computeBoundingSphere();
  return geometry;
}

function indexedTexture(data: Uint8Array, width: number, height: number, format: THREE.PixelFormat): THREE.DataTexture {
  const texture = new THREE.DataTexture(data, width, height, format, THREE.UnsignedByteType);
  texture.minFilter = texture.magFilter = THREE.NearestFilter;
  texture.generateMipmaps = false; texture.unpackAlignment = 1; texture.colorSpace = THREE.NoColorSpace; texture.needsUpdate = true;
  return texture;
}

/** Presents the native selector and its live pixels; simulation and animation remain native-owned. */
export class VoxelSprites {
  readonly drawnSelectors = new Set<number>();
  readonly metrics = { visible: 0, batches: 0, triangles: 0, cachedGeometries: 0 };
  private readonly images = new Map<number, Image>();
  private readonly silhouette = new SilhouetteField();
  private readonly animatedShapes = new SilhouetteFrames();
  private readonly shapeTextures = new Map<number,THREE.DataTexture>();
  private readonly flatTextures = new Map<number, THREE.DataTexture>();
  private readonly flatMaterials = new Map<string, THREE.ShaderMaterial>();
  private readonly nearest = new Map<number, Int32Array>();
  private readonly bySlot = new Map<number, WorldSprite>();
  private readonly scene: THREE.Scene;
  private readonly relief: boolean;
  private readonly impacts=new Map<number,{source:number,start:bigint,jet?:THREE.Vector3}>();
  private readonly caveBillboards: boolean;
  private readonly bank: number;
  private spriteAlbedo?: SpriteAlbedoAtlas;
  private albedoTexture?: THREE.CanvasTexture<SpriteAlbedoAtlas['image']>;
  private readonly shadeBytes: Uint8Array;
  private readonly blendBytes: Uint8Array;
  private readonly unavailable: Set<number>;
  private readonly pixelState: TmapPixelState;
  private readonly geometries = new Map<string, THREE.BufferGeometry>();
  private readonly batches = new Map<string, Batch>();
  private readonly blendAnchors = new THREE.Vector2();
  private readonly paletteData = new Uint8Array(1024);
  private readonly palette = indexedTexture(this.paletteData, 256, 1, THREE.RGBAFormat);
  private readonly shade: THREE.DataTexture;
  private readonly blend: THREE.DataTexture;
  private readonly opaque: THREE.ShaderMaterial;
  private readonly translucent: THREE.ShaderMaterial;
  private frame: WorldFrame | null = null;
  private serial = 0;
  private shadowsEnabled = true;
  private readonly contactShadows?: ReturnType<typeof contactShadows>;
  private readonly breakers?: BreakerFoam;
  private readonly contact = { radius: 0, opacity: 0 };
  private readonly cameraPose = { x: 0, y: 0, yaw: 0 };
  private readonly rimDir = new THREE.Vector2();
  private planes?: TerrainPlanes;
  private readonly matrix = new THREE.Matrix4();
  private readonly scale = new THREE.Vector3();
  private readonly pos = new THREE.Vector3();
  private readonly color = new THREE.Color();
  private readonly frustum = new THREE.Frustum();
  private readonly projection = new THREE.Matrix4();
  private readonly sphere = new THREE.Sphere();
  private readonly jetQuat = new THREE.Quaternion();
  private readonly jetCenter = new THREE.Vector3();
  private readonly jetAxis = new THREE.Vector3(0, 0, 1);
  private readonly worldQuat = new THREE.Quaternion();
  private readonly eye = new THREE.Vector3();

  constructor(scene: THREE.Scene, manifest: WorldAssetManifest, blob: Uint8Array, { breakers, billows, ground, water, lightField, caveLighting, spellLights, windowLights, relief = true, spriteAlbedo }: SpritePresentation = {}) {
    this.breakers = breakers;
    this.scene = scene;
    this.relief = relief;
    this.bank = manifest.map_type;
    this.caveBillboards = manifest.map_type === 2 && !relief;
    // Keep the live MC2 silhouettes and pixels for flat cave sprites.
    if (spriteAlbedo) this.setPaint(spriteAlbedo);
    if (ground && water) {
      this.contactShadows = contactShadows(ground, water);
      scene.add(this.contactShadows);
    }
    this.unavailable = new Set(manifest.unavailable_selectors);
    for (const row of manifest.tmaps) {
      if (row.width <= 0 || row.height <= 0 || !row.frames.length || this.images.has(row.selector)) throw new Error('Invalid source sprite extent');
      this.images.set(row.selector, { width: row.width, height: row.height, animated: row.animated,
        pixels: assetBytes(blob, row.frames[0]!, row.width * row.height).slice() });
    }
    this.pixelState = new TmapPixelState([...this.images].map(([selector, image]) => ({ selector, pixels: image.pixels })));
    this.shadeBytes = assetBytes(blob, manifest.palette.shade_lut, 65536);
    this.blendBytes = assetBytes(blob, manifest.palette.blend_lut, 65536);
    this.shade = indexedTexture(this.shadeBytes, 256, 256, THREE.RedFormat);
    this.blend = indexedTexture(this.blendBytes, 256, 256, THREE.RedFormat);
    const study = tributeStudyParameters(new URLSearchParams(typeof window === 'undefined' ? '' : window.location.search));
    const uniforms = { blendAnchors: { value: this.blendAnchors }, palette: { value: this.palette }, shadeLut: { value: this.shade }, blendLut: { value: this.blend },
      lightField: { value: lightField ?? null }, moon: { value: 0 },
      ground: { value: ground ?? null }, water: { value: water ?? null }, hasGround: { value: !!ground }, hasWater: { value: !!water },
      ...caveLighting?.uniforms, ...spellLights?.uniforms, ...windowLights?.uniforms,
      billows: { value: billows ?? null }, skyLight: { value: new THREE.Vector3() }, smokeTime: { value: 0 },
      emberRim: { value: 0 }, reflectionPass: { value: false }, rimDir: { value: this.rimDir }, fogDensity: { value: 0 }, eye: { value: new THREE.Vector3() }, fogColor: { value: new THREE.Color() }, sunDir: { value: new THREE.Vector3() },
      sunColor: { value: new THREE.Vector3() }, mistStrength: { value: caveLighting ? 0 : study.mist }, shaftStrength: { value: caveLighting ? 0 : study.shafts }, contactStrength: { value: study.contact } };
    const vertexShader = `
      #ifdef LOCAL_LIGHT
        uniform sampler2D lightField, ground, water;
        flat varying vec4 localLight;
        flat varying float skim;
      #endif
      #ifdef DISTANT_SPRITE
        varying vec2 atlasUv; varying vec3 vRight;
      #else
        attribute float paletteIndex;
      #endif
      varying float vIndex; flat varying vec3 vParams; varying vec3 vNormal; varying vec3 vWorld; varying vec3 vBase; varying float vHeight;
      void main(){
        #ifdef DISTANT_SPRITE
          vRight = normalize(mat3(modelMatrix)*instanceMatrix[0].xyz);
          atlasUv=vec2(uv.x,1.-uv.y); vIndex=0.;
        #else
          vIndex=paletteIndex;
        #endif
        vParams=instanceColor;
        vNormal=normalize(mat3(modelMatrix)*mat3(instanceMatrix)*normal);
        vWorld=(modelMatrix*instanceMatrix*vec4(position,1.)).xyz;
        vBase=(modelMatrix*instanceMatrix*vec4(0.,0.,0.,1.)).xyz; vHeight=position.y;
        #ifdef LOCAL_LIGHT
          // Sample once per corner at the same footpoint. Rotating and
          // mirrored frames retain the light of the actor's world position.
          vec2 root = vBase.xz/1024.;
          vec2 probe = root + .5/256.;
          float altitude = vBase.y - texture2D(ground,probe).r*127.5;
          localLight = mix(texture2D(lightField,probe),vec4(1.,0.,0.,0.),smoothstep(1.,16.,altitude));
          skim = texture2D(water,root).r*(1.-smoothstep(.6,6.,abs(vBase.y)));
        #endif
        gl_Position=projectionMatrix*modelViewMatrix*instanceMatrix*vec4(position,1.0);}`;
    const fragmentShader = `precision highp float;
      #ifdef DISTANT_SPRITE
        varying vec2 atlasUv; varying vec3 vRight; uniform sampler2D spriteTex; uniform vec2 spriteTexel;
      #endif
      #ifdef REPAINTED_SPRITE
        uniform sampler2D spriteAlbedo;
        uniform vec4 paintRect;
        uniform vec2 paintTexel;
        vec4 paintedSprite(vec2 uv) {
          return texture2D(spriteAlbedo, clamp(paintRect.xy + uv * paintRect.zw,
            paintRect.xy + .5 * paintTexel, paintRect.xy + paintRect.zw - .5 * paintTexel));
        }
      #endif
      #ifdef SILHOUETTE
        uniform sampler2D shapeTexture, craftMap;
        uniform float craft, footfall;
      #endif
      uniform sampler2D palette, shadeLut, blendLut, ground, water;
      #ifdef SPELL_LIGHTS
        ${spellLightUniformsGlsl}
      #endif
      #ifdef WINDOW_LIGHTS
        ${windowLightingGlsl}
      #endif
      #ifdef CAVE_LIGHTING
        ${caveLightingGlsl}
      #endif
      #ifdef LOCAL_LIGHT
        flat varying vec4 localLight;
        flat varying float skim;
      #endif
      uniform float moon;
      uniform float emberRim, smokeTime;
      #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
        ${combustionGlsl}
        #ifdef BREAKER
          ${breakerGlsl}
        #endif
      #endif
      uniform vec3 skyLight;
      uniform bool hasGround, hasWater, reflectionPass;
      uniform vec2 rimDir;
      uniform vec2 blendAnchors;
      uniform vec3 eye, fogColor, sunDir, sunColor;
      uniform float mistStrength, shaftStrength, contactStrength, fogDensity;
      #ifdef SILHOUETTE
        ${finishGlsl}
      #endif
      varying float vIndex; flat varying vec3 vParams; varying vec3 vNormal; varying vec3 vWorld; varying vec3 vBase; varying float vHeight;
      float lookup(sampler2D tex, float x, float y){return floor(texture2D(tex,(vec2(x,y)+0.5)/256.0).r*255.0+0.5);}
      vec3 rgb(float index){return texture2D(palette, vec2((index+.5)/256.,.5)).rgb;}
      #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE) && !defined(REPAINTED_SPRITE)
        // Reconstruct only magnified, opaque source frames. Filter palette
        // colours and coverage separately to avoid fringes on moving limbs.
        vec4 ink(float index) { return vec4(rgb(index),1.) * step(.5,index); }
        vec4 tap(vec2 uv) {
          if (any(lessThan(uv,vec2(0.))) || any(greaterThan(uv,vec2(1.)))) return vec4(0.);
          return ink(floor(texture2D(spriteTex,uv).r*255.+.5));
        }
        float relief(vec4 p) { return dot(p,vec4(.19,.43,.08,.54)); }
        vec4 magnified(float index, out vec2 slope) {
          vec2 sub = fract(atlasUv/spriteTexel) - .5;
          vec2 shift = sign(sub) * spriteTexel;
          vec2 w = abs(sub);
          vec4 a = ink(index), b = tap(atlasUv+vec2(shift.x,0.));
          vec4 c = tap(atlasUv+vec2(0.,shift.y)), d = tap(atlasUv+shift);
          // Derive a bevel from coverage and the painted ridges of this
          // animation frame. Reuse the four taps, including at cutouts.
          vec4 dx = mix(b-a,d-c,w.y), dy = mix(c-a,d-b,w.x);
          slope = vec2(-relief(dx),relief(dy)) * sign(sub) * (4.*w*(1.-w));
          // Join like-colored diagonal runs first. This keeps the edge of
          // a sash or a one-texel bow from dissolving into its background.
          vec4 bc=b-c, ad=a-d;
          float bias=clamp(dot(ad,ad)-dot(bc,bc),-.9,.9);
          vec4 sampleInk=mix(mix(a,b,w.x),mix(c,d,w.x),w.y);
          sampleInk+=bias*(b+c-a-d)*w.x*w.y;
          vec3 paint=sampleInk.rgb/max(.001,sampleInk.a);
          return vec4(max(vec3(0.),paint+.16*a.a*(a.rgb-paint)),sampleInk.a);
        }
      #endif
      vec3 composite(float mode, float src, float dst, float shade){
        float value = dst;
        if(mode==2. || mode==6.) value=lookup(blendLut,dst,src);
        if(mode==3. || mode==7.) value=lookup(blendLut,src,dst);
        if(mode==6. || mode==7. || mode==8.) value=lookup(shadeLut,value,shade);
        return rgb(value);
      }
      void main(){
        if (reflectionPass && mod(floor(vParams.x),2.) > .5) discard;
        float dist = length(eye-vWorld);
        #ifdef CAVE_LIGHTING
          float fog = 1. - caveTransmittance(dist * fogDensity);
        #else
          float fog = 1. - exp(-pow(dist * fogDensity, 2.));
        #endif
        float mode=floor(fract(vParams.x)*255.0+0.5), owner=floor(vParams.y*255.0+0.5), shade=floor(vParams.z*255.0+0.5), idx=vIndex;
        #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
          if (vParams.x>=64.) {
            vec4 flame=vParams.x>=128. ? detonation(atlasUv,vParams.y,vParams.z)
              : hearth(atlasUv,vParams.y,smokeTime);
            gl_FragColor=flame*(1.-fog);
            return;
          }
          if (vParams.x>=16. && vParams.x<32.) {
            gl_FragColor=chimney(atlasUv,vParams.y,smokeTime,vParams.z)*(1.-fog);
            return;
          }
          // Keep the four points of the flying spark.
          if (vParams.x >= 32.) {
            vec2 p = abs(2.*atlasUv-1.);
            float radius = length(p);
            float flicker = .5+.5*sin(smokeTime*27.);
            float star = radius+2.8*min(p.x,p.y);
            float core = 1.-smoothstep(.24,.49,radius+.08*sin(smokeTime*21.)*p.x);
            float tips = 1.-smoothstep(.38,.74+.13*flicker,star);
            float glow = 1.-smoothstep(.05,1.,radius);
            float alpha = (1.-fog)*min(1.,core+tips+.83*glow*glow);
            if (alpha<.003) discard;
            vec3 fire = mix(vec3(1.,.27,.018),vec3(1.,.72,.14),tips);
            fire = mix(fire,vec3(1.67,1.31,.74),core);
            gl_FragColor = vec4(fire*alpha,alpha);
            return;
          }
        #endif
        #ifdef DISTANT_SPRITE
          idx=floor(texture2D(spriteTex,atlasUv).r*255.+.5);
          #ifdef SILHOUETTE
            vec2 pixel=fwidth(atlasUv);
            vec4 form=texture2D(shapeTexture,atlasUv);
            // These cards have sub-texel rigging or fletching. Sample their
            // own coverage instead of cutting it out with the old pixel mask.
            #ifdef REPAINTED_SPRITE
              const bool illustrated = false;
            #else
              bool illustrated = craft > 0. && craft < 4. && mode <= 1.;
            #endif
            vec4 pigment = vec4(0.);
            if (illustrated) {
              vec2 propUV=atlasUv;
              if (craft==3.) {
                float heat=smoothstep(.25,.82,max(propUV.x,abs(propUV.y-.5)*1.8));
                propUV.y+=.037*heat*sin(propUV.x*18.-smokeTime*29.);
              }
              pigment=texture2D(craftMap,propUV);
              // Mip filtering spreads a subpixel shaft over neighbouring
              // samples. Keep it readable when the arrow is just a few pixels.
              float cutoff=craft==1. ? .35 : mix(.35,.13,smoothstep(.1,.47,max(pixel.x,pixel.y)));
              if (pigment.a < cutoff) discard;
              pigment.rgb /= pigment.a;
            }
            float detail=1.-smoothstep(.036,.091,max(pixel.x,pixel.y));
            float closeUp=1.-smoothstep(.24,.84,max(pixel.x/spriteTexel.x,pixel.y/spriteTexel.y));
          #endif
          #ifdef REPAINTED_SPRITE
            bool painted = mode <= 1.;
            vec4 paint = painted ? paintedSprite(atlasUv) : vec4(0.);
            #ifdef SILHOUETTE
              // A nearest-neighbour alpha enlargement can leave square steps
              // around a 4x repaint. Interpolate the native contour and pull
              // colour from the covered side where the two edges disagree.
              if (painted) {
                float coverage=mix(paint.a,form.a,.89*closeUp);
                #ifdef BREAKER
                  coverage=waveCoverage(atlasUv,coverage,closeUp);
                #endif
                if (coverage<.48) discard;
                if (paint.a<.99 && closeUp>0.) {
                  vec2 normal=(2.*form.xy-form.a)*vec2(1.,-1.);
                  vec4 inside=paintedSprite(atlasUv-spriteTexel*normal);
                  paint.rgb=mix(inside.rgb,paint.rgb,paint.a);
                }
              } else if (idx==0.) discard;
            #else
              if (painted ? paint.a < .5 : idx == 0.) discard;
            #endif
            float sourceIndex = idx;
          #elif defined(LIVING_CARDS)
            float footprint = max(fwidth(atlasUv.x)/spriteTexel.x,fwidth(atlasUv.y)/spriteTexel.y);
            float zoom = (mode <= 1. && floor(vParams.x) < 2.) ? 1.-smoothstep(.42,1.,footprint) : 0.;
            vec2 slope = vec2(0.);
            vec4 brush = vec4(0.);
            #ifdef SILHOUETTE
              if (illustrated) zoom=0.;
            #endif
            if (zoom > 0.) brush = magnified(idx,slope);
            float mask=mix(step(.5,idx),brush.a,zoom);
            #ifdef BREAKER
              mask=waveCoverage(atlasUv,mask,zoom);
            #endif
            #ifdef SILHOUETTE
              // The nine mana images share an elliptical outline. Fit
              // the rim inside their source coverage when magnified.
              if (surface==${finish.pearl} && zoom>0.) {
                float ellipse=1.-smoothstep(.969,.996,length((atlasUv-.5)*2.));
                mask=mix(mask,ellipse*step(.001,brush.a),zoom);
              }
              if (!illustrated && mask < .48) discard;
            #else
              if (mask < .48) discard;
            #endif
          #else
            if (idx == 0.) discard;
          #endif
        #endif
        #ifdef CAVE_LIGHTING
          float effect = floor(vParams.x/2.);
          if (mod(effect,2.) > .5) {
            vec3 flame = rgb(idx);
            float core = smoothstep(.03,.75,max(flame.r,flame.g));
            float transmittance = exp(-pow(length(eye-vWorld)*fogDensity*.52,2.));
            gl_FragColor = vec4(mix(vec3(.68,.08,.007),vec3(1.,.86,.45),core)*transmittance,1.);
            return;
          }
        #endif
        if(mode==2. || mode==3. || mode==6. || mode==7. || mode==8.){
          // Approximate the indexed destination operation on an RGB world.
          // Fit its response over the native palette's darkest and lightest entries.
          vec3 low = composite(mode,idx,blendAnchors.x,shade);
          vec3 high = composite(mode,idx,blendAnchors.y,shade);
          vec3 dark = rgb(blendAnchors.x), span = rgb(blendAnchors.y)-dark;
          float keep = clamp(dot(high-low,span)/max(dot(span,span),.001),0.,1.);
          float alpha = 1.-keep;
          float mist=mistStrength*(1.0-smoothstep(1.0,18.0,vWorld.y))*(1.0-exp(-dist*.018))*.20;
          float shaft=pow(max(dot(normalize(vWorld-eye),sunDir),0.0),32.0)*(1.0-exp(-dist*.01));
          vec3 premul=mix(max(low-dark*keep,0.),fogColor*alpha,mist)+sunColor*shaft*shaftStrength*.045*alpha;
          #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
            // Preserve the palette transfer and premultiplied alpha for
            // transparent particles. Only modulate the light they return.
            float front=length(atlasUv-.5);
            float shimmer=sin(25.*front-smokeTime*5.);
            float veil=1.-smoothstep(.05,.17,max(fwidth(atlasUv.x),fwidth(atlasUv.y)));
            premul*=1.+veil*(.12*shimmer+.17*(.5-front));
            premul+=alpha*veil*vec3(.066,.094,.135)*smoothstep(.2,.54,front);
          #endif
          gl_FragColor=vec4(premul,alpha)*(1.-fog);
          return;
        }
        if(mode==4.0) idx=lookup(blendLut,idx,owner);
        if(mode==5.0) idx=lookup(blendLut,owner,idx);
        #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE) && !defined(REPAINTED_SPRITE)
          if(mode==1. && zoom>0.) {
            // Preserve the published shade while filtering colours across
            // the interior of moving silhouettes. Never average indices.
            vec3 luminance=vec3(.2126,.7152,.0722);
            float shaded=dot(rgb(lookup(shadeLut,idx,shade)),luminance);
            brush.rgb*=clamp(shaded/max(.04,dot(rgb(idx),luminance)),.32,1.6);
          }
        #endif
        if(mode==1.0) idx=lookup(shadeLut,idx,shade);
        vec3 n = normalize(vNormal);
        float light = .80 + .20 * max(dot(n, sunDir), 0.);
        vec3 color = rgb(idx) * light;
        #ifdef REPAINTED_SPRITE
          if (painted) {
            // Art keeps its true color while source-shaded sprites track native light.
            vec3 luma = vec3(.2126,.7152,.0722);
            float shadeRatio = dot(rgb(idx), luma) / max(.04, dot(rgb(sourceIndex), luma));
            color = paint.rgb * light * (mode == 1. ? clamp(shadeRatio, .38, 1.45) : 1.);
          }
        #endif
        #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
          // Shade the live animated frame as a rounded form. Mirroring
          // reverses the local X axis but keeps the lit edge facing the sun.
          vec3 up = normalize(cross(n, vRight));
          float signX = dot(up,vec3(0.,1.,0.)) < 0. ? -1. : 1.;
          up *= signX;
          vec2 face = vec2(atlasUv.x-.5,.5-atlasUv.y);
          vec3 cardN = normalize(n + (vRight*face.x + up*face.y)*1.62);
          #ifdef SILHOUETTE
            // Filter the encoded normal and its coverage together. The
            // source sprite remains responsible for all colours and cutouts.
            vec3 local=form.rgb*2.-form.a;
            vec3 outward=vRight*local.x+up*local.y+n*max(.14,local.z);
            float amount=.87*detail*smoothstep(.16,.62,form.a);
            cardN=normalize(mix(cardN,normalize(outward),amount));
          #endif
          #ifndef REPAINTED_SPRITE
            cardN = normalize(cardN + (vRight*slope.x + up*slope.y)*zoom*.83);
            color = mix(color,brush.rgb*light,zoom);
          #endif
          #ifdef SILHOUETTE
            if (craft==4. && mode <= 1.) {
              // Only the visible surface receives the costume, never the
              // transparent gaps between legs, bows, straps or sleeves.
              vec2 clothUv = atlasUv-vec2(0.,footfall*spriteTexel.y);
              vec4 trim = texture2D(craftMap,clothUv);
              vec3 dusk=mix(vec3(1.),vec3(.42,.58,.82),moon+emberRim);
              #ifdef CAVE_LIGHTING
                dusk=vec3(.84,.78,.73);
              #endif
              #ifndef REPAINTED_SPRITE
                color=mix(color,trim.rgb*dusk*light/max(.001,trim.a),trim.a*detail);
              #endif
            }
            if (illustrated) {
              vec3 nightDye=mix(vec3(.39,.54,.72),vec3(.84,.65,.57),atlasUv.y);
              color = pigment.rgb * light * mix(vec3(1.),nightDye,moon+emberRim);
              vec2 arc = vec2(face.x*1.98, (face.y-.085)*2.6);
              float z = sqrt(max(.08,1.-dot(arc,arc)));
              vec3 convex = normalize(n*z+vRight*arc.x+up*arc.y);
              cardN = craft==1. && atlasUv.y<.79 ? convex : n;
            }
          #endif
        #endif
        float rim;
        #ifdef DISTANT_SPRITE
          vec2 lightEdge = rimDir;
          #ifdef LIVING_CARDS
            lightEdge.x *= signX;
          #endif
          vec2 edgeUv = atlasUv + lightEdge * spriteTexel;
          float neighbor = step(.001, texture2D(spriteTex, edgeUv).r);
          #ifdef REPAINTED_SPRITE
            if (painted) {
              edgeUv = atlasUv + lightEdge * (1.75 * paintTexel / paintRect.zw);
              neighbor = step(.5, paintedSprite(edgeUv).a);
            }
          #endif
          if (any(lessThan(edgeUv, vec2(0.))) || any(greaterThan(edgeUv, vec2(1.)))) neighbor = 0.;
          rim = 1. - neighbor;
          #ifdef SILHOUETTE
            vec2 toward=atlasUv+lightEdge*spriteTexel*.73;
            float coverage=texture2D(shapeTexture,toward).a;
            float curve=clamp(dot(cardN,sunDir)+.23,0.,1.);
            float bevel=(1.-coverage)*(.17+.58*curve);
            rim=mix(rim,bevel,detail);
          #endif
        #else
          float facing = abs(dot(n, normalize(eye-vWorld)));
          rim = (1. - facing) * smoothstep(-.1, .75, dot(n, sunDir));
        #endif
        #ifdef CAVE_LIGHTING
          vec3 albedo = color / light;
          vec3 view = normalize(eye-vWorld);
          vec3 surfaceN = n;
          #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
            n = cardN;
          #elif defined(DISTANT_SPRITE)
            vec2 face = vec2(atlasUv.x-.5,.5-atlasUv.y)*1.35;
            vec3 right = normalize(cross(vec3(0.,1.,0.),n));
            n = normalize(n + right*face.x + vec3(0.,face.y,0.));
          #endif
          float inland = texture2D(lavaShore,vWorld.xz/1024.).g * tileToWorld;
          vec3 underlight = lavaBounce(vWorld,n,surfaceN,albedo,inland);
          #if defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
            // Roll off the reflected lava so wing and body markings remain
            // visible even when the creature skims a molten surface.
            underlight /= 1. + .85 * underlight.r;
            underlight += vec3(.12,.16,.23)*max(0.,n.y)*sqrt(albedo);
          #endif
          color = caveAmbientLight(albedo) + underlight;
          #ifdef LOCAL_LIGHT
            color *= .77+.23*localLight.r;
            float heat = localLight.b * (1.-smoothstep(2.,26.,vWorld.y));
            color += vec3(.62,.142,.03)*heat*(.18 + .58*rim + .49*max(0.,-n.y))*(.54+albedo);
          #endif
          color += carpetGlow(eye-vWorld, n, albedo);
          color += caveSpells(vWorld,n,surfaceN,view,albedo,caveWetness(inland,vWorld.y));
          if (effect >= 2.) color += mushroomEmission(albedo,vHeight);
        #elif defined(LIVING_CARDS) && defined(DISTANT_SPRITE)
          vec3 albedo = color / light;
          vec3 view = normalize(eye-vWorld);
          float key = max(0.,dot(cardN,sunDir));
          float top = smoothstep(.0,.86,vHeight);
          vec3 bounce = .11*sqrt(max(albedo,vec3(0.))) * (.3+skyLight);
          color = albedo * (.56 + .18*top + skyLight*.14 + sunColor*key*.48) + bounce;
          color += sunColor * rim * .14 * (.3 + .7*top);
          float silk=pow(max(0.,dot(cardN,normalize(view+sunDir))),21.);
          color+=sunColor*silk*(.037+.115*max(0.,cardN.y));
          color*=.88+.12*smoothstep(.0,.34,vHeight);
          #ifdef LOCAL_LIGHT
            float sky = mix(localLight.r,1.,.38*top);
            color *= mix(vec3(.58,.69,.83),vec3(1.),sky);
            color += (albedo+.12) * (vec3(.21,.14,.071)*localLight.g +
                     vec3(.51,.18,.04)*localLight.a*moon) * (1.-.62*top);
            float edge = 1.-clamp(dot(view,cardN),0.,1.);
            float back = smoothstep(.05,.94,dot(-view,sunDir));
            color += sunColor * (.19*rim+.27*edge*edge)*back*sky;
            // A crest follows the actual water mask. This also catches a
            // serpent's submerged segments without classifying animation IDs.
            float gloss = pow(max(0.,dot(cardN,normalize(sunDir+view))),38.);
            vec3 sea = mix(vec3(.18,.47,.54),vec3(.16,.29,.48),moon);
            color += sea * localLight.b * (.12+.38*max(0.,-cardN.y));
            color += skim * (sea*(.39*edge+.18*rim)+sunColor*(.52*gloss+.085*key));
          #endif
          #ifdef BREAKER
            color=breakingWave(color,local,albedo,atlasUv,detail);
          #endif
          #ifdef SPELL_LIGHTS
            for (int i=0; i<${MAX_SPELL_LIGHTS}; ++i) {
              if (i >= activeLights) break;
              vec3 delta = spellLightPos[i] - vWorld;
              float d2 = dot(delta,delta);
              float diffuse = max(dot(cardN,delta)*inversesqrt(d2+.05),0.);
              float wrap = .17+diffuse;
              #ifdef LOCAL_LIGHT
                vec3 incoming = delta*inversesqrt(d2+.05);
                wrap += .53*edge*max(0.,dot(-view,incoming)) + .32*skim*diffuse*diffuse;
              #endif
              color += (albedo+.08)*spellLightColor[i]*wrap/(1.+d2*.018);
            }
          #endif
          #ifdef WINDOW_LIGHTS
            color += (albedo+.08) * windowSpill(vWorld,cardN,view,0.);
          #endif
        #endif
        #ifdef SILHOUETTE
          float texelSpan=max(pixel.x/spriteTexel.x,pixel.y/spriteTexel.y);
          color=finishCard(color,albedo,cardN,view,atlasUv,rim,detail,texelSpan,
            dot(local.xy,vec2(-.36,.81)));
          if (illustrated && craft==3.) {
            float flame=smoothstep(.53,.89,pigment.r)*smoothstep(.07,.37,pigment.g-pigment.b);
            float flicker=sin(smokeTime*23.+atlasUv.x*14.+atlasUv.y*8.);
            color+=vec3(1.,.45,.055)*flame*(.72+.2*flicker);
          }
        #endif
        float portal = step(8.,floor(vParams.x));
        color += emberRim * vec3(.23,.055,.012) * rim * mix(.36,1.,portal)
          * mix(1.,.26+.74*(1.-smoothstep(.30,.90,vHeight)),portal);
        color += sunColor * rim * .16 * (.50 + .50 * max(color.r,max(color.g,color.b)));
        if (hasGround && vHeight < .18) {
          vec2 mapUv = vBase.xz / 1024.;
          float groundHeight = texture2D(ground, mapUv + .5/256.).r * 127.5;
          float feet = 1. - smoothstep(0., .18, vHeight);
          float grounded = 1. - smoothstep(.15, 1.5, abs(vBase.y-groundHeight));
          float wet = 0.;
          if (hasWater) wet = texture2D(water,mapUv).r * (1. - smoothstep(.25, 1.2, vBase.y));
          color *= 1. - (contactStrength * grounded * .13 + wet * .12) * feet;
          color += sunColor * wet * feet * .025;
        }
        float mist = mistStrength * (1.0-smoothstep(1.0,18.0,vWorld.y)) * (1.0-exp(-dist*.018)) * .20;
        color = mix(color, fogColor, fog + (1. - fog) * mist);
        float shaft = pow(max(dot(normalize(vWorld-eye),sunDir),0.0),32.0) * (1.0-exp(-dist*.01));
        color += sunColor * shaft * shaftStrength * .045;
        gl_FragColor=vec4(color,1.);}`;
    const defines: Record<string, number> = {};
    if (!relief) defines.LIVING_CARDS = 1;
    if (!relief && lightField && ground && water) defines.LOCAL_LIGHT = 1;
    if (spellLights) defines.SPELL_LIGHTS = 1;
    if (windowLights) defines.WINDOW_LIGHTS = 1;
    if (caveLighting && spellLights) defines.CAVE_LIGHTING = 1;
    this.opaque = new THREE.ShaderMaterial({ defines, uniforms, vertexShader, fragmentShader, side: THREE.DoubleSide, toneMapped: false });
    // Translucent sprites always use instanced cards, including at close range.
    this.translucent = new THREE.ShaderMaterial({ defines: { ...defines, DISTANT_SPRITE: 1 },
      uniforms, vertexShader, fragmentShader, side: THREE.DoubleSide, toneMapped: false,
      transparent: true, premultipliedAlpha: true, depthWrite: false });
    this.translucent.forceSinglePass = true;
  }

  /** Match the program key of a live effect without allocating an atlas or a batch. */
  effectProgram(geometry: THREE.BufferGeometry = new THREE.PlaneGeometry(1, 1)): THREE.InstancedMesh {
    const card = new THREE.InstancedMesh(geometry, this.translucent, 1);
    card.setColorAt(0, this.color);
    return card;
  }

  updateAtmosphere(camera: THREE.PerspectiveCamera, palette: BiomePalette, time = 0): void {
    const u = this.opaque.uniforms;
    u.skyLight!.value.set(...palette.skyHorizon);
    u.smokeTime!.value = time;
    u.moon!.value = palette.biome === 'night' ? 1 : 0;
    u.emberRim!.value = palette.biome === 'fire_night' ? 1 : 0;
    u.eye!.value.copy(camera.position); u.fogColor!.value.setHex(palette.fogColor, palette.isCave ? THREE.LinearSRGBColorSpace : THREE.SRGBColorSpace);
    const sun = u.sunDir!.value as THREE.Vector3;
    sun.set(...palette.sunDir).normalize();
    if (this.contactShadows) this.contactShadows.material.uniforms.sunDir!.value.copy(sun);
    const matrix = camera.matrixWorld.elements;
    // Camera axes are supplied by draw(), with V increasing down the sprite.
    this.rimDir.set(matrix[0]! * sun.x + matrix[1]! * sun.y + matrix[2]! * sun.z,
      -(matrix[4]! * sun.x + matrix[5]! * sun.y + matrix[6]! * sun.z)).normalize();
    u.sunColor!.value.set(...palette.sunColor);
    u.fogDensity!.value = palette.fogDensity;
  }

  setStudyParameter(name: TributeStudyParameter, value: number): void {
    if (this.opaque.defines.CAVE_LIGHTING && (name === 'mist' || name === 'shafts')) return;
    const uniform = this.opaque.uniforms[`${name}Strength`];
    if (uniform) uniform.value = value;
  }

  setShadowsEnabled(enabled: boolean): void { this.shadowsEnabled = enabled; }
  private readonly illustrations = new Map<number, {texture:THREE.CanvasTexture; kind:number; footfall:{value:number}}>();
  private readonly paintTargets = new Map<THREE.ShaderMaterial, number>();

  setPaint(atlas: SpriteAlbedoAtlas): void {
    if (this.caveBillboards || this.spriteAlbedo) return;
    this.spriteAlbedo = atlas;
    const texture = new THREE.CanvasTexture(atlas.image);
    texture.flipY = false;
    texture.minFilter = texture.magFilter = THREE.LinearFilter;
    texture.generateMipmaps = false;
    this.albedoTexture = texture;
    for (const [material, selector] of this.paintTargets) this.paintSprite(material, selector);
  }

  private paintSprite(material: THREE.ShaderMaterial, selector: number): void {
    const { defines, uniforms } = material;
    // The optional desktop atlas may arrive after flight begins. Keep
    // the same illustrated poses as the browser when it does.
    if (this.illustrations.has(selector)) return;
    const rect = this.spriteAlbedo?.selectors.get(selector);
    if (rect && this.albedoTexture) {
      const { width, height } = this.spriteAlbedo!.image;
      defines.REPAINTED_SPRITE = 1;
      material.needsUpdate = true;
      Object.assign(uniforms, {
        spriteAlbedo: { value: this.albedoTexture },
        paintRect: { value: new THREE.Vector4(rect.x / width, rect.y / height, rect.width / width, rect.height / height) },
        paintTexel: { value: new THREE.Vector2(1 / width, 1 / height) },
      });
    }
  }

  setTerrain(planes: TerrainPlanes): void { this.planes = planes; }
  setReflectionPass(enabled: boolean): void { this.opaque.uniforms.reflectionPass!.value = enabled; }

  /** Distant art and translucent effects need only two triangles per instance. */
  private flatMaterial(selector: number, image: Image, transparent: boolean, breaker: boolean): THREE.ShaderMaterial {
    const key = selector + ':' + transparent + (breaker ? ':wave' : '');
    const cached = this.flatMaterials.get(key);
    if (cached) return cached;
    let texture = this.flatTextures.get(selector);
    if (!texture) {
      texture = indexedTexture(image.pixels, image.width, image.height, THREE.RedFormat);
      this.flatTextures.set(selector, texture);
    }
    const source = transparent ? this.translucent : this.opaque;
    const uniforms = { ...source.uniforms, spriteTex: { value: texture },
      spriteTexel: { value: new THREE.Vector2(1 / image.width, 1 / image.height) } };
    const defines: Record<string, number> = { ...source.defines, DISTANT_SPRITE: 1 };
    const kind=surfaceFor(selector,this.bank);
    if (!this.relief) Object.assign(uniforms, {surface:{value:kind ? finish[kind] : 0}});
    if (!this.relief && !transparent) {
      let shape=this.shapeTextures.get(selector);
      if (!shape) {
        const data=new Uint8Array(image.width*image.height*4);
        this.silhouette.write(image.pixels,image.width,image.height,data);
        shape=indexedTexture(data,image.width,image.height,THREE.RGBAFormat);
        shape.minFilter=shape.magFilter=THREE.LinearFilter;
        this.shapeTextures.set(selector,shape);
      }
      if (breaker) defines.BREAKER=1;
      defines.SILHOUETTE=1;
      let illustration = this.illustrations.get(selector);
      if (!illustration) {
        const prop = !image.animated && craftSurface(selector,image.width,image.height);
        const surface = prop || figureSurface(selector,image.width,image.height,image.pixels)
          || (!image.animated && ornamentSurface(selector,image.width,image.height));
        if (surface) {
          const texture = new THREE.CanvasTexture(surface);
          texture.flipY = false;
          texture.premultiplyAlpha = true;
          const kind = !prop ? 4 : selector<=95 ? 1 : selector<=109 ? 2 : 3;
          const footfall = {value:image.animated ? stepOffset(image.pixels,image.width) : 0};
          illustration = { texture, kind, footfall };
          this.illustrations.set(selector,illustration);
        }
      }
      Object.assign(uniforms,{
        shapeTexture:{value:shape}, craftMap:{value:illustration?.texture ?? shape},
        craft:{value:illustration?.kind ?? 0}, footfall:illustration?.footfall ?? {value:0},
      });
    }
    const material = new THREE.ShaderMaterial({
      uniforms, defines,
      vertexShader: source.vertexShader, fragmentShader: source.fragmentShader,
      side: THREE.DoubleSide, toneMapped: false, transparent, premultipliedAlpha: transparent, depthWrite: !transparent,
    });
    material.forceSinglePass = true;
    if (!transparent) {
      this.paintTargets.set(material, selector);
      this.paintSprite(material, selector);
    }
    this.flatMaterials.set(key, material);
    return material;
  }

  observe(frame: WorldFrame, tmapPixels?: readonly TmapPixels[]): void {
    if (frame.palette.length !== 768) throw new Error('Invalid native palette');
    this.pixelState.apply(tmapPixels, (selector, pixels) => {
      this.images.get(selector)!.pixels = pixels.slice(); this.nearest.delete(selector);
      const illustration = this.illustrations.get(selector);
      if (illustration?.kind===4) illustration.footfall.value=stepOffset(pixels,this.images.get(selector)!.width);
      const texture = this.flatTextures.get(selector);
      if (texture) { texture.image.data = this.images.get(selector)!.pixels; texture.needsUpdate = true; }
      const shape=this.shapeTextures.get(selector);
      if (shape) {
        const {data,width,height}=shape.image;
        if (this.silhouette.write(pixels,width,height,data as Uint8Array,this.animatedShapes)) shape.needsUpdate=true;
      }
      const prefix = `${selector}:near`;
      this.geometries.get(prefix)?.dispose(); this.geometries.delete(prefix);
      for (const kind of ['opaque', 'translucent']) this.removeBatch(`${prefix}:${kind}`);
    });
    let paletteChanged = !this.frame;
    for (let i = 0; !paletteChanged && i < 256; i++) {
      paletteChanged = this.paletteData[i*4] !== frame.palette[i*3] ||
        this.paletteData[i*4+1] !== frame.palette[i*3+1] || this.paletteData[i*4+2] !== frame.palette[i*3+2];
    }
    if (paletteChanged) {
      let darkest = Infinity, lightest = -Infinity;
      for (let i = 0; i < 256; i++) {
        const light = frame.palette[i*3]! * .2126 + frame.palette[i*3+1]! * .7152 + frame.palette[i*3+2]! * .0722;
        if (light < darkest) { darkest = light; this.blendAnchors.x = i; }
        if (light > lightest) { lightest = light; this.blendAnchors.y = i; }
        this.paletteData[i * 4] = frame.palette[i * 3]!; this.paletteData[i * 4 + 1] = frame.palette[i * 3 + 1]!;
        this.paletteData[i * 4 + 2] = frame.palette[i * 3 + 2]!; this.paletteData[i * 4 + 3] = 255;
      }
      this.palette.needsUpdate = true;
    }
    // Advance the impact front in simulation ticks. Repeated draws reuse
    // its phase, but loads and repurposed entity slots must restart it.
    if (this.impacts.size && (!this.frame || this.frame.sessionGeneration!==frame.sessionGeneration ||
        this.frame.runtimeGeneration!==frame.runtimeGeneration || this.frame.tick>frame.tick)) this.impacts.clear();
    this.frame=frame;
    this.bySlot.clear();
    for (const row of frame.sprites) {
      this.bySlot.set(row.entity,row);
      if (!this.relief && explosion(row) && this.impacts.get(row.entity)?.source!==row.source) {
        this.impacts.set(row.entity,{source:row.source,start:frame.tick,jet:meteorJet(row, frame)});
      }
    }
    for (const id of this.impacts.keys()) {
      const row=this.bySlot.get(id);
      if (!row || !explosion(row)) this.impacts.delete(id);
    }
  }

  draw(camera: THREE.PerspectiveCamera, t: number, previousPositions: ReadonlyMap<number, Position>, replacedEntities?: ReadonlySet<number>,
    mirrorHeight?: number, scenery?: LivingScenery, bees?: LivingBees, mushrooms?: LivingMushrooms, worms?: LivingWorms): void {
    this.serial++; this.drawnSelectors.clear();
    this.breakers?.begin();
    for (const batch of this.batches.values()) { batch.used = 0; batch.mesh.count = 0; batch.mesh.visible = false; }
    this.metrics.visible = this.metrics.batches = this.metrics.triangles = 0;
    const shadowGeometry = this.contactShadows?.geometry;
    if (shadowGeometry) shadowGeometry.instanceCount = 0;
    if (!this.frame) return;
    camera.updateMatrixWorld(); camera.getWorldPosition(this.eye); camera.getWorldQuaternion(this.worldQuat);
    this.projection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse); this.frustum.setFromProjectionMatrix(this.projection);
    const cameraPose = this.cameraPose;
    cameraPose.x = this.eye.x * UNIT; cameraPose.y = this.eye.z * UNIT;
    cameraPose.yaw = -camera.rotation.y * 1024 / Math.PI;
    const shadowBuffer = shadowGeometry?.getAttribute('footprint') as THREE.InstancedBufferAttribute | undefined;
    const canopy = shadowGeometry?.getAttribute('canopy') as THREE.InstancedBufferAttribute | undefined;
    const contactStrength = this.shadowsEnabled ? Number(this.opaque.uniforms.contactStrength!.value) : 0;
    let shadowCount = 0;
    const alpha = Math.max(0, Math.min(1, t));
    for (const row of this.frame.sprites) {
      // Mode 8 is a projected ground shadow. The airborne sprite has its own row.
      if (row.pixelMode === 8 || row.drawOrder === 0xffffffff || !row.height) continue;
      const { x: sx, y: sy, z: sz } = interpolateWorldSprite(row, previousPositions.get(row.entity), alpha);
      if (this.relief ? !admitsSprite(row, cameraPose, sx, sy)
        : !admitsLandscapeSprite(row, cameraPose, LIVING_WORLD_SPRITE_RANGE, sx, sy)) continue;
      const image = this.images.get(row.selector);
      if (!image) { if (this.unavailable.has(row.selector)) continue; throw new Error(`Unbound native TMAP ${row.selector}`); }
      if (row.pixelMode > 8) throw new Error(`Unsupported native sprite pixel mode ${row.pixelMode}`);
      const blast = !this.relief && explosion(row);
      const impact = blast ? this.impacts.get(row.entity) : undefined;
      const seed = impact ? (row.entity * 0.61803399) % 1 : 0;
      const h = (row.height / UNIT) * (impact?.jet ? 0.17 + 0.68 * seed ** 2 : 1);
      const x = this.eye.x + wrappedDelta(sx / UNIT, this.eye.x), z = this.eye.z + wrappedDelta(sy / UNIT, this.eye.z);
      this.pos.set(x, sz / UNIT, z);
      let rotation = this.worldQuat;
      if (impact?.jet) {
        // Point the trailing edge back at the impact in perspective, even
        // when flying through it. A little scatter breaks up the spokes.
        const head = this.sphere.center.copy(this.pos).applyMatrix4(camera.matrixWorldInverse);
        const end = this.jetCenter.addVectors(this.pos, impact.jet).applyMatrix4(camera.matrixWorldInverse);
        const right = end.x * head.z - head.x * end.z, up = end.y * head.z - head.y * end.z;
        const angle = Math.atan2(right, -up) + 0.57 * ((row.entity * 0.41421) % 1 - 0.5);
        rotation = this.jetQuat.setFromAxisAngle(this.jetAxis, angle).premultiply(this.worldQuat);
      }
      this.sphere.center.set(0, h / 2, 0).applyQuaternion(rotation).add(this.pos);
      this.sphere.radius = Math.hypot(h * image.width / image.height, h, h * .2) / 2;
      const visible = this.frustum.intersectsSphere(this.sphere);
      const spark = !this.relief && isFireball(row);
      const fire = !this.relief && standingFire(row);
      const plume = !this.relief && checkpointSmoke(row);
      const transparent = plume || fire || blast || spark || row.pixelMode === 2 || row.pixelMode === 3 || row.pixelMode >= 6;
      const noReflection = transparent || row.entity <= 0 || row.entity >= 1000 || (row.controlFlags & 0x20) !== 0;
      if (!visible) {
        if (mirrorHeight === undefined || noReflection) continue;
        const y = this.sphere.center.y;
        this.sphere.center.y = 2 * mirrorHeight - y;
        const visibleInWater = this.frustum.intersectsSphere(this.sphere);
        this.sphere.center.y = y;
        if (!visibleInWater) continue;
      }
      if (visible && shadowBuffer && this.planes && contactStrength > 0 && shadowCount < MAX_CONTACT_SHADOWS &&
          castsContactShadow(row)) {
        const distance2 = (this.eye.x - x) ** 2 + (this.eye.z - z) ** 2;
        if (distance2 < 72 ** 2) {
          spriteContactShadow(this.pos.y - terrainHeight(this.planes, x, z), h * image.width / image.height, h, this.contact);
          const opacity = this.contact.opacity * contactStrength * Math.min(1, (72 ** 2 - distance2) / (72 ** 2 - 48 ** 2));
          if (opacity > .005) {
            canopy!.setX(shadowCount,0);
            shadowBuffer.setXYZW(shadowCount++, x, z, this.contact.radius, opacity);
          }
        }
      }
      if (replacedEntities?.has(row.entity)) { if (visible && image.animated) this.drawnSelectors.add(row.selector); continue; }
      const tree = row.pixelMode<=1 && scenery?.placeTree(row,this.pos,noReflection);
      if (tree && visible && shadowBuffer && contactStrength>0 && shadowCount<MAX_CONTACT_SHADOWS) {
        const opacity = .51*contactStrength*(1-THREE.MathUtils.smoothstep(this.pos.distanceTo(this.eye),45,75));
        if (opacity>.005) {
          canopy!.setX(shadowCount,h);
          shadowBuffer.setXYZW(shadowCount++,x,z,Math.min(7.5,h*.6),opacity);
        }
      }
      if (row.pixelMode <= 1 && (tree || bees?.place(row,this.pos,this.eye,noReflection) ||
        mushrooms?.place(row,this.pos,this.eye,image.width/image.height) ||
        worms?.place(row,this.pos,this.eye,noReflection,image.pixels,this.frame.palette))) {
        if (visible) {
          this.metrics.visible++;
          if (image.animated) this.drawnSelectors.add(row.selector);
        }
        continue;
      }
      const near = this.relief && !transparent && this.sphere.center.distanceToSquared(this.eye) < FAR_RELIEF * FAR_RELIEF;
      const shapeKey = `${row.selector}:${near ? 'near' : 'far'}`;
      let geometry = this.geometries.get(shapeKey);
      if (!geometry) {
        geometry = near ? voxelSpriteGeometry(image.pixels, image.width, image.height, true)
          : new THREE.PlaneGeometry(image.width / image.height, 1).translate(0, .5, 0);
        this.geometries.set(shapeKey, geometry);
      }
      const breaker = !this.relief && !transparent && isBreaker(row) && !!this.opaque.uniforms.billows!.value;
      if (breaker && visible && Math.abs(this.pos.y) < .5)
        this.breakers?.place(x,z,h*image.width/image.height,this.eye.distanceTo(this.pos));
      const key = `${shapeKey}:${transparent ? 'translucent' : breaker ? 'wave' : 'opaque'}`;
      let batch = this.batches.get(key);
      if (!batch || batch.used === batch.capacity) {
        const previous = batch, capacity = previous ? previous.capacity * 2 : 4;
        const material = near ? this.opaque : this.flatMaterial(row.selector, image, transparent, breaker);
        const mesh = new THREE.InstancedMesh(geometry, material, capacity);
        mesh.frustumCulled = false; mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
        if (previous) {
          mesh.instanceMatrix.array.set(previous.mesh.instanceMatrix.array);
          if (previous.mesh.instanceColor) { mesh.instanceColor = new THREE.InstancedBufferAttribute(new Float32Array(capacity * 3), 3); mesh.instanceColor.array.set(previous.mesh.instanceColor.array); }
          this.scene.remove(previous.mesh); previous.mesh.dispose();
        }
        batch = { mesh, capacity, used: previous?.used ?? 0, touched: this.serial }; this.scene.add(mesh); this.batches.set(key, batch);
      }
      this.scale.set(row.mirrored ? -h : h, h, h);
      if (impact?.jet) this.scale.x *= 0.048 + 0.037 * seed;
      this.matrix.compose(this.pos, rotation, this.scale); batch.mesh.setMatrixAt(batch.used, this.matrix);
      const smoke = plume || (!this.relief && transparent && row.baseTmap === 63 && row.renderParameter >= 9 && row.renderParameter <= 16);
      const flags = 128 * Number(blast) + 64 * Number(fire) + 32 * Number(spark) + 16 * Number(smoke) + Number(noReflection) + (this.opaque.defines.CAVE_LIGHTING
        ? 2 * Number(isFireball(row)) + 4 * Number(this.relief ? isCaveMushroom(row) : isLivingMushroom(row)) : 0) + 8 * Number(isDemonPortal(row));
      const pixelMode = this.relief ? row.pixelMode : landscapeSpritePixelMode(row.pixelMode);
      this.color.setRGB(pixelMode / 255 + flags, row.ownerColor / 255, (row.brightness >> 8) / 255);
      if (fire || blast || smoke) {
        this.color.g=impact ? seed : (row.entity*.61803399)%1;
        if (smoke) this.color.b=plume ? (row.renderParameter-67)/7 : -1;
        if (impact) this.color.b=Math.min(.995,Number(this.frame.tick-impact.start)/6 + (impact.jet ? 0.14 + 0.14 * (1 - seed) : 0));
      }
      batch.mesh.setColorAt(batch.used, this.color); batch.used++; batch.touched = this.serial;
      if (visible) {
        this.metrics.visible++;
        this.metrics.triangles += (geometry.index?.count ?? 0) / 3;
        if (image.animated) this.drawnSelectors.add(row.selector);
      }
    }
    for (const [key, batch] of this.batches) {
      if (!batch.used) { if (this.serial - batch.touched > 180) this.removeBatch(key); continue; }
      batch.mesh.count = batch.used; batch.mesh.visible = true; batch.mesh.instanceMatrix.needsUpdate = true;
      if (batch.mesh.instanceColor) batch.mesh.instanceColor.needsUpdate = true;
      this.metrics.batches++;
    }
    for (const [key, geometry] of this.geometries) {
      if (!this.batches.has(`${key}:opaque`) && !this.batches.has(`${key}:translucent`) && !this.batches.has(`${key}:wave`)) {
        geometry.dispose(); this.geometries.delete(key);
      }
    }
    this.metrics.cachedGeometries = this.geometries.size;
    if (shadowGeometry && shadowBuffer && shadowCount) {
      shadowGeometry.instanceCount = shadowCount;
      shadowBuffer.clearUpdateRanges();
      shadowBuffer.addUpdateRange(0, shadowCount * 4);
      shadowBuffer.needsUpdate = true;
      canopy!.clearUpdateRanges();
      canopy!.addUpdateRange(0,shadowCount);
      canopy!.needsUpdate=true;
    }
  }

  /** Sample the current source art for a native damaged volume, in top-left UV coordinates. */
  colorForNativeFace(slot: number, u: number, v: number): THREE.Color | undefined {
    const row = this.bySlot.get(slot), frame = this.frame;
    if (!row || !frame || !Number.isFinite(u) || !Number.isFinite(v)) return undefined;
    const image = this.images.get(row.selector); if (!image) return undefined;
    const sx = Math.min(image.width - 1, Math.max(0, Math.floor((row.mirrored ? 1 - u : u) * image.width)));
    const sy = Math.min(image.height - 1, Math.max(0, Math.floor(v * image.height)));
    let nearest = this.nearest.get(row.selector);
    if (!nearest) {
      // Multi-source breadth-first fill finds the closest opaque texel in Manhattan distance.
      nearest = new Int32Array(image.pixels.length); nearest.fill(-1);
      const queue = new Int32Array(image.pixels.length); let head = 0, tail = 0;
      for (let i = 0; i < image.pixels.length; i++) if (image.pixels[i]) { nearest[i] = i; queue[tail++] = i; }
      while (head < tail) {
        const at = queue[head++]!, x = at % image.width, y = Math.floor(at / image.width);
        const visit = (to: number) => { if (nearest![to] === -1) { nearest![to] = nearest![at]!; queue[tail++] = to; } };
        if (x > 0) visit(at - 1); if (x + 1 < image.width) visit(at + 1);
        if (y > 0) visit(at - image.width); if (y + 1 < image.height) visit(at + image.width);
      }
      this.nearest.set(row.selector, nearest);
    }
    const at = nearest[sy * image.width + sx]!; if (at < 0) return undefined;
    let index = image.pixels[at]!;
    if (row.pixelMode === 4) index = this.blendBytes[(row.ownerColor << 8) | index]!;
    if (row.pixelMode === 5) index = this.blendBytes[(index << 8) | row.ownerColor]!;
    if (row.pixelMode === 1 || row.pixelMode === 6 || row.pixelMode === 7) index = this.shadeBytes[(row.brightness & 0xff00) | index]!;
    return new THREE.Color().setRGB(frame.palette[index * 3]! / 255, frame.palette[index * 3 + 1]! / 255,
      frame.palette[index * 3 + 2]! / 255, THREE.SRGBColorSpace);
  }

  private removeBatch(key: string): void {
    const batch = this.batches.get(key); if (!batch) return;
    this.scene.remove(batch.mesh); batch.mesh.dispose(); this.batches.delete(key);
  }
  releaseSpriteBuffers(): void {
    for (const geometry of this.geometries.values()) geometry.dispose();
    for (const material of this.flatMaterials.values()) material.dispose();
    for (const texture of this.flatTextures.values()) texture.dispose();
    for (const texture of this.shapeTextures.values()) texture.dispose();
    for (const {texture} of this.illustrations.values()) texture.dispose();
    this.albedoTexture?.dispose();
  }

  dispose(): void {
    if (this.contactShadows) {
      this.scene.remove(this.contactShadows);
      this.contactShadows.geometry.dispose();
      this.contactShadows.material.dispose();
    }
    for (const key of this.batches.keys()) this.removeBatch(key);
    this.releaseSpriteBuffers();
    if (this.spriteAlbedo && 'close' in this.spriteAlbedo.image) this.spriteAlbedo.image.close();
    this.flatMaterials.clear(); this.flatTextures.clear(); this.shapeTextures.clear();
    this.illustrations.clear();
    this.geometries.clear(); this.palette.dispose(); this.shade.dispose(); this.blend.dispose(); this.opaque.dispose(); this.translucent.dispose();
  }
}
