import * as THREE from 'three';
import type { Cell, Projection, Volume } from './voxel-mesh';
import { removedBoundaryFaces, type VoxelBoundaryFaces } from './voxel-removal-faces';

export type VoxelBounds = { minX: number; maxX: number; minZ: number; maxZ: number };
type VoxelIdentity = { kind: number; slot: number; stage?: number };
export const voxelVolumeKey = ({ kind, slot, stage }: VoxelIdentity): string => `${kind}:${slot}:${stage ?? 0}`;

export type DetachedCluster = VoxelIdentity & { sequence: string; revision: string; decision: 'ShedDetached' | 'Topple' | 'Collapse'; cells: (Cell & VoxelIdentity)[]; mass_microkg: string; com_um: number[]; inertia_diag: string[] };
export type VoxelDelta = { from_revision: string; to_revision: string; base_hash: string; content_hash: string; added_volumes: (Volume & VoxelIdentity)[]; removed_cells: (Cell & VoxelIdentity)[]; detached_clusters: DetachedCluster[] };

export type VoxelProjection = Omit<Projection, 'volumes' | 'removed'> & {
  world_generation: string; content_hash: string; base_hash: string;
  volumes: (Volume & VoxelIdentity)[]; removed: (Cell & VoxelIdentity)[]; detached_clusters?: DetachedCluster[]; delta?: VoxelDelta | null;
};
export type VoxelFaceColor = (slot: number, u: number, v: number) => THREE.Color | undefined;
export type VoxelTerrainFactory = (volume: Volume, removed: Cell[], faces: VoxelBoundaryFaces) => { geometry: THREE.BufferGeometry; material: THREE.Material } | null;

/** The native simulation supplies every occupied and removed cell. */
export class OriginalVoxels {
  readonly group = new THREE.Group();
  readonly replacedEntities = new Set<number>();
  terrainBounds: VoxelBounds | null = null;
  private revision = '';
  private lastClusterSequence = 0n;
  private readonly pendingClusters: DetachedCluster[] = [];
  private projection: VoxelProjection | null = null;
  private readonly removals = new Map<string, Cell[]>();
  private readonly chunkVolumes = new Map<string, Volume>();
  private readonly removedIndices = new Map<string, Set<number>>();
  private readonly meshes = new Map<string, { key: string; mesh: THREE.Mesh }>();
  private groundVisible = true;
  private eye: THREE.Vector3 | null = null;
  private readonly terrainFactory?: VoxelTerrainFactory;
  constructor(_colorForFace?: VoxelFaceColor, terrainFactory?: VoxelTerrainFactory) {
    this.terrainFactory = terrainFactory;
  }

  private buildInterior(volume: Volume, removed: Cell[]): THREE.Mesh | null {
    let faces: VoxelBoundaryFaces;
    if (volume.kind === 3) {
      // The shared cavity mesher expects columns filled upward from the grid
      // origin. Reflect roof columns and their cavity faces to use it.
      const depth = volume.dimensions[2]!;
      const mirrored = { ...volume, kind: 0, origin_z: 0,
        terrain_columns: volume.terrain_columns.map(bottom => depth - bottom) };
      const cells = removed.map(cell => ({ ...cell, kind: 0, z: depth - 1 - cell.z }));
      faces = removedBoundaryFaces(mirrored, cells);
      const top = (volume.origin_z + depth * volume.cell_size) / 64;
      for (let i = 1; i < faces.positions.length; i += 3) {
        faces.positions[i] = top - faces.positions[i]!;
        faces.normals[i] = -faces.normals[i]!;
      }
      for (let i = 0; i < faces.positions.length; i += 9) {
        for (let axis = 0; axis < 3; axis++) {
          const b = i + 3 + axis, c = i + 6 + axis;
          [faces.positions[b], faces.positions[c]] = [faces.positions[c]!, faces.positions[b]!];
        }
      }
    } else {
      const kind = volume.kind === 2 || volume.kind === 0 ? 0 : 1;
      faces = removedBoundaryFaces({ ...volume, kind }, removed.map(cell => ({ ...cell, kind })));
    }
    if (volume.kind === 2 || volume.kind === 3) this.appendChunkBoundaryFaces(volume, removed, faces);
    if (!faces.positions.length) return null;
    const adapted = this.terrainFactory?.(volume, removed, faces);
    return adapted ? new THREE.Mesh(adapted.geometry, adapted.material) : null;
  }

  private appendChunkBoundaryFaces(volume: Volume, removed: Cell[], faces: VoxelBoundaryFaces): void {
    const [width, depth] = volume.dimensions as [number, number];
    const size = volume.cell_size / 64;
    const cx = volume.slot & 15, cz = volume.slot >> 4;
    const ceiling = volume.kind === 3;
    for (const cell of removed) {
      const top = volume.terrain_columns[cell.y * width + cell.x];
      if (top === undefined || (ceiling ? cell.z < top : cell.z >= top)) continue;
      for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]] as const) {
        const x = cell.x + dx, z = cell.y + dz;
        if (x >= 0 && x < width && z >= 0 && z < depth) continue;
        const slot = (((cz + dz) & 15) << 4) | ((cx + dx) & 15);
        const id = voxelVolumeKey({ kind: volume.kind, slot });
        const neighbor = this.chunkVolumes.get(id);
        if (!neighbor) continue;
        const nx = (x + width) % width, nz = (z + depth) % depth;
        const column = neighbor.terrain_columns[nz * width + nx];
        if (column === undefined || (ceiling ? cell.z < column : cell.z >= column) ||
            this.removedIndices.get(id)?.has((cell.z * depth + nz) * width + nx)) continue;
        const worldX = volume.origin_x / 64 + cell.x * size;
        const worldZ = volume.origin_y / 64 + cell.y * size;
        const low = volume.origin_z / 64 + cell.z * size, high = low + size;
        let corners: number[][];
        if (dx) {
          const edge = worldX + (dx > 0 ? size : 0);
          corners = [[edge, low, worldZ], [edge, high, worldZ],
            [edge, high, worldZ + size], [edge, low, worldZ + size]];
        } else {
          const edge = worldZ + (dz > 0 ? size : 0);
          corners = [[worldX, low, edge], [worldX + size, low, edge],
            [worldX + size, high, edge], [worldX, high, edge]];
        }
        for (const i of dx > 0 || dz > 0 ? [0, 2, 1, 0, 3, 2] : [0, 1, 2, 0, 2, 3]) {
          faces.positions.push(...corners[i]!);
          faces.normals.push(-dx, 0, -dz);
        }
      }
    }
  }

  private removeMesh(id: string): void {
    const existing = this.meshes.get(id);
    if (!existing) return;
    this.group.remove(existing.mesh);
    existing.mesh.geometry.dispose();
    this.meshes.delete(id);
  }

  setGroundVisible(visible: boolean): void {
    this.groundVisible = visible;
    for (const [id, entry] of this.meshes) if (id.startsWith('0:') || id.startsWith('2:') || id.startsWith('3:')) entry.mesh.visible = visible;
  }

  /** Place each volume at the map-period copy nearest the current camera. */
  wrapTo(eye: THREE.Vector3): void {
    if (!this.eye) this.eye = new THREE.Vector3();
    this.eye.copy(eye);
    for (const volume of this.projection?.volumes ?? []) {
      const mesh = this.meshes.get(voxelVolumeKey(volume))?.mesh;
      if (!mesh) continue;
      const centerX = (volume.origin_x + volume.dimensions[0]! * volume.cell_size / 2) / 64;
      const centerZ = (volume.origin_y + volume.dimensions[1]! * volume.cell_size / 2) / 64;
      mesh.position.set(Math.round((eye.x - centerX) / 1024) * 1024, 0,
                        Math.round((eye.z - centerZ) / 1024) * 1024);
    }
  }

  /** Reapply current source terrain art after the source planes change. */
  refreshTerrain(): void {
    if (!this.projection) return;
    for (const volume of this.projection.volumes) {
      const id = voxelVolumeKey(volume);
      const existing = this.meshes.get(id);
      if (!existing) continue;
      const mesh = this.buildInterior(volume, this.removals.get(id) ?? []);
      this.removeMesh(id);
      if (!mesh) continue;
      this.group.add(mesh);
      this.meshes.set(id, { key: existing.key, mesh });
      if (volume.kind === 0 || volume.kind === 2 || volume.kind === 3) mesh.visible = this.groundVisible;
    }
    if (this.eye) this.wrapTo(this.eye);
  }

  /** Consume the newly published debris handoffs once, in sequence order. */
  takeDetachedClusters(): DetachedCluster[] { return this.pendingClusters.splice(0); }

  /** Apply a contiguous decoded MVD2 delta to an already loaded snapshot. */
  applyDelta(delta: VoxelDelta): void {
    const current = this.projection;
    if (!current || current.revision !== delta.from_revision) throw new Error('voxel delta cursor mismatch');
    this.apply({ ...current, revision: delta.to_revision, base_hash: delta.base_hash,
      content_hash: delta.content_hash, volumes: [...current.volumes, ...delta.added_volumes],
      removed: [...current.removed, ...delta.removed_cells], detached_clusters: delta.detached_clusters, delta: null });
  }

  apply(projection: VoxelProjection): void {
    if (projection.delta && this.projection?.world_generation === projection.world_generation &&
        this.projection.revision === projection.delta.from_revision) {
      this.applyDelta(projection.delta);
      return;
    }
    const revision = `${projection.world_generation}:${projection.revision}:${projection.content_hash}`;
    if (revision === this.revision) return;
    if (this.projection && this.projection.world_generation !== projection.world_generation) {
      this.lastClusterSequence = 0n;
      this.pendingClusters.length = 0;
    }
    for (const cluster of projection.detached_clusters ?? []) {
      const sequence = BigInt(cluster.sequence);
      if (sequence > this.lastClusterSequence) {
        this.pendingClusters.push(cluster);
        if (this.pendingClusters.length > 256) this.pendingClusters.shift();
        this.lastClusterSequence = sequence;
      }
    }
    this.projection = projection;
    this.terrainBounds = null;
    this.replacedEntities.clear();
    const active = new Set<string>();
    this.removals.clear();
    for (const cell of projection.removed) {
      const id = voxelVolumeKey(cell);
      let cells = this.removals.get(id);
      if (!cells) this.removals.set(id, cells = []);
      cells.push(cell);
    }
    this.chunkVolumes.clear();
    this.removedIndices.clear();
    for (const volume of projection.volumes) {
      if (volume.kind !== 2 && volume.kind !== 3) continue;
      const id = voxelVolumeKey(volume);
      this.chunkVolumes.set(id, volume);
      const [width, depth] = volume.dimensions as [number, number];
      this.removedIndices.set(id, new Set(this.removals.get(id)?.map(cell => (cell.z * depth + cell.y) * width + cell.x)));
    }
    for (const volume of projection.volumes) {
      const id = voxelVolumeKey(volume);
      const removed = this.removals.get(id);
      if (!removed?.length) continue;
      active.add(id);
      const neighborEdits = volume.kind === 2 || volume.kind === 3
        ? [[1, 0], [-1, 0], [0, 1], [0, -1]].map(([dx, dz]) => {
            const x = ((volume.slot & 15) + dx!) & 15, z = ((volume.slot >> 4) + dz!) & 15;
            return this.removals.get(voxelVolumeKey({ kind: volume.kind, slot: z * 16 + x }));
          })
        : [];
      const key = `${projection.world_generation}:${projection.base_hash}:${JSON.stringify([removed, neighborEdits])}`;
      if (this.meshes.get(id)?.key === key) continue;
      const mesh = this.buildInterior(volume, removed);
      this.removeMesh(id);
      if (!mesh) continue;
      this.group.add(mesh);
      this.meshes.set(id, { key, mesh });
      if (volume.kind === 0 || volume.kind === 2 || volume.kind === 3) mesh.visible = this.groundVisible;
    }
    for (const id of this.meshes.keys()) if (!active.has(id)) this.removeMesh(id);
    if (this.eye) this.wrapTo(this.eye);
    this.revision = revision;
  }

  clear(): void {
    for (const id of this.meshes.keys()) this.removeMesh(id);
    this.replacedEntities.clear();
    this.projection = null;
    this.removals.clear();
    this.chunkVolumes.clear();
    this.removedIndices.clear();
    this.terrainBounds = null;
    this.revision = '';
    this.lastClusterSequence = 0n;
    this.pendingClusters.length = 0;
  }

  dispose(): void { this.clear(); }
}
