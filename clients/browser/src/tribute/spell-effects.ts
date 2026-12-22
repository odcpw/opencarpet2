import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldFrame } from '../original-world-data';
import { WATER_HEIGHT, type SpellLights } from './world-lighting';
import type { TributeVfx } from './vfx';

const TAU = Math.PI * 2,
  LIMIT = 2048;
// Linear radiance. Values above unity feed the existing HDR bloom pyramid.
type Light = readonly [number, number, number];
const amber: Light = [1.72, 0.58, 0.09],
  ice: Light = [0.28, 0.86, 1.62],
  gold: Light = [1.58, 1.16, 0.36];
const violet: Light = [0.78, 0.27, 1.38],
  ruby: Light = [1.6, 0.12, 0.19],
  mint: Light = [0.18, 1.27, 0.8];
const colors: Light[] = [
  amber,
  violet,
  gold,
  ice,
  mint,
  ruby,
  ice,
  ice,
  gold,
  amber,
  violet,
  ice,
  mint,
  violet,
  ruby,
  gold,
  amber,
  gold,
  amber,
  amber,
  violet,
  ice,
  ruby,
  ice,
  gold,
  ice,
];
const lava: Light = [2.64, 0.36, 0.025], fire: Light = [0.98, 0.19, 0.02],
  steam: Light = [0.51, 0.76, 0.85];
const dust: Light = [0.39, 0.33, 0.27], copper: Light = [2.68, 0.81, 0.13];
const tide: Light = [0.065, 1.32, 1.48], frost: Light = [0.47, 1.11, 1.58],
  foam: Light = [0.65, 1.54, 2.05], pearl: Light = [2.24, 1.92, 1.02];

// A zero coverage premultiplied fragment adds light. Opaque fragments use
// the same draw to occlude the trail behind the rock and shade the smoke.
const vertexShader = `
  attribute vec4 anchor, tail, pigment;
  varying vec2 st;
  varying vec4 tint;
  varying vec3 detail;
  varying float shape;
  void main(){
    vec3 a=(modelViewMatrix*vec4(anchor.xyz,1.)).xyz;
    vec2 p=position.xy;
    vec3 v=a;
    detail=tail.xyz;
    if(tail.w==1.){
      vec3 b=(modelViewMatrix*vec4(tail.xyz,1.)).xyz;
      vec2 axis=b.xy*max(.01,-a.z)-a.xy*max(.01,-b.z);
      axis=dot(axis,axis)>.00000001?normalize(axis):vec2(1.,0.);
      v=mix(a,b,p.y*.5+.5);
      v.xy+=vec2(axis.y,-axis.x)*anchor.w*p.x;
    }else if(tail.w==5.){
      // Standing sheet between adjacent samples of the moving terrain.
      detail=mix(anchor.xyz,tail.xyz,p.y*.5+.5);
      vec3 top=detail;
      top.y+=anchor.w*(p.x*.5+.5);
      v=(modelViewMatrix*vec4(top,1.)).xyz;
    }else v.xy+=p*anchor.w;
    gl_Position=projectionMatrix*vec4(v,1.);
    st=p;tint=pigment;shape=tail.w;
  }`;
const fragmentShader = `
  varying vec2 st;
  varying vec4 tint;
  varying vec3 detail;
  varying float shape;

  vec2 grain(vec2 p){
    vec3 v=fract(p.xyx*vec3(.1031,.1030,.0973));
    v+=dot(v,v.yzx+33.33);
    return fract((v.xx+v.yz)*v.zy);
  }
  float mist(vec2 p){
    vec2 g=floor(p),f=fract(p);
    f=f*f*(3.-2.*f);
    return mix(mix(grain(g).x,grain(g+vec2(1.,0.)).x,f.x),
               mix(grain(g+vec2(0.,1.)).x,grain(g+1.).x,f.x),f.y);
  }
  // Difference between distances to the two nearest cell centres opens narrow hot
  // seams between dark plates. The whole pattern rolls with the rock.
  vec4 basalt(vec2 q){
    float c=cos(detail.x),s=sin(detail.x);
    vec2 p=mat2(c,s,-s,c)*q;
    float r=length(p);
    float rim=r+.068*sin(p.x*6.+p.y*2.)*sin(7.*p.y)+.036*sin(p.y*11.-4.*p.x);
    float cover=1.-smoothstep(.84,.89,rim);
    if(cover<=0.) return vec4(0.);
    float z=sqrt(max(0.,1.-r*r));
    // Tiny slivers use two fracture planes instead of the full stone.
    if(detail.z<.5){
      vec2 f=grain(vec2(detail.y,7.));
      float edge=max(abs(p.x+.32*p.y)-.52-.27*f.x,abs(p.y-.24*p.x)-.35-.37*f.y);
      float cut=max(edge,abs(p.y+.7*p.x)-.68);
      float side=smoothstep(-.12,.02,cut);
      float facet=step(p.x*.4,p.y)*.13;
      vec3 chip=vec3(.045,.026,.022)+vec3(.74,.55,.37)*facet;
      chip+=vec3(3.6,.72,.04)*detail.z*(.48+1.9*side+.4*facet);
      return vec4(chip,1.)*((1.-smoothstep(-.09,.02,cut))*cover*tint.a);
    }
    vec2 uv=p*(4.15-1.32*z)+detail.y;
    uv+=.065*vec2(sin(5.*uv.y+uv.x),cos(5.*uv.x-uv.y));
    float first=8.,second=8.,tone=0.;
    for(int j=-1;j<=1;j++)for(int i=-1;i<=1;i++){
      vec2 cell=floor(uv)+vec2(float(i),float(j));
      vec2 h=grain(cell);
      vec2 d=cell+.18+.64*h-uv;
      float ds=dot(d,d);
      if(ds<first){second=first;first=ds;tone=h.x;}
      else second=min(second,ds);
    }
    float edge=second-first;
    float melt=(1.-smoothstep(.006,.115,edge))*(.22+.78*tone);
    float relief=mist(uv*4.6);
    float facet=(.22+.76*tone)*(.32+.68*relief)*(.6+.54*q.y);
    float heat=smoothstep(.57,.90,rim);
    vec3 stone=vec3(.45,.29,.21)*facet;
    vec3 light=vec3(1.24,.12,.007)*(heat+max(0.,.32-edge))+
      vec3(3.4,.88,.08)*(melt+heat*heat*.62);
    return vec4(stone+detail.z*light,1.)*(cover*tint.a);
  }
  vec4 plume(vec2 q){
    vec2 p=3.1*q+detail.xy;
    float f=mist(p)*.59+mist(p*2.31)*.27+mist(p*5.1)*.14;
    float d=dot(q,q)+.74*(f-.5);
    float density=1.-smoothstep(-.12,.85,d);
    float hot=detail.z<=0.?0.:smoothstep(.0,.88,detail.z-.61*d+1.17*(.5-f)-.145);
    vec3 lit=tint.rgb*(.18+.64*f+1.4*hot)+vec3(.94,.62,.09)*hot*hot;
    if(detail.z>=0.) lit=mix(vec3(.072,.051,.04)*(.42+f),lit,smoothstep(.0,.52,detail.z+.26-.56*f));
    return vec4(lit,.77-.48*hot)*(density*tint.a);
  }
  void main(){
    float r=dot(st,st);
    // The per-instance tag is constant, but perspective interpolation on
    // a tilted quad can move it a few ULPs either side of its integer.
    float kind=floor(shape+.5);
    float opacity=0.;
    vec3 color=tint.rgb;
    if(kind==1.){
      float d=abs(st.x);
      opacity=(1.-smoothstep(.0,1.,d))*(.42+.58*exp(-23.*d*d));
    }else if(kind==2.){
      float edge=abs(r-.79);
      opacity=(1.-smoothstep(.012,.20,edge))*.86+.09*(1.-smoothstep(.12,1.,r));
    }else if(kind==3.){
      gl_FragColor=basalt(st);return;
    }else if(kind==4.){
      gl_FragColor=plume(st);return;
    }else if(kind==5.){
      float h=st.x*.5+.5;
      float n=mist(detail.xz*1.6+vec2(0.,h*1.6))+.3*mist(detail.xz*4.7-h);
      float crest=.18+.54*n;
      color=mix(color,vec3(.36,.75,1.55),.36*h);
      float lace=1.-smoothstep(.01,.076,abs(h-crest));
      opacity=(1.-smoothstep(.0,crest,h))*(.15+.76*n)+.35*lace*n;
    }else {
      opacity=max(0.,1.-r)*(.2*exp(-4.*r)+.8*exp(-19.*r));
    }
    gl_FragColor=vec4(color*(tint.a*opacity),0.);
  }`;

interface Carrier {
  id: number;
  owner: number;
  family: number;
  phase: number;
  strength: number;
  x: number;
  y: number;
  z: number;
  dx: number;
  dy: number;
  dz: number;
  since: number;
  tick: bigint;
}
interface Burst {
  x: number;
  y: number;
  z: number;
  family: number;
  start: number;
  seed: number;
  water: boolean;
  grounded: boolean;
}

// One depth-tested batch shared by cores, strands, fragments and halos.
// No frame history textures or per-effect scene nodes.
export class SpellEffects {
  readonly lens = new THREE.Vector4();
  private readonly geom = new THREE.InstancedBufferGeometry();
  private readonly mat = new THREE.ShaderMaterial({
    vertexShader,
    fragmentShader,
    transparent: true,
    depthWrite: false,
    premultipliedAlpha: true,
    side: THREE.DoubleSide,
    toneMapped: false,
  });
  readonly mesh = new THREE.Mesh(this.geom, this.mat);
  private readonly data = new Float32Array(LIMIT * 12);
  private readonly buffer = new THREE.InstancedInterleavedBuffer(this.data, 12).setUsage(THREE.DynamicDrawUsage);
  private readonly carriers = new Map<number, Carrier>();
  private readonly bursts: Burst[] = [];
  private readonly center = new THREE.Vector3();
  private camera!: THREE.PerspectiveCamera;
  private planes!: TerrainPlanes;
  private count = 0;
  private time = 0;
  private tick?: bigint;
  private lights!: SpellLights;
  private lightLimit = 4;
  private readonly vfx: TributeVfx;

  constructor(vfx: TributeVfx) {
    this.vfx = vfx;
    this.geom.setAttribute('position', new THREE.Float32BufferAttribute([-1, -1, 0, 1, -1, 0, -1, 1, 0, 1, 1, 0], 3));
    this.geom.setIndex([0, 1, 2, 2, 1, 3]);
    for (const [i, key] of ['anchor', 'tail', 'pigment'].entries())
      this.geom.setAttribute(key, new THREE.InterleavedBufferAttribute(this.buffer, 4, i * 4));
    this.mat.forceSinglePass = true;
    this.mesh.frustumCulled = false;
    this.mesh.visible = false;
    this.mesh.renderOrder = 6;
    this.geom.instanceCount = 0;
  }

  reset() {
    this.carriers.clear();
    this.bursts.length = 0;
    this.tick = undefined;
    this.time = 0;
    this.mesh.visible = false;
    this.lens.set(0, 0, 0, 0);
  }
  dispose() {
    this.mesh.removeFromParent();
    this.geom.dispose();
    this.mat.dispose();
  }

  private mark(x: number, y: number, z: number, r: number, color: Light, alpha: number, shape = 0, bx = x, by = y, bz = z) {
    if (this.count >= LIMIT || alpha <= 0.002) return;
    const a = this.data,
      i = this.count++ * 12;
    a[i] = x;
    a[i + 1] = y;
    a[i + 2] = z;
    a[i + 3] = r;
    a[i + 4] = bx;
    a[i + 5] = by;
    a[i + 6] = bz;
    a[i + 7] = shape;
    a[i + 8] = color[0];
    a[i + 9] = color[1];
    a[i + 10] = color[2];
    a[i + 11] = Math.min(1, alpha);
  }

  private light(x: number, y: number, z: number, color: Light, power: number, radius: number) {
    const u = this.lights.uniforms;
    let i = u.activeLights.value;
    if (i >= this.lightLimit) {
      const eye = this.camera.position;
      let far = (x - eye.x) ** 2 + (y - eye.y) ** 2 + (z - eye.z) ** 2;
      i = -1;
      for (let j = 0; j < this.lightLimit; j++) {
        const d = eye.distanceToSquared(u.spellLightPos.value[j]!);
        if (d > far) {
          far = d;
          i = j;
        }
      }
      if (i < 0) return;
    } else u.activeLights.value++;
    u.spellLightPos.value[i]!.set(x, y, z);
    u.spellLightColor.value[i]!.set(...color).multiplyScalar(power);
    u.spellLightRadius.value[i] = radius;
    this.lights.trailDirections[i]!.set(0, 0, 0);
  }

  private refract(x: number, y: number, z: number, r: number) {
    const p = this.center.set(x, y, z).applyMatrix4(this.camera.matrixWorldInverse);
    if (p.z < -0.1 && (!this.lens.w || -p.z < -this.lens.z)) this.lens.set(p.x, p.y, p.z, r);
  }

  private burst(family: number, x: number, y: number, z: number, seed: number) {
    const wet = this.vfx.liquidAt(this.planes, x, z);
    const floor = wet ? WATER_HEIGHT : terrainHeight(this.planes, x, z);
    const grounded = family === 15 || Math.abs(y - floor) < 4;
    const water = grounded && wet;
    if (family === 15) {
      y = floor;
      this.vfx.shockFront(x, y, z, water);
    }
    if (family === 9 && grounded) {
      y = floor;
      this.vfx.meteorStrike(x, y, z, water);
    }
    if (this.bursts.length === 24) this.bursts.shift();
    this.bursts.push({ family, x, y, z, start: this.time, seed, water, grounded });
  }

  private observe(frame: WorldFrame) {
    const rows = frame.spellVisuals ?? [];
    for (let i = 0; i < rows.length; i += 8) {
      const id = rows[i]!,
        owner = rows[i + 1]!,
        family = rows[i + 2]!,
        phase = rows[i + 3]!,
        strength = rows[i + 7]!;
      if (family > 25 || phase < 1 || phase > 3) continue;
      let x = rows[i + 4]! / 64,
        y = ((rows[i + 6]! << 16) >> 16) / 64,
        z = rows[i + 5]! / 64;
      if (phase === 3) {
        if (!owner) continue;
        if (owner === frame.spellViewer) {
          const p = this.camera.position;
          x = p.x;
          y = p.y;
          z = p.z;
        } else {
          const actor = frame.sprites.find((s) => s.entity === owner && s.drawOrder !== 0xffffffff);
          if (!actor || family === 11) continue;
          x = actor.x / 64;
          y = actor.z / 64 + actor.height / 128;
          z = actor.y / 64;
        }
      }
      let c = this.carriers.get(id);
      if (!c || c.family !== family || c.phase !== phase || c.owner !== owner || strength > c.strength) {
        c = { id, owner, family, phase, strength, x, y, z, dx: 0, dy: 0, dz: 0, since: this.time, tick: frame.tick };
        this.carriers.set(id, c);
        if (phase === 2) this.burst(family, x, y, z, id);
      } else {
        c.dx = wrappedDelta(x, c.x);
        c.dy = y - c.y;
        c.dz = wrappedDelta(z, c.z);
        if (Math.hypot(c.dx, c.dy, c.dz) > 32) c.dx = c.dy = c.dz = 0;
        c.x = x;
        c.y = y;
        c.z = z;
        c.tick = frame.tick;
        c.strength = strength;
      }
    }
    for (const [id, c] of this.carriers) if (c.tick !== frame.tick) this.carriers.delete(id);
    this.tick = frame.tick;
  }

  update(
    frame: WorldFrame,
    planes: TerrainPlanes,
    camera: THREE.PerspectiveCamera,
    t: number,
    dt: number,
    lights: SpellLights,
    ultra: boolean,
  ) {
    if (this.tick !== undefined && (frame.tick < this.tick || frame.tick - this.tick > 15n)) this.reset();
    this.planes = planes;
    this.camera = camera;
    this.lights = lights;
    this.lightLimit = ultra ? 8 : 4;
    this.time += dt;
    this.count = 0;
    this.lens.set(0, 0, 0, 0);
    if (this.tick !== frame.tick) this.observe(frame);
    const eye = camera.position;
    for (let i = this.bursts.length - 1; i >= 0; i--) {
      const b = this.bursts[i]!,
        age = this.time - b.start;
      if (age > 1.5) {
        this.bursts.splice(i, 1);
        continue;
      }
      const x = eye.x + wrappedDelta(b.x, eye.x),
        z = eye.z + wrappedDelta(b.z, eye.z);
      if ((x - eye.x) ** 2 + (z - eye.z) ** 2 < 180 ** 2) this.impact(b, x, z, age);
    }
    for (const c of this.carriers.values()) {
      const x = eye.x + wrappedDelta(c.x, eye.x) - c.dx * (1 - t),
        z = eye.z + wrappedDelta(c.z, eye.z) - c.dz * (1 - t);
      if ((x - eye.x) ** 2 + (z - eye.z) ** 2 > 180 ** 2) continue;
      this.draw(c, x, c.y - c.dy * (1 - t), z, c.owner === frame.spellViewer);
    }
    this.geom.instanceCount = this.count;
    this.mesh.visible = this.count > 0;
    if (this.count) {
      this.buffer.clearUpdateRanges();
      this.buffer.addUpdateRange(0, this.count * 12);
      this.buffer.needsUpdate = true;
    }
  }

  private surface(x: number, z: number) {
    return this.vfx.liquidAt(this.planes, x, z) ? WATER_HEIGHT : terrainHeight(this.planes, x, z);
  }

  // Keep the leading edge on the same clock as the wind and refraction.
  // The lifted curtain and trailing ripples each sample the live terrain.
  private shock(b: Burst, x: number, z: number, age: number) {
    if (age >= 0.9) return;
    const radius = 0.62 + 12 * age;
    const fade = (1 - age / 0.9) ** 0.72;
    const tremor = b.family === 15;
    const crest = b.water ? foam : tremor ? frost : lava;
    this.refract(x, b.y, z, radius);
    this.light(x, b.y + 1, z, crest, fade * (tremor ? 0.95 : 1.35), radius + 7);

    const segments = tremor ? 64 : 48;
    let ax = x + radius, az = z, ay = this.surface(ax, az);
    for (let i = 1; i <= segments; i++) {
      const a = (i * TAU) / segments;
      const dx = Math.cos(a), dz = Math.sin(a);
      const u = x + radius * dx, v = z + radius * dz;
      const wet = this.vfx.liquidAt(this.planes, u, v);
      const h = wet ? WATER_HEIGHT : terrainHeight(this.planes, u, v);
      if (Math.abs(ay - h) < 2.5) {
        const body = wet ? foam : tremor ? tide : lava;
        const edge = wet ? frost : tremor ? pearl : amber;
        const height = (wet ? 2.8 : tremor ? 2.78 : 0.92) * (0.62 + fade);
        const ripple = Math.sin(11 * a + age * 14 + b.seed);
        this.mark(ax, ay + 0.04, az, height, body, fade * 0.87, 5, u, h + 0.04, v);
        this.mark(ax, ay + 0.18, az, 0.17 + 0.05 * ripple, edge, fade, 1, u, h + 0.18, v);
        this.mark(ax, ay + 0.26, az, 0.97, body, 0.38 * fade, 1, u, h + 0.26, v);
        if (i % 2 === 0) {
          // Stones and water droplets lag the travelling crest.
          const phase = (age * 2.8 + i * 0.618) % 1;
          const arc = phase * (1 - phase);
          const r = radius - Math.min(radius, 2.43) * phase;
          const px = x + r * dx, pz = z + r * dz;
          const py = this.surface(px, pz) + 0.17 + arc * height * (2.8 + ripple);
          const power = fade * Math.min(1, age * 12) * arc * 4;
          if (tremor && i % 4 === 0) {
            const dustY = py - 0.58 * arc * height;
            this.mark(px, dustY, pz, 0.95 + arc * 2.7, wet ? steam : dust, power * 0.82,
              4, i, 5.3 * i - age * 2, -1);
          }
          if (wet || i % 4) {
            this.mark(px, py, pz, 0.084, wet ? foam : pearl, power * 1.6, 1,
              px - dx * 0.48, py - height * (0.5 - phase) * 0.94, pz - dz * 0.48);
          } else {
            this.mark(px, py, pz, 0.22 + 0.13 * (1 + ripple), amber, power, 3, a + age * 6, i, tremor ? 0.015 : 0.17);
          }
        }
      }
      ax = u; ay = h; az = v;
    }
    if (!tremor || age < 0.12) return;
    this.ripple(x, z, radius - 1.38, fade, crest);
  }

  private ripple(x: number, z: number, echo: number, fade: number, crest: Light) {
    let ax = x + echo, az = z, ay = this.surface(ax, az);
    const steps = echo < 12 ? 48 : 96;
    for (let i = 1; i <= steps; i++) {
      const a = (i * TAU) / steps;
      const u = x + echo * Math.cos(a), v = z + echo * Math.sin(a);
      const h = this.surface(u, v);
      if (Math.abs(ay - h) < 2.5) {
        const power = fade * (0.62 + 0.27 * Math.cos(a * 7 + echo * 0.2));
        this.mark(ax, ay + 0.14, az, 0.16, crest, power, 1, u, h + 0.14, v);
        if (echo > 4)
          this.mark(ax, ay + 0.04, az, Math.min(1.65, (echo - 4) * 0.45), tide, power, 5, u, h + 0.04, v);
      }
      ax = u; ay = h; az = v;
    }
  }

  private meteor(c: Carrier, x: number, y: number, z: number) {
    const speed = Math.hypot(c.dx, c.dy, c.dz);
    const length = Math.min(4, 13 / Math.max(0.1, speed));
    const phase = this.time * 2.18 + c.id % 31;
    const distance = Math.hypot(x - this.camera.position.x, y - this.camera.position.y, z - this.camera.position.z);
    const visible = Math.min(1, Math.max(0, (distance - 1.6) / 3));
    this.light(x, y, z, amber, 1.22, 27);
    if (!visible) return;
    // Build up from the cooling end so the opaque crust can eclipse the
    // fire, even when the rider is looking directly along the trajectory.
    for (let i = speed > 0.01 ? 17 : 0; i > 0; i--) {
      const t = i / 18, f = t * length;
      // Fade the wake as it approaches the rider instead of filling the lens.
      const near = Math.max(0, Math.min(1, (distance - f * speed - 1.8) * 0.29));
      if (near === 0) continue;
      const a = 2.4 * i + phase, reach = 0.23 + t * 0.65;
      const u = x - c.dx * f + reach * Math.cos(a);
      const v = z - c.dz * f + reach * Math.sin(a);
      const h = y - c.dy * f + t * (0.95 + 0.46 * Math.sin(2 * a));
      const heat = (1 - t) ** 2;
      const intensity = near * (1 - t);
      this.mark(u, h, v, 1.62 + 0.61 * Math.sin(a) + t * 0.5, fire, intensity * 0.74,
        4, i + phase * 0.36, i * 3.7, heat);
      this.mark(u, h, v, 1.2 + heat, lava, intensity * 0.62);
      const side = 1.32 + 1.85 * t;
      const sx = u + side * Math.sin(a), sy = h + side * Math.cos(a);
      this.mark(sx, sy, v, 0.048 + 0.042 * heat, i % 3 ? amber : pearl, intensity, 1,
        sx - c.dx * 0.26, sy - c.dy * 0.26 + 0.12, v - c.dz * 0.26);
    }
    this.mark(x, y, z, 5.2, lava, 0.57 * visible);
    this.mark(x, y, z, 1.61, amber, visible, 3, phase, c.id % 23, 1);
  }

  private ejecta(b: Burst, x: number, z: number, age: number) {
    const fade = 1 - age / 1.5;
    const heat = Math.exp(-3.5 * age);
    const color = b.water ? foam : lava;
    if (b.grounded) this.shock(b, x, z, age);
    else this.light(x, b.y, z, amber, fade, 21);
    const y = b.y + 0.28;
    // Staggered lobes of incandescent gas roll upward, cooling into ash.
    // Water trades the hot plume for steam and a much taller spray crown.
    for (let i = 0; i < 12; i++) {
      const t = age - (i % 4) * 0.045;
      if (t <= 0) continue;
      const a = i * 2.4 + b.seed;
      const r = (i % 3 === 0 ? 0.76 : 1.98) * (1 - Math.exp(-6 * t)) * (1 + 0.41 * t);
      const rise = (i % 3 === 0 ? 9.6 : 3.1) + 0.8 * Math.cos(a);
      const h = y + t * rise / (1 + t * 0.7);
      const warmth = b.water ? -1 : Math.max(0, 1.02 - t * (1.66 + 0.42 * Math.cos(a)));
      const size = 0.51 + Math.min(t * 5.6, 1.48) + t * 0.69;
      this.mark(x + Math.sin(a) * r, h, z + Math.cos(a) * r, size,
        b.water ? steam : fire, fade * 0.79, 4, i * 2.31, b.seed % 17 - t * 1.85, warmth);
    }
    this.mark(x, y + 0.88, z, 7 + age * 9, color, heat);
    for (let i = 0; i < 48; i++) {
      const a = 2.39996 * i + b.seed;
      const v = 2 + ((17 * i) % 31) * 0.32;
      const dx = Math.cos(a) * v, dz = Math.sin(a) * v;
      const rise = 5 + ((13 * i) % 19) * (b.water ? 0.82 : 0.63);
      const u = x + dx * age, w = z + dz * age;
      const h = y + age * (rise - age * 11);
      if (h < this.surface(u, w)) continue;
      const dt = Math.min(age, 0.21 - 0.052 * (i % 4));
      this.mark(u, h, w, 0.064 + 0.043 * (i % 3), b.water ? foam : i % 4 ? copper : gold, fade, 1,
        u - dx * dt, h - (rise - 22 * age + 11 * dt) * dt, w - dz * dt);
      this.mark(u, h, w, 0.9, color, fade * 0.62);
      if (!b.water && i % 3 === 0)
        this.mark(u, h, w, 0.13 + 0.072 * (i % 5), amber, Math.min(1, fade * 2), 3, a + age * 7, i, fade * 0.4);
    }
  }

  private impact(b: Burst, x: number, z: number, age: number) {
    if (b.family === 9) this.ejecta(b, x, z, age);
    if (b.family === 15) this.shock(b, x, z, age);
    const power = Math.max(0, 1 - age * 2.4);
    if (power > 0) this.mark(x, b.y + 0.35, z, 2 + age * 7, b.water ? ice : colors[b.family]!, power * 0.68);
  }

  private bolt(x: number, y: number, z: number, u: number, h: number, v: number, seed: number) {
    const phase = seed + Math.floor(this.time * 14);
    const scale = Math.min(1.6, Math.hypot(x - u, y - h, z - v) * 0.083);
    for (let i = 1, px = x, py = y, pz = z; i <= 12; i++) {
      const t = i / 12,
        k = scale * Math.sin(t * Math.PI),
        a = i * 13.4 + phase * 2.5;
      const nx = x + (u - x) * t + k * Math.cos(a),
        ny = y + (h - y) * t + k * Math.sin(a * 11),
        nz = z + (v - z) * t + k * Math.cos(a * 7);
      this.mark(px, py, pz, 0.11, ice, 1, 1, nx, ny, nz);
      this.mark(px, py, pz, 0.45, ice, 0.29, 1, nx, ny, nz);
      if (i % 3 === 0)
        this.mark(px, py, pz, 0.082, ice, 0.71, 1, nx + 2 * k * Math.sin(a), ny + 0.38, nz + 2 * k * Math.cos(a));
      px = nx;
      py = ny;
      pz = nz;
    }
  }

  // Caster effects stay outside the aiming area in first person. Project
  // through the live off-axis lens so the marks follow pitch, FOV and roll.
  private aura(c: Carrier, x: number, y: number, z: number, local: boolean) {
    const f = c.family,
      age = this.time - c.since,
      color = colors[f]!;
    const persistent = f === 3 || f === 6 || f === 8 || f === 11 || f === 12;
    const power = persistent ? 0.42 + 0.35 * Math.exp(-age * 5) : Math.max(0, 1 - age * 2);
    if (!power) return;
    if (f < 3 || f === 7 || f === 9 || f >= 13) return;
    const shield = f === 6 || f === 8;
    let px = 0,
      py = 0,
      pz = 0;
    const n = shield ? 36 : 22;
    for (let i = 0; i <= n; i++) {
      const cycle = (this.time * (f === 3 ? 2 : 0.74) + i * 0.618) % 1;
      const a = (TAU * i) / n + (f === 3 ? 0 : this.time * (f === 10 ? 3 : 0.26));
      const r = shield
        ? local
          ? 1.04 - 0.14 * Math.exp(-age * 4)
          : 0.89
        : f === 3
          ? 0.59 + 0.55 * cycle
          : f === 10
            ? 0.99 - 0.54 * cycle
            : 0.82 + 0.14 * Math.cos(5 * a + age * 7);
      const u = Math.cos(a) * r,
        v = Math.sin(a) * r;
      const point = this.center;
      if (local) {
        point.set(u * (f === 4 ? 1.1 : 1), v - (f === 5 ? cycle * 0.66 - 0.32 : 0), 0.82).unproject(this.camera);
      } else point.set(x + 2 * u, y + v * 1.6 + (f === 5 ? cycle * 2 : 0), z + Math.sin(a * 2) * 1.38);
      const w = local ? point.distanceTo(this.camera.position) * 0.027 : 0.19;
      const alpha = power * (local ? (shield ? 0.25 : 0.36) : 0.82);
      if (shield && i > 0 && (f === 6 || i % 3)) this.mark(px, py, pz, w, color, alpha, 1, point.x, point.y, point.z);
      if (f === 3) {
        if (!local)
          this.mark(
            point.x,
            point.y,
            point.z,
            w * 0.48,
            ice,
            alpha * (1 - cycle),
            1,
            point.x - c.dx,
            point.y - c.dy,
            point.z - c.dz,
          );
        if (local) {
          // Perspective rays through the eye collapse to dots. Span two
          // screen radii to leave visible peripheral streaks at any speed.
          const ox = point.x,
            oy = point.y,
            oz = point.z;
          point.set(u * 1.24, v * 1.24, 0.82).unproject(this.camera);
          this.mark(ox, oy, oz, w * 0.35, ice, alpha * (1 - cycle), 1, point.x, point.y, point.z);
        }
      } else if (f === 5) {
        this.mark(point.x, point.y, point.z, w * 4, i % 2 ? mint : gold, alpha * (1 - cycle));
      } else if (f === 11 || f === 12 || f === 10) {
        this.mark(point.x, point.y, point.z, w * (f === 10 ? 2.1 : 1.6), color, alpha * cycle, f === 11 ? 0 : 2);
      } else if (f === 4) {
        this.mark(point.x, point.y, point.z, w * 2.2, i % 2 ? violet : mint, alpha, 2);
      } else this.mark(point.x, point.y, point.z, w * 2, i % 6 ? color : gold, alpha);
      px = point.x;
      py = point.y;
      pz = point.z;
    }
    if (!local && f !== 11) this.light(x, y, z, color, 0.43 * power, 8);
  }

  private field(c: Carrier, x: number, y: number, z: number) {
    const f = c.family,
      age = this.time - c.since,
      color = colors[f]!;
    if (f === 9) return;
    if (f === 15) {
      // Only a live Tremor controller can sustain aftershocks. Let the
      // initial, wind-linked front lead, then wash across the changing ground.
      if (age > 0.62) {
        const t = ((age - 0.62) / 1.18) % 1;
        this.ripple(x, z, 1 + t * 25, Math.sin(t * Math.PI) * 0.87, frost);
      }
      return;
    }
    if (f === 7) {
      this.bolt(x, y, z, x + 0.3, y + 5, z - 0.7, c.id);
      this.light(x, y + 1, z, ice, 0.72, 17);
      return;
    }
    const phase = age * 4 + c.id * 1.3;
    if (f === 21 || f === 20) {
      // Helical streamlines accelerate toward the gravity sink. A wind
      // column carries its particles up and progressively widens instead.
      const wind = f === 21;
      for (let k = 0; k < 3; k++) {
        let px = x,
          py = y,
          pz = z;
        for (let i = 0; i <= 28; i++) {
          const t = i / 28,
            a = t * (wind ? 12 : 6) + phase + (TAU * k) / 3;
          const r = wind ? 0.45 + 3.3 * t * t : 7 * (1 - t) + 0.12;
          const u = x + Math.sin(a) * r + (wind ? t * t * Math.sin(phase * 0.4) : 0),
            v = z + Math.cos(a) * r;
          const h = y + (wind ? 10 * t : 1.5 * (1 - t)) + 0.25;
          if (i > 0) this.mark(px, py, pz, 0.12 + 0.31 * (wind ? t : 1 - t), color, 0.24 * (1 - t * t), 1, u, h, v);
          if (i % 4 === 0) this.mark(u, h, v, 1.14, wind ? ice : violet, 0.34);
          px = u;
          py = h;
          pz = v;
        }
      }
      if (!wind) this.refract(x, y, z, 3 + 0.37 * Math.sin(phase));
    } else if (f === 18 || f === 25) {
      for (let i = 0; i < 27; i++) {
        const t = (i * 0.618 + age * 0.79) % 1,
          a = i * 5.79;
        const r = f === 18 ? 4 * t : 4;
        const h = f === 18 ? y + 28 * t * (1 - t) : y + 11 * (1 - t * t);
        this.mark(x + Math.cos(a) * r, h, z + Math.sin(a) * r, 1.24, i % 3 ? color : gold, (1 - t) * 0.81);
      }
    } else if (f === 16 || f === 17) {
      for (let i = 0; i < 6; i++) {
        const a = (TAU * i) / 6 + c.id;
        let px = x,
          pz = z,
          h = terrainHeight(this.planes, x, z) + 0.18;
        for (let j = 1; j <= 7; j++) {
          const r = j * Math.min(f === 17 ? 2 : 1.23, 0.42 + age * 3),
            b = a + 0.16 * Math.cos(i * 9 + j * 13);
          const u = x + r * Math.cos(b),
            v = z + r * Math.sin(b),
            ny = terrainHeight(this.planes, u, v) + 0.18;
          if (Math.abs(ny - h) < 3) this.mark(px, h, pz, 0.18, amber, 0.7 * (1 - j / 9), 1, u, ny, v);
          px = u;
          pz = v;
          h = ny;
        }
      }
    } else {
      // Possession, siphon, duel and decoy mana use different orbits.
      for (let i = 0; i < 18; i++) {
        const t = (i * 0.381 + age * 1.75) % 1,
          a = i * 2.4 + phase;
        const r = f === 13 ? 3 * (1 - t) : f === 22 ? 0.58 : 1.8 * (1 - t);
        const h = y + (f === 14 ? Math.sin(2 * a) : t * 2.2);
        const hue = f === 22 ? [ruby, mint, gold][i % 3]! : i % 3 ? color : gold;
        this.mark(x + Math.cos(a) * r, h, z + Math.sin(a) * r, 0.48, hue, 0.79 * Math.sin(t * Math.PI));
      }
    }
    if (f !== 22) this.light(x, y + 1, z, color, 0.51 + 0.14 * Math.cos(phase), f === 18 ? 24 : 12);
  }

  private draw(c: Carrier, x: number, y: number, z: number, local: boolean) {
    const f = c.family,
      color = colors[f]!;
    if (c.phase === 3) return this.aura(c, x, y, z, local);
    if (c.phase === 2) return this.field(c, x, y, z);
    if (f === 9) return this.meteor(c, x, y, z);
    const speed = Math.hypot(c.dx, c.dy, c.dz);
    const length = Math.min(2.5, 6 / Math.max(0.01, speed));
    if (f === 7) this.bolt(x, y, z, x - c.dx * length, y - c.dy * length, z - c.dz * length, c.id);
    if (f !== 0) this.light(x, y, z, color, f === 7 ? 0.92 : 0.61, 14);
    this.mark(x, y, z, 1.65, color, 0.56);
    const n = f === 0 ? 9 : 12;
    for (let i = 1; i <= n; i++) {
      const t = i / n,
        a = t * 9 + this.time * 9 + c.id;
      const r = (f === 0 ? 0.42 : f === 23 ? 0.69 : 0.28) * Math.sin(t * Math.PI);
      const u = x - c.dx * t * length + r * Math.cos(a),
        v = z - c.dz * t * length + r * Math.sin(a);
      const h = y - c.dy * t * length + r * Math.sin(a * 2) + (f === 18 || f === 0 ? t * t * 0.66 : 0);
      if (f === 19 || f === 24) {
        // Paired streamers for the summoning and alliance standards.
        for (const side of [-1, 1])
          this.mark(u + side * 0.29, h, v, 0.34, side === 1 ? gold : f === 19 ? amber : ruby, 1 - t);
      } else if (f === 1 || f === 13 || f === 14 || f === 23) {
        this.mark(u, h, v, 0.56, i % 2 ? gold : color, 1 - t, i % 3 === 0 ? 2 : 0);
      } else if (f !== 7) {
        this.mark(u, h, v, f === 0 ? 1.04 : 0.65, i % 3 || f !== 0 ? color : gold, (1 - t) * 0.64);
      }
    }
  }
}
