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

/** Native steep cells keep their source triangles and full texture projection. */
function appendSourceCell(data: VoxelChunkData, cx: number, cz: number, x: number, z: number,
  planes: TerrainPlanes, terrain: WorldAssetManifest['terrain'], rock: number): void {
  const at = (z & 255) * SIDE + (x & 255), tile = planes.types[at]!, group = terrain.uv_groups[(planes.angles[at]! >> 4) & 7]!;
  if (tile >= terrain.count) throw new Error(`Source terrain tile ${tile} unavailable`);
  const corners = [[x,z],[x+1,z],[x,z+1],[x+1,z+1]].map(([px,pz]) => [
    (px! - cx * CHUNK) * CELL, planes.heights[(pz! & 255) * SIDE + (px! & 255)]! * .5,
    (pz! - cz * CHUNK) * CELL]);
  const order = ((x + z) & 1) === 0 ? [0,2,3,0,3,1] : [0,2,1,1,2,3];
  for (let i = 0; i < 6; i += 3) {
    const a = corners[order[i]!]!, b = corners[order[i+1]!]!, c = corners[order[i+2]!]!;
    const ab = b.map((v,j) => v - a[j]!), ac = c.map((v,j) => v - a[j]!);
    let nx = ab[1]! * ac[2]! - ab[2]! * ac[1]!, ny = ab[2]! * ac[0]! - ab[0]! * ac[2]!, nz = ab[0]! * ac[1]! - ab[1]! * ac[0]!;
    const inv = 1 / Math.hypot(nx,ny,nz); nx *= inv; ny *= inv; nz *= inv;
    const base = data.positions.length / 3;
    for (let j = 0; j < 3; j++) {
      const k = order[i+j]!, tc = group[k]!;
      data.positions.push(...corners[k]!); data.normals.push(nx,ny,nz); data.rock.push(rock);
      data.mapUvs.push(((x & 255) + .5) / SIDE, ((z & 255) + .5) / SIDE);
      data.tileUvs.push(((tile % 16) * 32 + .5 + tc[0]! * 31) / 512,
        (Math.floor(tile / 16) * 32 + .5 + (1 - tc[1]!) * 31) / (Math.ceil(terrain.count / 16) * 32));
    }
    data.indices.push(base,base+1,base+2);
  }
}

function steepCell(heights: Uint8Array, x: number, z: number): boolean {
  const a = heights[(z & 255) * SIDE + (x & 255)]!, b = heights[(z & 255) * SIDE + ((x+1) & 255)]!;
  const c = heights[((z+1) & 255) * SIDE + (x & 255)]!, d = heights[((z+1) & 255) * SIDE + ((x+1) & 255)]!;
  return Math.max(a,b,c,d) - Math.min(a,b,c,d) >= 6;
}

export function sourceChunkData(cx: number, cz: number, planes: TerrainPlanes,
  terrain: WorldAssetManifest['terrain'], patch: TerrainPatchBounds | null = null, rock = 0): VoxelChunkData {
  const result: VoxelChunkData = { positions: [], normals: [], mapUvs: [], tileUvs: [], rock: [], indices: [] };
  for (let dz = 0; dz < CHUNK; dz++) for (let dx = 0; dx < CHUNK; dx++) {
    const x = cx * CHUNK + dx, z = cz * CHUNK + dz;
    if (!inTerrainPatch(x * CELL + 2, z * CELL + 2, patch)) appendSourceCell(result,cx,cz,x,z,planes,terrain,rock);
  }
  return result;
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
