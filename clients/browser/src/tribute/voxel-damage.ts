import type { TerrainPlanes } from '../original-world-data';
import { voxelVolumeKey, type VoxelProjection } from '../original-voxels';

export const DAMAGE_GRID = 256;
export const DAMAGE_CHUNK_SIZE = 64;
export const DAMAGE_CHUNKS_PER_SIDE = 16;
export const CEILING_MASK_OFFSET = DAMAGE_CHUNKS_PER_SIDE ** 2;
const PIXEL = DAMAGE_CHUNK_SIZE / DAMAGE_GRID;

export interface VoxelDamageMask { data: Uint8Array; centerX: number; centerZ: number; worldSize: number }
type Region = { x: number; z: number; size: number; ceiling: boolean };

function surfaceRegions(projection: VoxelProjection | null, planes: TerrainPlanes): Region[] {
  if (!projection) return [];
  const volumes = new Map(projection.volumes.map(volume => [voxelVolumeKey(volume), volume]));
  const sample = (plane: Uint8Array, x: number, z: number) => {
    const gx = Math.floor(x / 4), gz = Math.floor(z / 4);
    const u = x / 4 - gx, v = z / 4 - gz;
    const at = (dx: number, dz: number) => plane[((gz + dz) & 255) * 256 + ((gx + dx) & 255)]! * .5;
    const a = at(0, 0), b = at(1, 0), c = at(0, 1), d = at(1, 1);
    return ((gx + gz) & 1) === 0
      ? (u <= v ? a + v * (c - a) + u * (d - c) : a + v * (d - b) + u * (b - a))
      : (u + v <= 1 ? a + u * (b - a) + v * (c - a) : d + (1 - u) * (c - d) + (1 - v) * (b - d));
  };
  const regions: Region[] = [];
  for (const cell of projection.removed) {
    const volume = volumes.get(voxelVolumeKey(cell));
    if (!volume) continue;
    const [width, depth, height] = volume.dimensions as [number, number, number];
    if (cell.x < 0 || cell.x >= width || cell.y < 0 || cell.y >= depth || cell.z < 0 || cell.z >= height) continue;
    const size = volume.cell_size / 64;
    if (!Number.isFinite(size) || size <= 0) continue;
    const x = (volume.origin_x + cell.x * volume.cell_size) / 64;
    const z = (volume.origin_y + cell.y * volume.cell_size) / 64;
    const ceiling = volume.kind === 3;
    if (volume.kind === 2 || ceiling) {
      const boundary = volume.terrain_columns?.[cell.y * width + cell.x];
      if (boundary === undefined || cell.z !== boundary - (ceiling ? 0 : 1)) continue;
    }
    const low = (volume.origin_z + cell.z * volume.cell_size) / 64;
    const surface = sample(ceiling ? planes.secondary : planes.heights, x + size / 2, z + size / 2);
    // Legacy shell and BUILD facades differ from the collision geometry.
    const tolerance = volume.kind === 2 || ceiling ? Math.max(PIXEL, size * 2) : Math.max(4, size * 2);
    if (surface >= low - tolerance && surface <= low + size + tolerance) {
      regions.push({ x, z, size, ceiling });
    }
  }
  return regions;
}

function newMask(x: number, z: number): VoxelDamageMask {
  return { data: new Uint8Array(DAMAGE_GRID ** 2), centerX: x + DAMAGE_CHUNK_SIZE / 2,
    centerZ: z + DAMAGE_CHUNK_SIZE / 2, worldSize: DAMAGE_CHUNK_SIZE };
}

function paint(mask: VoxelDamageMask, originX: number, originZ: number, { x, z, size }: Region): void {
  const x0 = Math.max(0, Math.floor((x - originX) / PIXEL));
  const x1 = Math.min(DAMAGE_GRID, Math.ceil((x + size - originX) / PIXEL));
  const z0 = Math.max(0, Math.floor((z - originZ) / PIXEL));
  const z1 = Math.min(DAMAGE_GRID, Math.ceil((z + size - originZ) / PIXEL));
  if (x0 >= x1 || z0 >= z1) return;
  for (let row = z0; row < z1; row++) mask.data.fill(255, row * DAMAGE_GRID + x0, row * DAMAGE_GRID + x1);
}

/** Rasterize each affected 16×16-tile chunk at a fixed quarter-unit resolution. */
export function voxelDamageMasks(projection: VoxelProjection | null, planes: TerrainPlanes): Map<number, VoxelDamageMask> {
  const masks = new Map<number, VoxelDamageMask>();
  for (const region of surfaceRegions(projection, planes)) {
    const { x, z, size, ceiling } = region;
    for (let cz = Math.floor(z / DAMAGE_CHUNK_SIZE); cz < Math.ceil((z + size) / DAMAGE_CHUNK_SIZE); cz++) {
      for (let cx = Math.floor(x / DAMAGE_CHUNK_SIZE); cx < Math.ceil((x + size) / DAMAGE_CHUNK_SIZE); cx++) {
        const wrappedX = cx & (DAMAGE_CHUNKS_PER_SIDE - 1);
        const wrappedZ = cz & (DAMAGE_CHUNKS_PER_SIDE - 1);
        const key = wrappedZ * DAMAGE_CHUNKS_PER_SIDE + wrappedX + (ceiling ? CEILING_MASK_OFFSET : 0);
        let mask = masks.get(key);
        if (!mask) {
          mask = newMask(wrappedX * DAMAGE_CHUNK_SIZE, wrappedZ * DAMAGE_CHUNK_SIZE);
          masks.set(key, mask);
        }
        paint(mask, cx * DAMAGE_CHUNK_SIZE, cz * DAMAGE_CHUNK_SIZE, region);
      }
    }
  }
  return masks;
}

/** A fixed-size sample around the first surface edit for terrain diagnostics. */
export function voxelDamageMask(projection: VoxelProjection | null, planes: TerrainPlanes): VoxelDamageMask {
  const regions = surfaceRegions(projection, planes);
  const first = regions[0];
  if (!first) return newMask(-DAMAGE_CHUNK_SIZE / 2, -DAMAGE_CHUNK_SIZE / 2);
  const x = Math.floor(first.x / PIXEL) * PIXEL - PIXEL;
  const z = Math.floor(first.z / PIXEL) * PIXEL - PIXEL;
  const mask = newMask(x, z);
  const near = (point: number, anchor: number) => point - Math.round((point - anchor) / 1024) * 1024;
  for (const region of regions) {
    paint(mask, x, z, { ...region, x: near(region.x, first.x), z: near(region.z, first.z) });
  }
  return mask;
}


// A persistent char layer for excavated surfaces. Multiplication preserves the
// repaint's rock grains and the fresh impact glow can still decay over it.
export const craterCharGlsl = `
  vec3 craterChar(vec3 albedo, float strata, float grain) {
    return albedo * mix(vec3(.32, .29, .31), vec3(.62, .55, .53),
      clamp(.56 + .26 * strata + .16 * grain, 0., 1.));
  }
`;
