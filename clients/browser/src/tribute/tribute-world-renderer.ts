import { SpellEffects } from './spell-effects';
import { flightRenderer, releaseFlightScene } from '../flight-renderer';
import { LivingWorms } from './living-worms';
import { releaseFlightBuffers } from './living-recovery';
import { LivingAir, caveAirGlsl } from './living-air';
import { LivingVisibility, visibilityGlsl } from './living-visibility';
import * as THREE from 'three';
import { WorldFrameMotion,
  assetBytes, mapScreenToHudPoint, TmapDrawGate, type TmapDraw,
  applySourceProjection,
  sourceViewportRect,
  type TerrainPlanes,
  type TmapPixels,
  type WorldAssetManifest,
  type WorldFrame,
} from '../original-world-data';
import { fetchBytesTracked, type AssetProgressTracker, type ArtPack } from '../original-art-pack';
import { LivingMushrooms } from './living-mushrooms';
import { LivingBees } from './living-bees';
import { chartPoint, chartWidth } from './living-chart';
import { LivingHud } from './living-hud';
import { LivingScenery } from './living-scenery';
import { WindField } from './wind';
import { TributeFlora, TRIBUTE_FLORA_LAYER } from './flora';
import { TributeVfx } from './vfx';
import type { SourceCamera } from '../original-world-renderer';
import type { HudGeometryPlan } from '../original-hud';
import { sourceMinimap, sourceSplitMap, splitMapProjection } from '../original-split-map';
import {
  ATMOSPHERE_PRESETS,
  biomeFromMapType,
  caveHorizon,
  initialQuality,
  livingNights,
  FlightResolution, laptopScale, recordingScale,
  type AtmospherePresetId,
  type BiomeKind,
  type BiomePalette,
  type QualityTier,
} from './atmosphere';
import { SPRITE_SHADOW_LAYER, VoxelSprites } from './voxel-sprites';
import { TemporalResolve } from './temporal-resolve';
import { VoxelDisplay } from './voxel-display';
import { OriginalVoxels, type VoxelProjection } from '../original-voxels';
import { createTributeSky } from './sky';
import { LivingExposure } from './living-light';
import { prepareFlightMaterials, type FlightMaterials } from './flight-materials';
import { flightTiles, TributeTerrain } from './terrain';
import { createTributeWater } from './water';
import { WindowLights } from './window-lights';
import { CaveDetails, CaveLightField, MAX_SPELL_LIGHTS, SpellLights, SpellTrails, WATER_HEIGHT } from './world-lighting';
import { tributeStudyParameters, type TributeStudyParameter } from './source-material';

const UNIT = 64;

export type FlightArtLoader = (world: WorldAssetManifest, blob: Uint8Array, maxTextureSize: number,
  onTerrain?: (tiles: NonNullable<LivingWorldArt['terrainPbr']>) => void) => Promise<LivingWorldArt | undefined>;

type LivingWorldArt = Pick<ArtPack, 'terrainPbr' | 'spriteAlbedo'>;

export interface TributeStateSnapshot {
  preset: AtmospherePresetId;
  biome: BiomeKind;
  quality: QualityTier;
}

function rawTexture(bytes: Uint8Array, width: number, height: number, format: THREE.PixelFormat = THREE.RedFormat): THREE.DataTexture {
  const texture = new THREE.DataTexture(bytes, width, height, format, THREE.UnsignedByteType);
  texture.minFilter = texture.magFilter = THREE.NearestFilter;
  texture.generateMipmaps = false;
  texture.colorSpace = THREE.NoColorSpace;
  texture.unpackAlignment = 1;
  texture.needsUpdate = true;
  return texture;
}

/**
 * Clean-room procedural Three.js world renderer ("as if Bullfrog made it today")
 * that shares the exact simulation, camera, and 640x480 HUD/minimap contract
 * with the mission’s terrain tiles and presentation-only atmospheric layers.
 */
export class TributeWorldRenderer {
  onError: (error: unknown) => void = () => {};
  onDrawRate?: (fps: number, simHz: number) => void;
  onGraphicsLoss?: (lost: boolean) => void;
  private graphicsLost = false;
  get waitingForGraphics() { return this.graphicsLost; }
  onStateChange?: (state: TributeStateSnapshot) => void;
  readonly gpu: string;
  onTmapDraw: (draw: TmapDraw) => void = () => {};
  private readonly drawGate = new TmapDrawGate();
  private readonly sprites: VoxelSprites;
  private readonly voxelDisplay?: VoxelDisplay;
  private readonly volumes?: OriginalVoxels;
  private appliedVoxelKey = '';
  private lastVoxelState: VoxelProjection | null = null;

  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.PerspectiveCamera(60, 1, 0.25, 900);
  private readonly visibility?: LivingVisibility;
  private readonly air?: LivingAir;
  private outdoor?: import('./original-webgpu.mjs').OutdoorRenderer;

  static wantsWebGPU() {
    const params = new URLSearchParams(location.search);
    return params.get('gpu') === 'webgpu' && params.get('aa') !== 'temporal';
  }
  private readonly scenery?: LivingScenery;
  private readonly bees?: LivingBees;
  private readonly worms?: LivingWorms;
  private readonly mushrooms?: LivingMushrooms;
  readonly flightHud?: LivingHud;
  private readonly hudQuad = new THREE.PlaneGeometry(2, 2);
  private readonly hudScene = new THREE.Scene();
  private readonly hudCamera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);

  private readonly biome: BiomeKind;
  private readonly mapType: number;
  private readonly wind = new WindField();
  private readonly vfx: TributeVfx;
  private readonly flora?: TributeFlora;
  private presetId: AtmospherePresetId = 'arabian_nights';
  private readonly resolution: FlightResolution;
  private quality: QualityTier = 'ultra';

  private readonly hemiLight: THREE.HemisphereLight;
  private readonly dirLight: THREE.DirectionalLight;
  private readonly sky: ReturnType<typeof createTributeSky>;
  private readonly terrain: TributeTerrain;
  private readonly water: ReturnType<typeof createTributeWater>;
  private readonly study = tributeStudyParameters(new URLSearchParams(location.search));
  private reflectionsEnabled = false;
  private shadowsEnabled = true;
  private readonly studyControls = {
    values: this.study,
    set: (name: TributeStudyParameter, value: number) => {
      if (!Object.hasOwn(this.study, name) || !Number.isFinite(value)) throw new Error('Invalid graphics study parameter');
      this.study[name] = Math.max(0, Math.min(1, value));
      this.applyStudyParameter(name); this.dirty = true;
    },
  };

  private applyStudyParameter(name: TributeStudyParameter): void {
    const value = this.study[name];
    const effective = name === 'contact' && !this.shadowsEnabled ? 0 : value;
    this.terrain.setStudyParameter(name, effective);
    this.sprites.setStudyParameter(name, effective);
    this.water.setStudyParameter(name, name === 'reflection' && !this.reflectionsEnabled ? 0 : value);
  }

  private readonly magic?: SpellEffects;
  private readonly spellLights = new SpellLights();
  private readonly caveLighting?: CaveLightField;
  private readonly caveDetails?: CaveDetails;
  private readonly outdoorTrails?: SpellTrails;
  private readonly windowLights?: WindowLights;

  private readonly shadeBytes: Uint8Array;
  private readonly mapColors: Uint8Array;
  private readonly mapSine: DataView;
  private readonly mapDivider: number;
  private readonly mapCave: boolean;

  private readonly paletteBytes = new Uint8Array(256 * 4);
  private readonly palette: THREE.DataTexture;
  private readonly hudBytes = new Uint8Array(640 * 480 * 2);
  private readonly hud: THREE.DataTexture;
  private transferBytes = new Uint8Array(256 * 256);
  private transferCapacity = 256;
  private transfer: THREE.DataTexture;
  private readonly hudMaterial: THREE.RawShaderMaterial;

  private planes: TerrainPlanes | null = null;
  private frame: WorldFrame | null = null;
  private sourceCamera: SourceCamera | null = null;
  private readonly motion = new WorldFrameMotion();
  private fov = 1;
  private viewportSize = 40;
  private mapOpen = false;
  private playing = false;
  private dirty = false;
  private lastDraw = 0;
  private drawCount = 0;
  private drawRateStart = performance.now();
  private simTickStart: bigint | null = null;
  private simTimeStart = 0;
  private simRate = 0;
  private width = 1;
  private height = 1;
  private raf = 0;
  private disposed = false;
  private loadDetail?: () => Promise<void>;

  private readonly keyHandler: (e: KeyboardEvent) => void;

  static async load(
    canvas: HTMLCanvasElement, apiBase = '/original-api', voxel = false, tracker?: AssetProgressTracker,
    loadArt?: FlightArtLoader,
    localBlob?: ArrayBuffer, localManifest?: ArrayBuffer, preview?: string,
  ): Promise<TributeWorldRenderer> {
    tracker?.setStage('Downloading mission terrain…');
    const query = preview ? '?frames=base&preview=' + encodeURIComponent(preview) : '?frames=base';
    const materials = (localManifest ? Promise.resolve(new Response(localManifest))
      : fetch(`${apiBase}/world-assets/manifest${query}`, { signal: AbortSignal.timeout(15000) }))
      .then(async response => {
        if (!response.ok) throw new Error(`Failed to load world-assets manifest (${response.status})`);
        const manifest = await response.json() as WorldAssetManifest;
        // Both night palettes use the same geometry and procedural materials.
        const prepared = voxel ? undefined : await prepareFlightMaterials(biomeFromMapType(manifest.map_type));
        return { manifest, prepared };
      });
    const assets = Promise.all([
      materials, localBlob ? new Uint8Array(localBlob) : fetchBytesTracked(`${apiBase}/world-assets/blob${query}`, AbortSignal.timeout(60000), tracker),
    ]);
    const webgpu = !voxel && TributeWorldRenderer.wantsWebGPU();
    const context = canvas.getContext('webgl2', { alpha: webgpu, antialias: false, powerPreference: voxel ? 'default' : 'high-performance' });
    const [{ manifest, prepared }, blob] = await assets;
    if (!context) throw new Error('Living World requires WebGL2');
    const size = context.getParameter(context.MAX_TEXTURE_SIZE);
    const art = !loadArt ? undefined : voxel ? await loadArt(manifest, blob, size) : { terrainPbr: flightTiles(manifest, blob) };
    tracker?.setStage('Preparing terrain and atmosphere…');
    const flight = new TributeWorldRenderer(canvas, context, manifest, blob, voxel, art, prepared);
    if (webgpu && flight.biome !== 'cave' && context.getContextAttributes()?.alpha) {
      try {
        const { createOutdoor } = await import('./original-webgpu.mjs');
        flight.outdoor = await createOutdoor(flight);
      } catch (error) {
        canvas.dataset.webgpu = 'fallback';
        console.warn('Keeping WebGL for this mission.', error);
      }
    }
    if (preview && !voxel) flight.prepareRoomPrograms();
    if (loadArt && !voxel) {
      flight.loadDetail = async () => {
        const pack = await loadArt(manifest, blob, size, tiles => {
          if (flight.disposed) return;
          flight.terrain.setMaterials(tiles);
          flight.windowLights?.setMaterials(tiles);
          flight.dirty = true;
        });
        if (flight.disposed && pack?.spriteAlbedo && 'close' in pack.spriteAlbedo.image) pack.spriteAlbedo.image.close();
        if (!flight.disposed && pack?.spriteAlbedo) {
          flight.sprites.setPaint(pack.spriteAlbedo);
          flight.dirty = true;
        }
      };
    }
    return flight;
  }

  private constructor(private readonly canvas: HTMLCanvasElement, context: WebGL2RenderingContext,
    manifest: WorldAssetManifest, blob: Uint8Array, private readonly voxel: boolean, art?: LivingWorldArt, prepared?: FlightMaterials) {
    this.mapType = manifest.map_type;
    this.biome = biomeFromMapType(this.mapType, assetBytes(blob, manifest.palette.rgb8, 768)[0]);
    this.shadeBytes = assetBytes(blob, manifest.palette.shade_lut, 65536);
    this.mapColors = assetBytes(blob, manifest.terrain.map_colors, 256);
    const sine = assetBytes(blob, manifest.terrain.sine, 2048 * 4);
    this.mapSine = new DataView(sine.buffer, sine.byteOffset, sine.byteLength);
    this.mapDivider = assetBytes(blob, manifest.palette.clrn, 4096)[0]!;
    this.mapCave = manifest.map_type === 2;

    this.renderer = flightRenderer(canvas, context);
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.1;
    const gl = this.renderer.getContext();
    const debug = gl.getExtension('WEBGL_debug_renderer_info');
    this.gpu = debug ? String(gl.getParameter(debug.UNMASKED_RENDERER_WEBGL)) : String(gl.getParameter(gl.RENDERER));

    this.resolution=new FlightResolution(this.gpu);
    if (!voxel) this.quality = initialQuality(this.gpu);
    const initial = this.currentPalette();
    if (initial.biome === 'night' && art?.terrainPbr?.emissiveRgba)
      this.windowLights = new WindowLights(art.terrainPbr, manifest.terrain.uv_groups);
    if (initial.isCave) {
      this.caveLighting = new CaveLightField();
      if (!voxel) this.mushrooms = new LivingMushrooms(this.scene, this.spellLights, this.caveLighting);
      this.caveDetails = new CaveDetails(this.scene, this.caveLighting, !voxel);
    } else if (!voxel) {
      this.outdoorTrails = new SpellTrails(this.scene, true);
    }
    this.scene.fog = new THREE.FogExp2(initial.fogColor, initial.fogDensity);

    this.hemiLight = new THREE.HemisphereLight(initial.hemiSky, initial.hemiGround, initial.hemiIntensity);
    this.dirLight = new THREE.DirectionalLight(initial.dirColor, initial.dirIntensity);
    this.dirLight.position.set(initial.sunDir[0], initial.sunDir[1], initial.sunDir[2]).multiplyScalar(200);
    this.scene.add(this.hemiLight, this.dirLight);

    this.sky = createTributeSky(initial, voxel, prepared?.clouds);
    this.terrain = new TributeTerrain(initial, { manifest, blob, prepared, terrainPbr: art?.terrainPbr, smooth: !voxel,
      anisotropy: Math.min(8, this.renderer.capabilities.getMaxAnisotropy()),
      caveLighting: this.caveLighting, spellLights: this.spellLights, windowLights: this.windowLights });
    if (this.mushrooms) this.terrain.material.uniforms.contacts!.value=this.mushrooms.colonies.texture;
    if (!voxel && !initial.isCave) {
      const weather=this.sky.mesh.material.uniforms;
      for(const key of ['weather','cloudTravel','cloudDensity']) this.terrain.material.uniforms[key]=weather[key]!;
    }
    this.terrain.material.uniforms.stormShadow={value:this.wind.uniforms.whirl.value[0]!};
    this.vfx = new TributeVfx(!voxel, voxel ? undefined : this.terrain.waterData);
    if (this.terrain.architecture) this.terrain.architecture.fracture.vfx=this.vfx;
    if (this.terrain.architecture) this.terrain.architecture.onBreak =
      (x,y,z,collapse)=>this.vfx.masonryBreak(x,y,z,collapse);
    if (!voxel) {
      this.magic=new SpellEffects(this.vfx,this.terrain.architecture?.fracture,initial.biome,this.wind);
      const earth=this.magic.earth;
      if(earth)this.terrain.onDeform=(old,next,indices,count)=>{
        earth.deform(old,next,indices,count);
        this.scenery?.markRows(indices,count);
      };
      this.scene.add(this.magic.mesh);
    }
    if (voxel) this.flora = new TributeFlora(this.study.mist);
    if (!voxel && !initial.isCave) {
      this.scenery = new LivingScenery(this.wind, this.spellLights, this.terrain.erosion, this.terrain);
      this.terrain.material.uniforms.contacts!.value = this.scenery.contacts;
      this.scene.add(this.scenery.group);
    }
    if (!voxel) this.worms = new LivingWorms(this.scene,this.spellLights,this.terrain.erosion,this.terrain.light?.texture,this.caveLighting);
    if (!voxel) this.bees = new LivingBees(this.scene, this.spellLights, this.caveLighting, this.terrain.light?.texture);
    this.camera.layers.enable(TRIBUTE_FLORA_LAYER);
    this.camera.layers.enable(SPRITE_SHADOW_LAYER);
    this.water = createTributeWater(initial, this.terrain.waterMask, this.terrain.heightTexture, this.terrain, this.wind.uniforms, this.spellLights, this.caveLighting, this.windowLights, !voxel, this.vfx.sea);
    if (this.caveLighting) this.caveLighting.uniforms.lavaShore.value = this.water.shoreTexture;
    this.sprites = new VoxelSprites(this.scene, manifest, blob, {
      breakers: this.water.breakers,
      billows: this.vfx.billows, lightField: this.terrain.light?.texture, ground: this.terrain.heightTexture, water: this.terrain.waterMask, relief: voxel, spriteAlbedo: art?.spriteAlbedo,
      caveLighting: this.caveLighting, spellLights: this.spellLights, windowLights: voxel ? undefined : this.windowLights,
    });
    if (voxel) {
      const software = this.resolution.software;
      this.quality = software ? 'laptop' : 'ultra';
      this.voxelDisplay = new VoxelDisplay(software);
      this.volumes = new OriginalVoxels(undefined,
        (volume, removed, faces) => this.terrain.buildNativeInterior(volume, removed, faces));
      this.scene.add(this.volumes.group);
      this.sky.mesh.renderOrder = 1;
    }
    this.terrain.bindWorldLayers(this.water.shoreTexture, this.vfx.getScorchUniforms());
    this.scenery?.bindGroundHeat(this.terrain.material);
    if (this.terrain.talus) this.scene.add(this.terrain.talus.mesh,this.terrain.talus.pendants,this.terrain.talus.drops);
    if (this.terrain.architecture) this.scene.add(this.terrain.architecture.group);
    this.scene.add(this.sky.mesh, this.terrain.group, this.water.mesh, this.vfx.group);
    if (this.flora) this.scene.add(this.flora.group);
    for (const key of Object.keys(this.study) as TributeStudyParameter[]) this.applyStudyParameter(key);
    Object.assign(window, { tributeStudy: this.studyControls });

    this.palette = rawTexture(this.paletteBytes, 256, 1, THREE.RGBAFormat);
    this.hud = rawTexture(this.hudBytes, 640, 480, THREE.RGFormat);
    this.transfer = rawTexture(this.transferBytes, 256, this.transferCapacity);

    if(!voxel) {
      this.visibility=new LivingVisibility(!initial.isCave);
      this.air=new LivingAir(this.visibility,initial.isCave ? {
        light:this.terrain.light!.texture,drift:this.terrain.erosion,
      } : undefined);
      this.visibility.register(this.terrain.group,true);
      if(this.terrain.architecture) this.visibility.register(this.terrain.architecture.group);
      if(this.scenery) this.visibility.register(this.scenery.group);
    }
    this.hudMaterial = new THREE.RawShaderMaterial({
      defines:voxel ? {} : initial.isCave ? { WORLD_DEPTH:1, CAVE_ASH:1 } : { WORLD_DEPTH:1, SUN_SHADOWS:1 },
      glslVersion: THREE.GLSL3,
      transparent: true,
      depthTest: false,
      depthWrite: false,
      uniforms: {
        palette: { value: this.palette },
        hud: { value: this.hud },
        hudTransfer: { value: this.transfer },
        ...this.visibility?.uniforms,
        ...this.air?.uniforms,
        worldBuffer: { value: null },
        scenePyramid: { value: null },
        compositeWorld: { value: false },
        sceneGain: { value: 1 },
        blastMap: { value: this.vfx.blasts.texture },
        blastEast: { value: this.magic?.blastEast ?? new THREE.Vector4() },
        blastSouth: { value: this.magic?.blastSouth ?? new THREE.Vector3() },
        funnel: {value:this.magic?.twister.path??[new THREE.Vector4(0,0,0,0),new THREE.Vector4()]},
        arcPath: { value: this.magic?.arc.optics ?? Array.from({length:4},()=>new THREE.Vector4()) },
        spellPressure: this.magic?.pressure ?? { value: 0 },
        spellLens: { value: this.magic?.lens ?? new THREE.Vector4(0,0,0,0) },
        viewport: { value: new THREE.Vector2(1, 1) },
        mapOpen: { value: false },
        useTransfer: { value: false },
      },
      vertexShader: `precision highp float; in vec3 position; in vec2 uv; out vec2 screenUv;
        void main() { screenUv = uv; gl_Position = vec4(position.xy, 0., 1.); }`,
      fragmentShader: `precision highp float;
        uniform sampler2D palette, hud, hudTransfer; uniform vec2 viewport; uniform bool mapOpen, useTransfer;
        uniform sampler2D worldBuffer;
        #ifdef TEMPORAL
          uniform sampler2D scenePyramid;
        #else
          #define scenePyramid worldBuffer
        #endif
        uniform bool compositeWorld;
        uniform float sceneGain;
        uniform vec4 arcPath[4],funnel[2];
        uniform vec4 spellLens;
        uniform float spellPressure;
        uniform vec4 blastEast;
        uniform vec3 blastSouth;
        uniform sampler2D blastMap;
        in vec2 screenUv; out vec4 fragColor;
        #ifdef WORLD_DEPTH
          ${visibilityGlsl}
        #endif
        #ifdef CAVE_ASH
          ${caveAirGlsl}
        #endif
        vec3 radiance(float level) {
          vec3 blur=max(vec3(0.),textureLod(scenePyramid,screenUv,level).rgb);
          float peak=max(blur.r,max(blur.g,blur.b));
          return blur*smoothstep(.51,1.12,peak);
        }
        void worldPixel() {
          if (!compositeWorld) discard;
          // This pass only touches the flight view. Keep palette UI, maps
          // and help at fixed brightness. The shoulder fits over-range fire
          // and glass back into the display without whitening their edges.
          vec2 sceneUv=screenUv;
          float scatter=0.;
          #ifdef CAVE_ASH
            float heat;
            sceneUv=throughAsh(screenUv,heat);
          #endif
          #ifdef WORLD_DEPTH
            if(funnel[0].w>0.){
              vec3 p=eyePoint(sceneUv,textureLod(worldDepth,sceneUv,0.).r);
              vec3 a=funnel[0].xyz,v=funnel[1].xyz-a,ray=normalize(p);
              vec3 axis=v-ray*dot(v,ray);
              float t=clamp(-dot(axis,a)/max(.0001,dot(axis,axis)),0.,1.);
              vec3 q=a+t*v;
              float z=dot(q,ray);
              if(z>.45 && z<length(p)+.1){
                vec2 d=(ray*z-q).xy;
                float r=length(ray*z-q)/(1.4+3.7*t*t);
                float k=(1.-smoothstep(.35,2.3,r))*funnel[0].w;
                float wave=sin(41.*t+funnel[1].w*9.+r*3.);
                sceneUv+=vec2(-d.y,d.x)/max(.9,length(d))*k*(.0027+.0019*wave);
              }
            }
            if(arcPath[0].w+arcPath[2].w>0.){
              vec3 scenePoint=eyePoint(sceneUv,textureLod(worldDepth,sceneUv,0.).r);
              vec3 ray=normalize(scenePoint);
              // Closest point on the discharge to this viewing ray.
              // Reject portions behind the first visible surface.
              for(int i=0;i<4;i+=2){
                vec4 a=arcPath[i],b=arcPath[i+1];
                if(a.w<=0.)continue;
                vec3 v=b.xyz-a.xyz,axis=v-ray*dot(v,ray);
                float t=clamp(-dot(axis,a.xyz)/max(dot(axis,axis),.0001),0.,1.);
                vec3 q=a.xyz+v*t;
                float depth=dot(q,ray);
                if(depth<.75 || depth>length(scenePoint)+.15)continue;
                vec3 delta=ray*depth-q;
                float r=length(delta),noise=sin(t*48.+b.w*37.+r*6.);
                float shock=1.-smoothstep(.0,1.05,abs(length(ray*max(0.,dot(ray,b.xyz))-b.xyz)-b.w*22.));
                float wave=(1.-smoothstep(.14,1.67,r))*noise+.84*shock;
                sceneUv+=delta.xy/max(.51,r)*wave*(.0036*a.w);
                scatter+=a.w*(.11*exp2(-.13*r*r)+.034*exp2(-.008*r*r));
              }
            }
            if(spellLens.w>0.){
              vec3 p=eyePoint(sceneUv,textureLod(worldDepth,sceneUv,0.).r);
              vec3 d=p-spellLens.xyz;
              // Closest point between the eye and the visible surface.
              // This bends the sky behind the shell, never foreground walls.
              float delay=0., strength=1.;
              if(spellPressure>0.) {
                d=p*clamp(dot(p,spellLens.xyz)/max(.0001,dot(p,p)),0.,1.)-spellLens.xyz;
                vec2 uv=(vec2(dot(d,blastEast.xyz),dot(d,blastSouth))+32.5)/65.;
                vec2 path=textureLod(blastMap,vec2(uv.x,(uv.y+blastEast.w)/3.),0.).rg;
                delay=path.r*(255./8.);
                strength=path.g;
              }
              float edge=length(d)+delay-spellLens.w;
              float wave=(1.-smoothstep(.0,1.25+spellPressure,abs(edge)))*clamp(edge*3.,-1.,1.);
              sceneUv+=d.xy/max(1.,length(d))*(.003+.011*spellPressure)*wave*strength;
            }
          #endif
          vec3 scene = max(vec3(0.),textureLod(worldBuffer,sceneUv,0.).rgb);
          #ifdef TEMPORAL
            // Even rejected samples take a round trip through half-float
            // history. Preserve native colour below that rounding error.
            vec3 current=textureLod(scenePyramid,sceneUv,0.).rgb;
            scene=mix(current,scene,smoothstep(vec3(.0005),vec3(.002),abs(scene-current)));
          #endif
          // Reuse the native scene pyramid for broad diffusion and
          // local contrast. The native instruments never enter this buffer.
          vec3 small = textureLod(scenePyramid,sceneUv,1.32).rgb;
          scene+=clamp(scene-small,vec3(-.13),vec3(.13))*.255;
          #ifdef WORLD_DEPTH
            scene=visibility(sceneUv,scene);
          #endif
          #ifdef CAVE_ASH
            scene+=heat*vec3(.493,.142,.071);
          #endif
          scene+=scatter*vec3(.27,.51,1.);
          float scale=log2(float(textureSize(worldBuffer,0).y)/720.);
          vec3 glow=radiance(2.68+scale)*.143+radiance(4.74+scale)*.096;
          scene=(max(vec3(0.),scene)+glow*(1.-min(scene,vec3(1.))))*sceneGain;
          float luma = dot(scene,vec3(.25,.62,.13));
          vec2 radius=screenUv-.5;
          scene *= 1. + .105*smoothstep(.04,.47,luma) - .139*dot(radius,radius);
          scene += vec3(.004,.008,.013)*(1.-smoothstep(.0,.29,luma));
          vec3 high = max(vec3(0.),scene-.79);
          scene = min(scene,vec3(.79)) + high/(1.+3.65*high);
          fragColor = vec4(scene,1.);
        }
        void main() {
          vec2 h;
          bool hudRegion = true;
          if (viewport.x * 3. > viewport.y * 4.) {
            float hudWidth = viewport.y * 4. / 3.;
            float hudLeft = (viewport.x - hudWidth) * .5;
            h = vec2((screenUv.x * viewport.x - hudLeft) * 640. / hudWidth, (1. - screenUv.y) * 480.);
            hudRegion = h.x >= 0. && h.x < 640.;
          } else {
            float logicalHeight = viewport.y * 640. / max(1., viewport.x);
            h = vec2(screenUv.x * 640., (1. - screenUv.y) * logicalHeight);
            if (mapOpen || logicalHeight <= 480.) { h.y = (1. - screenUv.y) * 480.; }
            else if (h.y >= logicalHeight - 120.) h.y += 480. - logicalHeight;
            else if (h.y >= 360.) hudRegion = false;
          }
          if (!hudRegion || h.x < 0. || h.x >= 640. || h.y < 0. || h.y >= 480.) { worldPixel(); return; }
          vec4 sampleHud = texelFetch(hud, ivec2(clamp(ivec2(floor(h)), ivec2(0), ivec2(639, 479))), 0);
          int idx = 0;
          if (useTransfer) {
            int code = int(sampleHud.r * 255. + .5) + (int(sampleHud.g * 255. + .5) << 8);
            if (code == 0) { worldPixel(); return; }
            if (code <= 256) idx = code - 1;
            else idx = int(texelFetch(hudTransfer, ivec2(0, code - 257), 0).r * 255. + .5);
          } else {
            if (sampleHud.g < .5) { worldPixel(); return; }
            idx = int(sampleHud.r * 255. + .5);
          }
          fragColor = vec4(texelFetch(palette, ivec2(idx, 0), 0).rgb, 1.);
        }`,
    });
    this.hudScene.add(new THREE.Mesh(this.hudQuad, this.hudMaterial));

    if (!voxel && new URLSearchParams(location.search).get('hud') !== 'classic')
      this.flightHud = new LivingHud(this.hudScene,this.biome);
    this.keyHandler = (e: KeyboardEvent) => {
      if (e.repeat) return;
      if (e.key === 'g' || e.key === 'G') {
        this.setQuality(this.quality === 'ultra' ? 'laptop' : 'ultra');
      } else if (e.key === 't' || e.key === 'T') {
        this.setPreset(this.presetId === 'arabian_nights' ? 'storybook_gold' : 'arabian_nights');
      }
    };
    window.addEventListener('keydown', this.keyHandler);
    if (!voxel) {
      canvas.addEventListener('webglcontextlost', this.contextLost);
      canvas.addEventListener('webglcontextrestored', this.contextRestored);
    }

    this.queueFrame();
  }

  currentPalette(): BiomePalette {
    if (!this.voxel && this.presetId === 'arabian_nights') return livingNights[this.biome];
    return ATMOSPHERE_PRESETS[this.presetId].biomes[this.biome];
  }

  getState(): TributeStateSnapshot {
    return { preset: this.presetId, biome: this.biome, quality: this.quality };
  }

  setPreset(preset: AtmospherePresetId): void {
    this.temporal?.reset();
    this.presetId = preset;
    this.applyPalette();
    this.dirty = true;
    this.onStateChange?.(this.getState());
  }

  setQuality(quality: QualityTier): void {
    this.quality = quality;
    this.resize(true);
    this.dirty = true;
    this.onStateChange?.(this.getState());
  }

  private applyPalette(): void {
    const p = this.currentPalette();
    (this.scene.fog as THREE.FogExp2).color.setHex(p.fogColor);
    (this.scene.fog as THREE.FogExp2).density = p.fogDensity;
    this.hemiLight.color.setHex(p.hemiSky);
    this.hemiLight.groundColor.setHex(p.hemiGround);
    this.hemiLight.intensity = p.hemiIntensity;
    this.dirLight.color.setHex(p.dirColor);
    this.dirLight.intensity = p.dirIntensity;
    this.dirLight.position.set(p.sunDir[0], p.sunDir[1], p.sunDir[2]).multiplyScalar(200);
  }

  updateTerrain(planes: TerrainPlanes): void {
    this.planes = planes;
    this.terrain.updatePlanes(planes);
    this.scenery?.invalidateTerrain();
    this.sprites.setTerrain(planes);
    this.volumes?.refreshTerrain();
    this.water.updateShore();
    this.caveLighting?.update(planes);
    this.flora?.updateTerrain(planes, this.mapType);
    this.dirty = true;
  }

  spellAudio(output:GainNode|null){
    this.magic?.arc.audio.connect(output);
    this.magic?.twister.audio.connect(output);
  }

  liquidCells(): Uint8Array { return this.terrain.waterData; }

  voxelKey(): string { return this.appliedVoxelKey; }

  applyVoxels(key: string, projection: VoxelProjection | null): void {
    if (!this.volumes || this.appliedVoxelKey === key) return;
    if (projection) this.volumes.apply(projection);
    else this.volumes.clear();
    this.terrain.setVoxelDamage(projection);
    this.appliedVoxelKey = key;
    this.lastVoxelState = projection;
    this.dirty = true;
  }

  present(
    frame: WorldFrame,
    camera: SourceCamera,
    fov: number,
    hudIndices: Uint8Array,
    coverage: Uint8Array,
    mapOpen: boolean,
    playing: boolean,
    plan?: HudGeometryPlan,
    _tmapPixels?: readonly TmapPixels[],
    reflections = false,
    flatShading = false,
    sky = true,
    viewportSize = 40,
    shadows = true,
  ): void {
    if (!this.planes) throw new Error('Native terrain must be installed before its world frame');
    const now = performance.now();
    const sameEpoch = this.frame?.runtimeGeneration === frame.runtimeGeneration && this.frame.sessionGeneration === frame.sessionGeneration;
    if (this.temporal && (!sameEpoch || !playing || mapOpen !== this.mapOpen || fov !== this.fov ||
        viewportSize !== this.viewportSize || (this.frame && frame.tick < this.frame.tick))) this.temporal.reset();
    if (!sameEpoch) {
      this.vfx.reset();
      this.magic?.reset();
      this.terrain.architecture?.reset();
      this.exposure.reset();
      this.terrain.clearScorch();
      this.simTickStart = null; this.simRate = 0;
    }
    this.motion.observe(frame, camera, now, playing);

    if (!playing) { this.simRate = 0; this.simTickStart = null; }
    else if (this.simTickStart === null) { this.simTimeStart = now; this.simTickStart = frame.tick; }
    else if (now - this.simTimeStart >= 750) {
      this.simRate = Number(frame.tick - this.simTickStart) * 1000 / (now - this.simTimeStart);
      this.simTimeStart = now; this.simTickStart = frame.tick;
    }
    this.sourceCamera = camera;
    this.frame = frame;
    this.sky.mesh.visible = sky;
    this.terrain.material.uniforms.flatShading!.value = flatShading;
    if (this.reflectionsEnabled !== reflections) {
      this.reflectionsEnabled = reflections; this.applyStudyParameter('reflection');
    }
    if (this.shadowsEnabled !== shadows) {
      this.shadowsEnabled = shadows; this.sprites.setShadowsEnabled(shadows); this.applyStudyParameter('contact');
    }
    this.sprites.observe(frame, _tmapPixels);
    this.terrain.setSourcePalette(frame.palette);
    this.fov = fov;
    this.mapOpen = mapOpen;
    this.playing = playing;
    this.viewportSize = Number.isFinite(viewportSize) ? Math.max(16, Math.min(40, Math.trunc(viewportSize))) : 40;

    let paletteChanged = false;
    for (let i = 0; i < 256; i++) {
      if (this.paletteBytes[i * 4] === frame.palette[i * 3] &&
          this.paletteBytes[i * 4 + 1] === frame.palette[i * 3 + 1] &&
          this.paletteBytes[i * 4 + 2] === frame.palette[i * 3 + 2] &&
          this.paletteBytes[i * 4 + 3] === 255) continue;
      paletteChanged = true;
      this.paletteBytes[i * 4] = frame.palette[i * 3]!;
      this.paletteBytes[i * 4 + 1] = frame.palette[i * 3 + 1]!;
      this.paletteBytes[i * 4 + 2] = frame.palette[i * 3 + 2]!;
      this.paletteBytes[i * 4 + 3] = 255;
    }
    if (paletteChanged) this.palette.needsUpdate = true;
    if (plan) {
      this.hud.needsUpdate = true;
      if (plan.rowCount > this.transferCapacity) {
        this.transferCapacity = Math.min(this.renderer.capabilities.maxTextureSize, 2 ** Math.ceil(Math.log2(plan.rowCount)));
        this.transferBytes = new Uint8Array(256 * this.transferCapacity);
        this.transfer.dispose();
        this.transfer = rawTexture(this.transferBytes, 256, this.transferCapacity);
        this.hudMaterial.uniforms.hudTransfer!.value = this.transfer;
      }
      this.transferBytes.set(plan.rows);
      this.transfer.needsUpdate = true;
      for (let i = 0; i < 640 * 480; i++) {
        const code = plan.codes[i]!;
        this.hudBytes[i * 2] = code & 255;
        this.hudBytes[i * 2 + 1] = code >> 8;
      }
    } else {
      // The instruments have their own textures. The indexed overlay is often
      // empty, but a transition back to empty still needs to clear the GPU copy.
      const chart = mapOpen && !this.flightHud;
      let changed = false;
      const bytes = this.hudBytes;
      for (let i = 0; i < 640 * 480; i++) {
        const index = hudIndices[i]!, alpha = chart && i % 640 < 386 ? 255 : coverage[i]!;
        if (bytes[i * 2] === index && bytes[i * 2 + 1] === alpha) continue;
        bytes[i * 2] = index;
        bytes[i * 2 + 1] = alpha;
        changed = true;
      }
      if (changed) this.hud.needsUpdate = true;
    }
    this.hudMaterial.uniforms.useTransfer!.value = !!plan;
    this.hudMaterial.uniforms.mapOpen!.value = mapOpen;
    this.dirty = true;
  }

  setPlaying(value: boolean): void {
    this.temporal?.reset();
    this.playing = value;
    this.lastDraw = 0;
    if (!value) this.dirty = true;
  }

  private readonly exposure = new LivingExposure();
  private temporal?: TemporalResolve;
  private worldTarget?: THREE.WebGLRenderTarget;
  private resolutionScale: 'auto' | number = 'auto';

  private recording = false;

  setRecording(active: boolean): void {
    this.recording = active;
    if (!this.disposed) this.resize();
  }

  setResolutionScale(mode: 'auto' | number): void {
    this.resolutionScale = mode;
    this.resize(true);
  }

  hudPoint(x: number, y: number): [number, number] {
    const rect = this.canvas.getBoundingClientRect();
    if (this.flightHud && this.mapOpen && rect.width && rect.height)
      return chartPoint(x - rect.left, y - rect.top, rect.width, rect.height);
    return mapScreenToHudPoint(x, y, rect, this.mapOpen);
  }

  minimap(camera: SourceCamera): number[] {
    if (!this.planes) throw new Error('Minimap requires the published terrain planes');
    return sourceMinimap(camera, this.planes, this.shadeBytes, this.mapColors);
  }

  prepareChart(camera: SourceCamera) {
    if (!this.planes || !this.flightHud) throw new Error('Chart requires Living World instruments and terrain');
    this.flightHud.overlay.surface = {
      projection: splitMapProjection(camera,this.mapSine), planes: this.planes,
      shades: this.shadeBytes, colors: this.mapColors, cave: this.mapCave,
    };
  }

  fullMapTerrain(camera: SourceCamera): Uint8Array {
    if (!this.planes) throw new Error('Full map requires the published terrain planes');
    return sourceSplitMap(camera, this.planes, this.mapSine, this.shadeBytes, this.mapColors, this.mapDivider, this.mapCave);
  }

  private viewport(width: number, height: number) {
    if (this.flightHud && this.mapOpen) {
      const x = Math.floor(chartWidth(width,height));
      return {x, y:0, width:width-x, height};
    }
    return sourceViewportRect(width,height,this.viewportSize,this.mapOpen);
  }

  private resize(force = false): void {
    const rect = this.canvas.getBoundingClientRect();
    const scale = this.resolutionScale === 'auto'
      ? Math.min(devicePixelRatio || 1, 1)
      : Math.max(0.5, Math.min(2, this.resolutionScale));
    const capture = this.recording && this.quality === 'laptop' && this.resolutionScale === 'auto'
      ? recordingScale(rect.width*scale, rect.height*scale) : 1;
    const width = Math.max(1, Math.round(rect.width * scale * capture));
    const height = Math.max(1, Math.round(rect.height * scale * capture));
    if (!force && width === this.width && height === this.height) return;
    this.width = width;
    this.height = height;
    this.renderer.setSize(width, height, false);
    this.flightHud?.resize(width,height);
    if (!this.voxelDisplay && !this.temporal && new URLSearchParams(location.search).get('aa') === 'temporal' &&
        this.renderer.extensions.has('EXT_color_buffer_float')) this.temporal = new TemporalResolve('living');
    this.temporal?.reset();
    const worldScale = !this.temporal && !this.voxelDisplay && this.quality === 'laptop' && this.resolutionScale === 'auto'
      ? laptopScale(width, height, this.resolution.detail) : 1;
    // Resolve the complete scene before painting the HUD. Drawing directly
    // into a multisampled canvas can intermittently lose sky or terrain on
    // ANGLE. Keep multisampling on the Ultra scene target only. The voxel
    // renderer already owns its own target and composite pass.
    if (!this.voxelDisplay) {
      const samples = this.quality === 'ultra' ? Math.min(4, this.renderer.capabilities.maxSamples) : 0;
      if (this.worldTarget?.samples !== samples) {
        this.worldTarget?.dispose();
        const gl = this.renderer.getContext() as WebGL2RenderingContext;
        // Only promote the intermediate buffer if it supports our MSAA
        // count and floating-point blending. Keep laptop bandwidth unchanged.
        const hdr = this.quality==='ultra' && gl.getExtension('EXT_color_buffer_float') &&
          (samples===0 || (gl.getInternalformatParameter(gl.RENDERBUFFER,gl.RGBA16F,gl.SAMPLES) as Int32Array)?.includes(samples));
        this.worldTarget = new THREE.WebGLRenderTarget(1,1,{
          samples, type: hdr ? THREE.HalfFloatType : THREE.UnsignedByteType,
          depthTexture:new THREE.DepthTexture(1,1,THREE.UnsignedIntType),
          generateMipmaps:true, minFilter:THREE.LinearMipmapLinearFilter,
        });
      }
      this.worldTarget.setSize(Math.max(1, Math.round(width * worldScale)), Math.max(1, Math.round(height * worldScale)));
    }
    // The HUD binds the GL depth sampler even when it discards world pixels.
    // After resize attach the new depth storage before the HUD can allocate
    // it at its old size and leave the fallback framebuffer incomplete.
    if (this.outdoor && this.worldTarget) this.renderer.initRenderTarget(this.worldTarget);
    if (!!this.hudMaterial.defines.TEMPORAL !== !!this.temporal) {
      if (this.temporal) this.hudMaterial.defines.TEMPORAL = 1;
      else delete this.hudMaterial.defines.TEMPORAL;
      this.hudMaterial.needsUpdate = true;
    }
    this.hudMaterial.uniforms.scenePyramid!.value = this.worldTarget?.texture ?? null;
    this.hudMaterial.uniforms.worldBuffer!.value = this.worldTarget?.texture ?? null;
    this.hudMaterial.uniforms.compositeWorld!.value = !!this.worldTarget;
    this.hudMaterial.uniforms.viewport!.value.set(width, height);
    this.dirty = true;
  }

  // Start linking the programs that would otherwise block the first shared
  // frame. Use the flight target so Three can reuse the same program keys.
  private prepareRoomPrograms(): void {
    this.resize(true);
    const target = this.renderer.getRenderTarget();
    try {
      if (this.worldTarget) {
        this.renderer.setRenderTarget(this.worldTarget);
        this.preparePrograms();
        this.renderer.compile(this.scene, this.camera);
      }
      this.renderer.setRenderTarget(null);
      this.renderer.compile(this.hudScene, this.hudCamera);
    } finally {
      this.renderer.setRenderTarget(target);
    }
  }

  private programsPrepared = false;

  // On open water neither the structural terrain nor a translucent effect
  // need be visible at spawn. Link both with the linear world target bound
  // so the first construction or impact doesn't stall an active flight.
  private preparePrograms(): void {
    // Three keys programs by the presence of position and normal attributes,
    // even for custom shaders. A bare buffer would compile the wrong pair.
    const geometry = new THREE.PlaneGeometry(1, 1);
    const ground = new THREE.Mesh(geometry, this.terrain.groundMaterials);
    const effects = this.sprites.effectProgram(geometry);
    ground.add(effects);
    try {
      this.renderer.compile(ground, this.camera, this.scene);
      // These instanced shaders are usually invisible at spawn. Queue
      // their real program variants before the first cast or collapse.
      this.magic?.prepare(this.renderer, this.camera);
      const fracture = this.terrain.architecture?.fracture;
      if (fracture) this.renderer.compile(fracture.panels, this.camera, this.scene);
      this.programsPrepared = true;
    } finally {
      effects.dispose();
      geometry.dispose();
    }
  }

  private readonly contextLost = (event: Event) => {
    this.programsPrepared = false;
    event.preventDefault(); // Let the browser restore this context in place.
    this.graphicsLost = true;
    this.outdoor?.dispose();
    this.outdoor = undefined;
    this.onGraphicsLoss?.(true);
    this.worldTarget?.dispose();
    this.temporal?.dispose();
    this.temporal = undefined;
    this.visibility?.invalidate();
    this.air?.dispose();
    this.water.invalidateReflection();
    this.terrain.releaseChunkBuffers();
    this.terrain.architecture?.roofs.releaseFlightBuffer();
    this.sprites.releaseSpriteBuffers();
    releaseFlightBuffers(this.scene, this.hudScene);
  };

  private readonly contextRestored = () => {
    // The scene and current frame survive. Force a full redraw even if
    // the pause menu has stopped frame delivery.
    this.graphicsLost = false;
    this.lastDraw = this.drawCount = 0;
    this.drawRateStart = performance.now();
    this.resize(true);
    this.onGraphicsLoss?.(false);
  };

  private queueFrame(): void {
    if (this.disposed) return;
    this.raf = requestAnimationFrame(time => {
      try {
        this.loop(time);
      } catch (error) {
        this.playing = false;
        this.dirty = false;
        this.onError(error);
      }
    });
  }

  private loop(now: number): void {
    this.queueFrame();
    this.renderFrame(now, false);
  }

  renderNow(): boolean {
    return this.renderFrame(performance.now(), true);
  }

  private firstFlight = true;
  private renderFrame(now: number, force: boolean): boolean {
    if (this.graphicsLost) return false;
    this.resize();
    if (!this.frame || !this.sourceCamera) return false;
    this.magic?.environment.attach(this);
    // Software rasterization competes with packet decoding on the CPU.
    // Leave it time to deliver the next frame instead of repainting old data.
    if (!force && !this.dirty && (!this.playing || this.resolution.software)) return false;
    this.dirty = false;

    const to = this.sourceCamera;
    const t = this.playing ? this.motion.fraction(now) : 1;
    const { x, y, z, yaw, pitch, roll } = this.playing ? this.motion.camera(now) : to;
    const eyeY = z / UNIT;
    this.camera.position.set(x / UNIT, eyeY, y / UNIT);
    const vp = this.viewport(this.width,this.height);
    if (!this.voxel && this.biome === 'cave') this.camera.far = caveHorizon(this.currentPalette().fogDensity);
    applySourceProjection(this.camera, this.fov, yaw, pitch, roll, this.mapOpen, this.viewportSize, vp.width / vp.height, true);

    this.volumes?.wrapTo(this.camera.position);
    const mirrorHeight = this.biome !== 'cave' && this.reflectionsEnabled && this.study.reflection > 0 &&
      eyeY > WATER_HEIGHT + .06 ? WATER_HEIGHT : undefined;
    this.scenery?.begin(this.planes!, this.camera.position, this.currentPalette(), this.quality);
    this.mushrooms?.begin(this.currentPalette());
    this.worms?.begin(this.currentPalette(),(Number(this.frame.tick) + t) / 30);
    this.bees?.begin(this.currentPalette(),(Number(this.frame.tick) + t) / 30);
    this.sprites.draw(this.camera, t, this.motion.previousSprites,
      this.volumes?.replacedEntities ?? this.magic?.replacements(this.frame,this.motion.previousSprites,t,this.camera.position), mirrorHeight, this.scenery, this.bees, this.mushrooms, this.worms);
    this.mushrooms?.finish();
    this.bees?.finish();
    this.worms?.finish();
    this.scenery?.finish(this.camera);
    this.drawGate.publish(this.frame, to.yaw, this.sprites.drawnSelectors, this.onTmapDraw);
    this.spellLights.update(this.frame.sprites, this.motion.previousSprites, t, this.camera.position, !!this.caveLighting,
      this.quality === 'ultra' ? MAX_SPELL_LIGHTS : 4, !this.voxelDisplay);

    const dtSec = force || !this.playing ? 0 : this.lastDraw ? Math.min(0.1, (now - this.lastDraw) / 1000) : 1 / 60;
    const timeSec = this.voxelDisplay ? (Number(this.frame.tick) + t) / 30 : now * 0.001;
    this.magic?.update(this.frame,this.planes!,this.camera,t,dtSec,this.spellLights,this.quality==='ultra',
      {x:to.x/UNIT, y:to.z/UNIT, z:to.y/UNIT});
    this.outdoorTrails?.update(this.camera.position, this.spellLights);
    const palette = this.currentPalette();
    if (this.terrain.light) this.hudMaterial.uniforms.sceneGain!.value = this.exposure.update(
      this.terrain.light.texture.image.data!,x/UNIT,y/UNIT,yaw,palette.sunDir,this.biome,dtSec);
    if (this.caveLighting) {
      this.mushrooms?.colonies.update(this.frame.sprites);
      this.caveLighting.uniforms.lightingTime.value = timeSec;
      this.caveDetails!.update(this.frame.sprites, this.planes!, this.camera.position, this.spellLights);
    }
    this.sprites.updateAtmosphere(this.camera, palette, timeSec);
    this.wind.update(timeSec, this.biome);
    if(this.magic)this.sky.discharge.copy(this.magic.arc.cloudLight);
    this.sky.update(timeSec, this.camera.position, palette, this.wind);
    this.flora?.update(timeSec, this.camera.position, palette, this.wind, this.biome);
    this.vfx.update(dtSec, timeSec, this.frame, this.planes, this.camera.position, palette, this.wind, this.biome);
    this.magic?.environment.gust(this);
    this.windowLights?.update(this.planes!, this.camera.position);
    this.terrain.update(dtSec, this.camera.position, palette, this.quality, timeSec);
    this.water.update(timeSec, this.camera.position, palette, this.quality);
    const eligible = this.playing && !this.mapOpen && !this.recording && !this.temporal && !force &&
      this.shadowsEnabled && this.viewportSize === 40 && this.programsPrepared;
    const gpu = this.outdoor?.draw(eligible, () => this.drawLayers(now, force, timeSec, true));
    const [renderWidth, renderHeight] = gpu ? [this.worldTarget!.width, this.worldTarget!.height]
      : this.drawLayers(now, force, timeSec, false);
    if (gpu) {
      // Keep both the indexed instruments and the Living HUD on the input
      // canvas. Only world pixels are transparent over the WebGPU surface.
      this.renderer.setClearColor(0, 0);
      this.renderer.clear(true, true, false);
      this.renderer.setClearColor(0, 1);
      this.hudMaterial.uniforms.compositeWorld!.value = false;
    }
    this.renderer.render(this.hudScene, this.hudCamera);
    if (gpu) this.hudMaterial.uniforms.compositeWorld!.value = true;
    if (force) return true;

    if (this.firstFlight && this.playing) {
      this.firstFlight = false;
      requestAnimationFrame(() => performance.mark('first-flight-paint'));
    }
    this.lastDraw = now;
    this.drawCount++;
    // Leave bandwidth to the initial state, HUD and controls until flight.
    if (this.playing && this.loadDetail) {
      const load = this.loadDetail;
      this.loadDetail = undefined;
      void load().catch(error => console.warn('Keeping the current flight artwork.', error));
    }
    if (now - this.drawRateStart >= 500) {
      const fps = this.drawCount * 1000 / (now - this.drawRateStart);
      const simHz = this.simRate;
      if (this.voxelDisplay) Object.assign(window, { voxelMetrics: {
        levelTick: String(this.frame.tick), gpu: this.gpu, fps, simHz, width: renderWidth, height: renderHeight,
        hudWidth: this.width, hudHeight: this.height, calls: this.renderer.info.render.calls,
        triangles: this.renderer.info.render.triangles, sprites: { ...this.sprites.metrics },
        reflection: { ...this.water.reflectionStats },
        graphics: { sky: this.sky.mesh.visible, reflections: this.reflectionsEnabled, shadows: this.shadowsEnabled,
          flatShading: this.terrain.material.uniforms.flatShading!.value, study: { ...this.study } },
        removals: this.lastVoxelState?.removed.length ?? 0, volumes: this.lastVoxelState?.volumes.length ?? 0,
        replacedEntities: [...(this.volumes?.replacedEntities ?? [])],
      } });
      if (this.playing && !this.temporal && !this.voxelDisplay && this.quality==='laptop' &&
          this.resolutionScale==='auto' && !this.recording && !document.hidden &&
          this.resolution.observe(fps,now-this.drawRateStart)) this.resize(true);
      this.onDrawRate?.(fps, simHz);
      this.drawCount = 0;
      this.drawRateStart = now;
    }
    return true;
  }

  private drawLayers(now: number, force: boolean, timeSec: number, gpu: boolean) {
    this.bees?.setReflectionPass(true);
    this.worms?.setReflectionPass(true);
    this.scenery?.setReflectionPass(true);
    this.sprites.setReflectionPass(true);
    try {
      this.water.updateReflection(this.renderer, this.scene, this.camera, timeSec);
    } finally {
      this.bees?.setReflectionPass(false);
      this.worms?.setReflectionPass(false);
      this.scenery?.setReflectionPass(false);
      this.sprites.setReflectionPass(false);
    }

    this.visibility?.update(this.renderer,this.scene,this.camera,this.terrain.material.uniforms.sunDir!.value,
      this.terrain.heightTexture.version+this.terrain.waterCells.version,this.scenery?.canopyKey ?? 0,
      timeSec,this.shadowsEnabled,this.biome==='day');

    const target = this.worldTarget ?? this.voxelDisplay?.begin(this.renderer, this.width, this.height, now - this.lastDraw, this.playing);
    const renderWidth = target?.width ?? this.width, renderHeight = target?.height ?? this.height;
    const worldRect = this.viewport(renderWidth,renderHeight);
    if(this.worldTarget) this.visibility?.bind(this.worldTarget,this.camera,worldRect);
    this.air?.update(this.renderer,this.camera,this.terrain.material.uniforms.sunDir!.value,
      this.biome,worldRect.width,worldRect.height,this.quality==='ultra',timeSec);
    if (this.worldTarget && !gpu) {
      this.renderer.setRenderTarget(this.worldTarget);
      if (!this.programsPrepared) this.preparePrograms();
    }
    this.renderer.info.autoReset = false;
    this.renderer.info.reset();
    this.renderer.setViewport(0, 0, renderWidth, renderHeight);
    this.renderer.setScissorTest(false);
    if (!gpu) this.renderer.clear(true, true, false);

    this.renderer.setViewport(worldRect.x, worldRect.y, worldRect.width, worldRect.height);
    this.renderer.setScissor(worldRect.x, worldRect.y, worldRect.width, worldRect.height);
    this.renderer.setScissorTest(true);
    this.voxelDisplay?.prepareCamera(this.camera, worldRect);
    const roofs=this.terrain.architecture?.roofs;
    roofs?.selectFlight(this.camera);
    try {
      this.renderer.render(this.scene, this.camera);
    } finally {
      roofs?.restoreBatch();
    }

    this.renderer.setScissorTest(false);
    if (this.temporal && this.worldTarget) {
      let texture = this.worldTarget.texture;
      if (this.playing && !force && !this.mapOpen) {
        if (now - this.lastDraw > 150) this.temporal.reset();
        this.temporal.prepareCamera(this.camera, worldRect, this.spellLights.uniforms.activeLights.value > 0);
        texture = this.temporal.resolve(this.renderer, this.worldTarget, worldRect, renderWidth, renderHeight);
      } else {
        this.temporal.reset();
      }
      this.hudMaterial.uniforms.worldBuffer!.value = texture;
    }
    if (this.worldTarget) this.renderer.setRenderTarget(null);
    this.renderer.setViewport(0, 0, this.width, this.height);
    this.voxelDisplay?.composite(this.renderer, this.width, this.height, worldRect);
    return [renderWidth, renderHeight] as const;
  }

  dispose(): void {
    this.magic?.environment.detach(this);
    this.outdoor?.dispose();
    const w = window as Window & { tributeStudy?: unknown };
    if (w.tributeStudy === this.studyControls) delete w.tributeStudy;
    this.disposed = true;
    cancelAnimationFrame(this.raf);
    window.removeEventListener('keydown', this.keyHandler);
    this.canvas.removeEventListener('webglcontextlost', this.contextLost);
    this.canvas.removeEventListener('webglcontextrestored', this.contextRestored);
    this.sprites.dispose();
    this.volumes?.dispose();
    this.voxelDisplay?.dispose();
    this.temporal?.dispose();
    this.worldTarget?.dispose();
    this.flora?.dispose();
    this.air?.dispose();
    this.visibility?.dispose();
    this.scenery?.dispose();
    this.bees?.dispose();
    this.worms?.dispose();
    this.mushrooms?.dispose();
    this.flightHud?.dispose();
    this.hudQuad.dispose();
    this.hudMaterial.dispose();
    this.palette.dispose();
    this.hud.dispose();
    this.transfer.dispose();
    this.magic?.dispose();
    this.vfx.dispose();
    this.water.dispose();
    this.caveDetails?.dispose();
    this.outdoorTrails?.dispose();
    this.caveLighting?.dispose();
    this.terrain.dispose();
    this.sky.dispose();
    releaseFlightScene(this.renderer);
  }
}
