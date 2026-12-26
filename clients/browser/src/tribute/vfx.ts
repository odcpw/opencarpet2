import { BlastAtlas, type BlastField } from './blast-field';
import { ImpactWater } from './impact-water';
import { explosion, standingFire } from './living-combustion';
import * as THREE from 'three';
import { reflectiveMaterial, wrappedDelta, type TerrainPlanes, type WorldFrame, type WorldSprite } from '../original-world-data';
import { isFireball } from './world-lighting';
import type { BiomeId, BiomePalette } from './atmosphere';
import type { WindField } from './wind';

const CAPACITY = 1024, AMBIENT_LIMIT = 720, MAX_SCORCH = 32;
const UNIT = 64, WORLD = 1024, WATER_Y = 0.24;
const STEAM = 0, SPRAY = 1, SMOKE = 2, EMBER = 3, CHAFF = 4, POWDER = 5;
const SHOT = 1, CONTACT = 2, EXPLOSION = 3, FIRE = 4, SPLASH = 5;
const TAU = Math.PI * 2;

function spriteRole(s: WorldSprite): number {
  // Painter admission can change while the projectile remains in the publication.
  if (isFireball(s)) return SHOT;
  if (explosion(s)) return EXPLOSION;
  if (standingFire(s)) return FIRE;
  if (s.renderParameter === 244 && s.baseTmap === 186) return SPLASH;
  return 0;
}

function waterAt(planes: TerrainPlanes, x: number, z: number, liquid?: Uint8Array): boolean {
  const cell = ((Math.floor(z / 4) & 255) << 8) | (Math.floor(x / 4) & 255);
  if (liquid) return !!liquid[cell];
  return !!(planes.angles[cell]! & 8) || (planes.heights[cell] === 0 && reflectiveMaterial(planes.types[cell]!));
}

// Same alternating triangles as terrainHeight, without creating a sampler closure per query.
function landHeight(planes: TerrainPlanes, x: number, z: number): number {
  const gx = x / 4, gz = z / 4, ix = Math.floor(gx), iz = Math.floor(gz);
  const u = gx - ix, v = gz - iz;
  const left = ix & 255, right = (ix + 1) & 255, top = (iz & 255) << 8, bottom = ((iz + 1) & 255) << 8;
  const a = planes.heights[top | left]!, b = planes.heights[top | right]!;
  const c = planes.heights[bottom | left]!, d = planes.heights[bottom | right]!;
  if ((ix + iz) & 1) return 0.5 * (u + v <= 1 ? a + u * (b - a) + v * (c - a) : d + (1 - u) * (c - d) + (1 - v) * (b - d));
  return 0.5 * (u <= v ? a + v * (c - a) + u * (d - c) : a + u * (b - a) + v * (d - b));
}

// Bake three periodic octaves of value noise once. Every puff can then sample its evolving
// cross section with one filtered fetch, including mip filtering for distant plumes.
function billowNoise(): THREE.DataTexture {
  const size = 128, bytes = new Uint8Array(size * size);
  function lattice(x: number, z: number, period: number): number {
    let h = Math.imul(x & (period - 1), 0x8da6b343) ^ Math.imul(z & (period - 1), 0xd8163841);
    h = Math.imul(h ^ (h >>> 16), 0x7feb352d);
    return ((h ^ (h >>> 15)) >>> 0) / 4294967296;
  }
  function octave(u: number, v: number, period: number): number {
    const x = u * period, z = v * period, ix = Math.floor(x), iz = Math.floor(z);
    const fx = x - ix, fz = z - iz, sx = fx * fx * (3 - 2 * fx), sz = fz * fz * (3 - 2 * fz);
    const a = lattice(ix, iz, period), b = lattice(ix + 1, iz, period);
    const c = lattice(ix, iz + 1, period), d = lattice(ix + 1, iz + 1, period);
    return (a + (b - a) * sx) * (1 - sz) + (c + (d - c) * sx) * sz;
  }
  for (let z = 0; z < size; z++) for (let x = 0; x < size; x++) {
    const u = (x + .5) / size, v = (z + .5) / size;
    bytes[z * size + x] = 255 * (.57 * octave(u,v,8) + .29 * octave(u,v,16) + .14 * octave(u,v,32));
  }
  const texture = new THREE.DataTexture(bytes, size, size, THREE.RedFormat);
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.magFilter = THREE.LinearFilter;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}

const vertexShader = /* glsl */`
  attribute vec3 center;
  #ifdef LIVING_WORLD
    attribute vec4 flight;
  #endif
  attribute vec4 style; // kind, normalized age, birth radius, noise seed
  uniform vec2 breeze;
  uniform vec3 sunDir;
  varying vec2 disc;
  flat out int particleKind;
  varying vec3 noiseUvCurl;
  varying vec3 lightView;
  varying float opacity, thermal;
  void main() {
    float kind = style.x, age = style.y;
    vec4 eye = modelViewMatrix * vec4(center, 1.);
    vec2 offset = position.xy;
    float radius = style.z;
    thermal=1.-smoothstep(0.,.21,age);
    if (kind == 0. || kind == 2.) {
      radius *= 1. + age * (kind == 0. ? 2.5 : 3.1);
      vec2 shear = (mat3(viewMatrix) * vec3(breeze.x, 0., breeze.y)).xy;
      offset += shear * offset.y * (.024 + .035 * age);
    } else {
      offset *= kind == 1. ? vec2(.58, 1.2) : vec2(.72, 1.);
      #ifdef LIVING_WORLD
        vec2 projected=(mat3(viewMatrix)*flight.xyz).xy;
        float speed=length(projected);
        if(speed>.1) {
          vec2 axis=projected/speed;
          float stretch=min(speed*.18,2.6);
          if(kind==3.) offset*=vec2(.46,.77);
          offset=axis*(offset.y*(1.+stretch)-stretch*.36)
            +vec2(axis.y,-axis.x)*offset.x*.73;
        }
      #endif
    }
    // Fade close billboards and bound their screen footprint as the carpet flies through a plume.
    opacity = smoothstep(.18, 1.3, -eye.z) * (1. - smoothstep(.38, 1., age));
    if (kind == 0. || kind == 2.) opacity *= .32 + .68 * smoothstep(0., .07, age);
    if (kind == 3.) opacity *= .84 + .16 * sin(style.w + age * 41.);
    eye.xy += offset * min(radius, .24 * max(-eye.z, 0.));
    gl_Position = projectionMatrix * eye;
    disc = position.xy;
    // Interpolating a material id can turn 2.0 into 1.9999999. A smoke
    // quad would then use the ember shader at its full, expanding radius.
    particleKind = int(kind);
    noiseUvCurl = vec3(disc * .3 + vec2(style.w * .125, style.w * .23 - age * .21),
                       .095 * sin(style.w + age * 4.));
    lightView = mat3(viewMatrix) * sunDir;
  }`;

const fragmentShader = /* glsl */`
  uniform vec3 sunColor;
  uniform sampler2D billows;
  varying vec2 disc;
  flat in int particleKind;
  varying vec3 noiseUvCurl;
  varying vec3 lightView;
  varying float opacity, thermal;
  void main() {
    float rr = dot(disc, disc);
    if (rr >= 1. || opacity < .003) discard;
    int kind = particleKind;
    vec3 color;
    float alpha;
    if (kind == 0 || kind == 2) {
      vec2 uv = noiseUvCurl.xy;
      uv.x += disc.y * disc.y * noiseUvCurl.z;
      float billow = texture2D(billows, uv).r;
      #ifdef LIVING_WORLD
      float ash=texture2D(billows,uv*2.47+noiseUvCurl.z+billow*.24).r;
      float curl=texture2D(billows,uv*4.03+ash*.31).r;
      float density=1.-smoothstep(.06,.87,sqrt(rr)+(.5-billow)*.91+(.5-ash)*.34+(.5-curl)*.14);
      density*=1.-smoothstep(.68,1.,rr);
      #else
      float density = 1. - smoothstep(.12, .79, sqrt(rr) + (.5 - billow) * .65);
      #endif
      if (kind == 0) {
        color = mix(vec3(.51,.69,.82), vec3(.96,.99,1.), .32 + .68 * billow);
        alpha = density * (.28 + .3 * billow);
      } else {
        float light = clamp(.45 + .55 * dot(vec3(disc, sqrt(1. - rr)), lightView), 0., 1.);
        color = mix(vec3(.034,.036,.041), vec3(.34,.30,.26) * sunColor,
                    light * (.35 + .65 * billow));
        #ifdef LIVING_WORLD
          float sky=texture2D(billows,uv+.057*lightView.xy).r;
          float rim=clamp((billow-sky)*2.3,0.,1.)*light;
          color+=vec3(.33,.288,.25)*rim+vec3(.068,.087,.121)*ash;
          color+=vec3(1.25,.32,.024)*thermal*thermal*max(0.,.7-disc.y)*curl;
          alpha=density*(.236+.33*billow)*(.54+.76*ash);
        #else
          alpha = density * (.45 + .37 * billow);
        #endif
      }
    } else if (kind == 4 || kind == 5) {
      color=kind==4 ? vec3(.94,.71,.33)*sunColor : vec3(.58,.76,.98);
      alpha=(1.-smoothstep(.03,.94,rr))*(kind==4 ? .67 : .38);
    } else if (kind == 1) {
      float glint = 1. - smoothstep(.02,.32,length(disc - vec2(-.18,.25)));
      color = mix(vec3(.57,.82,.96),vec3(1.6),glint);
      alpha = (1. - smoothstep(.36,1.,rr)) * (.61 + .28 * glint);
    } else {
      #ifdef LIVING_WORLD
      float core = 1. - smoothstep(.0,.15,rr);
      color = mix(vec3(.91,.173,.014),vec3(1.73,1.06,.33),core);
      alpha = (1. - smoothstep(.035,.52,rr)) * .81 + (1.-rr)*.19;
      #else
      float core = 1. - smoothstep(.02,.5,rr);
      color = mix(vec3(1.5,.16,.015),vec3(2.3,1.28,.23),core);
      alpha = 1. - smoothstep(.24,1.,rr);
      #endif
    }
    alpha *= opacity;
    if (alpha < .003) discard;
    gl_FragColor = vec4(color, alpha);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }`;

/** Presentation-only effects in renderer coordinates (+Y up, 1024-unit XZ torus). */
export class TributeVfx {
  readonly group = new THREE.Group();
  private readonly geometry = new THREE.InstancedBufferGeometry();
  private readonly uniforms = {
    breeze: { value: new THREE.Vector2() }, sunDir: { value: new THREE.Vector3() }, sunColor: { value: new THREE.Color() },
    billows: { value: billowNoise() },
  };
  get billows() { return this.uniforms.billows.value; }
  private readonly material = new THREE.ShaderMaterial({ vertexShader, fragmentShader, uniforms: this.uniforms,
    transparent: true, depthTest: true, depthWrite: false });
  // The two dense buffers share indices, including swap-removal on expiry.
  private readonly instances = new Float32Array(CAPACITY * 7);
  private readonly motion = new Float32Array(CAPACITY * 4);
  private readonly flight = new THREE.InstancedBufferAttribute(this.motion,4).setUsage(THREE.DynamicDrawUsage);
  private readonly buffer = new THREE.InstancedInterleavedBuffer(this.instances, 7).setUsage(THREE.DynamicDrawUsage);
  private readonly upload = { start: 0, count: 0 };
  private readonly localWind = new THREE.Vector2();
  private readonly eye = new THREE.Vector3();
  private count = 0;
  private seed = 0x25a95d;
  private elapsed = 0;
  private lastWake = 0;
  private previous: WorldFrame | null = null;
  // Native entity IDs are u16. A publication has at most 4096 rows. Store indices as index + 1.
  private readonly byEntity = new Uint16Array(65536);
  private roles = new Uint8Array(4096);
  private nextRoles = new Uint8Array(4096);
  readonly sea = new ImpactWater();
  private readonly waterHits = new Uint16Array(64);
  private readonly burners = new Uint16Array(4096);
  private readonly freshEmitter = new Uint8Array(4096);
  private burnerCount = 0;
  // A projectile and its separately allocated impact sprite can report the same contact in adjacent packets.
  private readonly recent = new Float32Array(64 * 4); // x, y, z, timestamp
  private readonly reportedBy = new Int8Array(64); // +1 native explosion, -1 inferred contact, 0 consumed
  // A contact can be reported in two different slots. Publish the
  // pressure wave only after the existing impact deduplication.
  private readonly waves=Array.from({length:3},()=>new THREE.Vector4(0,0,0,2));
  private waveHead=0;
  // The live Meteor crest takes priority over its many secondary explosions.
  readonly blasts = new BlastAtlas();
  private readonly fronts=this.waves.map(()=>new THREE.Vector4());
  private frontCount=0;
  private recentHead = 0;
  private readonly scorch = {
    scorchCount: { value: 0 }, scorchCenters: { value: new Float32Array(MAX_SCORCH * 2) },
    scorchHeights: { value: new Float32Array(MAX_SCORCH) },
    scorchRadii: { value: new Float32Array(MAX_SCORCH) }, scorchAlpha: { value: new Float32Array(MAX_SCORCH) },
  };

  private readonly living: boolean;

  private readonly liquid?: Uint8Array;
  private molten = false;

  constructor(living = true, liquid?: Uint8Array) {
    this.liquid = liquid;
    this.living = living;
    if (living) this.material.defines.LIVING_WORLD = 1;
    this.geometry.setAttribute('position', new THREE.Float32BufferAttribute([-1,-1,0, 1,-1,0, -1,1,0, 1,1,0], 3));
    this.geometry.setIndex([0,1,2, 2,1,3]);
    this.geometry.setAttribute('center', new THREE.InterleavedBufferAttribute(this.buffer, 3, 0));
    if (living) this.geometry.setAttribute('flight',this.flight);
    this.geometry.setAttribute('style', new THREE.InterleavedBufferAttribute(this.buffer, 4, 3));
    this.geometry.instanceCount = 0;
    const mesh = new THREE.Mesh(this.geometry, this.material);
    mesh.frustumCulled = false;
    mesh.renderOrder = 5; // transparent water draws first
    this.group.add(mesh);
  }

  /** Bind these stable Three.js uniforms directly. Centers are packed vec2s in canonical world XZ.
   * Terrain shaders use mod(worldXZ - center + 512., 1024.) - 512. for the displacement. */
  getScorchUniforms() { return this.scorch; }

  reset(): void {
    this.previous = null;
    this.count = this.geometry.instanceCount = this.burnerCount = this.scorch.scorchCount.value = 0;
    this.byEntity.fill(0);
    this.reportedBy.fill(0);
    this.sea.reset();
    this.waveHead=0;
    this.frontCount=0;
    for(const wave of this.waves) wave.w=2;
    this.elapsed = this.lastWake = this.recentHead = 0;
    this.seed = 0x25a95d;
  }

  dispose(): void {
    this.reset();
    this.group.removeFromParent();
    this.sea.dispose();
    this.blasts.texture.dispose();
    this.geometry.dispose();
    this.material.dispose();
    this.uniforms.billows.value.dispose();
    this.group.clear();
  }

  update(dtSec: number, timeSec: number, frame: WorldFrame, planes: TerrainPlanes | null, cameraPos: THREE.Vector3,
    palette: BiomePalette, wind: WindField, biome: BiomeId): void {
    if (this.previous && (this.previous.runtimeGeneration !== frame.runtimeGeneration ||
        this.previous.sessionGeneration !== frame.sessionGeneration || frame.tick < this.previous.tick)) this.reset();
    if (!planes) {
      if (this.previous) this.reset();
      return;
    }
    const dt = Math.max(0, dtSec);
    this.elapsed += dt;
    const dx = wrappedDelta(cameraPos.x, this.eye.x), dz = wrappedDelta(cameraPos.z, this.eye.z);
    const hadCamera = this.previous !== null;
    if(this.living) wind.sweep(cameraPos.x,cameraPos.y,cameraPos.z,dx,dz,dt,hadCamera);
    this.eye.copy(cameraPos);
    const breeze = wind.sample(timeSec, biome);
    this.uniforms.breeze.value.set(breeze.dirX * breeze.speed, breeze.dirZ * breeze.speed);
    this.uniforms.sunDir.value.fromArray(palette.sunDir).normalize();
    this.uniforms.sunColor.value.fromArray(palette.sunColor);
    this.molten = this.living && biome === 'cave';
    this.advance(dt, timeSec, wind, biome);
    this.fadeScorch(dt);
    if (frame !== this.previous) this.observe(frame, planes);
    this.emitTrails(frame, planes, dt);
    this.sea.update(dt);
    if(this.living) {
      const {pulses,pulseCount}=wind.uniforms;
      wind.uniforms.blastMap.value = this.blasts.texture;
      pulseCount.value=this.frontCount;
      for(let i=0;i<this.frontCount;i++) pulses.value[i]!.copy(this.fronts[i]!);
      this.frontCount=0;
      for(const wave of this.waves) {
        if(wave.w>=.9) continue;
        // Do not let native secondary flashes reintroduce an unshielded
        // circular gust under a large front.
        let secondary = false;
        for (let i = 0; i < pulseCount.value; i++) {
          const p = pulses.value[i]!;
          if (p.w < 0 && wrappedDelta(wave.x,p.x)**2 + wrappedDelta(wave.z,p.z)**2 < (4-p.w)**2) secondary = true;
        }
        if (secondary) { wave.w = 2; continue; }
        if(pulseCount.value<pulses.value.length)
          pulses.value[pulseCount.value++]!.set(cameraPos.x+wrappedDelta(wave.x,cameraPos.x),
            wave.y,cameraPos.z+wrappedDelta(wave.z,cameraPos.z),wave.w);
        wave.w+=dt;
      }
    }
    const distance = Math.hypot(dx, dz);
    // Sample the same live liquid mask as the water mesh. The native cave
    // solid bit alone would emit spray from sealed floor-to-roof columns.
    if (this.molten && this.count < AMBIENT_LIMIT && this.elapsed-this.lastWake >= .06) {
      this.lastWake = this.elapsed;
      const angle = TAU*this.random(), radius = 3+this.random()*28;
      const x = this.eye.x+Math.cos(angle)*radius, z = this.eye.z+Math.sin(angle)*radius;
      if (waterAt(planes,x,z,this.liquid) && landHeight(planes,x,z) <= WATER_Y)
        this.emit(EMBER,x,WATER_Y,z,.68,1.1+this.random()*1.35);
    }
    if (!this.molten && hadCamera && dt > 0 && this.count < AMBIENT_LIMIT && this.elapsed - this.lastWake >= .12 && distance > dt * 2 &&
        distance < 12 && cameraPos.y >= WATER_Y && cameraPos.y < WATER_Y + 3 && waterAt(planes, cameraPos.x, cameraPos.z, this.liquid)) {
      const x = cameraPos.x - 1.8 * dx / distance, z = cameraPos.z - 1.8 * dz / distance;
      if (waterAt(planes, x, z, this.liquid)) {
        this.emit(STEAM, x, WATER_Y, z, .34);
        this.emit(SPRAY, x, WATER_Y, z, .43);
        this.lastWake = this.elapsed;
      }
    }
    if(this.living && hadCamera && dt>0 && wind.uniforms.carpet.value.w>.29 &&
        this.elapsed-this.lastWake>.075 && this.count<AMBIENT_LIMIT && distance>.001) {
      const x=cameraPos.x-dx/distance, z=cameraPos.z-dz/distance;
      const h=landHeight(planes,x,z), gap=cameraPos.y-h;
      const type=planes.types[((Math.floor(z/4)&255)<<8)|(Math.floor(x/4)&255)]!;
      if(h>WATER_Y && gap>0 && gap<3.2 && (type<6 || type>=35) && !waterAt(planes,x,z,this.liquid)) {
        this.lastWake=this.elapsed;
        for(const sign of [-1,1]) {
          const m=this.count*4;
          this.emit(this.molten ? EMBER : biome==='night' ? POWDER : CHAFF,x,h,z,.49,.84);
          this.motion[m]=sign*dz/distance*3;
          this.motion[m+2]=-sign*dx/distance*3;
        }
      }
    }
    this.geometry.instanceCount = this.count;
    if (this.count) {
      this.upload.count = this.count * 7;
      this.buffer.updateRanges[0] = this.upload;
      this.buffer.needsUpdate = true;
      if(this.living) {
        this.flight.clearUpdateRanges();
        this.flight.addUpdateRange(0,this.count*4);
        this.flight.needsUpdate=true;
      }
    }
  }

  private observe(frame: WorldFrame, planes: TerrainPlanes): void {
    const prev = this.previous;
    let waterHitCount = 0;
    this.burnerCount = 0;
    for (let i = 0; i < frame.sprites.length; i++) {
      const s = frame.sprites[i]!;
      const priorIndex = this.byEntity[s.entity]! - 1;
      const prior = prev && priorIndex >= 0 ? prev.sprites[priorIndex] : undefined;
      const last = prior?.source === s.source ? this.roles[priorIndex]! : 0;
      let role = spriteRole(s);
      const x = s.x / UNIT, y = s.z / UNIT, z = s.y / UNIT;
      if (role === SHOT) {
        if (last === CONTACT) role = CONTACT;
        else if (last === SHOT && prior && s.z < prior.z && waterAt(planes, x, z, this.liquid) && y <= WATER_Y + .35) {
          this.impact(planes, x, y, z, false);
          role = CONTACT;
        }
      } else if (role === EXPLOSION && last !== EXPLOSION && last !== CONTACT) {
        this.impact(planes, x, y, z, true, last !== SHOT);
      } else if (role === SPLASH && last !== SPLASH && waterHitCount < this.waterHits.length &&
          Math.abs(y - WATER_Y) <= 3 && waterAt(planes, x, z, this.liquid)) {
        this.waterHits[waterHitCount++] = i;
      }
      if (role === FIRE || role === SHOT) this.burners[this.burnerCount++] = i;
      this.freshEmitter[i] = Number(role !== last);
      // A surviving or repurposed slot has positive evidence. Only missing shots need inference.
      if (priorIndex >= 0 && (role === SHOT || role === CONTACT || role === EXPLOSION)) this.roles[priorIndex] = 0;
      this.nextRoles[i] = role;
    }
    if (prev) for (let i = 0; i < prev.sprites.length; i++) {
      const s = prev.sprites[i]!;
      this.byEntity[s.entity] = 0;
      if (this.roles[i] !== SHOT) continue;
      let x = s.x / UNIT, y = s.z / UNIT, z = s.y / UNIT;
      // Prefer the published splash position at a shore. Ordinary splashes alone never boil the water.
      let nearest = -1, bestDistance = 64;
      for (let j = 0; Math.abs(y - WATER_Y) <= 8 && j < waterHitCount; j++) {
        const splash = frame.sprites[this.waterHits[j]!]!;
        const sx = splash.x / UNIT, sz = splash.y / UNIT;
        const distance = wrappedDelta(sx, x) ** 2 + wrappedDelta(sz, z) ** 2;
        if (distance <= bestDistance) { nearest = j; bestDistance = distance; }
      }
      if (nearest >= 0) {
        const splash = frame.sprites[this.waterHits[nearest]!]!;
        x = splash.x / UNIT; y = WATER_Y; z = splash.y / UNIT;
        this.waterHits[nearest] = this.waterHits[--waterHitCount]!;
      }
      this.impact(planes, x, y, z, false);
    }
    const old = this.roles;
    this.roles = this.nextRoles;
    this.nextRoles = old;
    for (let i = 0; i < frame.sprites.length; i++) if (this.roles[i]) this.byEntity[frame.sprites[i]!.entity] = i + 1;
    this.previous = frame;
  }

  private emitTrails(frame: WorldFrame, planes: TerrainPlanes, dt: number): void {
    for (let j = 0; j < this.burnerCount && this.count < AMBIENT_LIMIT; j++) {
      const i = this.burners[j]!, s = frame.sprites[i]!;
      const fire = this.roles[i] === FIRE;
      const period = fire ? .24 : .12;
      const phase = this.elapsed + (s.entity * .61803398875 % 1) * period;
      if (!this.freshEmitter[i] && Math.floor(phase / period) === Math.floor((phase - dt) / period)) continue;
      this.freshEmitter[i] = 0;
      const x = s.x / UNIT, z = s.y / UNIT;
      if (wrappedDelta(x, this.eye.x) ** 2 + wrappedDelta(z, this.eye.z) ** 2 > 200 ** 2 || waterAt(planes, x, z, this.liquid)) continue;
      const y = s.z / UNIT;
      if (fire) {
        const size=s.height/UNIT;
        const flameY=y+(this.living ? .56 : .35)*size;
        this.emit(SMOKE, x, flameY, z, this.living ? Math.min(2.63,1.+.11*size) : 1);
        this.emit(EMBER, x, flameY, z, 1);
      } else {
        // A short-lived spark stays close to the projectile.
        this.emit(EMBER, x, y, z, .28, .065);
      }
    }
  }

  private impact(planes: TerrainPlanes, x: number, y: number, z: number, explicit: boolean, matchOtherSlot = true): void {
    if (wrappedDelta(x, this.eye.x) ** 2 + wrappedDelta(z, this.eye.z) ** 2 > 220 ** 2) return;
    const water = waterAt(planes, x, z, this.liquid);
    const surface = water ? WATER_Y : landHeight(planes, x, z);
    const nearSurface = Math.abs(y - surface) <= 3;
    if (!nearSurface && !explicit) return;
    // Meteor's trail publishes explosion sprites all the way down to
    // sea level. Only the projectile contact may displace the surface.
    if (this.living && water && !this.molten && nearSurface && explicit && matchOtherSlot) return;
    const origin = explicit ? 1 : -1;
    if (matchOtherSlot && this.matchedReport(x, y, z, origin)) return;
    const splash = water && nearSurface;
    const baseY = nearSurface ? surface : y;
    if (this.living && splash && !this.molten) {
      this.boil(planes, x, z, 0);
      return;
    }
    if(this.living) this.waves[this.waveHead++%this.waves.length]!.set(x,baseY,z,0);
    if (nearSurface && !water) this.addScorch(x, z, surface);
    if (splash && this.molten) {
      for (let i=0; i<17 && this.count<CAPACITY; i++) this.emit(EMBER,x,baseY,z,1.28,.52+this.random());
      return;
    }
    const puffs = splash ? 18 : this.living ? 4 : 7;
    const flecks = splash ? 16 : this.living ? 20 : 9;
    for (let i = 0; i < puffs && this.count < CAPACITY; i++) this.emit(splash ? STEAM : SMOKE, x, baseY, z, splash || !this.living ? 1 : .78);
    const phase=this.living && !splash ? this.random()*TAU : 0;
    for (let i=0;i<flecks && this.count<CAPACITY;i++) {
      const m=this.count*4;
      this.emit(splash ? SPRAY : EMBER,x,baseY,z,1);
      if (!splash && this.living) {
        // Hot fragments leave the contact radially, then slow and fall.
        // Balance opposing pairs so wind, rather than RNG bias, carries
        // the centre of the shower across a wrapping edge.
        const angle=phase+Math.floor(i/2)*2.4;
        const kick=4.5+this.random()*6;
        this.motion[m]=i%2 ? -this.motion[m-4]! : Math.cos(angle)*kick;
        this.motion[m+1]=4.1+this.motion[m+1]!*(.81+this.random()*1.04);
        this.motion[m+2]=i%2 ? -this.motion[m-2]! : Math.sin(angle)*kick;
        this.motion[m+3]=-(1.04+this.random()*.38);
      }
    }
  }

  private matchedReport(x: number, y: number, z: number, origin: number): boolean {
    for (let i = 0; i < this.reportedBy.length; i++) {
      const at = i * 4;
      if (this.reportedBy[i] !== -origin || this.elapsed - this.recent[at + 3]! > .16) continue;
      if (wrappedDelta(x, this.recent[at]!) ** 2 + (y - this.recent[at + 1]!) ** 2 +
          wrappedDelta(z, this.recent[at + 2]!) ** 2 > 16) continue;
      this.reportedBy[i] = 0;
      return true;
    }
    const index = this.recentHead, at = index * 4;
    this.recentHead = (index + 1) % this.reportedBy.length;
    this.reportedBy[index] = origin;
    this.recent[at] = x; this.recent[at + 1] = y; this.recent[at + 2] = z; this.recent[at + 3] = this.elapsed;
    return false;
  }

  private random(): number {
    this.seed = (Math.imul(1664525, this.seed) + 1013904223) >>> 0;
    return this.seed / 4294967296;
  }

  liquidAt(planes:TerrainPlanes,x:number,z:number) {
    return waterAt(planes,x,z,this.liquid);
  }

  // A busy renderer can skip the final flyer tick. Look only for a
  // newly published splash on that flight path, never a despawn alone.
  freshSplash(frame: WorldFrame, planes: TerrainPlanes, owner: number, x: number, z: number, reach: number) {
    let nearest: WorldSprite | undefined, best = reach * reach;
    for (const s of frame.sprites) {
      if (s.source !== owner || spriteRole(s) !== SPLASH) continue;
      const prior = this.byEntity[s.entity]! - 1;
      if (prior >= 0 && this.roles[prior] === SPLASH) continue;
      const u = s.x / UNIT, v = s.y / UNIT;
      const distance = wrappedDelta(u, x) ** 2 + wrappedDelta(v, z) ** 2;
      if (distance <= best && Math.abs(s.z / UNIT - WATER_Y) <= 3 && this.liquidAt(planes, u, v)) {
        nearest = s;
        best = distance;
      }
    }
    return nearest;
  }

  shockFront(x:number,y:number,z:number,water:boolean) {
    this.kickUp(x,y,z,water);
  }

  // Coordinates are already wrapped to the camera by SpellEffects.
  pressureFront(x: number, z: number, radius: number, force: number, field: BlastField) {
    if (!this.living || this.frontCount === this.fronts.length) return -1;
    const slot = this.frontCount++;
    this.blasts.bind(slot, field);
    this.fronts[slot]!.set(x, force, z, -radius);
    return slot;
  }

  private kickUp(x:number,y:number,z:number,water:boolean) {
    for(let j=0;j<18 && this.count<AMBIENT_LIMIT;j++)
      this.emit(water?SPRAY:POWDER,x,y,z,1.9,water?1.8:-1.25);
  }

  private boil(planes: TerrainPlanes, x: number, z: number, rank: number) {
    this.sea.strike(x, z, rank, (u, v) => this.liquidAt(planes, u, v));
    const scale = rank ? 1.19 + .31 * rank : 1;
    // Two layers of wind-driven vapour. The skirt rolls out across the
    // surface while the hotter centre rises through it.
    for (let i = 0; i < (rank ? 11 + rank * 3 : 18) && this.count < CAPACITY; i++) {
      const col = i % 3 === 0, m = this.count * 4;
      this.emit(STEAM, x, WATER_Y, z, scale, 1.85 + .25 * rank + .85 * this.random());
      this.motion[m+1] = scale * (col ? 3.3 : .75) * (.7 + this.random() * .6);
      const spread = col ? .63 : 3.6;
      this.motion[m] = this.motion[m]! * spread;
      this.motion[m+2] = this.motion[m+2]! * spread;
    }
    for (let i = 0; i < 16 + 6 * rank && this.count < CAPACITY; i++)
      this.emit(SPRAY, x, WATER_Y, z, scale, 1.65 + .28 * rank);
  }

  meteorStrike(planes: TerrainPlanes, x: number, y: number, z: number, water: boolean, rank: number) {
    if (water && !this.molten) {
      this.boil(planes, x, z, rank);
      return;
    }
    this.kickUp(x,y,z,false);
    if (!water) this.addScorch(x,z,y);
    for(let i=0;i<20 && this.count<AMBIENT_LIMIT;i++) {
      this.emit(SMOKE,x,y,z,1.75+(i%4)*.47,2.3);
      this.emit(EMBER,x,y,z,2.55,-2.1);
    }
  }

  masonryBreak(x:number,y:number,z:number,collapse:boolean) {
    if (collapse && y>WATER_Y) this.addScorch(x,z,y);
    for(let j=0;j<(collapse?6:2) && this.count<AMBIENT_LIMIT;j++) {
      this.emit(POWDER,x,y,z,1.34,-.86);
      this.emit(SMOKE,x,y,z,collapse?1.82:.71,1.25);
    }
  }

  // Keep a reserve for the primary impact, even under sustained collapse.
  debrisContact(p:TerrainPlanes,x:number,y:number,z:number,size:number,wet:boolean) {
    if(this.count>=AMBIENT_LIMIT)return;
    if(wet && !this.molten && size>.52)
      this.sea.strike(x,z,0,(u,v)=>this.liquidAt(p,u,v),size*.14);
    for(let i=0;i<3;i++)
      this.emit(wet ? this.molten ? EMBER : SPRAY : POWDER,x,y,z,size,wet ? 1.15 : -.76);
    if(size>.55)this.emit(wet ? STEAM : SMOKE,x,y,z,size*.69,1.13);
  }

  lightningSpray(x:number,z:number) {
    if(this.molten || this.count+18>=AMBIENT_LIMIT)return;
    // A hollow crown, lower and narrower than Meteor's ejecta.
    for(let j=0;j<18;j++){
      const a=TAU*j/18, c=Math.cos(a),s=Math.sin(a);
      this.emit(SPRAY,x+.48*c,WATER_Y,z+.48*s,1.26,.95);
      const i=(this.count-1)*4, v=2.1+this.random()*2.65;
      this.motion[i]=c*v;
      this.motion[i+1]=4.2+this.random()*5.1;
      this.motion[i+2]=s*v;
    }
  }

  vent(x:number,y:number,z:number,scale:number,steam=false) {
    if(this.count>=AMBIENT_LIMIT)return;
    this.emit(steam?STEAM:SMOKE,x,y,z,scale,2.1+this.random()*1.5);
    if(!steam)this.emit(EMBER,x,y,z,scale*.85,1.3);
  }

  private emit(kind: number, x: number, y: number, z: number, scale: number, lifetime?: number): void {
    if (this.count === CAPACITY) return;
    const angle = this.random() * TAU, ux = Math.cos(angle), uz = Math.sin(angle);
    const spread = Math.sqrt(this.random()) * scale * .85;
    const i = this.count++, at = i * 7, m = i * 4;
    const speed = (kind === SPRAY ? 1.6 + 3.3 * this.random() : .45 + 1.1 * this.random()) * scale;
    this.instances[at] = this.eye.x + wrappedDelta(x + ux * spread, this.eye.x);
    this.instances[at + 1] = y + .12 + this.random() * .3 * scale;
    this.instances[at + 2] = this.eye.z + wrappedDelta(z + uz * spread, this.eye.z);
    this.instances[at + 3] = kind;
    this.instances[at + 4] = 0;
    const cloud = kind === STEAM || kind === SMOKE;
    this.instances[at + 5] = scale * (cloud ? .75 + this.random() * .65 : .09 + this.random() * .13);
    this.instances[at + 6] = this.random() * 95;
    this.motion[m] = ux * speed;
    this.motion[m + 1] = (kind === SPRAY ? 3.8 + this.random() * 3.8 : 1.4 + this.random() * 2.5) * scale;
    this.motion[m + 2] = uz * speed;
    this.motion[m + 3] = lifetime ?? (kind === SPRAY ? 2 : (kind === SMOKE ? 3.3 : 1.6) + this.random() * 1.6);
  }

  private advance(dt: number, time: number, wind: WindField, biome: BiomeId): void {
    const p = this.instances, v = this.motion, drag = Math.exp(-1.6 * dt);
    for (let i = this.count - 1; i >= 0; i--) {
      const at = i * 7, m = i * 4, kind = p[at + 3]!;
      // Negative lifetime marks ballistic fragments in the shared buffer.
      const lifetime=v[m+3]!;
      const age = p[at + 4]! + dt / Math.abs(lifetime);
      let y = p[at + 1]! + v[m + 1]! * dt;
      if (kind === SPRAY || lifetime<0) {
        y -= 4.9 * dt * dt;
        v[m + 1] = v[m + 1]! - 9.8 * dt;
      }
      if (age >= 1 || (kind === SPRAY && y <= WATER_Y)) {
        const last = --this.count;
        if (last !== i) {
          p.copyWithin(at, last * 7, last * 7 + 7);
          v.copyWithin(m, last * 4, last * 4 + 4);
        }
        continue;
      }
      const x = p[at]!, z = p[at + 2]!;
      wind.vectorAt(x, z, time, biome, this.localWind);
      const up=wind.uniforms.whirl.value[0]!.w ? wind.entrain(x,y,z,this.localWind) : 0;
      y+=dt*up*(kind===SPRAY?.66:.95);
      const carry = kind === SPRAY ? .16+Math.min(.58,up*.08) : .74 + .46 * age;
      let vx = v[m]! + this.localWind.x * carry, vz = v[m + 2]! + this.localWind.y * carry;
      if (kind === EMBER) {
        const spin = p[at + 6]! + age * 11.;
        vx += .85 * Math.cos(spin); vz += .85 * Math.sin(spin);
      }
      if (kind !== SPRAY) { v[m] = v[m]! * drag; v[m + 2] = v[m + 2]! * drag; }
      p[at] = this.eye.x + wrappedDelta(x + vx * dt, this.eye.x);
      p[at + 1] = y;
      p[at + 2] = this.eye.z + wrappedDelta(z + vz * dt, this.eye.z);
      p[at + 4] = age;
    }
  }

  addScorch(x: number, z: number, height: number): void {
    const { scorchCount: count, scorchCenters: centers, scorchRadii: radii, scorchAlpha: alpha } = this.scorch;
    if (count.value === MAX_SCORCH) this.dropOldestScorches(1);
    const i = count.value++;
    centers.value[2 * i] = THREE.MathUtils.euclideanModulo(x, WORLD);
    centers.value[2 * i + 1] = THREE.MathUtils.euclideanModulo(z, WORLD);
    this.scorch.scorchHeights.value[i] = height;
    radii.value[i] = 1.65 + this.random() * 1.3;
    alpha.value[i] = .88;
  }

  private fadeScorch(dt: number): void {
    const { scorchCount: count, scorchAlpha: alpha } = this.scorch;
    let expired = 0;
    for (let i = 0; i < count.value; i++) {
      alpha.value[i] = alpha.value[i]! - dt / 16;
      if (alpha.value[i]! <= 0) expired++;
    }
    if (expired) this.dropOldestScorches(expired);
  }

  private dropOldestScorches(n: number): void {
    const { scorchCount: count, scorchCenters: centers, scorchRadii: radii, scorchAlpha: alpha } = this.scorch;
    centers.value.copyWithin(0, 2 * n, 2 * count.value);
    this.scorch.scorchHeights.value.copyWithin(0, n, count.value);
    radii.value.copyWithin(0, n, count.value);
    alpha.value.copyWithin(0, n, count.value);
    count.value -= n;
  }
}
