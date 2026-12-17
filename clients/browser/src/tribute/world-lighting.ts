import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldSprite } from '../original-world-data';
import { SHORE_DISTANCE_STEPS_PER_TILE } from './shore-distance';

export const MAX_SPELL_LIGHTS = 8;
export const WATER_HEIGHT = 0.24;
const CAVE_LIVING_PAIRS = 3;
export const GILL_REACH=1.45, GILL_HEIGHT=.48;

export function isFireball(row: WorldSprite): boolean {
  return row.baseTmap === 463 || (row.renderParameter === 42 && row.baseTmap === 55);
}

export function isSpellEmitter(row: WorldSprite): boolean {
  if (row.height === 0) return false;
  if (isFireball(row)) return true;
  if (row.drawOrder === 0xffffffff) return false;
  return (row.renderParameter >= 177 && row.renderParameter <= 184 && row.baseTmap === row.renderParameter - 81) ||
    (row.renderParameter === 41 && row.baseTmap === 54) || (row.renderParameter === 7 && row.baseTmap === 38) ||
    (row.renderParameter >= 228 && row.renderParameter <= 235 && row.baseTmap === 77);
}

export function isCaveMushroom(row: WorldSprite): boolean {
  return row.baseTmap === 424 && (row.renderParameter === 324 || row.renderParameter === 325);
}

export function isLivingMushroom(row: WorldSprite): boolean {
  return row.baseTmap === 424 && row.selector === 424 && row.renderParameter >= 324 && row.renderParameter <= 327 &&
    row.drawOrder !== 0xffffffff && row.pixelMode <= 1 && row.height > 0;
}

export function isDemonPortal(row: WorldSprite): boolean {
  return row.baseTmap === 168 && row.renderParameter === 223;
}

type NativePosition = Pick<WorldSprite, 'x' | 'y' | 'z'>;

// One set of interpolated emitter positions serves the floor, roof, water, and actors.
export class SpellLights {
  readonly uniforms = {
    activeLights: { value: 0 },
    spellLightPos: { value: Array.from({ length: MAX_SPELL_LIGHTS }, () => new THREE.Vector3()) },
    spellLightColor: { value: Array.from({ length: MAX_SPELL_LIGHTS }, () => new THREE.Vector3()) },
    spellLightRadius: { value: new Float32Array(MAX_SPELL_LIGHTS) },
  };
  private readonly distances = new Float64Array(MAX_SPELL_LIGHTS);
  readonly trailLengths = new Float32Array(MAX_SPELL_LIGHTS);
  readonly trailDirections = Array.from({ length: MAX_SPELL_LIGHTS }, () => new THREE.Vector3());

  update(rows: readonly WorldSprite[], previous: ReadonlyMap<number, NativePosition>,
    t: number, eye: THREE.Vector3, cave: boolean, limit: number, living = false): void {
    const { activeLights, spellLightPos, spellLightColor, spellLightRadius } = this.uniforms;
    const positions = spellLightPos.value, colors = spellLightColor.value, radii = spellLightRadius.value;
    this.distances.fill(Infinity);
    activeLights.value = 0;
    for (const row of rows) {
      if (!isSpellEmitter(row)) continue;
      let { x, y, z } = row;
      let vx = 0, vy = 0, vz = 0;
      const prior = (living || t < 1) ? previous.get(row.entity) : undefined;
      if (prior) {
        const dx = wrappedDelta(x, prior.x, 65536), dy = wrappedDelta(y, prior.y, 65536);
        if (Math.abs(dx) < 2048 && Math.abs(dy) < 2048) {
          vx = dx; vy = z - prior.z; vz = dy;
          x = prior.x + dx * t;
          y = prior.y + dy * t;
          z = prior.z + (z - prior.z) * t;
        }
      }
      const dx = wrappedDelta(x / 64, eye.x), dz = wrappedDelta(y / 64, eye.z);
      const wy = z / 64 + Math.max(.5, row.height / 64) * .45;
      const distance = dx * dx + dz * dz + (wy - eye.y) ** 2;
      let i = limit - 1;
      if (distance >= this.distances[i]!) continue;
      while (i > 0 && distance < this.distances[i - 1]!) {
        this.distances[i] = this.distances[i - 1]!;
        positions[i]!.copy(positions[i - 1]!);
        colors[i]!.copy(colors[i - 1]!);
        radii[i] = radii[i - 1]!;
        this.trailLengths[i] = this.trailLengths[i-1]!;
        this.trailDirections[i]!.copy(this.trailDirections[i - 1]!);
        i--;
      }
      this.distances[i] = distance;
      positions[i]!.set(eye.x + dx, wy, eye.z + dz);
      const fireball = (cave || living) && isFireball(row);
      const impact = living && row.renderParameter === 7 && row.baseTmap === 38;
      radii[i] = fireball ? 25 : impact ? 22 : 18;
      if (fireball) colors[i]!.set(1, .30, .055);
      else if (impact) colors[i]!.set(1.34, .49, .12);
      else colors[i]!.set(1, .50, .15);
      // Anchor each tail to one observed step. No guessed direction on a
      // new shot, no history after contact, no streak across a slot jump.
      const direction = this.trailDirections[i]!.set(vx, vy, vz);
      if (!fireball || (living && Math.abs(vy) >= 2048)) direction.set(0,0,0);
      this.trailLengths[i] = living ? Math.min(4, direction.length()/64) : 6;
      direction.normalize();
      activeLights.value = Math.min(activeLights.value + 1, limit);
    }
  }
}

export class CaveLightField {
  private readonly shell = new Uint8Array(256 * 256 * 2);
  private readonly texture = new THREE.DataTexture(this.shell, 256, 256, THREE.RGFormat);
  readonly uniforms = {
    caveShell: { value: this.texture },
    lavaShore: { value: null as THREE.DataTexture | null },
    lightingTime: { value: 0 },
    livingLightCount: { value: 0 },
    gillRadius: { value: new Float32Array(CAVE_LIVING_PAIRS) },
    livingLightPos: { value: Array.from({ length: CAVE_LIVING_PAIRS * 2 }, () => new THREE.Vector3()) },
  };

  constructor() {
    this.texture.wrapS = this.texture.wrapT = THREE.RepeatWrapping;
    this.texture.minFilter = this.texture.magFilter = THREE.LinearFilter;
  }

  update(planes: TerrainPlanes): void {
    let changed = this.texture.version === 0;
    for (let i = 0; i < planes.heights.length; i++) {
      const floor = planes.heights[i]!, roof = planes.secondary[i]!;
      changed ||= this.shell[2 * i] !== floor || this.shell[2 * i + 1] !== roof;
      this.shell[2 * i] = floor;
      this.shell[2 * i + 1] = roof;
    }
    if (changed) this.texture.needsUpdate = true;
  }

  dispose(): void { this.texture.dispose(); }
}

export const spellLightUniformsGlsl = `
  uniform int activeLights;
  uniform vec3 spellLightPos[${MAX_SPELL_LIGHTS}], spellLightColor[${MAX_SPELL_LIGHTS}];
`;

// The static shell lookup and the gill response are shared by the
// fragment shader on bedrock and the vertex shader on loose stone.
export const gillLightingGlsl = `
  // Heightfield visibility limits local light to its chamber. Bias both endpoints
  // into the air so a lit face does not cast a shadow on itself.
  float caveVisibility(vec3 p, vec3 target) {
    float visibility = 1.;
    for (int i = 1; i <= 4; i++) {
      vec3 q = mix(p,target,float(i)*.2);
      vec2 shell = texture(caveShell,q.xz/1024.+.5/256.).rg * 127.5;
      float air = min(q.y-shell.x, shell.y-q.y);
      visibility = min(visibility,smoothstep(-.3,.55,air));
    }
    return visibility;
  }

  vec3 gillLight(vec3 delta, float reach, vec3 albedo, float falloff, float facing) {
    float below=smoothstep(-.23,.47,delta.y/reach);
    vec3 pigment=sqrt(max(albedo,vec3(0.)));
    float gain=falloff*(.27+.73*facing)*(.12+.88*below);
    // The stem occludes the centre of the pool where it meets the rock.
    float root=1.-smoothstep(.072,.195,length(delta.xz)/reach);
    gain*=1.12-.98*root*smoothstep(.19,.32,delta.y/reach);
    return vec3(1.,.49,.145)*(.29+1.28*pigment)*gain;
  }
`;

export const caveLightingGlsl = `
  uniform sampler2D caveShell, lavaShore;
  uniform float lightingTime;
  uniform int livingLightCount;
  uniform float gillRadius[${CAVE_LIVING_PAIRS}];
  uniform vec3 livingLightPos[${CAVE_LIVING_PAIRS * 2}];
  uniform float spellLightRadius[${MAX_SPELL_LIGHTS}];
  const vec3 caveAmbient = vec3(.060,.065,.078);
  const float lavaY = ${WATER_HEIGHT};
  const float tileToWorld = 4.0 * ${255 / SHORE_DISTANCE_STEPS_PER_TILE};
  const vec3 displayLuma = vec3(.2126,.7152,.0722);

  float lavaFlicker(vec2 p) {
    float phase = dot(p / 1024., vec2(17.,29.)) * 6.2831853;
    #if defined(LIVING_WORLD) || defined(LIVING_CARDS)
      float swell=dot(p,vec2(-11.,7.))*(6.2831853/1024.);
      return .913+.103*sin(.87*lightingTime+swell)+.061*sin(phase-1.21*lightingTime)
        +.027*sin(5.3*lightingTime+2.*phase);
    #else
      return .90 + .07*sin(6.9*lightingTime+phase) + .03*sin(13.1*lightingTime+2.*phase);
    #endif
  }

  vec3 moltenLava(vec2 p, float bankDepth) {
    vec2 uv = p / 1024. * 6.2831853;
    float t = lightingTime;
    float fold = sin(dot(uv,vec2(12.,-11.)) + .7*sin(uv.y*24.+t*.62));
    float phase = dot(uv,vec2(31.,43.)) + 1.6*fold + .65*sin(uv.x*77.-t*.7) - t*1.15;
    float ridge = abs(sin(phase));
    float aa = clamp(fwidth(phase)*.5,.025,.65);
    float crack = 1.-smoothstep(.24-aa,.52+aa,ridge);
    float core = (1.-smoothstep(.03,.10+aa,ridge)) * smoothstep(-.46,.76,fold);
    float hotBank = .28 * (1.-smoothstep(.05,1.2,bankDepth));
    vec3 lava = mix(vec3(.035,.010,.006),vec3(.88,.075,.008),max(crack,hotBank));
    return mix(lava,vec3(1.,.40,.045),core) * lavaFlicker(p);
  }

  ${gillLightingGlsl}

  float caveTransmittance(float fogDepth) {
    // Keep the near chamber clear and let the far rock merge into the void.
    float depth = .62*fogDepth;
    float depth2 = depth*depth;
    return exp(-depth2*depth2);
  }

  float moltenTransmittance(float fogDepth) {
    return caveTransmittance(.90*fogDepth);
  }

  vec3 caveAmbientLight(vec3 albedo) {
    // The cave tiles already carry deep shadows. Lift the display-referred
    // response so those painted details survive the low slate irradiance.
    return 2.15 * sqrt(max(albedo,vec3(0.)) * caveAmbient);
  }

  // The carpet's glow is broad and soft enough to pick out silhouettes on
  // both sides of the flight path without flattening the rock's relief.
  vec3 carpetGlow(vec3 delta, vec3 n, vec3 albedo) {
    float d2 = dot(delta,delta);
    float falloff = 1.-smoothstep(16.,324.,d2);
    float facing = max(0.,dot(n,delta*inversesqrt(max(d2,.01))));
    vec3 tint = mix(vec3(.24,.29,.38),vec3(.39,.32,.23),facing);
    return albedo * tint * (.40+.60*facing) * falloff;
  }

  float caveWetness(float inland, float height) {
    return 1.-smoothstep(1.2,12.,length(vec2(inland,height)));
  }

  vec3 lavaBounce(vec3 p, vec3 n, vec3 surfaceN, vec3 albedo, float inland) {
    float range = length(vec2(inland,max(p.y-lavaY,0.)));
    if (range >= 24.) return vec3(0.);
    vec2 uv = p.xz/1024., stepUv = vec2(.5/256.,0.);
    vec2 left = texture(lavaShore,uv-stepUv).rg;
    vec2 right = texture(lavaShore,uv+stepUv).rg;
    vec2 back = texture(lavaShore,uv-stepUv.yx).rg;
    vec2 front = texture(lavaShore,uv+stepUv.yx).rg;
    vec2 towardLava = vec2(dot(left-right,vec2(-1.,1.)),dot(back-front,vec2(-1.,1.)));
    towardLava *= inversesqrt(max(dot(towardLava,towardLava),1e-10));
    vec2 bank = p.xz + towardLava*(inland+.8);
    vec3 source = vec3(bank.x,lavaY+.9,bank.y);
    vec3 delta = source-p;
    float facing = max(0., dot(n,delta*inversesqrt(max(dot(delta,delta),.01))));
    float response = .26 + .74*facing + .85*max(0.,-surfaceN.y);
    float attenuation = (1.-smoothstep(3.,24.,range))/(1.+.024*range*range);
    float visibility = caveVisibility(p+surfaceN*.65, source);
    return mix(vec3(.22),albedo,.65) * vec3(1.,.17,.025)
      * (6.4 * response * attenuation * lavaFlicker(bank) * visibility);
  }

  // Local radiance has headroom above the dark, display-referred base.
  vec3 exposeLocalLight(vec3 light) {
    return light * (2.8 / (1. + 2. * max(light.r,max(light.g,light.b))));
  }

  vec3 caveDirect(vec3 p, vec3 n, vec3 surfaceN, vec3 view, vec3 albedo, float wet) {
    vec3 light = vec3(0.);
    float roughness = mix(.70,.18,wet);
    for (int i = 0; i < ${MAX_SPELL_LIGHTS}; i++) {
      if (i >= activeLights) break;
      vec3 delta = spellLightPos[i]-p;
      float d2 = dot(delta,delta);
      float radius = spellLightRadius[i];
      if (d2 >= radius*radius) continue;
      vec3 l = delta * inversesqrt(max(d2,.001));
      float facing = max(dot(n,l),0.);
      if (facing <= 0.) continue;
      float gain = radius / 18.;
      float scaledD2 = d2 / (gain*gain);
      float attenuation = gain * (1.-smoothstep(12.,18.,sqrt(scaledD2)))/(1.+.025*scaledD2);
      float visibility = caveVisibility(p+surfaceN*.60,spellLightPos[i]);
      float exponent = 64.*pow(.18/roughness,2.);
      float spec = pow(max(dot(n,normalize(l+view)),0.),exponent) * .34 * wet;
      light += spellLightColor[i] * (2.2*albedo*facing+spec) * attenuation * visibility;
    }
    return exposeLocalLight(light);
  }

  vec3 caveSpells(vec3 p, vec3 n, vec3 surfaceN, vec3 view, vec3 albedo, float wet) {
    vec3 light=caveDirect(p,n,surfaceN,view,albedo,wet);
    for (int i = 0; i < ${CAVE_LIVING_PAIRS * 2}; i++) {
      if (i >= livingLightCount) break;
      vec3 delta = livingLightPos[i]-p;
      float reach = i % 2 == 0 ? gillRadius[i/2] : 0.;
      #if defined(LIVING_WORLD) && defined(COLONY_FLOOR)
        if (reach>0.) continue;
      #endif
      float radius = reach > 0. ? reach : (i % 2 == 0 ? 1. : .5);
      float d2 = dot(delta,delta);
      if (d2 >= radius*radius) continue;
      float facing = max(0.,dot(n,delta*inversesqrt(max(d2,.001))));
      float falloff = 1.-smoothstep(0.,radius,sqrt(d2));
      float visibility = caveVisibility(p+surfaceN*.22,livingLightPos[i]);
      if (reach > 0.) {
        light+=gillLight(delta,reach,albedo,falloff,facing)*visibility;
      } else {
        light += albedo*vec3(.32,.16,.045)*falloff*facing*visibility;
      }
    }
    return light;
  }

  // Coverage comes from the native sprite silhouette. The warm gill pixels
  // in the upper part of the cap provide the authored per-pixel mask.
  vec3 mushroomEmission(vec3 albedo, float height) {
    float gills = smoothstep(.33,.50,height) * (1.-smoothstep(.70,.90,height));
    float pigment = smoothstep(.02,.14,albedo.r-.6*albedo.b) * smoothstep(.10,.36,albedo.g);
    return vec3(.44,.21,.049) * gills * pigment;
  }
`;

/** Near-field accents use depth-tested geometry and leave the spell budget free. */
export class CaveDetails {
  private readonly fireflies: THREE.Points<THREE.BufferGeometry, THREE.ShaderMaterial>;
  private readonly trails: SpellTrails;
  private readonly nearMushrooms: { row: WorldSprite; x: number; z: number; distance: number }[] = [];

  private readonly field: CaveLightField;

  private readonly living: boolean;

  constructor(scene: THREE.Scene, field: CaveLightField, living = false) {
    this.living = living;
    this.field = field;
    const clock = field.uniforms.lightingTime;
    const points = new THREE.BufferGeometry();
    points.setAttribute('position', new THREE.BufferAttribute(new Float32Array(CAVE_LIVING_PAIRS * 3), 3).setUsage(THREE.DynamicDrawUsage));
    this.fireflies = new THREE.Points(points, new THREE.ShaderMaterial({
      uniforms: { lightingTime: clock },
      vertexShader: `
        uniform float lightingTime;
        varying float glow;
        void main(){
          vec4 p=modelViewMatrix*vec4(position,1.);
          glow=exp(-pow(length(p.xyz)*.06,2.))*(.65+.35*sin(lightingTime*4.3+position.x));
          gl_Position=projectionMatrix*p;
          gl_PointSize=clamp(32./max(1.,-p.z),1.5,4.);
        }`,
      fragmentShader: `
        varying float glow;
        void main(){
          float d=length(gl_PointCoord-.5);
          gl_FragColor=vec4(mix(vec3(1.,.37,.04),vec3(1.,.93,.61),1.-smoothstep(.08,.31,d)),glow*(1.-smoothstep(.17,.50,d)));
        }`,
      transparent: true, depthWrite: false, toneMapped: false,
    }));
    this.fireflies.frustumCulled = false;
    this.fireflies.renderOrder = 3;
    this.fireflies.visible = false;
    scene.add(this.fireflies);
    this.trails = new SpellTrails(scene, living);
  }

  update(rows: readonly WorldSprite[], planes: TerrainPlanes, eye: THREE.Vector3, lights: SpellLights): void {
    const { livingLightCount, livingLightPos, lightingTime, gillRadius } = this.field.uniforms;
    const candidates = this.nearMushrooms;
    candidates.length = 0;
    for (const row of rows) {
      if (this.living ? !isLivingMushroom(row) : !isCaveMushroom(row) || row.height <= 0) continue;
      const dx = wrappedDelta(row.x / 64, eye.x), dz = wrappedDelta(row.y / 64, eye.z);
      const distance = dx * dx + dz * dz + (row.z / 64 - eye.y) ** 2;
      if (distance < 24 ** 2) candidates.push({ row, x: eye.x + dx, z: eye.z + dz, distance });
    }
    candidates.sort((a, b) => a.distance - b.distance);
    const points = this.fireflies.geometry.attributes.position!;
    const count = Math.min(candidates.length, CAVE_LIVING_PAIRS);
    gillRadius.value.fill(0);
    for (let i = 0; i < count; i++) {
      const { row, x, z } = candidates[i]!;
      const height = row.height / 64;
      const gillY = row.z / 64 + height * (this.living ? GILL_HEIGHT : .60);
      if (this.living) gillRadius.value[i] = height * GILL_REACH;
      const phase = lightingTime.value * 1.3 + row.entity;
      const orbit = this.living ? .68 * height : .8;
      const fx = x + Math.cos(phase) * orbit, fz = z + Math.sin(phase) * (this.living ? orbit : .54);
      const fy = Math.max(gillY + .28 + Math.sin(phase * 1.7) * .22, terrainHeight(planes, fx, fz) + .22);
      livingLightPos.value[2 * i]!.set(x,gillY,z);
      livingLightPos.value[2 * i + 1]!.set(fx,fy,fz);
      points.setXYZ(i,fx,fy,fz);
    }
    livingLightCount.value = count * 2;
    this.fireflies.visible = count > 0;
    this.fireflies.geometry.setDrawRange(0,count);
    if (count) points.needsUpdate = true;

    this.trails.update(eye, lights);
  }

  dispose(): void {
    this.fireflies.removeFromParent();
    this.fireflies.geometry.dispose();
    this.fireflies.material.dispose();
    this.trails.dispose();
  }
}

/** A single depth-tested draw for moving fireballs in the light budget. */
export class SpellTrails {
  private readonly trail: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
  private readonly direction = new THREE.Vector3();
  private readonly cameraRay = new THREE.Vector3();
  private readonly right = new THREE.Vector3();
  private readonly living: boolean;

  constructor(scene: THREE.Scene, living: boolean) {
    this.living = living;
    const ribbon = new THREE.BufferGeometry();
    ribbon.setAttribute('position', new THREE.BufferAttribute(new Float32Array(MAX_SPELL_LIGHTS * 18), 3).setUsage(THREE.DynamicDrawUsage));
    const uv = new Float32Array(MAX_SPELL_LIGHTS * 12);
    for (let i = 0; i < MAX_SPELL_LIGHTS; i++) uv.set([0,0,1,0,0,1,1,0,1,1,0,1], i * 12);
    ribbon.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
    this.trail = new THREE.Mesh(ribbon, new THREE.ShaderMaterial({
      defines: living ? {LIVING_WORLD: 1} : {},
      vertexShader: `
        varying vec2 ribbonUv;
        varying float glow;
        void main(){
          vec4 p=modelViewMatrix*vec4(position,1.);
          ribbonUv=uv;
          glow=exp(-pow(length(p.xyz)*.022,2.));
          #ifdef LIVING_WORLD
            glow*=smoothstep(.65,2.4,-p.z);
          #endif
          gl_Position=projectionMatrix*p;
        }`,
      fragmentShader: `
        varying vec2 ribbonUv;
        varying float glow;
        void main(){
          float lateral=abs(ribbonUv.x*2.-1.);
          float spine=1.-smoothstep(0.,.46,lateral);
          vec3 flame=mix(vec3(.76,.09,.005),vec3(1.,.64,.19),spine*ribbonUv.y);
          float alpha=(1.-smoothstep(.05,.98,lateral))*ribbonUv.y*ribbonUv.y*glow;
          #ifdef LIVING_WORLD
            alpha*=.79;
            flame+=vec3(.25,.40,.23)*spine*pow(ribbonUv.y,3.);
          #endif
          gl_FragColor=vec4(flame,alpha);
        }`,
      transparent: true, depthWrite: false, side: THREE.DoubleSide, blending: THREE.AdditiveBlending, toneMapped: false,
    }));
    this.trail.frustumCulled = false;
    this.trail.renderOrder = 3;
    this.trail.visible = false;
    this.trail.material.forceSinglePass = true;
    scene.add(this.trail);
  }

  update(eye: THREE.Vector3, lights: SpellLights): void {
    const vertices = this.trail.geometry.attributes.position!;
    let segments = 0;
    for (let i = 0; i < lights.uniforms.activeLights.value; i++) {
      const direction = lights.trailDirections[i]!;
      if (direction.lengthSq() < .01) continue;
      const head = lights.uniforms.spellLightPos.value[i]!;
      this.cameraRay.subVectors(eye,head).normalize();
      this.right.crossVectors(direction,this.cameraRay).normalize();
      const length = lights.trailLengths[i]!;
      this.direction.copy(direction).multiplyScalar(length);
      const width = this.living ? Math.min(.17,.064*length) : .29;
      const at = segments++ * 6;
      for (let j = 0; j < 6; j++) {
        const leading = j === 2 || j === 4 || j === 5;
        const side = (j === 1 || j === 3 || j === 4 ? 1 : -1) * (leading ? width : .018);
        const offset = leading ? 0 : 1;
        vertices.setXYZ(at+j,head.x+this.right.x*side-this.direction.x*offset,
          head.y+this.right.y*side-this.direction.y*offset,head.z+this.right.z*side-this.direction.z*offset);
      }
    }
    this.trail.visible = segments > 0;
    this.trail.geometry.setDrawRange(0,segments*6);
    if (segments) vertices.needsUpdate = true;
  }

  dispose(): void {
    this.trail.removeFromParent();
    this.trail.geometry.dispose();
    this.trail.material.dispose();
  }
}
