import { DataTexture, LinearFilter, RepeatWrapping } from 'three';
import type { TerrainPlanes } from '../original-world-data';

const SIDE = 256, BLOCK = 8, GRID = SIDE / BLOCK, REACH = 5;
// The second reflection can depend on one additional axial neighbour.
const HALO = REACH+1;
const DX = [1,1,0,-1,-1,-1,0,1], DZ = [0,1,1,1,0,-1,-1,-1];

/** Integrate diffuse light on the native height lattice. Each channel is an
 * independent lighting term, so a changing sky or flickering lava needs no bake.
 * R open sky, G reflected stone/soil, B liquid, A warm painted window light. */
export class LivingLight {
  // Transport samples only the eight lattice directions. Keep the
  // original upload blocks and second bounce, but retrace just rays
  // that can see a changed cell. All cells participate in the first bake.
  private readonly retrace = new Uint8Array(SIDE*SIDE).fill(1);
  private readonly relight = new Uint8Array(SIDE*SIDE).fill(1);
  private readonly incident = new Uint8Array(SIDE * SIDE * 4);
  readonly pixels = new Uint8Array(SIDE * SIDE * 4);
  readonly texture = new DataTexture(this.pixels, SIDE, SIDE);
  private readonly dirty = new Uint8Array(GRID * GRID).fill(1);
  private readonly reflectance = new Float32Array(256);
  private readonly windows = new Float32Array(256);
  private readonly cave: boolean;
  private pendingFull = true;

  constructor(cave: boolean, indices: Uint8Array, palette: Uint8Array) {
    this.cave = cave;
    const texture = this.texture;
    texture.minFilter = texture.magFilter = LinearFilter;
    texture.wrapS = texture.wrapT = RepeatWrapping;
    texture.onUpdate = () => { this.pendingFull = false; };
    // Match the painted lights in sourceMaterialAtlas. Only the building bank
    // can emit. A warm sand tile should never illuminate its neighbours.
    for (let tile = 0; tile < indices.length / 1024; tile++) {
      let luminance = 0, panes = 0;
      for (let i = 0; i < 1024; i++) {
        const at = indices[tile * 1024 + i]! * 3;
        const r = palette[at]!, g = palette[at+1]!, b = palette[at+2]!;
        luminance += .3*r + .6*g + .1*b;
        if (r >= 150 && g >= 65 && g >= b*1.5 && r >= g*1.08) panes++;
      }
      this.reflectance[tile] = luminance / (1024 * 255);
      if (tile >= 21 && tile <= 27) this.windows[tile] = Math.min(1, panes / 40);
    }
  }

  // Called from the terrain owner's existing diff, including the two seams.
  invalidate(at: number): void {
    const x = at & 255, z = at >> 8;
    this.retrace[at] = 1;
    for (let d=0; d<8; d++) {
      const dx=DX[d]!, dz=DZ[d]!;
      for (let k=1; k<=REACH; k++)
        this.retrace[((z+k*dz)&255)*SIDE+((x+k*dx)&255)] = 1;
    }
    for (let j = (z-HALO) >> 3; j <= (z+HALO) >> 3; j++)
      for (let i = (x-HALO) >> 3; i <= (x+HALO) >> 3; i++)
        this.dirty[(j & 31)*GRID + (i & 31)] = 1;
  }

  update(planes: TerrainPlanes, liquid: Uint8Array): number {
    let blocks = 0;
    const texture = this.texture;
    // Complete the incident field before any transfer. Keeping these buffers
    // separate makes a partial bake independent of traversal and edit order.
    for (let i=0; i<this.dirty.length; i++) {
      if (!this.dirty[i]) continue;
      const x = (i % GRID)*BLOCK, z = Math.floor(i / GRID)*BLOCK;
      for (let j=z; j<z+BLOCK; j++) for (let k=x; k<x+BLOCK; k++) {
        const at=j*SIDE+k;
        if (!this.retrace[at]) continue;
        this.retrace[at]=0;
        // Only this texel and its four axial neighbours read this
        // incident sample. Keep the original upload blocks on the GPU.
        const dirty=this.relight;
        dirty[at]=dirty[j*SIDE+((k+1)&255)]=dirty[j*SIDE+((k-1)&255)]=1;
        dirty[((j+1)&255)*SIDE+k]=dirty[((j-1)&255)*SIDE+k]=1;
        this.bake(k,j,planes,liquid);
      }
    }
    for (let i = 0; i < this.dirty.length; i++) {
      if (!this.dirty[i]) continue;
      this.dirty[i] = 0;
      const x = (i % GRID)*BLOCK, z = Math.floor(i / GRID)*BLOCK;
      // A small edit can use row uploads. For widespread destruction a
      // single 256 KiB transfer costs less than hundreds of GL calls.
      if (!this.pendingFull && texture.updateRanges.length >= 48) {
        texture.clearUpdateRanges();
        this.pendingFull = true;
      }
      for (let j = z; j < z + BLOCK; j++) {
        for (let k = x; k < x + BLOCK; k++) {
          if (!this.relight[j*SIDE+k]) continue;
          this.relight[j*SIDE+k]=0;
          this.reflect(k, j, planes);
        }
        if (!this.pendingFull) texture.addUpdateRange((j*SIDE+x)*4, BLOCK*4);
      }
      blocks++;
    }
    if (blocks) texture.needsUpdate = true;
    return blocks * BLOCK * BLOCK;
  }

  private bake(x: number, z: number, planes: TerrainPlanes, liquid: Uint8Array): void {
    const at = z*SIDE+x, floor = planes.heights[at]!;
    let obstruction = 0, bounce = 0, water = 0, glow = 0;
    for (let d = 0; d < 8; d++) {
      const dx = DX[d]!, dz = DZ[d]!, step = (d & 1) ? 11.314 : 8;
      let horizon = 0, diffuse = 0;
      for (let k = 1; k <= REACH; k++) {
        const p = ((z+dz*k) & 255)*SIDE + ((x+dx*k) & 255);
        const tile = planes.types[p]!, h = planes.heights[p]!;
        const rise = h - floor, distance = k * step;
        // One cell spans eight height units. A nearer ridge screens light
        // behind it, while an exposed higher facade can still catch the sun.
        const slope = Math.max(0, rise / distance);
        const weight = Math.max(0, 1 - horizon) / (k*k + rise*rise/100);
        if (this.cave && planes.secondary[p]! <= h) { horizon = 1; break; }
        if (liquid[p]) water += weight;
        glow += weight * this.windows[tile]!;
        if (slope > horizon) {
          diffuse += (Math.min(1, slope) - horizon)*this.reflectance[tile]!;
          horizon = Math.min(1, slope);
          if (horizon === 1) break;
        }
      }
      obstruction += horizon;
      bounce += diffuse;
    }
    const i = at*4;
    this.incident[i] = Math.round(255*(1-obstruction/8));
    this.incident[i+1] = Math.min(255, Math.round(bounce*64));
    this.incident[i+2] = Math.min(255, Math.round(water*22 + (liquid[at] ? 36 : 0)));
    this.incident[i+3] = Math.min(255, Math.round(glow*78 + this.windows[planes.types[at]!]!*50));
  }

  // Approximate one more diffuse bounce off the four facing surfaces.
  // Shared air limits transport in caves. Large steps reduce the solid angle.
  private reflect(x: number,z: number,planes: TerrainPlanes) {
    const at=z*SIDE+x, floor=planes.heights[at]!, i=at*4;
    const src=this.incident, dest=this.pixels;
    let stone=0, liquid=0, warm=0;
    for (let d=0; d<8; d+=2) {
      const p=((z+DZ[d]!)&255)*SIDE+((x+DX[d]!)&255);
      const h=planes.heights[p]!;
      const sharedAir=this.cave ? Math.min(planes.secondary[at]!,planes.secondary[p]!)-Math.max(h,floor) : 8;
      if (sharedAir<=0) continue;
      const albedo=this.reflectance[planes.types[p]!]!;
      const fraction=.17*albedo*Math.min(1,sharedAir/8)/(1+(h-floor)**2/64);
      const j=p*4;
      stone+=fraction*src[j+1]!;
      liquid+=fraction*src[j+2]!;
      warm+=fraction*src[j+3]!;
    }
    dest[i]=src[i]!;
    dest[i+1]=Math.min(255,src[i+1]!+Math.round(stone));
    dest[i+2]=Math.min(255,src[i+2]!+Math.round(liquid));
    dest[i+3]=Math.min(255,src[i+3]!+Math.round(warm));
  }
}

/** Adapt to the view without stalling the GPU to read back a frame. Use the
 * near and middle distance to keep the horizon from dominating in a valley.
 * These values are gains on the game's display-referred palette. */
export class LivingExposure {
  private gain = 0;

  reset() { this.gain=0; }

  update(field: ArrayLike<number>, x: number,z: number, yaw: number,
    sun: readonly number[], biome: string, dt: number): number {
    const dx=Math.sin(yaw*Math.PI/1024), dz=-Math.cos(yaw*Math.PI/1024);
    let sky=0, heat=0;
    for (let i=0;i<3;i++) {
      const range=4+12*i;
      const j=(((Math.floor((z+dz*range)/4)&255)<<8)+(Math.floor((x+dx*range)/4)&255))*4;
      sky+=field[j]!/765;
      heat+=field[j+2]!/765;
    }
    const sunward=Math.max(0,dx*sun[0]!+dz*sun[2]!);
    const target=biome==='day' ? 1.07+.18*(1-sky)-.13*sunward**5 :
      biome==='cave' ? 1.17-.19*heat : 1.07+.08*(1-sky);
    // Contract rapidly on entering sunlight, recover gradually in shadow.
    const rate=target<this.gain ? 3.1 : 1.18;
    this.gain=this.gain ? target+(this.gain-target)*Math.exp(-dt*rate) : target;
    return this.gain;
  }
}
