import { DataTexture, LinearFilter } from 'three';
import { terrainHeight, type TerrainPlanes } from '../original-world-data';
import { masonry } from './building-materials';

const HALF = 32, WIDTH = 2 * HALF + 1, AREA = WIDTH * WIDTH;
const FAR = 1000, CENTER = HALF * WIDTH + HALF;
const radial = Float32Array.from({ length: AREA }, (_, k) =>
  Math.hypot(k % WIDTH - HALF, Math.floor(k / WIDTH) - HALF));

type Segment = (ax: number, az: number, bx: number, bz: number, power: number, dx: number, dz: number) => void;

// A local travel-time field in renderer units. The terrain is sampled once
// at contact. A subsequent crater cannot move a front that's already gone by.
// These numbers drive presentation only, never targeting or damage.
export class BlastField {
  readonly distance = new Float32Array(AREA).fill(FAR);
  readonly pixels = new Uint8Array(AREA * 4);
  private readonly extent: number;

  constructor(planes: TerrainPlanes, x: number, z: number, reach: number) {
    const n = this.extent = Math.min(HALF - 1, Math.ceil(reach) + 1);
    const h = new Float32Array(AREA);
    const cost = new Float32Array(AREA);
    const cell = (u: number, v: number) => ((Math.floor(v / 4) & 255) << 8) | (Math.floor(u / 4) & 255);
    const source = terrainHeight(planes, x, z);
    // A cast can hit a roof directly. Walk its connected footprint at
    // tile resolution so the front can spill off the eaves, but cannot
    // climb an adjoining tower or enter a separate house across a lane.
    const building = new Set<number>();
    if (masonry(planes.types[cell(x,z)]!)) {
      const visit = (i: number, j: number) => {
        if (Math.abs(i) > 32 || Math.abs(j) > 32) return;
        const id = cell(x+i, z+j);
        if (building.has(id) || !masonry(planes.types[id]!)) return;
        building.add(id);
        visit(i-4,j); visit(i+4,j); visit(i,j-4); visit(i,j+4);
      };
      visit(0,0);
    }
    for (let j = -n-1; j <= n+1; j++) for (let i = -n-1; i <= n+1; i++) {
      const k = CENTER + j * WIDTH + i;
      h[k] = terrainHeight(planes, x+i, z+j);
      const id = cell(x+i, z+j);
      if (masonry(planes.types[id]!) && (!building.has(id) || h[k]! > source + .5)) continue;
      cost[k] = 1;
    }
    for (let j = -n; j <= n; j++) for (let i = -n; i <= n; i++) {
      const k = CENTER + j * WIDTH + i;
      if (!cost[k]) continue;
      const dx = h[k+1]! - h[k-1]!, dz = h[k+WIDTH]! - h[k-WIDTH]!;
      const slope = .5 * Math.sqrt(dx*dx + dz*dz);
      const uphill = Math.max(0, (dx*i + dz*j) / (2 * Math.max(1, radial[k]!)));
      cost[k] = slope > 2.6 && uphill > 1 ? 0 : Math.sqrt(1 + .17*slope*slope) + .68*uphill;
    }

    // Fast sweeping solution of |grad(distance)| = travel cost. Each
    // update uses the earliest horizontal and vertical arrivals. Sweeping
    // back from both sides lets the wave fold into a street behind a wall.
    const d = this.distance;
    d[CENTER] = 0;
    for (let pass = 0; pass < 8; pass++) {
      const sx = pass & 1 ? -1 : 1, sz = pass & 2 ? -1 : 1;
      let changed = false;
      for (let j = -n; j <= n; j++) for (let i = -n; i <= n; i++) {
        const k = CENTER + j * sz * WIDTH + i * sx, c = cost[k]!;
        if (!c || k === CENTER) continue;
        const a = Math.min(d[k-1]!, d[k+1]!), b = Math.min(d[k-WIDTH]!, d[k+WIDTH]!);
        const delta = Math.abs(a-b);
        const t = delta >= c ? Math.min(a,b) + c : .5 * (a+b+Math.sqrt(2*c*c - delta*delta));
        if (t + .0001 < d[k]!) { d[k] = t; changed = true; }
      }
      if (!changed && pass >= 3) break;
    }

    // Store excess travel, attenuation and local direction for the grass,
    // sea and air passes. Correct the small diagonal lag of the grid solver.
    for (let j = -n; j <= n; j++) for (let i = -n; i <= n; i++) {
      const k = CENTER + j * WIDTH + i, r = radial[k]!;
      if (d[k]! >= FAR) continue;
      const bias = Math.abs(i*j) / (1+r*r) * Math.log1p(r) * .72;
      d[k] = Math.max(r, d[k]! - bias);
    }
    for (let k = WIDTH; k < AREA-WIDTH; k++) {
      if (d[k]! >= FAR) continue;
      const delay = d[k]! - radial[k]!;
      const dx = Math.max(0,d[k]!-d[k-1]!) - Math.max(0,d[k]!-d[k+1]!);
      const dz = Math.max(0,d[k]!-d[k-WIDTH]!) - Math.max(0,d[k]!-d[k+WIDTH]!);
      const scale = 127 / Math.max(.001, Math.sqrt(dx*dx+dz*dz));
      this.pixels[k*4] = Math.min(255, Math.round(delay * 8));
      this.pixels[k*4+1] = Math.round(255 * Math.exp(-.24 * delay));
      this.pixels[k*4+2] = 128 + Math.round(dx * scale);
      this.pixels[k*4+3] = 128 + Math.round(dz * scale);
    }
  }

  // Sample the same attenuated front used by the water and grass.
  arrival(dx:number,dz:number){
    const i=Math.round(dx),j=Math.round(dz);
    if(Math.max(Math.abs(i),Math.abs(j))>this.extent)return -1;
    const k=CENTER+i+j*WIDTH;
    return this.distance[k]!<FAR?k:-1;
  }

  // March the arrival contour. Do not connect across a blocked cell or
  // between separate branches emerging from opposite ends of a building.
  trace(radius: number, emit: Segment) {
    if (radius <= 0) return;
    const n = Math.min(this.extent, Math.ceil(radius));
    const d = this.distance;
    for (let j = -n; j < n; j++) for (let i = -n; i < n; i++) {
      const k = CENTER + j*WIDTH + i;
      const a=d[k]!, b=d[k+1]!, c=d[k+WIDTH+1]!, e=d[k+WIDTH]!;
      if (Math.min(a,b,c,e) >= radius || Math.max(a,b,c,e) < radius || Math.max(a,b,c,e) >= FAR) continue;
      let ax=0, az=0, bx=0, bz=0, hits=0;
      if ((a<radius) !== (b<radius)) { ax=(radius-a)/(b-a); hits++; }
      if ((b<radius) !== (c<radius)) {
        const v=(radius-b)/(c-b);
        if (hits++) { bx=1; bz=v; } else { ax=1; az=v; }
      }
      if ((c<radius) !== (e<radius)) {
        const u=(radius-e)/(c-e);
        if (hits++) { bx=u; bz=1; } else { ax=u; az=1; }
      }
      if ((e<radius) !== (a<radius)) { bz=(radius-a)/(e-a); hits++; }
      if (hits !== 2 || (bx-ax)**2+(bz-az)**2 < .00001) continue;
      const dx=b+c-a-e, dz=e+c-a-b;
      const length = Math.max(.001, Math.sqrt(dx*dx+dz*dz));
      const p = this.pixels;
      const power = (p[k*4+1]! + p[(k+1)*4+1]! + p[(k+WIDTH)*4+1]! + p[(k+WIDTH+1)*4+1]!) / 1020;
      emit(i+ax, j+az, i+bx, j+bz, power, dx/length, dz/length);
    }
  }
}

// The same three slots used by the wind uniforms. Only upload on a new
// front or when overlapping blasts move between slots.
export class BlastAtlas {
  private readonly bytes = new Uint8Array(AREA * 4 * 3);
  readonly texture = new DataTexture(this.bytes, WIDTH, WIDTH * 3);
  private readonly layers: BlastField[] = [];

  constructor() {
    this.texture.minFilter = this.texture.magFilter = LinearFilter;
    this.texture.needsUpdate = true;
  }

  bind(slot: number, field: BlastField) {
    if (this.layers[slot] === field) return;
    this.layers[slot] = field;
    this.bytes.set(field.pixels, slot * AREA * 4);
    this.texture.needsUpdate = true;
  }
}
