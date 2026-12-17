import * as THREE from 'three';
import { containsPart, marbleHash, type Design, type Part, type Surface } from './recipe';

export const cellSize = .30;
const chunkSize = 12;
const nx = 64, ny = 50, nz = 32;
const layer = nx * nz;
const volume = layer * ny;
const chunkColumns = Math.ceil(nx / chunkSize), chunkRows = Math.ceil(nz / chunkSize);
const surfaces: Surface[] = ['stone', 'trim', 'roof', 'iron', 'cloth', 'gold', 'glass'];
const capacity = 1450;

const faces = [
  { normal: [1, 0, 0], corners: [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]] },
  { normal: [-1, 0, 0], corners: [[0, 0, 1], [0, 1, 1], [0, 1, 0], [0, 0, 0]] },
  { normal: [0, 1, 0], corners: [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]] },
  { normal: [0, -1, 0], corners: [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]] },
  { normal: [0, 0, 1], corners: [[1, 0, 1], [1, 1, 1], [0, 1, 1], [0, 0, 1]] },
  { normal: [0, 0, -1], corners: [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]] },
] as const;

const index = (x: number, y: number, z: number) => x + z * nx + y * layer;
const inGrid = (x: number, y: number, z: number) => x >= 0 && x < nx && y >= 0 && y < ny && z >= 0 && z < nz;
const originX = -nx * cellSize / 2, originZ = -nz * cellSize / 2;
const worldX = (x: number) => originX + (x + .5) * cellSize;
const worldY = (y: number) => (y + .5) * cellSize;
const worldZ = (z: number) => originZ + (z + .5) * cellSize;

function bounds(part: Part): [number, number, number, number, number, number] {
  const { shape } = part;
  if (shape.kind === 'box') {
    const [x, y, z] = shape.center, [w, h, d] = shape.size;
    return [x - w / 2, x + w / 2, y - h / 2, y + h / 2, z - d / 2, z + d / 2];
  }
  if (shape.kind === 'section') {
    const [x, y, z] = shape.center, r = Math.max(shape.top, shape.bottom);
    return [x - r, x + r, y - shape.height / 2, y + shape.height / 2, z - r, z + r];
  }
  if (shape.kind === 'gate')
    return [-shape.width / 2, shape.width / 2, 0, shape.height, -shape.depth / 2, shape.depth / 2];
  return [-shape.outer, shape.outer, shape.spring, shape.spring + shape.outer, shape.z - shape.depth / 2, shape.z + shape.depth / 2];
}

function voxelize(parts: readonly Part[]): Uint8Array {
  const cells = new Uint8Array(volume);
  for (const part of parts) {
    // Thin decorative veneer receives a single visible block layer.
    const source = part.shape;
    const sample = source.kind === 'box' && source.size.some(size => size < cellSize)
      ? { ...part, shape: { ...source, size: source.size.map(size => Math.max(size, cellSize + .00001)) as [number, number, number] } }
      : part;
    const [x0, x1, y0, y1, z0, z1] = bounds(sample);
    const material = surfaces.indexOf(part.surface) + 1;
    for (let y = Math.max(0, Math.floor(y0 / cellSize)); y < Math.min(ny, Math.ceil(y1 / cellSize)); y++)
      for (let z = Math.max(0, Math.floor((z0 - originZ) / cellSize)); z < Math.min(nz, Math.ceil((z1 - originZ) / cellSize)); z++)
        for (let x = Math.max(0, Math.floor((x0 - originX) / cellSize)); x < Math.min(nx, Math.ceil((x1 - originX) / cellSize)); x++)
          if (containsPart(sample, worldX(x), worldY(y), worldZ(z))) cells[index(x, y, z)] = material;
  }
  return cells;
}

interface Fragment {
  x: number; y: number; z: number; vx: number; vy: number; vz: number;
  angle: number; spin: number; size: number; life: number; color: THREE.Color;
}
interface Detached { x: number; y: number; z: number; material: number }

export class VoxelGatehouse {
  readonly root = new THREE.Group();
  readonly structure = new THREE.Group();
  readonly debris = new THREE.InstancedMesh(
    new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial({ roughness: .93 }), capacity);
  readonly totalCells: number;
  readonly stats = { removed: 0, detached: 0, rebuiltChunks: 0, impactMs: 0 };
  private readonly original: Uint8Array;
  private readonly cells: Uint8Array;
  private readonly chunks = new Map<number, THREE.Mesh>();
  private readonly fragments: Fragment[] = [];
  private readonly palette: THREE.Color[];
  private readonly marker = new THREE.Object3D();
  private readonly material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: .88 });
  private readonly visited = new Uint8Array(volume);
  private readonly queue = new Uint32Array(volume);
  private readonly dirty = new Set<number>();

  constructor(parts: readonly Part[], design: Design) {
    this.cells = voxelize(parts);
    // Center sampling may leave an isolated decorative cell at a rounded edge.
    this.markSupported();
    for (let i = 0; i < volume; i++) if (!this.visited[i]) this.cells[i] = 0;
    this.original = this.cells.slice();
    this.totalCells = this.cells.reduce((total, material) => total + Number(material !== 0), 0);
    this.palette = [new THREE.Color(), ...surfaces.map(surface => new THREE.Color(design.colors[surface]))];
    this.material.onBeforeCompile = shader => {
      shader.vertexShader = 'attribute float litCell; varying float glowCell;\n' +
        shader.vertexShader.replace('#include <begin_vertex>', '#include <begin_vertex>\nglowCell=litCell;');
      shader.fragmentShader = 'varying float glowCell;\n' +
        shader.fragmentShader.replace('#include <emissivemap_fragment>', '#include <emissivemap_fragment>\ntotalEmissiveRadiance+=glowCell*vColor.rgb*2.1;');
    };
    this.material.customProgramCacheKey = () => 'gatehouse/voxel-glass';
    this.debris.count = 0;
    this.debris.frustumCulled = false;
    this.debris.receiveShadow = true;
    this.debris.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.root.add(this.structure, this.debris);
    this.markAllChunks();
    this.rebuild();
  }

  get fragmentsInView(): number { return this.debris.count; }

  private markAllChunks(): void {
    for (let i = 0; i < chunkColumns * chunkRows * Math.ceil(ny / chunkSize); i++) this.dirty.add(i);
  }

  private markChunk(x: number, y: number, z: number): void {
    if (inGrid(x, y, z)) this.dirty.add(Math.floor(x / chunkSize) + chunkColumns *
      (Math.floor(z / chunkSize) + chunkRows * Math.floor(y / chunkSize)));
  }

  private rebuild(): number {
    const affected = this.dirty.size;
    for (const chunk of this.dirty) {
      const x0 = (chunk % chunkColumns) * chunkSize;
      const z0 = (Math.floor(chunk / chunkColumns) % chunkRows) * chunkSize;
      const y0 = Math.floor(chunk / (chunkColumns * chunkRows)) * chunkSize;
      const positions: number[] = [], normals: number[] = [], colors: number[] = [], glow: number[] = [], indices: number[] = [];
      for (let y = y0; y < Math.min(y0 + chunkSize, ny); y++)
        for (let z = z0; z < Math.min(z0 + chunkSize, nz); z++)
          for (let x = x0; x < Math.min(x0 + chunkSize, nx); x++) {
            const material = this.cells[index(x, y, z)]!;
            if (!material) continue;
            const color = this.palette[material]!;
            const tint = .74 + .39 * marbleHash(x, y, z);
            for (const { normal, corners } of faces) {
              const [dx, dy, dz] = normal;
              if (inGrid(x + dx, y + dy, z + dz) && this.cells[index(x + dx, y + dy, z + dz)]) continue;
              const first = positions.length / 3;
              for (const [a, b, c] of corners) {
                positions.push(originX + (x + a) * cellSize, (y + b) * cellSize, originZ + (z + c) * cellSize);
                normals.push(dx, dy, dz);
                const m = tint * (.84 + .16 * marbleHash(x + a * 11, y + b * 7, z + c * 3));
                colors.push(color.r * m, color.g * m, color.b * m);
                glow.push(material === 7 ? 1 : 0);
              }
              indices.push(first, first + 1, first + 2, first, first + 2, first + 3);
            }
          }
      const previous = this.chunks.get(chunk);
      if (previous) {
        previous.removeFromParent();
        previous.geometry.dispose();
        this.chunks.delete(chunk);
      }
      if (!positions.length) continue;
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
      geometry.setAttribute('normal', new THREE.Float32BufferAttribute(normals, 3));
      geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
      geometry.setAttribute('litCell', new THREE.Float32BufferAttribute(glow, 1));
      geometry.setIndex(indices);
      geometry.computeBoundingSphere();
      const mesh = new THREE.Mesh(geometry, this.material);
      mesh.castShadow = mesh.receiveShadow = true;
      this.structure.add(mesh);
      this.chunks.set(chunk, mesh);
    }
    this.dirty.clear();
    return affected;
  }

  private markSupported(): void {
    this.visited.fill(0);
    let tail = 0;
    const enqueue = (id: number) => {
      if (this.cells[id] && !this.visited[id]) { this.visited[id] = 1; this.queue[tail++] = id; }
    };
    for (let i = 0; i < layer; i++) enqueue(i);
    for (let head = 0; head < tail; head++) {
      const id = this.queue[head]!;
      const x = id % nx, z = Math.floor(id / nx) % nz, y = Math.floor(id / layer);
      if (x > 0) enqueue(id - 1);
      if (x + 1 < nx) enqueue(id + 1);
      if (z > 0) enqueue(id - nx);
      if (z + 1 < nz) enqueue(id + nx);
      if (y > 0) enqueue(id - layer);
      if (y + 1 < ny) enqueue(id + layer);
    }
  }

  impact(point: THREE.Vector3, radius = 2.15): void {
    const start = performance.now(), changed: Detached[] = [];
    const remove = (x: number, y: number, z: number, id: number) => {
      const material = this.cells[id]!;
      if (!material) return;
      this.cells[id] = 0;
      this.markChunk(x, y, z);
      for (const { normal: [dx, dy, dz] } of faces) this.markChunk(x + dx, y + dy, z + dz);
      changed.push({ x, y, z, material });
    };
    for (let y = 0; y < ny; y++) for (let z = 0; z < nz; z++) for (let x = 0; x < nx; x++) {
      const dx = worldX(x) - point.x, dy = worldY(y) - point.y, dz = worldZ(z) - point.z;
      if (dx * dx + dy * dy + dz * dz < radius * radius * (.87 + .24 * marbleHash(x, y, z)))
        remove(x, y, z, index(x, y, z));
    }
    const direct = changed.length;
    if (!direct) return;
    this.markSupported();
    for (let id = 0; id < volume; id++) if (this.cells[id] && !this.visited[id])
      remove(id % nx, Math.floor(id / layer), Math.floor(id / nx) % nz, id);
    this.stats.removed += changed.length;
    this.stats.detached += changed.length - direct;
    const free = capacity - this.fragments.length;
    for (let i = 0, n = Math.min(free, changed.length); i < n; i++) {
      const item = changed[Math.floor(i * changed.length / n)]!;
      const { x, y, z, material } = item;
      const px = worldX(x), py = worldY(y), pz = worldZ(z);
      const noise = marbleHash(x, y, z), force = i < direct * n / changed.length ? 1 : .36;
      this.fragments.push({
        x: px, y: py, z: pz, vx: (px - point.x) * 2.6 * force + (noise - .5) * 1.4,
        vy: (py - point.y) * 2.1 * force + 1.6 * force, vz: (pz - point.z) * 2.6 * force + (noise - .5) * 1.4,
        angle: noise * Math.PI, spin: (noise - .5) * 12,
        size: cellSize * (.74 + .23 * noise), life: 4.4 + noise * 1.5,
        color: this.palette[material]!.clone().multiplyScalar(.72 + .42 * noise),
      });
    }
    this.stats.rebuiltChunks = this.rebuild();
    this.stats.impactMs = performance.now() - start;
  }

  step(dt: number): void {
    let count = 0;
    for (const fragment of this.fragments) {
      fragment.life -= dt;
      if (fragment.life <= 0) continue;
      this.fragments[count++] = fragment;
      fragment.vy -= 9.81 * dt;
      fragment.x += fragment.vx * dt;
      fragment.y += fragment.vy * dt;
      fragment.z += fragment.vz * dt;
      fragment.angle += fragment.spin * dt;
      const floor = fragment.size * .68;
      if (fragment.y < floor) {
        fragment.y = floor;
        fragment.vy = Math.abs(fragment.vy) > 1 ? Math.abs(fragment.vy) * .27 : 0;
        fragment.vx *= .71; fragment.vz *= .71; fragment.spin *= .69;
      }
    }
    this.fragments.length = count;
  }

  uploadDebris(): void {
    for (let i = 0; i < this.fragments.length; i++) {
      const f = this.fragments[i]!;
      this.marker.position.set(f.x, f.y, f.z);
      this.marker.rotation.set(f.angle, f.angle * .73, f.angle * .5);
      this.marker.scale.setScalar(f.size * Math.min(f.life * 1.6, 1));
      this.marker.updateMatrix();
      this.debris.setMatrixAt(i, this.marker.matrix);
      this.debris.setColorAt(i, f.color);
    }
    this.debris.count = this.fragments.length;
    if (this.debris.count) {
      this.debris.instanceMatrix.needsUpdate = true;
      if (this.debris.instanceColor) this.debris.instanceColor.needsUpdate = true;
    }
  }

  reset(): void {
    if (!this.stats.removed) return;
    this.cells.set(this.original);
    this.fragments.length = this.debris.count = 0;
    this.stats.removed = this.stats.detached = this.stats.rebuiltChunks = this.stats.impactMs = 0;
    this.markAllChunks();
    this.rebuild();
  }

  dispose(): void {
    for (const mesh of this.chunks.values()) mesh.geometry.dispose();
    this.material.dispose();
    this.debris.geometry.dispose();
    (this.debris.material as THREE.Material).dispose();
    this.debris.dispose();
    this.root.removeFromParent();
  }
}
