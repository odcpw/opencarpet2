import { ChargedWater } from './charged-water';
import { DataTexture, LinearFilter, Vector3 } from 'three';
import { wrappedDelta } from '../original-world-data';

// One world unit per texel. The two patches share an upload. Nearby impacts
// inject energy into the same surface, including across the map seam.
const SIZE = 128, MID = SIZE / 2, AREA = SIZE * SIZE, STEP = 1 / 40;

// A quiet texel has a flat normal. Keep the two unused boundary rows
// zero, just as in the wave encoder. Reused pools can start anywhere.
const still = new Uint8ClampedArray(AREA * 4);
const absorption = new Float32Array(AREA);
for (let k = SIZE; k < AREA - SIZE; k++) {
  still[4*k] = 16;
  still[4*k+1] = still[4*k+2] = 128;
  const i = k % SIZE, j = Math.floor(k / SIZE);
  const edge = Math.min(i, j, SIZE - 1 - i, SIZE - 1 - j);
  absorption[k] = .978 - .42 * Math.max(0, 1 - edge / 14) ** 2;
}

class Pool {
  readonly center = new Vector3();
  current = new Float32Array(AREA);
  previous = new Float32Array(AREA);
  readonly damping = new Float32Array(AREA);
  readonly froth = new Float32Array(AREA);
  remaining = 0;
  dirty = false;
  clear = false;
  private left = SIZE;
  private right = 0;
  private top = SIZE;
  private bottom = 0;

  start(x: number, z: number, wet: (x: number, z: number) => boolean) {
    this.clear = true;
    this.left = this.top = SIZE;
    this.right = this.bottom = 0;
    this.center.set(x, z, 1);
    this.current.fill(0);
    this.previous.fill(0);
    this.froth.fill(0);
    this.mask(wet);
  }

  mask(wet: Uint8Array | ((x: number, z: number) => boolean)) {
    const { x, y: z } = this.center;
    this.dirty = true;
    // Initial contacts can supply a custom sampler. Shore revisions
    // already have the exact wrapped mask, four world units per tile.
    for (let j = 1; j < SIZE - 1; j++) {
      const v = z + j - MID, row = (Math.floor(v / 4) & 255) << 8;
      for (let i = 1; i < SIZE - 1; i++) {
        const k = j * SIZE + i, u = x + i - MID;
        const liquid = typeof wet === 'function' ? wet(u, v) : wet[row | (Math.floor(u / 4) & 255)];
        this.damping[k] = liquid ? absorption[k]! : 0;
        if (!liquid) this.previous[k] = this.current[k] = this.froth[k] = 0;
      }
    }
  }

  strike(x: number, z: number, rank: number, impulse: number) {
    this.dirty = true;
    const cx = MID + wrappedDelta(x, this.center.x), cz = MID + wrappedDelta(z, this.center.y);
    // Meteor excavates a wider cavity and lifts its rim. Keep small
    // impulses (Fireball, spray and rain) on their old scale.
    const span = rank ? 3.6 + .88 * rank : 2.55;
    const lift = impulse * (rank ? 3.15 + 1.81 * rank : 1.72);
    this.remaining = Math.max(this.remaining, rank ? 3.9 : 2);
    const reach = rank ? Math.ceil(3 * span) : 14;
    this.left = Math.min(this.left, Math.floor(cx - reach));
    this.right = Math.max(this.right, Math.floor(cx + reach));
    this.top = Math.min(this.top, Math.floor(cz - reach));
    this.bottom = Math.max(this.bottom, Math.floor(cz + reach));
    for (let j = Math.floor(cz - reach); j <= cz + reach; j++) for (let i = Math.floor(cx - reach); i <= cx + reach; i++) {
      const k = j * SIZE + i;
      if (!this.damping[k]) continue;
      // Displace the centre into a raised lip. Bias the initial velocity
      // outwards so the lip breaks first and a rebound follows the spray.
      const dx = i - cx, dz = j - cz;
      const breakup = rank ? .068 * Math.sin(dx * .75 + dz * .45) * Math.cos(dz * .67) : 0;
      const r = Math.hypot(dx, dz) / span + breakup;
      const h = lift * (.68 * Math.exp(-4 * (r - 1.15) ** 2) - Math.exp(-1.8 * r * r));
      this.current[k] = this.current[k]! + h;
      this.previous[k] = this.previous[k]! + h + .44 * lift * (1.27 - r) * Math.exp(-3 * (r - 1.15) ** 2);
      this.froth[k] = Math.min(1, this.froth[k]! + Math.abs(h));
    }
  }

  step() {
    const h = this.current, next = this.previous;
    // The four-neighbour stencil can advance at most one cell per
    // substep. Grow the union of all impulses, including tiny ripples.
    this.left = Math.max(1, this.left - 1);
    this.right = Math.min(SIZE - 2, this.right + 1);
    this.top = Math.max(1, this.top - 1);
    this.bottom = Math.min(SIZE - 2, this.bottom + 1);
    for (let j = this.top; j <= this.bottom; j++) for (let i = this.left; i <= this.right; i++) {
      const k = j * SIZE + i;
      const damp = this.damping[k]!;
      if (!damp) continue;
      // Fixed-step damped wave equation. Dry neighbours are fixed at
      // still water. At the outer edge damp velocity to absorb the wave.
      const lap = h[k-1]! + h[k+1]! + h[k-SIZE]! + h[k+SIZE]! - 4 * h[k]!;
      next[k] = h[k]! + (h[k]! - next[k]!) * damp + .29 * lap;
      this.froth[k] = Math.max(this.froth[k]! * .925, Math.min(1, -1.47 * lap + .86 * h[k]! - .07));
    }
    this.previous = h;
    this.current = next;
  }

  write(out: Uint8ClampedArray, at: number, h: Float32Array) {
    // The original sea bed can be just .24 units below sea level. Compress
    // troughs there while keeping the full crest and the optical slope.
    if (this.clear) out.set(still, at);
    // Slope reads one cell beyond the displaced heights, including
    // the two edge columns. Preserve the full encoded boundary.
    const top = Math.max(1, this.top - 1), bottom = Math.min(SIZE - 2, this.bottom + 1);
    for (let j = top; j <= bottom; j++) for (let x = this.left - 1; x <= this.right + 1; x++) {
      const k = j * SIZE + x;
      const i = at + k * 4;
      const y = h[k]!;
      // Preserve the low-amplitude encoding. Compress only crests
      // above 1.75 to leave room for breakers up to 9.7 units.
      const height = y < 0 ? y / (1 - 6 * y) : y;
      out[i] = 16 + 64 * (height - .75 * Math.max(0, height - 1.75));
      const dx = h[k+1]! - h[k-1]!, dz = h[k+SIZE]! - h[k-SIZE]!;
      out[i+1] = 128 + 53 * dx;
      out[i+2] = 128 + 53 * dz;
      out[i+3] = 255 * this.froth[k]!;
    }
  }
}

export class ImpactWater {
  // Pack both time slices, then interpolate on the GPU. A faster display
  // never causes extra wave solves, normal calculations or texture uploads.
  private readonly bytes = new Uint8ClampedArray(AREA * 16);
  private readonly texture = new DataTexture(new Uint8Array(this.bytes.buffer), SIZE, SIZE * 4);
  private readonly pools = [new Pool(), new Pool()] as const;
  readonly current=new ChargedWater();
  readonly uniforms = {
    ...this.current.uniforms,
    impactMix: { value: 0 },
    impactMap: { value: this.texture },
    impactA: { value: this.pools[0].center },
    impactB: { value: this.pools[1].center },
  };
  private remainder = 0;

  constructor() {
    this.texture.magFilter = this.texture.minFilter = LinearFilter;
    this.texture.needsUpdate = true;
  }

  reset() {
    this.current.reset();
    this.remainder = 0;
    for (const p of this.pools) p.remaining = p.center.z = 0;
  }

  dispose() { this.current.dispose(); this.texture.dispose(); }

  strike(x: number, z: number, rank: number, wet: (x: number, z: number) => boolean, impulse=1) {
    let pool = this.pools.find(p => p.remaining && Math.abs(wrappedDelta(x, p.center.x)) < 28 &&
      Math.abs(wrappedDelta(z, p.center.y)) < 28);
    if (!pool) {
      const [a, b] = this.pools;
      pool = a.remaining <= b.remaining ? a : b;
      pool.start(x, z, wet);
    }
    pool.strike(x, z, rank, impulse);
  }

  refresh(wet: Uint8Array) {
    for (const p of this.pools) if (p.remaining) p.mask(wet);
  }

  update(dt: number) {
    this.current.update(dt);
    if (!this.pools[0].remaining && !this.pools[1].remaining) return;
    this.remainder += Math.min(.1, dt);
    const steps = Math.floor(this.remainder / STEP);
    this.remainder -= steps * STEP;
    this.uniforms.impactMix.value = this.remainder / STEP;
    for (let i = 0; i < this.pools.length; i++) {
      const p = this.pools[i]!;
      p.remaining = Math.max(0, p.remaining - dt);
      if (!p.remaining) { p.center.z = 0; continue; }
      p.center.z = Math.min(1, p.remaining * 2);
      if (!p.dirty && !steps) continue;
      const at = i * AREA * 4, prev = at + AREA * 8;
      for (let j = 0; j < steps; j++) p.step();
      if (p.dirty || steps !== 1) p.write(this.bytes, prev, p.previous);
      else this.bytes.copyWithin(prev, at, at + AREA * 4);
      p.write(this.bytes, at, p.current);
      p.clear = p.dirty = false;
      this.texture.needsUpdate = true;
    }
  }
}

export const waterImpulseGlsl = /* glsl */ `
  uniform sampler2D impactMap;
  uniform float impactMix;
  uniform vec3 impactA, impactB;
  vec4 poolAt(vec2 p, vec3 patchCenter, float row) {
    if (patchCenter.z <= 0.) return vec4(0.);
    vec2 d = mod(p - patchCenter.xy + 512., 1024.) - 512.;
    float edge = max(abs(d.x), abs(d.y));
    if (edge >= 62.) return vec4(0.);
    vec2 uv = (d + 64.5) / 128.;
    uv.y = .25 * uv.y + row;
    vec4 s = mix(textureLod(impactMap,uv+vec2(0.,.5),0.),textureLod(impactMap,uv,0.),impactMix);
    vec4 wave = (255. * s - vec4(16.,128.,128.,0.)) / vec4(64.,106.,106.,255.);
    wave.x += 3. * max(0.,wave.x-1.75);
    return wave
         * (patchCenter.z * (1. - smoothstep(48.,62.,edge)));
  }
  vec4 impactAt(vec2 p) { return poolAt(p, impactA, 0.) + poolAt(p, impactB, .25); }
`;
