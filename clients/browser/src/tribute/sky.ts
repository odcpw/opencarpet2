import { lunarSurface, nightGlsl } from './living-night';
import * as THREE from 'three';
import type { BiomePalette } from './atmosphere';
import { cloudGlsl, cloudVolume } from './cloud-volume';
import { WindField } from './wind';

const NOISE_SIZE = 128;
const MAX_MOTES = 256;
const MOTE_BOX_WIDTH = 64;
const MOTE_BOX_HEIGHT = 32;

export interface TributeSky {
  discharge: THREE.Vector4;
  mesh: THREE.Mesh<THREE.SphereGeometry, THREE.ShaderMaterial>;
  dispose(): void;
  update(timeSec: number, cameraPos: THREE.Vector3, palette: BiomePalette, wind?: WindField): void;
}

function wrapCentered(value: number, extent: number): number {
  return value - extent * Math.floor(value / extent + 0.5);
}

function createWeatherMotes(random: () => number) {
  const positions = new Float32Array(MAX_MOTES * 3);
  const seeds = new Float32Array(MAX_MOTES);
  for (let i = 0; i < MAX_MOTES; i++) {
    positions[i * 3] = (random() - 0.5) * MOTE_BOX_WIDTH;
    positions[i * 3 + 1] = (random() - 0.5) * MOTE_BOX_HEIGHT;
    positions[i * 3 + 2] = (random() - 0.5) * MOTE_BOX_WIDTH;
    seeds[i] = random();
  }
  const position = new THREE.BufferAttribute(positions, 3).setUsage(THREE.DynamicDrawUsage);
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', position);
  geometry.setAttribute('seed', new THREE.BufferAttribute(seeds, 1));
  geometry.setDrawRange(0, 0);
  const uniforms = {
    time: { value: 0 },
    tint: { value: new THREE.Vector3() },
    intensity: { value: 0 },
    softness: { value: 0 },
    viewportHeight: { value: 1 },
  };
  const material = new THREE.ShaderMaterial({
    uniforms,
    transparent: true,
    depthWrite: false,
    vertexShader: `
      uniform float time, intensity, softness, viewportHeight;
      attribute float seed;
      varying float opacity;
      void main() {
        vec4 view = modelViewMatrix * vec4(position, 1.0);
        vec3 edge = abs(position) / vec3(${MOTE_BOX_WIDTH / 2}.0, ${MOTE_BOX_HEIGHT / 2}.0, ${MOTE_BOX_WIDTH / 2}.0);
        float fade = 1.0 - smoothstep(0.68, 1.0, max(edge.x, max(edge.y, edge.z)));
        float depth = -view.z;
        float pulse = 0.7 + 0.3 * sin(time * mix(0.8, 3.2, seed) + seed * 53.0);
        opacity = fade * smoothstep(1.2, 5.0, depth) * pulse * intensity;
        float diameter = mix(0.065, 0.18, seed) * (1.0 + softness * 0.8);
        float pixels = diameter * 0.5 * viewportHeight * projectionMatrix[1][1] / max(depth, 1.0);
        opacity *= smoothstep(0.55, 2.25, pixels);
        gl_PointSize = clamp(pixels, 1.0, 12.0);
        gl_Position = projectionMatrix * view;
      }`,
    fragmentShader: `
      uniform vec3 tint;
      uniform float softness;
      varying float opacity;
      void main() {
        vec2 p = gl_PointCoord * 2.0 - 1.0;
        float radius = dot(p, p);
        float core = 1.0 - smoothstep(0.0, 0.38, radius);
        float halo = 1.0 - smoothstep(0.0, 1.0, radius);
        gl_FragColor = vec4(mix(tint, vec3(1.0), core * 0.4),
          opacity * mix(core, halo * halo, softness));
      }`,
  });
  const points = new THREE.Points(geometry, material);
  points.frustumCulled = false;
  points.renderOrder = 3;
  const viewport = new THREE.Vector4();
  points.onBeforeRender = (renderer) => {
    uniforms.viewportHeight.value = renderer.getCurrentViewport(viewport).w;
  };

  const previousEye = new THREE.Vector3();
  const velocity = new THREE.Vector2();
  let previousTime: number | undefined;
  return {
    points,
    dispose() { geometry.dispose(); material.dispose(); },
    update(timeSec: number, eye: THREE.Vector3, palette: BiomePalette, wind: WindField) {
      const { moteColor, moteCount, moteSpeed } = palette.weather;
      const count = Math.min(MAX_MOTES, Math.max(0, Math.floor(moteCount)));
      points.visible = count > 0;
      geometry.setDrawRange(0, count);
      const dx = previousTime === undefined ? 0 : eye.x - previousEye.x;
      const dy = previousTime === undefined ? 0 : eye.y - previousEye.y;
      const dz = previousTime === undefined ? 0 : eye.z - previousEye.z;
      const elapsed = previousTime === undefined ? 0 : timeSec - previousTime;
      // A paused frame or a timeline jump should move the box, without a burst of advection.
      const dt = elapsed > 0 && elapsed <= 0.2 ? elapsed : 0;
      previousEye.copy(eye);
      previousTime = timeSec;
      if (count === 0) return;

      const ember = palette.biome === 'fire_night';
      const night = palette.biome === 'night';
      const rise = ember ? moteSpeed : palette.isCave || night ? moteSpeed * 0.4 : -moteSpeed;
      uniforms.time.value = timeSec;
      uniforms.tint.value.set(...moteColor);
      uniforms.intensity.value = ember ? 0.87 : night ? 0.55 : 0.49;
      uniforms.softness.value = ember ? 0.38 : night ? 0.82 : 0.57;

      if (dt === 0 && dx === 0 && dy === 0 && dz === 0) return;
      for (let i = 0; i < count; i++) {
        const at = i * 3;
        const seed = seeds[i]!;
        const x = wrapCentered(positions[at]! - dx, MOTE_BOX_WIDTH);
        const y = wrapCentered(positions[at + 1]! - dy, MOTE_BOX_HEIGHT);
        const z = wrapCentered(positions[at + 2]! - dz, MOTE_BOX_WIDTH);
        if (dt > 0) wind.vectorAt(eye.x + x, eye.z + z, timeSec, palette.biome, velocity);
        const drift = dt * (0.65 + 0.35 * seed);
        positions[at] = wrapCentered(x + velocity.x * drift, MOTE_BOX_WIDTH);
        positions[at + 1] = wrapCentered(y + (rise + Math.sin(timeSec * 1.1 + seed * 41) * moteSpeed * 0.42) * drift, MOTE_BOX_HEIGHT);
        positions[at + 2] = wrapCentered(z + velocity.y * drift, MOTE_BOX_WIDTH);
      }
      position.needsUpdate = true;
    },
  };
}

export function createTributeSky(initial: BiomePalette, voxel = false, weather?: Uint8Array): TributeSky {
  let seed = 0x48bc126a;
  const random = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 0x100000000;
  };
  // A repeating value-noise lattice lets each FBM octave use one texture sample.
  const grain = new Uint8Array(NOISE_SIZE * NOISE_SIZE);
  for (let i = 0; i < grain.length; i++) grain[i] = Math.floor(random() * 256);
  const noiseTile = new THREE.DataTexture(grain, NOISE_SIZE, NOISE_SIZE, THREE.RedFormat);
  noiseTile.wrapS = noiseTile.wrapT = THREE.RepeatWrapping;
  noiseTile.magFilter = noiseTile.minFilter = THREE.LinearFilter;
  noiseTile.needsUpdate = true;

  const uniforms = {
    noiseTile: { value: noiseTile },
    lunar: { value: !voxel && initial.moonCrescent ? lunarSurface() : null },
    weather: { value: voxel || initial.isCave ? null : cloudVolume(weather) },
    cloudTravel: { value: new THREE.Vector2() },
    skyOrigin: { value: new THREE.Vector2() },
    time: { value: 0 },
    zenith: { value: new THREE.Vector3() },
    horizon: { value: new THREE.Vector3() },
    hazeTint: { value: new THREE.Vector3() },
    fogColor: { value: new THREE.Color() },
    discharge: { value:new THREE.Vector4(0,0,0,0) },
    cloudTint: { value: new THREE.Vector3() },
    sunColor: { value: new THREE.Vector3() },
    sunDir: { value: new THREE.Vector3() },
    moonCutDir: { value: new THREE.Vector3() },
    cloudDensity: { value: 0 },
    cirrusOffset: { value: new THREE.Vector2() },
    cumulusOffset: { value: new THREE.Vector2() },
    sunGlow: { value: 0 },
    starStrength: { value: 0 },
    moonCrescent: { value: 0 },
    fireNight: { value: 0 },
    isCave: { value: 0 },
  };

  const material = new THREE.ShaderMaterial({
    defines: voxel ? {} : { LIVING_WORLD: 1, ...(initial.moonCrescent?{LUNAR_SKY:1}:{}) },
    side: THREE.BackSide,
    depthWrite: false,
    uniforms,
    vertexShader: `
      varying vec3 ray;
      void main() {
        ray = position;
        // Center on the active render camera, including the water reflection camera.
        vec4 p = projectionMatrix * vec4(mat3(viewMatrix) * position, 1.0);
        gl_Position = p.xyww;
      }`,
    fragmentShader: `
      uniform sampler2D noiseTile;
      uniform float time, starStrength, moonCrescent, fireNight, isCave, sunGlow, cloudDensity;
      uniform vec4 discharge;
      uniform vec3 zenith, horizon, hazeTint, fogColor, cloudTint, sunColor, sunDir, moonCutDir;
      uniform vec2 cirrusOffset, cumulusOffset;
      varying vec3 ray;

      #ifdef LIVING_WORLD
        ${cloudGlsl}
      #endif
      float lattice(vec2 p) {
        return texture2D(noiseTile, (p + 0.5) / ${NOISE_SIZE}.0).r;
      }

      float noise(vec2 p) {
        vec2 f = fract(p);
        return lattice(floor(p) + f * f * (3.0 - 2.0 * f));
      }

      #ifdef LUNAR_SKY
        ${nightGlsl}
      #endif
      float fbm(vec2 p, float base) {
        return 0.58 * base + 0.28 * noise(p * 2.0 + 11.3) + 0.14 * noise(p * 4.0 - 7.6);
      }

      void main() {
        vec3 d = normalize(ray);
        if (isCave > 0.5) {
          #ifdef LIVING_WORLD
            gl_FragColor = vec4(fogColor, 1.);
          #else
            gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
          #endif
          return;
        }

        float h = max(d.y, 0.0);
        #ifdef LIVING_WORLD
          float skyBlend = pow(smoothstep(-0.05, 0.67, d.y), 0.68);
        #else
          float skyBlend = pow(smoothstep(-0.12, 0.94, d.y), 0.68);
        #endif
        float haze = 1.0 - smoothstep(-0.02, 0.46, abs(d.y));
        vec3 col = mix(mix(horizon, zenith, skyBlend), hazeTint, haze * 0.44);
        col = mix(fogColor, col, smoothstep(-0.36, 0.04, d.y));

        float alignment = dot(d, sunDir);
        float forward = max(alignment, 0.0);
        float mie = 0.10 * pow(forward, 6.0) + 0.19 * pow(forward, 48.0);
        if (fireNight > 0.5) {
          col += vec3(.16,.031,.014) * (.3 + .7 * forward) * exp(-30.0 * abs(d.y - .025));
        }
        col += sunColor * mie * sunGlow;

        float diskDistance = max(0.0, 1.0 - alignment);
        float diskAA = max(fwidth(diskDistance), 0.000015);
        float radius = mix(0.00026, 0.00050, moonCrescent);
        float disc = 1.0 - smoothstep(radius - diskAA, radius + diskAA, diskDistance);
        #ifdef LUNAR_SKY
          col=nightSky(d,col,alignment,disc);
        #else
        if (moonCrescent > 0.5) {
          float cut = 1.0 - dot(d, moonCutDir);
          disc *= smoothstep(0.00048 - diskAA, 0.00048 + diskAA, cut);
        }
        col = mix(col, sunColor * 1.45, disc * (1.0 - fireNight));

        if (starStrength > 0.0 && d.y > 0.11) {
          vec2 stars = d.xz * (142.0 / (h + 0.48));
          vec2 cell = floor(stars);
          float chance = lattice(cell + 53.0);
          if (chance > 0.988) {
            vec2 center = vec2(0.5) + 0.25 * vec2(sin(chance * 5132.0), cos(chance * 6243.0));
            float light = 1.0 - smoothstep(0.02, 0.24, length(fract(stars) - center));
            float twinkle = 0.86 + 0.14 * sin(time * 1.8 + chance * 2304.0);
            col += vec3(0.75, 0.85, 1.0) * light * twinkle * starStrength * smoothstep(0.11, 0.46, h);
          }
        }

        #endif
        #ifdef LIVING_WORLD
          col = atmosphere(d,col,alignment,disc);
        #else
        // Intersect two projected cloud planes. Fade both before the horizon.
        if (cloudDensity > 0.0 && d.y > 0.015) {
          float cloudLight = mix(1.0, 0.16, max(moonCrescent, fireNight));
          vec2 highUV = d.xz * vec2(11.0, 34.0) / (h + 0.45) - cirrusOffset;
          float highNoise = fbm(highUV, noise(highUV));
          float cirrus = smoothstep(0.59 - cloudDensity * 0.1, 0.89, highNoise)
            * smoothstep(0.015, 0.30, h);
          float silverLight = pow(forward, 3.0);
          col = mix(col, cloudTint + cloudLight * sunColor * (0.07 + 0.32 * silverLight), cirrus * 0.66);

          vec2 lowUV = d.xz * 6.7 / (h + 0.31) - cumulusOffset + vec2(61.0, 29.0);
          float base = noise(lowUV);
          float lowNoise = fbm(lowUV, base);
          float banks = noise(lowUV * 0.5 + vec2(-13.0, 17.0));
          float threshold = 0.72 - 0.26 * cloudDensity + 0.26 * (0.5 - banks);
          float cumulus = smoothstep(threshold - 0.02, threshold + 0.13, lowNoise);
          float depth = smoothstep(threshold, threshold + 0.22, lowNoise);
          // A short lightward tap picks up the thinner edge of a cloud bank.
          float towardLight = noise(lowUV + sunDir.xz * 0.44) - base;
          float rim = (1.0 - depth) * clamp(0.43 + towardLight * 2.0, 0.0, 1.0);
          vec3 cloud = cloudTint * (0.67 + depth * 0.24);
          cloud += cloudLight * sunColor * (rim * (0.13 + silverLight * 0.64) + mie * 0.4) * (0.65 + sunGlow * 0.35);
          if(discharge.w>0.){
            float lobe=exp2(-8.*max(0.,1.-dot(d,discharge.xyz)));
            cloud+=vec3(.31,.43,.83)*discharge.w*lobe*(.44+rim+.45*(1.-depth));
          }
          col = mix(col, cloud, cumulus * smoothstep(0.025, 0.28, h) * 0.94);
        }
        #endif
        gl_FragColor = vec4(col, 1.0);
      }`,
  });

  const mesh = new THREE.Mesh(new THREE.SphereGeometry(900, 32, 16), material);
  // Draw only the sky pixels left by opaque terrain. Transparent water follows the dome.
  mesh.renderOrder = 1;
  mesh.frustumCulled = false;
  const motes = createWeatherMotes(random);
  mesh.add(motes.points);

  const fallbackWind = new WindField();
  const travel = new THREE.Vector2();
  const zenithTint = new THREE.Vector3();
  const moonOffset = new THREE.Vector3();
  let activePalette: BiomePalette | undefined;

  function update(timeSec: number, cameraPos: THREE.Vector3, palette: BiomePalette, wind = fallbackWind): void {
    const { weather, biome, isCave } = palette;
    mesh.position.copy(cameraPos);
    if (palette !== activePalette) {
      activePalette = palette;
      uniforms.zenith.value.set(...palette.skyZenith).lerp(zenithTint.set(...weather.zenithTint), 0.5);
      uniforms.horizon.value.set(...palette.skyHorizon);
      uniforms.hazeTint.value.set(...weather.horizonTint);
      uniforms.fogColor.value.setHex(palette.fogColor, isCave && !voxel ? THREE.LinearSRGBColorSpace : THREE.SRGBColorSpace);
      uniforms.cloudTint.value.set(...palette.cloudTint);
      uniforms.sunColor.value.set(...palette.sunColor);
      uniforms.sunDir.value.set(...palette.sunDir).normalize();
      const sun = uniforms.sunDir.value;
      moonOffset.set(-sun.z, 0.37, sun.x).normalize().multiplyScalar(0.024);
      uniforms.moonCutDir.value.copy(sun).add(moonOffset).normalize();
      uniforms.cloudDensity.value = isCave ? 0 : weather.cloudDensity;
      uniforms.sunGlow.value = isCave ? 0 : weather.sunGlow;
      uniforms.starStrength.value = isCave ? 0 : palette.starStrength;
      uniforms.moonCrescent.value = !isCave && palette.moonCrescent ? 1 : 0;
      uniforms.fireNight.value = !isCave && biome === 'fire_night' ? 1 : 0;
      uniforms.isCave.value = isCave ? 1 : 0;
    }
    wind.update(timeSec, biome);
    uniforms.time.value = timeSec;
    if (uniforms.cloudDensity.value > 0) {
      wind.displacementAt(timeSec, biome, travel).multiplyScalar(weather.cloudSpeed);
      // Integer translations repeat the base field. The high layer and
      // rolling edges move at half-integer rates, so their period is two.
      uniforms.skyOrigin.value.set(cameraPos.x,cameraPos.z);
      uniforms.cloudTravel.value.set((travel.x/1024)%2,(travel.y/1024)%2);
      // Modulo a full lattice period keeps coordinates small without a visible reset.
      uniforms.cirrusOffset.value.set((travel.x * 0.037) % NOISE_SIZE, (travel.y * 0.114) % NOISE_SIZE);
      const cumulusPeriod = 2 * NOISE_SIZE; // The broad cloud banks use a half-frequency octave.
      uniforms.cumulusOffset.value.set((travel.x * 0.115) % cumulusPeriod, (travel.y * 0.115) % cumulusPeriod);
    }
    motes.update(timeSec, cameraPos, palette, wind);
  }

  update(0, mesh.position, initial);
  return {
    mesh,
    discharge:uniforms.discharge.value,
    update,
    dispose() {
      noiseTile.dispose();
      uniforms.lunar.value?.dispose();
      uniforms.weather.value?.dispose();
      mesh.geometry.dispose();
      material.dispose();
      motes.dispose();
    },
  };
}
