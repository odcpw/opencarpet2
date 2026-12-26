import type { TerrainPlanes, WorldAssetManifest } from '../original-world-data';

/** Two columns per native cell. The same sampling rule is used on both sides of every chunk seam. */
const SUB = 2, SIDE = 256, CHUNK = 16, CELL = 4;
const WRAP = SIDE * SUB - 1;

export function voxelColumnHeight(heights: Uint8Array, sx: number, sz: number): number {
  sx &= WRAP; sz &= WRAP;
  const x = sx >> 1, z = sz >> 1, fx = (sx % SUB + 0.5) / SUB, fz = (sz % SUB + 0.5) / SUB;
  const h = (dx: number, dz: number) => heights[((z + dz) & 255) * SIDE + ((x + dx) & 255)]! * 0.5;
  const a = h(0, 0), b = h(1, 0), c = h(0, 1), d = h(1, 1);
  const height = ((x + z) & 1) === 0
    ? (fx <= fz ? a + fz * (c - a) + fx * (d - c) : a + fz * (d - b) + fx * (b - a))
    : (fx + fz <= 1 ? a + fx * (b - a) + fz * (c - a) : d + (1 - fx) * (c - d) + (1 - fz) * (b - d));
  return Math.round(height * 2) / 2;
}

export interface TerrainPatchBounds { minX: number; maxX: number; minZ: number; maxZ: number }

/** Bounds can cross the 1024-unit world wrap. Coordinates represent column centers. */
export function inTerrainPatch(x: number, z: number, bounds: TerrainPatchBounds | null): boolean {
  if (!bounds) return false;
  const wrap = (n: number) => ((n % 1024) + 1024) % 1024;
  return wrap(x - bounds.minX) < bounds.maxX - bounds.minX && wrap(z - bounds.minZ) < bounds.maxZ - bounds.minZ;
}

export const PROJECTED_ROCK = 1, EXCAVATED_ROCK = 2;

export interface VoxelChunkData { positions: number[]; normals: number[]; mapUvs: number[]; tileUvs: number[]; rock: number[]; indices: number[] }

const EVEN = [0,2,3,0,3,1], ODD = [0,2,1,1,2,3];

/** Native steep cells keep their source triangles and full texture projection. */
type SmoothChunk = { positions: Float32Array; normals: Float32Array; mapUvs: Float32Array;
  tileUvs: Float32Array; rock: Float32Array; indices: Uint16Array };

function appendSourceCell(data: VoxelChunkData | SmoothChunk, cx: number, cz: number, x: number, z: number,
  planes: TerrainPlanes, terrain: WorldAssetManifest['terrain'], rock: number, smooth?: Float32Array, base = data.positions.length / 3): void {
  const at = (z & 255) * SIDE + (x & 255), tile = planes.types[at]!, group = terrain.uv_groups[(planes.angles[at]! >> 4) & 7]!;
  if (tile >= terrain.count) throw new Error(`Source terrain tile ${tile} unavailable`);
  const order = ((x + z) & 1) === 0 ? EVEN : ODD;
  for (let i = 0; i < 6; i += 3) {
    for (let j = 0; j < 3; j++) {
      const k = order[i+j]!, tc = group[k]!;
      const px = x + (k & 1), pz = z + (k >> 1);
      const vertex = (pz & 255) * SIDE + (px & 255);
      const v = base+i+j;
      data.positions[3*v]=(px-cx*CHUNK)*CELL;
      data.positions[3*v+1]=planes.heights[vertex]!*.5;
      data.positions[3*v+2]=(pz-cz*CHUNK)*CELL;
      if (smooth) {
        const n = vertex*3;
        data.normals[3*v]=smooth[n]!;
        data.normals[3*v+1]=smooth[n+1]!;
        data.normals[3*v+2]=smooth[n+2]!;
      }
      data.rock[v]=rock;
      data.mapUvs[2*v]=((x&255)+.5)/SIDE;
      data.mapUvs[2*v+1]=((z&255)+.5)/SIDE;
      data.tileUvs[2*v]=((tile%16)*32+.5+tc[0]!*31)/512;
      data.tileUvs[2*v+1]=(Math.floor(tile/16)*32+.5+(1-tc[1]!)*31)/(Math.ceil(terrain.count/16)*32);
    }
    // Smooth terrain already has exact lattice normals. Only the faceted
    // meshes need the normal of each emitted triangle.
    if (!smooth) {
      const p = data.positions, n = (base+i)*3;
      const ux=p[n+3]!-p[n]!, uy=p[n+4]!-p[n+1]!, uz=p[n+5]!-p[n+2]!;
      const vx=p[n+6]!-p[n]!, vy=p[n+7]!-p[n+1]!, vz=p[n+8]!-p[n+2]!;
      const nx=uy*vz-uz*vy, ny=uz*vx-ux*vz, nz=ux*vy-uy*vx;
      const inv=1/Math.hypot(nx,ny,nz);
      for (let j=0; j<3; j++) {
        data.normals[n+3*j]=nx*inv;
        data.normals[n+3*j+1]=ny*inv;
        data.normals[n+3*j+2]=nz*inv;
      }
    }
    const at=data.indices instanceof Uint16Array ? base+i : data.indices.length;
    data.indices[at]=base+i; data.indices[at+1]=base+i+1; data.indices[at+2]=base+i+2;
  }
}

function steepCell(heights: Uint8Array, x: number, z: number): boolean {
  const a = heights[(z & 255) * SIDE + (x & 255)]!, b = heights[(z & 255) * SIDE + ((x+1) & 255)]!;
  const c = heights[((z+1) & 255) * SIDE + (x & 255)]!, d = heights[((z+1) & 255) * SIDE + ((x+1) & 255)]!;
  return Math.max(a,b,c,d) - Math.min(a,b,c,d) >= 6;
}

export function sourceChunkData(cx: number, cz: number, planes: TerrainPlanes,
  terrain: WorldAssetManifest['terrain'], patch: TerrainPatchBounds | null = null, rock = 0, smooth?: Float32Array): VoxelChunkData {
  const result: VoxelChunkData = { positions: [], normals: [], mapUvs: [], tileUvs: [], rock: [], indices: [] };
  for (let dz = 0; dz < CHUNK; dz++) for (let dx = 0; dx < CHUNK; dx++) {
    const x = cx * CHUNK + dx, z = cz * CHUNK + dz;
    if (!inTerrainPatch(x * CELL + 2, z * CELL + 2, patch)) appendSourceCell(result,cx,cz,x,z,planes,terrain,rock,smooth);
  }
  return result;
}

// Fixed topology allows direct writes into the final GPU attribute storage.
export function smoothChunk(cx:number,cz:number,planes:TerrainPlanes,terrain:WorldAssetManifest['terrain'],smooth:Float32Array) {
  const count=CHUNK*CHUNK*6;
  const data:SmoothChunk={positions:new Float32Array(3*count), normals:new Float32Array(3*count),
    mapUvs:new Float32Array(2*count),tileUvs:new Float32Array(2*count), rock:new Float32Array(count),
    indices:new Uint16Array(count)};
  for(let i=0;i<CHUNK*CHUNK;i++) appendSourceCell(data,cx,cz,cx*CHUNK+i%CHUNK,cz*CHUNK+Math.floor(i/CHUNK),
    planes,terrain,0,smooth,6*i);
  return data;
}

/** The atlas stores tiles in 16 columns, preserving all indexed source pixels. */
export function voxelChunkData(cx: number, cz: number, planes: TerrainPlanes, terrain: WorldAssetManifest['terrain'], patch: TerrainPatchBounds | null = null, seams = true): VoxelChunkData {
  const result: VoxelChunkData = { positions: [], normals: [], mapUvs: [], tileUvs: [], rock: [], indices: [] };
  const atlasWidth = 16 * 32, atlasHeight = Math.ceil(terrain.count / 16) * 32;
  const step = CELL / SUB, x0 = cx * CHUNK * SUB, z0 = cz * CHUNK * SUB;
  const column = (sx: number, sz: number) => voxelColumnHeight(planes.heights, sx, sz);
  // These samples are only taken on native cell edges, where both source
  // triangles have the same linear height, including across map wrap.
  const edgeHeight = (wx: number, wz: number) => {
    const x = Math.floor(wx / CELL), z = Math.floor(wz / CELL), u = wx / CELL - x, v = wz / CELL - z;
    const h = (dx: number, dz: number) => planes.heights[((z + dz) & 255) * SIDE + ((x + dx) & 255)]! * .5;
    return (h(0,0) * (1-u) + h(1,0) * u) * (1-v) + (h(0,1) * (1-u) + h(1,1) * u) * v;
  };
  for (let dz = 0; dz < CHUNK * SUB; dz++) for (let dx = 0; dx < CHUNK * SUB; dx++) {
    const sx = x0 + dx, sz = z0 + dz, x = sx >> 1, z = sz >> 1, at = z * SIDE + x;
    if (inTerrainPatch((sx + 0.5) * step, (sz + 0.5) * step, patch)) continue;
    if (steepCell(planes.heights, x, z)) {
      if (dx % SUB === 0 && dz % SUB === 0) appendSourceCell(result,cx,cz,x,z,planes,terrain,0);
      continue;
    }
    const tile = planes.types[at]!;
    if (tile >= terrain.count) throw new Error(`Source terrain tile ${tile} unavailable`);
    const group = terrain.uv_groups[(planes.angles[at]! >> 4) & 7]!;
    const uv = (u: number, v: number): [number, number] => {
      const a = group[0]!, b = group[1]!, c = group[2]!, d = group[3]!;
      const lerp = (i: number) => a[i]! * (1-u) * (1-v) + b[i]! * u * (1-v) + c[i]! * (1-u) * v + d[i]! * u * v;
      return [((tile % 16) * 32 + 0.5 + lerp(0) * 31) / atlasWidth,
        (Math.floor(tile / 16) * 32 + 0.5 + (1 - lerp(1)) * 31) / atlasHeight];
    };
    const u0 = (sx % SUB) / SUB, u1 = u0 + 1 / SUB, v0 = (sz % SUB) / SUB, v1 = v0 + 1 / SUB;
    const x1 = dx * step, z1 = dz * step, y = column(sx, sz);
    const emit = (points: number[][], normal: number[], tex: [number, number][]) => {
      const base = result.positions.length / 3;
      for (let i = 0; i < 4; i++) {
        result.positions.push(...points[i]!); result.normals.push(...normal); result.rock.push(normal[1] === 0 ? PROJECTED_ROCK : 0);
        result.mapUvs.push((x + 0.5) / SIDE, (z + 0.5) / SIDE); result.tileUvs.push(...tex[i]!);
      }
      result.indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
    };
    const a = uv(u0,v0), b = uv(u1,v0), c = uv(u0,v1), d = uv(u1,v1);
    emit([[x1,y,z1],[x1,y,z1+step],[x1+step,y,z1+step],[x1+step,y,z1]], [0,1,0], [a,c,d,b]);
    const sides: [number, number, number[], number[][], [number, number][]][] = [
      [-1,0,[-1,0,0],[[x1,y,z1+step],[x1,y,z1]], [c,a]],
      [1,0,[1,0,0],[[x1+step,y,z1],[x1+step,y,z1+step]], [b,d]],
      [0,-1,[0,0,-1],[[x1,y,z1],[x1+step,y,z1]], [a,b]],
      [0,1,[0,0,1],[[x1+step,y,z1+step],[x1,y,z1+step]], [d,c]],
    ];
    for (const [nx,nz,normal,edge,tex] of sides) {
      if (inTerrainPatch((sx + nx + 0.5) * step, (sz + nz + 0.5) * step, patch)) continue;
      if (steepCell(planes.heights, (sx + nx) >> 1, (sz + nz) >> 1)) {
        if (!seams) continue;
        const p = edge[0]!, q = edge[1]!;
        const hp = edgeHeight(cx * CHUNK * CELL + p[0]!, cz * CHUNK * CELL + p[2]!);
        const hq = edgeHeight(cx * CHUNK * CELL + q[0]!, cz * CHUNK * CELL + q[2]!);
        const a = tex[0]!, b = tex[1]!;
        const stitch = (v0: number[], v1: number[], h0: number, h1: number, t0: [number,number], t1: [number,number]) => {
          if (Math.abs(y-h0) + Math.abs(y-h1) < 1e-7) return;
          const top0 = [v0[0]!,y,v0[2]!], top1 = [v1[0]!,y,v1[2]!];
          const base0 = [v0[0]!,h0,v0[2]!], base1 = [v1[0]!,h1,v1[2]!];
          if (y-h0 + y-h1 >= 0) emit([top0,top1,base1,base0],normal,[t0,t1,t1,t0]);
          else emit([base1,base0,top0,top1],normal.map(n => -n),[t1,t0,t0,t1]);
        };
        // Split a crossing so neither triangle flips inside the seam.
        if ((y-hp) * (y-hq) < 0) {
          const t = (y-hp) / (hq-hp);
          const m = [p[0]! + (q[0]!-p[0]!) * t,y,p[2]! + (q[2]!-p[2]!) * t];
          const mt: [number,number] = [a[0] + (b[0]-a[0])*t,a[1] + (b[1]-a[1])*t];
          stitch(p,m,hp,y,a,mt); stitch(m,q,y,hq,mt,b);
        } else stitch(p,q,hp,hq,a,b);
        continue;
      }
      const below = column(sx + nx, sz + nz);
      if (below >= y) continue;
      const p = edge[0]!, q = edge[1]!;
      emit([p,q,[q[0]!,below,q[2]!],[p[0]!,below,p[2]!]], normal, [tex[0]!,tex[1]!,tex[1]!,tex[0]!]);
    }
  }
  return result;
}
