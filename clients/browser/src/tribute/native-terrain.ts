import { voxelFaces, type Cell, type Volume } from '../voxel-mesh';
import type { TerrainPlanes, WorldAssetManifest } from '../original-world-data';
import { EXCAVATED_ROCK, PROJECTED_ROCK, type VoxelChunkData } from './voxel-terrain';

type Face = { normal: number[]; min: number[]; max: number[]; tileX: number; tileZ: number };

/** Convert native exposed cells to textured quads, coalescing adjacent vertical runs. */
export function nativeTerrainData(volume: Volume, removed: Cell[], planes: TerrainPlanes,
  terrain: WorldAssetManifest['terrain'], faces?: { positions: number[]; normals: number[] }, excavated = false): VoxelChunkData | null {
  const step = volume.cell_size / 64;
  if ((volume.kind !== 0 && volume.kind !== 1) || !Number.isFinite(step) || step <= 0) return null;
  const { positions, normals } = faces ?? voxelFaces(volume, removed);
  const data: VoxelChunkData = { positions: [], normals: [], mapUvs: [], tileUvs: [], rock: [], indices: [] };
  const runs = new Map<string, Face[]>();
  const emit = (face: Face) => {
    const [nx, ny, nz] = face.normal as [number, number, number], [x0,y0,z0] = face.min as [number,number,number];
    const [x1,y1,z1] = face.max as [number,number,number];
    let points: number[][];
    if (ny > 0) points = [[x0,y1,z0],[x0,y1,z1],[x1,y1,z1],[x1,y1,z0]];
    else if (ny < 0) points = [[x0,y0,z0],[x1,y0,z0],[x1,y0,z1],[x0,y0,z1]];
    else if (nx < 0) points = [[x0,y1,z1],[x0,y1,z0],[x0,y0,z0],[x0,y0,z1]];
    else if (nx > 0) points = [[x1,y1,z0],[x1,y1,z1],[x1,y0,z1],[x1,y0,z0]];
    else if (nz < 0) points = [[x0,y1,z0],[x1,y1,z0],[x1,y0,z0],[x0,y0,z0]];
    else points = [[x1,y1,z1],[x0,y1,z1],[x0,y0,z1],[x1,y0,z1]];
    const ix = face.tileX & 255, iz = face.tileZ & 255, at = iz * 256 + ix;
    const tile = planes.types[at]!;
    if (tile >= terrain.count) throw new Error(`Source terrain tile ${tile} unavailable`);
    const group = terrain.uv_groups[(planes.angles[at]! >> 4) & 7]!;
    const base = data.positions.length / 3;
    const rock = excavated ? EXCAVATED_ROCK : volume.kind === 0 && ny < 1 ? PROJECTED_ROCK : 0;
    for (const p of points) {
      let u = (p[0]! - face.tileX * 4) / 4, v = (p[2]! - face.tileZ * 4) / 4;
      if (ny === 0) {
        // Project vertical faces back onto the source height-field tile. This retains
        // its facade/windows instead of stretching one edge texel down the wall.
        const height = (dx: number, dz: number) => planes.heights[((iz + dz) & 255) * 256 + ((ix + dx) & 255)]! * .5;
        const h00 = height(0,0), h10 = height(1,0), h01 = height(0,1), h11 = height(1,1);
        const gx = (h10 - h00) * (1-v) + (h11 - h01) * v;
        const gz = (h01 - h00) * (1-u) + (h11 - h10) * u;
        const surface = h00 * (1-u) * (1-v) + h10 * u * (1-v) + h01 * (1-u) * v + h11 * u * v;
        const magnitude = gx * gx + gz * gz;
        if (magnitude > .25) {
          const offset = (p[1]! - surface) / magnitude;
          u = Math.max(0, Math.min(1, u + gx * offset));
          v = Math.max(0, Math.min(1, v + gz * offset));
        } else {
          // Flat source tiles have no inverse slope; repeat their interior vertically.
          v = (p[1]! - Math.floor(y0 / 4) * 4) / 4;
        }
      }
      const lerp = (i: number) => group[0]![i]! * (1-u) * (1-v) + group[1]![i]! * u * (1-v) +
        group[2]![i]! * (1-u) * v + group[3]![i]! * u * v;
      data.positions.push(...p); data.normals.push(...face.normal); data.rock.push(rock);
      data.mapUvs.push((ix + 0.5) / 256, (iz + 0.5) / 256);
      data.tileUvs.push(((tile % 16) * 32 + 0.5 + lerp(0) * 31) / 512,
        (Math.floor(tile / 16) * 32 + 0.5 + (1 - lerp(1)) * 31) / (Math.ceil(terrain.count / 16) * 32));
    }
    data.indices.push(base,base+1,base+2,base,base+2,base+3);
  };
  for (let at = 0; at < positions.length; at += 18) {
    const normal = normals.slice(at, at + 3), min = [Infinity, Infinity, Infinity], max = [-Infinity, -Infinity, -Infinity];
    for (let v = 0; v < 6; v++) for (let axis = 0; axis < 3; axis++) {
      const value = positions[at + v * 3 + axis]!;
      min[axis] = Math.min(min[axis]!, value); max[axis] = Math.max(max[axis]!, value);
    }
    // Building cells may be smaller than a terrain cell or cross a tile edge.
    // Split at source tile boundaries so each quad retains its own source art.
    const spans = (lo: number, hi: number): [number,number][] => {
      if (lo === hi) return [[lo,hi]];
      const result: [number,number][] = [];
      while (lo < hi) { const next = Math.min(hi, (Math.floor(lo / 4) + 1) * 4); result.push([lo,next]); lo = next; }
      return result;
    };
    for (const [x0,x1] of spans(min[0]!,max[0]!)) for (const [z0,z1] of spans(min[2]!,max[2]!)) {
      const tileX = Math.floor(((x0+x1) / 2 - normal[0]! * 0.001) / 4);
      const tileZ = Math.floor(((z0+z1) / 2 - normal[2]! * 0.001) / 4);
      const face = { normal, min: [x0,min[1]!,z0], max: [x1,max[1]!,z1], tileX, tileZ };
      if (normal[1] !== 0) { emit(face); continue; }
      const key = `${normal.join(',')}:${x0},${x1},${z0},${z1}:${tileX},${tileZ}`;
      let list = runs.get(key); if (!list) { list = []; runs.set(key, list); } list.push(face);
    }
  }
  const emitRun = (face: Face) => {
    let bottom = face.min[1]!;
    while (bottom < face.max[1]!) {
      const top = Math.min(face.max[1]!, (Math.floor(bottom / 4) + 1) * 4);
      const min = [...face.min], max = [...face.max]; min[1] = bottom; max[1] = top;
      emit({ ...face, min, max }); bottom = top;
    }
  };
  for (const list of runs.values()) {
    list.sort((a,b) => a.min[1]! - b.min[1]!);
    let run = list[0]!;
    for (let i = 1; i < list.length; i++) {
      const face = list[i]!;
      if (face.min[1] === run.max[1]) run.max[1] = face.max[1]!;
      else { emitRun(run); run = face; }
    }
    emitRun(run);
  }
  return data;
}
