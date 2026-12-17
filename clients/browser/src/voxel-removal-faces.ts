import type { Cell, Volume } from './voxel-mesh';

export type VoxelBoundaryFaces = { positions: number[]; normals: number[] };

/** Expose only surviving native cells that border a removed occupied cell. */
export function removedBoundaryFaces(volume: Volume, cells: readonly Cell[]): VoxelBoundaryFaces {
  const [width, depth, height] = volume.dimensions as [number, number, number];
  const index = (x: number, y: number, z: number) => (z * depth + y) * width + x;
  const base = (x: number, y: number, z: number): boolean => {
    if (x < 0 || y < 0 || z < 0 || x >= width || y >= depth || z >= height) return false;
    const at = index(x, y, z);
    return volume.kind === 0 ? z < (volume.terrain_columns[y * width + x] ?? 0)
      : volume.kind === 1 && !!((volume.building_bytes[at >> 3] ?? 0) & (1 << (at & 7)));
  };
  const removed = cells.filter(cell => cell.kind === volume.kind && cell.slot === volume.slot && base(cell.x, cell.y, cell.z));
  const removedSet = new Set(removed.map(cell => index(cell.x, cell.y, cell.z)));
  const emitted = new Set<number>();
  const positions: number[] = [], normals: number[] = [];
  const directions = [[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]] as const;
  const size = volume.cell_size / 64;
  for (const cell of removed) {
    const removedIndex = index(cell.x, cell.y, cell.z);
    if (emitted.has(removedIndex)) continue;
    emitted.add(removedIndex);
    for (const [dx, dy, dz] of directions) {
      const x = cell.x + dx, y = cell.y + dy, z = cell.z + dz;
      if (!base(x, y, z) || removedSet.has(index(x, y, z))) continue;
      // Face of the surviving neighbor points back into the removed cell.
      const nx = -dx, ny = -dy, nz = -dz;
      const X = (volume.origin_x + x * volume.cell_size) / 64;
      const Y = (volume.origin_z + z * volume.cell_size) / 64;
      const Z = (volume.origin_y + y * volume.cell_size) / 64;
      let corners: number[][];
      if (nx) corners = [[X+(nx>0?size:0),Y,Z],[X+(nx>0?size:0),Y+size,Z],[X+(nx>0?size:0),Y+size,Z+size],[X+(nx>0?size:0),Y,Z+size]];
      else if (ny) corners = [[X,Y,Z+(ny>0?size:0)],[X+size,Y,Z+(ny>0?size:0)],[X+size,Y+size,Z+(ny>0?size:0)],[X,Y+size,Z+(ny>0?size:0)]];
      else corners = [[X,Y+(nz>0?size:0),Z],[X+size,Y+(nz>0?size:0),Z],[X+size,Y+(nz>0?size:0),Z+size],[X,Y+(nz>0?size:0),Z+size]];
      const reverse = nx < 0 || ny < 0 || nz > 0;
      for (const i of reverse ? [0,2,1,0,3,2] : [0,1,2,0,2,3]) {
        positions.push(...corners[i]!); normals.push(nx, nz, ny);
      }
    }
  }
  return { positions, normals };
}
