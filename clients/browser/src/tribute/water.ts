import { chargeGlsl } from './charged-water';
import { waterImpulseGlsl, type ImpactWater } from './impact-water';
import { flowingLavaGlsl, lavaSkin, lavaVertex } from './lava-surface';
import { swellGeometry, swellVertex } from './living-swell';
import { cloudShadow } from './cloud-volume';
import { slipstreamGlsl } from './wind';
import { BreakerFoam, breakerContactGlsl } from './living-breaker';
import { seaSurface } from './sea-surface';
import { shoreLightGlsl } from './shore-light';
import * as THREE from 'three';
import { SHORE_DISTANCE_STEPS_PER_TILE, shoreUpdater } from './shore-distance';
import { tributeStudyParameters, type TributeStudyParameter } from './source-material';
import type { TributeTerrain } from './terrain';
import type { BiomePalette, QualityTier } from './atmosphere';

import { windowLightingGlsl, type WindowLights } from './window-lights';
import { caveLightingGlsl, MAX_SPELL_LIGHTS, SpellLights, spellLightUniformsGlsl, WATER_HEIGHT, type CaveLightField } from './world-lighting';

const WORLD_SIZE = 1024;
const LIGHT_GRID_STEP = 16;

interface WaterWindUniforms {
  /** Unit direction in world XZ. */
  readonly windDir: THREE.IUniform<THREE.Vector2Like>;
  /** World units per second. */
  readonly windSpeed: THREE.IUniform<number>;
}

/** Periodic slope and breakup noise. Mipmaps filter both as the waves recede. */
function rippleTexture(): THREE.DataTexture {
  const size = 128;
  const heights = new Float32Array(size * size);
  const bytes = new Uint8Array(size * size * 4);

  function noise(u: number, v: number, width: number, height: number, seed: number): number {
    const x = Math.floor(u * width), z = Math.floor(v * height);
    const fx = u * width - x, fz = v * height - z;
    const a = fx * fx * (3 - 2 * fx), b = fz * fz * (3 - 2 * fz);
    const hash = (i: number, j: number) => {
      const ix = ((i % width) + width) % width, iz = ((j % height) + height) % height;
      let bits = Math.imul(ix + seed, 1597334677) ^ Math.imul(iz + seed, 3812015801);
      bits = Math.imul(bits ^ (bits >>> 16), 0x45d9f3b);
      return ((bits ^ (bits >>> 16)) >>> 0) / 0xffffffff;
    };
    const top = hash(x, z) * (1 - a) + hash(x + 1, z) * a;
    const bottom = hash(x, z + 1) * (1 - a) + hash(x + 1, z + 1) * a;
    return top * (1 - b) + bottom * b;
  }

  for (let z = 0; z < size; z++) for (let x = 0; x < size; x++) {
    const u = (x + 0.5) / size, v = (z + 0.5) / size;
    const eddy = noise(u, v, 5, 7, 17);
    const wave = Math.sin(2 * Math.PI * (u * 3 + v * 7 + eddy * 1.25));
    const i = z * size + x;
    heights[i] = wave * 0.52 + noise(u, v, 10, 13, 31) * 0.6 + noise(u, v, 19, 23, 43) * 0.24;
    bytes[i * 4 + 2] = Math.round(255 * (eddy * 0.7 + noise(u, v, 19, 23, 59) * 0.3));
    bytes[i * 4 + 3] = 255;
  }
  const h = (x: number, z: number) => heights[(z & (size - 1)) * size + (x & (size - 1))]!;
  for (let z = 0; z < size; z++) for (let x = 0; x < size; x++) {
    const i = (z * size + x) * 4;
    bytes[i] = Math.round(255 * THREE.MathUtils.clamp(0.5 + (h(x + 1, z) - h(x - 1, z)) * 0.85, 0, 1));
    bytes[i + 1] = Math.round(255 * THREE.MathUtils.clamp(0.5 + (h(x, z + 1) - h(x, z - 1)) * 0.85, 0, 1));
  }
  const texture = new THREE.DataTexture(bytes, size, size);
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.minFilter = THREE.LinearMipmapNearestFilter;
  texture.magFilter = THREE.LinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}

/** Sample local spell lighting densely around the viewer and sparsely out to the horizon. */
function litWaterGeometry(): THREE.PlaneGeometry {
  const outer = [160, 208, 288, 512, WORLD_SIZE];
  const axis = [...outer.map(x => -x).reverse()];
  for (let x = -128; x <= 128; x += LIGHT_GRID_STEP) axis.push(x);
  axis.push(...outer);
  const geometry = new THREE.PlaneGeometry(2 * WORLD_SIZE, 2 * WORLD_SIZE, axis.length - 1, axis.length - 1);
  geometry.rotateX(-Math.PI / 2);
  const positions = geometry.attributes.position!;
  for (let z = 0; z < axis.length; z++) for (let x = 0; x < axis.length; x++) {
    positions.setXYZ(z * axis.length + x, axis[x]!, 0, axis[z]!);
  }
  return geometry;
}

export function createTributeWater(
  initial: BiomePalette,
  waterMask: THREE.DataTexture,
  heightTexture: THREE.DataTexture,
  terrain: Pick<TributeTerrain, 'material' | 'light' | 'erosion' | 'waterCells' | 'waterCoverage' | 'waterOrientation'>,
  wind: WaterWindUniforms = {
    windDir: { value: new THREE.Vector2(0.94, 0.34).normalize() },
    windSpeed: { value: 0.9 },
  },
  spellLights = new SpellLights(),
  caveLighting?: CaveLightField,
  windowLights?: WindowLights,
  living = true,
  sea?: ImpactWater,
): {
  breakers?: BreakerFoam;
  mesh: THREE.Mesh;
  material: THREE.ShaderMaterial;
  reflectionStats: { captures: number; coastal: boolean; enabled: boolean };
  setStudyParameter(name: TributeStudyParameter, value: number): void;
  /** RG8 tile-center distances, R water and G land. Sample at world XZ / 1024. */
  readonly shoreTexture: THREE.DataTexture;
  updateShore(): void;
  invalidateReflection(): void;
  updateReflection(renderer: THREE.WebGLRenderer, scene: THREE.Scene, camera: THREE.PerspectiveCamera, time: number): void;
  dispose(): void;
  update: (
    time: number,
    eye: THREE.Vector3,
    palette: BiomePalette,
    quality: QualityTier,
  ) => void;
} {
  const study = tributeStudyParameters(new URLSearchParams(typeof window === 'undefined' ? '' : window.location.search));
  const reflectionTarget = new THREE.WebGLRenderTarget(1, 1, { depthBuffer: true });
  const reflectionCamera = new THREE.PerspectiveCamera();
  const reflectionMatrix = new THREE.Matrix4();
  const plane = new THREE.Plane(), normal = new THREE.Vector3(0,1,0);
  const forward = new THREE.Vector3(), up = new THREE.Vector3(), target = new THREE.Vector3();
  const clip = new THREE.Vector4(), q = new THREE.Vector4();
  const viewport = new THREE.Vector4(), scissor = new THREE.Vector4(), size = new THREE.Vector2();
  const capturedRotation = new THREE.Quaternion();
  let lastReflection = -Infinity, capturedPitch = NaN;
  const reflectionStats = { captures: 0, coastal: false, enabled: study.reflection > 0 };

  const { width, height } = waterMask.image;
  const shoreBytes = new Uint8Array(width * height * 2);
  const shoreTexture = new THREE.DataTexture(shoreBytes, width, height, THREE.RGFormat);
  shoreTexture.wrapS = shoreTexture.wrapT = THREE.RepeatWrapping;
  shoreTexture.minFilter = shoreTexture.magFilter = THREE.LinearFilter;

  const ripples = living ? (initial.isCave ? lavaSkin() : seaSurface()) : rippleTexture();
  let lastTime = 0;
  let lastPalette = initial;
  const capturedEye = new THREE.Vector3();
  const breakers = living && !initial.isCave ? new BreakerFoam() : undefined;
  const uniforms = {
    ...breakers?.uniforms,
    ...sea?.uniforms,
    weather: terrain.material.uniforms.weather ?? {value:null},
    cloudTravel: terrain.material.uniforms.cloudTravel ?? {value:new THREE.Vector2()},
    cloudDensity: terrain.material.uniforms.cloudDensity ?? {value:0},
    // Shared with WindField on the CPU. The shader receives the integrated phases.
    whirl:{value:[new THREE.Vector4(0,0,0,0),new THREE.Vector4(0,0,0,0)]},
    pulseCount: { value: 0 },
    pulses: { value: Array.from({length:3},()=>new THREE.Vector4()) },
    carpet: { value: new THREE.Vector4(0,0,0,0) },
    slip: { value: new THREE.Vector4(1,0,0,0) },
    spiralTime:{value:0},
    ...wind,
    shore: { value: shoreTexture },
    landscape: terrain.material.uniforms.landscape!,
    erosion: { value: terrain.erosion }, lightField: { value: terrain.light?.texture ?? null },
    liquidCells: { value: terrain.waterCells }, liquidCoverage: { value: terrain.waterCoverage },
    liquidOrientation: { value: terrain.waterOrientation },
    ripples: { value: ripples },
    reflectionMap: { value: reflectionTarget.texture }, reflectionMatrix: { value: reflectionMatrix },
    reflectionStrength: { value: 0 }, mistStrength: { value: initial.isCave ? 0 : study.mist }, shaftStrength: { value: initial.isCave ? 0 : study.shafts },
    time: { value: 0 },
    rippleOffset: { value: new THREE.Vector4() },
    heightTexelOffset: { value: new THREE.Vector2(0.5 / width, 0.5 / height) },
    eye: { value: new THREE.Vector3() },
    ground: { value: heightTexture },
    sunDir: { value: new THREE.Vector3(...initial.sunDir).normalize() },
    sunColor: { value: new THREE.Vector3(...initial.sunColor) },
    skyHorizon: { value: new THREE.Vector3(...initial.skyHorizon) },
    skyZenith: { value: new THREE.Vector3(...initial.skyZenith) },
    deepColor: { value: new THREE.Vector3(...initial.waterDeep) },
    shallowColor: { value: new THREE.Vector3(...initial.waterShallow) },
    sandColor: { value: new THREE.Vector3(...initial.sandColor) },
    foamColor: { value: new THREE.Vector3(...initial.waterFoam) },
    fogColor: { value: new THREE.Color(initial.fogColor) },
    fogDensity: { value: initial.fogDensity },
    isCave: { value: initial.isCave ? 1 : 0 },
    fireNight: { value: (initial.biome === 'fire_night') ? 1 : 0 },
    day: { value: !initial.isCave && !initial.moonCrescent && initial.biome !== 'fire_night' ? 1 : 0 },
    highQuality: { value: 1 },
    ...spellLights.uniforms, ...caveLighting?.uniforms, ...windowLights?.uniforms,
  };

  const swell=living ? swellGeometry() : null;
  const material = new THREE.ShaderMaterial({
    defines: { ...(swell && !initial.isCave ? { OCEAN_SWELL: 1 } : {}), ...(living ? { LIVING_WORLD: 1 } : {}), ...(caveLighting ? { CAVE_LIGHTING: 1 } : {}), ...(windowLights ? { WINDOW_LIGHTS: 1 } : {}) },
    transparent: true,
    depthWrite: false,
    uniforms,
    vertexShader: `
      uniform mat4 reflectionMatrix;
      #ifdef OCEAN_SWELL
        ${swellVertex}
        ${waterImpulseGlsl}
        ${breakerContactGlsl}
        ${slipstreamGlsl}
        ${cloudShadow}
        uniform vec3 sunDir;
        varying float cloudShade;
      #elif defined(CAVE_LIGHTING) && defined(LIVING_WORLD)
        ${lavaVertex}
      #endif
      ${spellLightUniformsGlsl}
      varying vec3 waterPosition;
      varying vec4 reflectionPosition;
      varying vec3 localLight;
      void main() {
        vec4 world = modelMatrix * vec4(position, 1.0);
        #ifdef OCEAN_SWELL
          displaceSea(world.xyz,length(position.xz));
          cloudShade=bankShadow(sunDir,world.xz);
          vec3 wake=downwash(world.xyz);
          world.y+=.077*wake.z-.038*dot(wake.xy,wake.xy);
          // Swell, downwash and impact troughs can coincide. Keep their
          // combined surface above the zero-height sea bed.
          if(whirl[0].w>0.){
            float e=circulating(world.xyz).z;
            world.y+=.94*e*e*e;
          }
          world.y=max(.035, world.y+impactAt(world.xz).x);
          churn=max(surfaceContact(world.xz),wake.z);
        #elif defined(CAVE_LIGHTING) && defined(LIVING_WORLD)
          displaceLava(world.xyz,length(position.xz));
        #endif
        waterPosition = world.xyz;
        reflectionPosition = reflectionMatrix * world;
        localLight = vec3(0.0);
        #ifndef CAVE_LIGHTING
        for (int i = 0; i < ${MAX_SPELL_LIGHTS}; i++) {
          if (i >= activeLights) break;
          vec3 toLight = spellLightPos[i] - world.xyz;
          float d2 = dot(toLight, toLight);
          if (d2 >= 16384.0) continue;
          float incidence = max(toLight.y, 0.0) * inversesqrt(max(d2, 0.0001));
          float atten = (1.0 - d2 / 16384.0) / (1.0 + d2 * 0.0045);
          localLight += spellLightColor[i] * atten * (0.12 + 0.30 * incidence);
        }
        #endif
        gl_Position = projectionMatrix * viewMatrix * world;
      }`,
    fragmentShader: `
      #ifdef OCEAN_SWELL
        ${waterImpulseGlsl}
        uniform vec4 whirl[2];
        uniform float spiralTime;
        ${chargeGlsl}
        varying vec3 waveShape;
        varying float churn,cloudShade;
        uniform mat4 reflectionMatrix;
      #endif
      uniform float time, fogDensity, isCave, fireNight, day, highQuality, reflectionStrength, mistStrength, shaftStrength;
      uniform sampler2D ground, shore, ripples, reflectionMap, liquidCells;
      uniform highp sampler2DArray liquidCoverage;
      uniform mat3 liquidOrientation[8];
      uniform vec4 rippleOffset;
      uniform vec2 heightTexelOffset;
      uniform vec3 eye, sunDir, sunColor, skyHorizon, skyZenith, deepColor, shallowColor, sandColor, foamColor, fogColor;
      varying vec3 waterPosition;
      varying vec4 reflectionPosition;
      varying vec3 localLight;

      uniform sampler2D erosion, lightField;
      #if defined(LIVING_WORLD) && !defined(CAVE_LIGHTING)
        uniform highp sampler2DArray landscape;
        ${shoreLightGlsl}
      #endif
      #ifdef CAVE_LIGHTING
        ${spellLightUniformsGlsl}
        ${caveLightingGlsl}

        #ifdef LIVING_WORLD
          uniform highp sampler2DArray landscape;
          ${flowingLavaGlsl}
        #endif
      #endif

      #ifdef WINDOW_LIGHTS
        ${windowLightingGlsl}
      #endif

      float highlight(float alignment, float width) {
        float lobe = max(0.0, 1.0 - (1.0 - alignment) * width);
        float squared = lobe * lobe;
        float fourth = squared * squared;
        return fourth * fourth;
      }

      void main() {
        // Integer repeats on both axes keep the pattern and its derivatives continuous on the torus.
        vec2 uv = waterPosition.xz / ${WORLD_SIZE}.0;
        vec2 shoreRG = texture2D(shore, uv).rg;
        float depth = (shoreRG.r - shoreRG.g) * ${(255 / SHORE_DISTANCE_STEPS_PER_TILE).toFixed(3)};
        float footprint = fwidth(depth);
        float edge = smoothstep(0.0, clamp(footprint, 0.12, 0.40), depth);
        vec2 swellUv = uv * vec2(12.0, 16.0) + rippleOffset.xy;
        vec2 chopUv = mat2(24.0, -15.0, 15.0, 24.0) * uv + rippleOffset.zw;
        vec2 swellDx = dFdx(swellUv), swellDy = dFdy(swellUv);
        vec2 chopDx = dFdx(chopUv), chopDy = dFdy(chopUv);
        vec2 cellPos = waterPosition.xz * .25;
        vec2 cellDx = dFdx(cellPos), cellDy = dFdy(cellPos);
        if (edge <= 0.0) discard;
        ivec2 cell = ivec2(texture2D(liquidCells,uv).rg * 255.0 + .5);
        if (cell.x != 0) {
          mat3 orient = liquidOrientation[cell.y];
          vec2 local = (orient * vec3(fract(cellPos),1.)).xy;
          float coverage = textureGrad(liquidCoverage, vec3(local,float(cell.x)),
            mat2(orient)*cellDx, mat2(orient)*cellDy).r;
          edge *= smoothstep(.24,.76,coverage);
          if (edge <= 0.) discard;
        }

        #if defined(CAVE_LIGHTING) && defined(LIVING_WORLD)
          vec3 v=eye-waterPosition, n;
          vec3 lava=flowingLava(waterPosition.xz,depth,normalize(v),n);
          float fogDepth = length(v) * fogDensity;
          vec3 reflectedSpell = caveSpells(waterPosition, n, vec3(0.,1.,0.), normalize(v), vec3(.34,.093,.028), 1.);
          // The hot seams light a shallow layer of suspended ash.
          float ash = texture2D(erosion,waterPosition.xz/64.+vec2(.012,-.007)*time).b;
          lava += vec3(.18,.036,.009)*ash*smoothstep(.18,.78,fogDepth);
          vec3 col = mix(fogColor,lava,moltenTransmittance(fogDepth)) + reflectedSpell*caveTransmittance(fogDepth);
          gl_FragColor = vec4(col,edge);
        #else
        vec3 swell = textureGrad(ripples, swellUv, swellDx, swellDy).rgb;
        vec4 shortWave = textureGrad(ripples, chopUv, chopDx, chopDy);
        vec3 chop = shortWave.rgb;
        vec2 slopes = (swell.rg - 0.5) * 0.63 +
          mat2(0.848, 0.530, -0.530, 0.848) * (chop.rg - 0.5) * mix(0.36, 0.56, highQuality);
        #ifdef OCEAN_SWELL
          vec3 capillary=textureGrad(ripples,chopUv*3.0+swell.rg*.024,chopDx*3.,chopDy*3.).rgb;
          // A second, crosswind train resolves centimetre-scale facets. Its
          // derivatives come from the surface before masking and refraction.
          mat2 little=mat2(190.,74.,-74.,190.)/256.;
          vec2 grain=little*cellPos+2.*rippleOffset.zw+.032*capillary.rg;
          vec4 wavelet=textureGrad(ripples,grain,little*cellDx,little*cellDy);
          float pixel=4.*sqrt(max(dot(cellDx,cellDx),dot(cellDy,cellDy)));
          float resolved=1.-smoothstep(.026,.32,pixel);
          vec4 splash=impactAt(waterPosition.xz);
          float aerated=max(churn,min(1.,splash.w));
          slopes+=waveShape.xy+splash.yz+(.23+.47*aerated)*(capillary.xy-.5)+.19*resolved*(wavelet.xy-.5);
        #endif
        vec3 n = normalize(vec3(-slopes.x * mix(1.0, 0.42, isCave), 1.0, -slopes.y * mix(1.0, 0.42, isCave)));

        if (depth < 3.5) {
          // Height samples live at grid vertices, while shore distance samples live at tile centers.
          float waterColumn = waterPosition.y - texture2D(ground, uv + heightTexelOffset).r * 127.5;
          edge *= smoothstep(0.0, 0.20, waterColumn);
        }

        float shallows = 1.0 - smoothstep(0.10, 6.0, depth);
        vec3 deep = deepColor;
        vec3 shallow = shallowColor;
        deep = mix(deep, vec3(0.014, 0.022, 0.03), isCave);
        shallow = mix(shallow, vec3(0.048, 0.067, 0.072), isCave);
        vec3 base = mix(deep, shallow, shallows);
        float sand = day * (1.0 - smoothstep(0.12, 1.9, depth));
        base = mix(base, sandColor * vec3(0.40, 0.73, 0.62), sand * 0.62);
        base *= 0.85 + 0.23 * swell.b + 0.12 * chop.b + 0.28 * dot(n.xz, sunDir.xz);

        float foam = 0.0;
        if (depth < 3.4) {
          // Positive time moves both crests toward decreasing distance from the coast.
          vec2 phase = depth * vec2(0.83, 1.38) + time * vec2(0.33, 0.22)
            + vec2(swell.b, chop.b) * vec2(0.80, 0.64);
          vec2 crest = 1.0 - abs(fract(phase) * 2.0 - 1.0);
          float limit = (1.0 - smoothstep(0.08, mix(.60, 1.55, day), depth)) * mix(.16, .64, day);
          float broken = smoothstep(0.31, 0.68, swell.b * 0.60 + chop.b * 0.40);
          float lace = smoothstep(0.51, 0.90, crest.y) * smoothstep(0.36, 0.7, chop.b);
          foam = (smoothstep(0.62, 0.95, crest.x) * broken + 0.34 * lace) * limit
            * (1.0 - smoothstep(0.10, 0.52, footprint)) * mix(1.0, 0.12, isCave);
        }
        if (fireNight > 0.5) {
          float crust = smoothstep(0.035, 0.22, abs(swell.b - 0.5 + (chop.b - 0.5) * 0.48));
          base += vec3(.032,.008,.003) * (1.0-crust) * (1.0-shallows);
        }

        vec3 toEye = eye - waterPosition;
        float dist = length(toEye);
        vec3 v = toEye / max(0.001, dist);
        vec3 reflDir = reflect(-v, n);
        // The reflection samples the tilted facet. Average its grazing response
        // across the swell so a long daylight vista does not stripe the sky into the sea.
        float grazing = 1.0 - clamp(mix(dot(n,v), v.y, .58 * day), 0.0, 1.0);
        float grazing2 = grazing * grazing;
        float fresnel = 0.025 + 0.975 * grazing2 * grazing2 * grazing;
        float skyHeight = sqrt(max(reflDir.y, 0.0));
        vec3 skyRefl = mix(skyHorizon, skyZenith, skyHeight);
        vec3 reflection = mix(skyRefl, skyRefl * vec3(0.30, 0.34, 0.43), isCave);
        if (reflectionStrength > 0.0 && reflectionPosition.w > 0.0) {
          #ifdef OCEAN_SWELL
            // Project a short distance along the reflected ray. The mirror
            // grid is frozen between captures, so project into that exact lens.
            vec3 ray=vec3(reflDir.x,max(.015,reflDir.y),reflDir.z);
            vec4 probe=reflectionPosition+reflectionMatrix*vec4(ray*min(28.,.56*dist),0.);
            vec2 flatUv=reflectionPosition.xy/reflectionPosition.w;
            vec2 bend=probe.xy/max(.01,probe.w)-flatUv;
            vec2 projected=flatUv+bend*(.74/(1.+9.*length(bend)));
          #else
            vec2 projected = reflectionPosition.xy / reflectionPosition.w + n.xz * mix(.0025,.005,day);
          #endif
          vec2 border = min(projected, 1.0 - projected);
          float weight = smoothstep(0.0, 0.065, min(border.x, border.y));
          if (weight > 0.0) {
            reflection = mix(reflection, texture2D(reflectionMap, projected).rgb, weight * reflectionStrength);
          }
        }
        float sunAlignment = max(dot(reflDir, sunDir), 0.0);
        float broadGlint = highlight(sunAlignment, 5.75);
        float glint2 = broadGlint * broadGlint;
        float spec = broadGlint * 0.12 + glint2 * broadGlint * mix(1.2, broadGlint * 1.2, day);
        #ifdef LIVING_WORLD
          vec4 bankLight = texture2D(lightField,uv+heightTexelOffset);
          float sheltered = (1.-bankLight.r)*shallows;
          float reflectance = mix(.19 + .78 * fresnel, .125 + .6 * fresnel, day);
          // Wind ripples break the reflection into short sun streaks.
          // Suppress highlights below a pixel instead of sparkling at the horizon.
          #ifdef OCEAN_SWELL
            vec3 ripple=n;
            // Unresolved wavelets broaden the distribution of reflecting
            // slopes at low angles. Integrate their lobe across the footprint.
            vec3 halfway=v+sunDir;
            float nh=max(.1,dot(n,halfway)*inversesqrt(max(.00001,dot(halfway,halfway))));
            float variance=mix(.013,.0027,resolved);
            float glitter=exp((nh*nh-1.)/(nh*nh*variance))*.008/variance;
            spec=.42*spec+glitter*(.65+.78*wavelet.b)*(.56+1.84*day);
          #else
            vec3 capillary=textureGrad(ripples,chopUv*3.0+swell.rg*.024,chopDx*3.,chopDy*3.).rgb;
            vec3 ripple=normalize(n+vec3(capillary.x-.5,0.,capillary.y-.5)*.246);
            float sunDot=max(0.,dot(reflect(-v,ripple),sunDir));
            float glitter=highlight(sunDot,43.)*(.44+.83*capillary.b);
            spec=.54*spec+glitter*mix(1.05,2.74,day)*(1.-smoothstep(.08,.42,footprint));
          #endif
          float roll=smoothstep(.26,.76,.6*swell.b+.4*chop.b);
          vec3 body=mix(vec3(.026,.137,.206),vec3(.038,.371,.377),shallows);
          base=mix(base,body*(.77+.45*roll),.68*day);
          base+=vec3(.086,.162,.154)*day*roll*max(0.,dot(ripple.xz,sunDir.xz)*3.);
          reflectance+=.15*day*roll*(1.-reflectance);
          #ifdef OCEAN_SWELL
            // Backlit crests transmit more green than the troughs.
            base*=1.-cloudShade*mix(.081,.21,day);
            spec*=1.-cloudShade*mix(.27,.67,day);
            float compression=smoothstep(.018,.115,waveShape.z);
            float forwardScatter=pow(max(0.,dot(-v,sunDir)),4.);
            base+=vec3(.043,.233,.157)*compression*(.32+1.2*forwardScatter)*day;
            base*=1.+.97*waveShape.z;
            float aeration=smoothstep(.39,.73,wavelet.b+.32*(wavelet.a-.5));
            foam+=compression*smoothstep(.53,.78,capillary.b)*aeration*.33;
          #endif
          // Shallows transmit the moving light pattern. A grazing pass
          // instead picks up the dark outline of the actual reflected coast.
          float sunPool = day*shallows*bankLight.r*(1.-grazing2)*(1.-smoothstep(.08,.48,footprint));
          #ifdef OCEAN_SWELL
            sunPool*=1.-.71*cloudShade;
          #endif
          if (sunPool>.01) {
            vec2 bed=waterPosition.xz+n.xz*2.;
            if (depth<2.8 && dist<120.) {
              // Project through the moving surface with Snell's law. The
              // optical depth grows offshore, leaving the actual mask,
              // water height and collision geometry untouched.
              vec3 ray=refract(-v,n,.7502);
              float path=(.14+.93*max(0.,depth))/max(.49,-ray.y);
              bed=waterPosition.xz+ray.xz*path;
              vec4 gravel=textureGrad(landscape,vec3(bed*.25+.125,3.),cellDx,cellDy);
              float facing=dot(gravel.rg-.5,sunDir.xz);
              vec3 sandBed=mix(vec3(.625,.551,.382),vec3(.389,.427,.407),gravel.a);
              sandBed*=.28+1.56*gravel.b+.44*facing;
              // Fine sediment gathers in lee pockets, tinting and diffusing
              // transmitted light while exposed pebble beds stay clear.
              float silt=smoothstep(.29,.83,gravel.a+.46*sheltered);
              vec3 through=exp(-(vec3(1.53,.77,.52)+silt*vec3(.11,.29,.53))*path);
              sandBed+=vec3(.076,.058,.029)*silt*(1.-through);
              float visible=(1.-smoothstep(1.25,2.8,depth))*(1.-smoothstep(52.,120.,dist));
              base=mix(base,sandBed,through*visible*.79);
              bed=mix(waterPosition.xz+n.xz*2.,bed,visible);
            }
            float pools=causticLace(bed,4.*cellDx,4.*cellDy,time);
            float focus=1.-smoothstep(.36,2.4,depth);
            base+=mix(vec3(.20,.39,.29),vec3(.44,.56,.32),focus)*sunPool*pools;
          }
          base *= 1.-.49*sheltered;
          // An elongated moon path along the viewing azimuth, modulated
          // by the same moving facets as the daytime glitter.
          float stripe=max(0.,dot(reflDir.xz,sunDir.xz)+reflDir.y*sunDir.y*.34);
          spec+=.29*(1.-day)*(1.-fireNight)*pow(min(1.,stripe),17.)*(.39+.84*roll);
          spec *= 1.-.81*sheltered;
          reflectance += .31*sheltered*(1.-reflectance);
          float scatter = (.28+.72*chop.b)*(.18+.82*swell.b);
          base += vec3(.65,.27,.043)*bankLight.a*scatter*(1.-day)*(1.-fireNight);
        #else
          float reflectance = mix(.19 + .78 * fresnel, .045, isCave);
        #endif
        vec3 col = mix(base, reflection, reflectance * mix(1.0,.70,fireNight))
          + sunColor * spec * (1.0 - isCave) * mix(1.0, .56, day) * mix(1.0, 0.10, fireNight);
        #ifdef LIVING_WORLD
        // Thin ribbons along the published water mask, broken by wave crests.
        if (day > .5) {
          float bank = (1. - smoothstep(.12,1.14,depth)) * smoothstep(.36,.74,chop.b);
          float froth=smoothstep(.16,.77,capillary.b+.34*(chop.b-.5));
          foam=(foam+bank*(.24+.56*smoothstep(.36,.67,swell.b)))*(.73+.61*froth);
          float crest=smoothstep(.48,.79,shortWave.a)*smoothstep(.46,.74,chop.b);
          float backwash=1.-smoothstep(.12,1.82,depth+.41*(swell.b-.5));
          vec2 washUv=waterPosition.xz*.125+chop.rg*.09-vec2(.022,.035)*time;
          vec4 bubbles=textureGrad(erosion,washUv,cellDx*.5,cellDy*.5);
          float lace=1.-smoothstep(.013,.174,abs(bubbles.r-.31));
          float reach=.60-.47*swash(waterPosition.xz,time)+.22*(chop.b-.5);
          float wash=1.-smoothstep(.04,.34,abs(depth-reach+.16*(bubbles.b-.5)));
          float filaments=smoothstep(.41,.74,bubbles.a+.21*(capillary.b-.5));
          foam+=backwash*(.29+.86*froth)*(.14+.39*lace+.33*crest)
              +wash*filaments*(.39+.86*froth);
          #ifdef OCEAN_SWELL
            foam+=.32*crest*froth*resolved*aeration*(.33+.67*compression);
          #else
            foam+=.29*crest*froth*(1.-smoothstep(.02,.24,footprint));
          #endif
        }
        #endif
        #ifdef OCEAN_SWELL
          if(aerated>.005) {
            vec2 uvWash=waterPosition.xz*.25+.12*chop.rg+.035*wavelet.rg-time*vec2(.019,.031);
            vec4 streak=textureGrad(erosion,uvWash,cellDx,cellDy);
            vec4 speck=textureGrad(erosion,uvWash*3.7+streak.ba*.09,cellDx*3.7,cellDy*3.7);
            float froth=smoothstep(.32,.73,streak.a+.34*(speck.b-.5)+.37*(chop.b-.5));
            float webs=1.-smoothstep(.01,.135,abs(streak.r+.26*speck.r-.47));
            foam+=aerated*aerated*(.07+.38*webs+.51*froth)*(.34+.57*speck.a+.36*capillary.b);
            // Breaking impact crests entrain air even under moonlight.
            float whitecap=smoothstep(.06,.85,splash.w+.09*(chop.b-.5));
            col=mix(col,mix(foamColor,vec3(.72,.86,.94),.58),
                    whitecap*(.14+.34*webs+.29*froth)*(.58+.84*speck.a));
          }
        #endif
        col = mix(col, mix(foamColor, vec3(0.87, 0.97, 0.94), day * 0.60), clamp(foam, 0.0, 0.78));
        if (fireNight > 0.5) col += vec3(0.02, 0.006, 0.002) * foam;

        #ifdef WINDOW_LIGHTS
          col += windowSpill(waterPosition,n,v,1.);
        #endif
        col += localLight * (0.58 + 0.72 * chop.b + 0.9 * abs(n.x));

        #ifdef OCEAN_SWELL
          if(whirl[0].w>0.)for(int j=0;j<2;j++){
            vec4 v=whirl[j];
            if(v.w<=0.)break;
            vec2 d=mod(waterPosition.xz-v.xz+512.,1024.)-512.;
            float r=length(d);
            if(r>10.)continue;
            float phase=atan(d.y,d.x+.00001)*4.+r*2.9+spiralTime*9.+dot(n.xz,vec2(4.,2.));
            float crest=smoothstep(-.28,.96,sin(phase)+.42*sin(phase*3.));
            float surf=(1.-smoothstep(1.,9.,r))*v.w;
            col=mix(col,vec3(.64,.88,.97),min(.87,surf*(.19+.67*crest)));
          }
          if(currentA.w+currentB.w>0.){
            col+=surfaceArc(currentA,0.,waterPosition.xz,n,aerated)
                +surfaceArc(currentB,.5,waterPosition.xz,n,aerated);
          }
        #endif
        float fogDepth = dist * fogDensity;
        #ifdef CAVE_LIGHTING
          vec3 lava = moltenLava(waterPosition.xz, depth);
          vec3 reflectedSpell = caveSpells(waterPosition,n,vec3(0.,1.,0.),v,vec3(.34,.093,.028),1.);
          col = mix(fogColor,lava,moltenTransmittance(fogDepth)) + reflectedSpell*caveTransmittance(fogDepth);
          gl_FragColor = vec4(col,edge*.99);
          return;
        #endif
        float fog2 = fogDepth * fogDepth;
        col = mix(fogColor, col, isCave > .5 ? exp(-fog2) : 1.0 / (1.0 + fog2 * (1.0 + 0.65 * fog2)));
        float haze = dist / (dist + 60.0);
        #ifdef LIVING_WORLD
          float veil = driftingMist(waterPosition.xz,time);
          float fogBank = (1.-smoothstep(0.,24.,eye.y))*smoothstep(14.,85.,dist);
          col = mix(col, fogColor, mistStrength * haze * (.12 + .20*veil + .15*fogBank*veil));
        #else
          col = mix(col, fogColor, mistStrength * haze * 0.20);
        #endif
        float shaft = highlight(dot(-v, sunDir), 4.0);
        col += sunColor * shaft * haze * shaftStrength * 0.045;
        #ifdef LIVING_WORLD
        if (day > .5 && sunDir.y < .24) {
          col += vec3(.64,.31,.086) * pow(max(dot(-v,sunDir),0.),9.) * .67;
          col += vec3(1.,.68,.19) * pow(sunAlignment,26.) * .29;
        }
        float alpha = mix(mix(.84,.92,day) + mix(.15,.07,day) * fresnel, .96, fireNight);
        #else
        float alpha = mix(0.84 + 0.15 * fresnel, 0.96, max(isCave, fireNight));
        #endif
        float horizonFade = 1.0 - smoothstep(690.0, 885.0, dist);
        gl_FragColor = vec4(col, edge * min(alpha, 0.99) * horizonFade);
        #endif
      }`,
  });

  const geometry = new THREE.PlaneGeometry(WORLD_SIZE * 2, WORLD_SIZE * 2);
  geometry.rotateX(-Math.PI / 2);
  const litGeometry = litWaterGeometry();
  const mesh = new THREE.Mesh(swell ?? geometry, swell ? [material] : material);
  mesh.position.y = WATER_HEIGHT;
  mesh.renderOrder = 2;

  // A large lava lake can cover the entire lower shell. Fill depth on
  // the opaque interior before expensive cave shading. Keep the native
  // coast mask, mixed tiles and their soft fringes in the colour pass.
  // Both draws use exactly the same displaced vertices.
  const lakeDepth=living && caveLighting && swell ? new THREE.ShaderMaterial({
    uniforms,defines:material.defines,vertexShader:material.vertexShader,
    colorWrite:false,
    fragmentShader:`
      uniform sampler2D shore,liquidCells;
      varying vec3 waterPosition;
      void main() {
        vec2 uv=waterPosition.xz/${WORLD_SIZE}.;
        vec2 bank=texture2D(shore,uv).rg;
        float depth=(bank.r-bank.g)*${(255/SHORE_DISTANCE_STEPS_PER_TILE).toFixed(3)};
        if(depth<=.4 || texture2D(liquidCells,uv).r>.001) discard;
        gl_FragColor=vec4(0.);
      }`,
  }) : undefined;
  if(lakeDepth && swell) {
    const occluder=new THREE.Mesh(swell,[lakeDepth]);
    occluder.name='Lake depth';
    occluder.renderOrder=-2;
    mesh.add(occluder);
  }
  const updateDistances = shoreUpdater(width, height, shoreBytes);
  let maskVersion = -1;
  const updateShore = () => {
    if (maskVersion === waterMask.version) return;
    const mask = waterMask.image.data as Uint8Array;
    updateDistances(mask);
    shoreTexture.needsUpdate = true;
    mesh.visible = mask.some(tile => tile !== 0);
    maskVersion = waterMask.version;
    sea?.refresh(mask);
  };
  updateShore();

  return {
    breakers, mesh,
    material,
    reflectionStats,
    shoreTexture,
    updateShore,
    setStudyParameter(name, value) {
      if (initial.isCave && (name === 'mist' || name === 'shafts')) return;
      if (name === 'reflection') {
        study.reflection = value; reflectionStats.enabled = value > 0;
        uniforms.reflectionStrength.value = 0; lastReflection = -Infinity;
      } else if (name === 'mist') uniforms.mistStrength.value = value;
      else if (name === 'shafts') uniforms.shaftStrength.value = value;
    },
    invalidateReflection() {
      reflectionTarget.dispose();
      lastReflection=-Infinity;
      uniforms.reflectionStrength.value=0;
    },
    updateReflection(renderer, scene, camera, time) {
      if (!study.reflection || lastPalette.isCave || !mesh.visible || camera.position.y <= WATER_HEIGHT + 0.06) {
        uniforms.reflectionStrength.value = 0;
        lastReflection = -Infinity;
        return;
      }
      const wrapped = Math.abs(camera.position.x - capturedEye.x) > WORLD_SIZE / 2 ||
        Math.abs(camera.position.z - capturedEye.z) > WORLD_SIZE / 2;
      // Reproject between refreshes. On integrated GPUs, spend fewer
      // pixels on the secondary view and update it less often in flight.
      const laptop = living && uniforms.highQuality.value === 0;
      const moving = capturedEye.distanceToSquared(camera.position) > .02 ||
        1 - Math.abs(capturedRotation.dot(camera.quaternion)) > .00001 ||
        Math.abs(capturedPitch - camera.projectionMatrix.elements[9]!) > .001;
      if (!wrapped && time >= lastReflection && time - lastReflection < (moving ? 1 / (laptop ? 10 : 15) : .2)) return;
      lastReflection = time;
      capturedPitch = camera.projectionMatrix.elements[9]!;
      capturedEye.copy(camera.position);
      capturedRotation.copy(camera.quaternion);
      // An elevated carpet can see the sea from beyond the distance field's
      // 32-tile range. Sample the visible wedge before skipping the mirror.
      camera.getWorldDirection(forward);
      let coastal = false;
      const halfWidth = 1 / camera.projectionMatrix.elements[0]!;
      for (let depth = 0; depth <= 640 && !coastal; depth += 96) {
        for (let side = -1; side <= 1 && !coastal; side++) {
          const lateral = side * depth * halfWidth;
          const x = camera.position.x + depth * forward.x - lateral * forward.z;
          const z = camera.position.z + depth * forward.z + lateral * forward.x;
          const ix = THREE.MathUtils.euclideanModulo(Math.floor(x * width / WORLD_SIZE), width);
          const iz = THREE.MathUtils.euclideanModulo(Math.floor(z * height / WORLD_SIZE), height);
          coastal = shoreBytes[(iz * width + ix) * 2 + 1]! < 255;
        }
      }
      reflectionStats.coastal = coastal;
      if (!coastal) { uniforms.reflectionStrength.value = 0; return; }
      renderer.getDrawingBufferSize(size);
      const scale = laptop ? Math.min(1/3, 384 / size.x, 288 / size.y) : Math.min(.5, 640 / size.x, 480 / size.y);
      reflectionTarget.setSize(Math.max(1, Math.round(size.x * scale)), Math.max(1, Math.round(size.y * scale)));
      forward.set(0,0,-1).applyQuaternion(camera.quaternion).reflect(normal);
      up.set(0,1,0).applyQuaternion(camera.quaternion).reflect(normal).negate();
      reflectionCamera.position.copy(camera.position);
      reflectionCamera.position.y = 2 * WATER_HEIGHT - camera.position.y;
      target.copy(reflectionCamera.position).add(forward);
      reflectionCamera.up.copy(up); reflectionCamera.lookAt(target); reflectionCamera.updateMatrixWorld();
      reflectionCamera.projectionMatrix.copy(camera.projectionMatrix);
      reflectionCamera.projectionMatrix.elements[9] *= -1; // mirror the source's off-axis pitch
      // Project world positions into the captured reflected camera before clipping.
      reflectionMatrix.set(.5,0,0,.5, 0,.5,0,.5, 0,0,.5,.5, 0,0,0,1)
        .multiply(reflectionCamera.projectionMatrix).multiply(reflectionCamera.matrixWorldInverse);
      // Oblique near plane prevents geometry below the water from reflecting.
      plane.set(normal, -WATER_HEIGHT).applyMatrix4(reflectionCamera.matrixWorldInverse);
      clip.set(plane.normal.x, plane.normal.y, plane.normal.z, plane.constant);
      const p = reflectionCamera.projectionMatrix.elements;
      q.set((Math.sign(clip.x)+p[8]!) / p[0]!, (Math.sign(clip.y)+p[9]!) / p[5]!, -1, (1+p[10]!) / p[14]!);
      const dot = clip.dot(q);
      if (Math.abs(dot) < 1e-6) {
        uniforms.reflectionStrength.value = 0;
        return;
      }
      clip.multiplyScalar(2 / dot); p[2] = clip.x; p[6] = clip.y; p[10] = clip.z + 1; p[14] = clip.w;
      reflectionCamera.projectionMatrixInverse.copy(reflectionCamera.projectionMatrix).invert();
      const oldTarget = renderer.getRenderTarget();
      renderer.getViewport(viewport); renderer.getScissor(scissor);
      const scissorTest = renderer.getScissorTest(), visible = mesh.visible;
      try {
        mesh.visible = false; renderer.setRenderTarget(reflectionTarget); renderer.setViewport(0,0,reflectionTarget.width,reflectionTarget.height);
        renderer.setScissorTest(false); renderer.clear(true,true,false); renderer.render(scene, reflectionCamera);
        reflectionStats.captures++;
        uniforms.reflectionStrength.value = study.reflection;
      } finally {
        mesh.visible = visible; renderer.setRenderTarget(oldTarget); renderer.setViewport(viewport);
        renderer.setScissor(scissor); renderer.setScissorTest(scissorTest);
      }
    },
    dispose() {
      swell?.dispose();
      geometry.dispose();
      litGeometry.dispose();
      material.dispose();
      lakeDepth?.dispose();
      shoreTexture.dispose();
      ripples.dispose();
      reflectionTarget.dispose();
    },
    update(time, eye, palette, quality) {
      if(swell) mesh.position.set(eye.x,WATER_HEIGHT,eye.z);
      else mesh.position.set(Math.round(eye.x / LIGHT_GRID_STEP) * LIGHT_GRID_STEP, WATER_HEIGHT,
        Math.round(eye.z / LIGHT_GRID_STEP) * LIGHT_GRID_STEP);
      if (palette !== lastPalette || (quality === 'ultra') !== !!uniforms.highQuality.value) {
        lastPalette = palette;
        lastReflection = -Infinity;
        uniforms.reflectionStrength.value = 0;
      }
      const dt = (time - lastTime) * (palette.isCave ? 0.35 : 1) / WORLD_SIZE;
      lastTime = time;
      const windDir = uniforms.windDir.value, windSpeed = uniforms.windSpeed.value;
      const dx = windDir.x * windSpeed, dz = windDir.y * windSpeed;
      const offset = uniforms.rippleOffset.value;
      // Integrate motion before wrapping texture phase so wind changes preserve wave positions.
      const advance = (phase: number, rate: number) => THREE.MathUtils.euclideanModulo(phase - dt * rate, 1);
      const chopX = dx * 0.58 - dz * 0.41, chopZ = dz * 0.58 + dx * 0.41;
      offset.set(
        advance(offset.x, (dx + 0.32) * 12), advance(offset.y, (dz + 0.12) * 16),
        advance(offset.z, chopX * 24 + chopZ * 15), advance(offset.w, chopZ * 24 - chopX * 15),
      );
      uniforms.time.value = time;
      uniforms.eye.value.copy(eye);
      uniforms.sunDir.value.set(...palette.sunDir).normalize();
      uniforms.sunColor.value.set(...palette.sunColor);
      uniforms.skyHorizon.value.set(...palette.skyHorizon);
      uniforms.skyZenith.value.set(...palette.skyZenith);
      uniforms.deepColor.value.set(...palette.waterDeep);
      uniforms.shallowColor.value.set(...palette.waterShallow);
      uniforms.sandColor.value.set(...palette.sandColor);
      uniforms.foamColor.value.set(...palette.waterFoam);
      uniforms.fogColor.value.setHex(palette.fogColor, palette.isCave ? THREE.LinearSRGBColorSpace : THREE.SRGBColorSpace);
      uniforms.fogDensity.value = palette.fogDensity;
      uniforms.isCave.value = palette.isCave ? 1 : 0;
      const fireNight = palette.biome === 'fire_night';
      uniforms.fireNight.value = fireNight ? 1 : 0;
      uniforms.day.value = !palette.isCave && !palette.moonCrescent && !fireNight ? 1 : 0;
      uniforms.highQuality.value = quality === 'ultra' ? 1 : 0;
      if(!swell) mesh.geometry = !caveLighting && uniforms.activeLights.value > 0 ? litGeometry : geometry;
    },
  };
}
