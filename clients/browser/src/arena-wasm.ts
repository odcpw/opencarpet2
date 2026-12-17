/** The arena module is freestanding wasm32 with no host imports. */
export interface ArenaExports extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  arena_alloc(len: number): number;
  arena_free(ptr: number, len: number): void;
  arena_create(seedLo: number, seedHi: number, coop: number, humans: number, wingmen: number, rivals: number, biome: number, tier: number): number;
  arena_start_voyage(handle: number, id: number, ptr: number, len: number): number;
  arena_load_terrain(handle: number, ptr: number, len: number): number;
  arena_height_samples_per_unit(): number;
  arena_cave_clearance(): number;
  arena_load_policy(handle: number, personality: number, ptr: number, len: number): number;
  arena_set_human_cmd(handle: number, slot: number, ptr: number): number;
  arena_set_smart_ping(handle: number, order: number, x: number, y: number): number;
  arena_step(handle: number): number;
  arena_terrain_len(handle: number): number;
  arena_terrain_copy(handle: number, ptr: number, cap: number): number;
  arena_snapshot_json(handle: number, viewer: number, ptr: number, cap: number): number;
  arena_destroy(handle: number): void;
}

export const ARENA_WORLD_SIZE = 256;
export const SET_GOD_MODE = 41;
const GRID_SIZE = 64;
const TERRAIN_CELLS = GRID_SIZE * GRID_SIZE;
const TERRAIN_BYTES = 4 + 2 * TERRAIN_CELLS;
const INITIAL_SCRATCH_BYTES = 16 * 1024;
const MAX_BUFFER_BYTES = 16 * 1024 * 1024;
const decoder = new TextDecoder('utf-8', { fatal: true });

export type BiomeId = 0 | 1 | 2 | 3;
export type ArenaOptions = {
  seed: bigint;
  coop: boolean;
  humans: number;
  wingmen: number;
  rivals: number;
  biome: BiomeId;
  tier: number;
  voyage?: number;
  customTerrain?: ExternalTerrain;
};
export type ExternalTerrain = { heights: Uint8Array; hazards: Uint8Array };
export type Terrain = {
  size: number; biome: BiomeId; heights: Uint8Array | Float32Array; hazards: Uint8Array; ceilingOffset?: number;
};

/** x and y wrap over [0, 256). z is altitude in the same world units. */
export type WorldPosition = { x: number; y: number; z: number };
export type ArenaWizard = WorldPosition & {
  slot: number;
  team: number;
  alive: boolean;
  /** Radians. Yaw zero points along +x. */
  yaw: number;
  pitch: number;
  roll: number;
  life: number;
  max_life: number;
  mana: number;
  max_mana: number;
  shield: number;
  selected_spell: number;
  score: number;
};
export type ArenaCastle = WorldPosition & { slot: number; team: number; stage: number; life: number; mana: number };
export type ArenaSphere = WorldPosition & { mana: number; owner: number | null };
export type ArenaCreature = WorldPosition & { kind: number; life: number; max_life: number };
export type ArenaProjectile = WorldPosition & { spell: number; owner: number };
export type ArenaPing = { order: number; x: number; y: number };
export type ArenaSnapshot = {
  tick: number;
  digest: number;
  biome: BiomeId;
  mode: 'pvp' | 'coop';
  viewer_slot: number;
  voyage?: (WorldPosition & { reached: number; gates: number; mana: number; quota: number;
    tower: number; required: number; guardians: number; remaining: number; victor: number | null }) | null;
  done: boolean;
  ping: ArenaPing;
  wizards: ArenaWizard[];
  castles: ArenaCastle[];
  spheres: ArenaSphere[];
  creatures: ArenaCreature[];
  projectiles: ArenaProjectile[];
};

function isBiome(value: unknown): value is BiomeId {
  return value === 0 || value === 1 || value === 2 || value === 3;
}

export class ArenaWasm {
  readonly exports: ArenaExports;
  readonly handle: number;
  private scratch = 0;
  private scratchSize = 0;
  private destroyed = false;
  private fullTerrain?: Terrain;

  private constructor(exports: ArenaExports, handle: number) {
    this.exports = exports;
    this.handle = handle;
  }

  static async load(options: ArenaOptions, url = '/sim_arena_wasm.wasm'): Promise<ArenaWasm> {
    const response = await fetch(url, { cache: 'no-cache' });
    if (!response.ok) throw new Error(`Arena WASM unavailable (${response.status})`);
    const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
    const exports = instance.exports as ArenaExports;
    if (!(exports.memory instanceof WebAssembly.Memory)) throw new Error('Arena WASM does not export memory');
    const seed = BigInt.asUintN(64, options.seed);
    const handle = exports.arena_create(
      Number(seed & 0xffffffffn), Number(seed >> 32n), Number(options.coop),
      options.humans, options.wingmen, options.rivals, options.biome, options.tier,
    );
    if (!handle) throw new Error('Could not create arena');
    const arena = new ArenaWasm(exports, handle);
    try {
      if (options.voyage !== undefined) arena.startVoyage(options.biome, options.voyage);
      else if (options.customTerrain) arena.installTerrain(options.biome, options.customTerrain);
      return arena;
    } catch (error) {
      arena.destroy();
      throw error;
    }
  }

  private allocate(size: number): number {
    if (this.destroyed) throw new Error('Arena has been destroyed');
    if (!Number.isSafeInteger(size) || size < 1 || size > MAX_BUFFER_BYTES) throw new Error('Invalid arena buffer size');
    const ptr = this.exports.arena_alloc(size);
    if (!ptr) throw new Error('Arena allocation failed');
    return ptr;
  }

  private reserve(size: number): number {
    if (size > this.scratchSize) {
      const ptr = this.allocate(size);
      if (this.scratch) this.exports.arena_free(this.scratch, this.scratchSize);
      this.scratch = ptr;
      this.scratchSize = size;
    }
    return this.scratch;
  }

  private bytes(ptr: number, len: number): Uint8Array {
    return new Uint8Array(this.exports.memory.buffer, ptr, len);
  }

  private startVoyage(biome: BiomeId, id: number): void {
    const n = ARENA_WORLD_SIZE ** 2;
    const ptr = this.allocate(2*n);
    try {
      if (!Number.isInteger(id) || id < 1 || id > 5 || this.exports.arena_start_voyage(this.handle, id, ptr, 2*n) !== 0)
        throw new Error('The island could not be loaded');
      const bytes = this.bytes(ptr, 2*n);
      this.setTerrain(biome, bytes.subarray(0,n), bytes.subarray(n));
    } finally {
      this.exports.arena_free(ptr, 2*n);
    }
  }

  private setTerrain(biome: BiomeId, heights: Uint8Array, hazards: Uint8Array): void {
    const scale = 1 / this.exports.arena_height_samples_per_unit();
    this.fullTerrain = {
      size: ARENA_WORLD_SIZE, biome, heights: Float32Array.from(heights, h => h * scale), hazards: hazards.slice(),
      ceilingOffset: biome === 3 ? this.exports.arena_cave_clearance() : undefined,
    };
  }

  private installTerrain(biome: BiomeId, { heights, hazards }: ExternalTerrain): void {
    const cells = ARENA_WORLD_SIZE ** 2;
    if (heights.length !== cells || hazards.length !== cells) throw new Error('Invalid terrain dimensions');
    const len = cells * 2;
    const ptr = this.allocate(len);
    try {
      const input = this.bytes(ptr, len);
      input.set(heights);
      input.set(hazards, cells);
      if (this.exports.arena_load_terrain(this.handle, ptr, len) !== 0) throw new Error('Arena rejected terrain');
      this.setTerrain(biome, heights, hazards);
    } finally {
      this.exports.arena_free(ptr, len);
    }
  }

  loadPolicy(personality: number, bytes: Uint8Array): void {
    const ptr = this.allocate(bytes.length);
    try {
      this.bytes(ptr, bytes.length).set(bytes);
      if (this.exports.arena_load_policy(this.handle, personality, ptr, bytes.length) !== 0) {
        throw new Error(`Arena rejected policy ${personality}`);
      }
    } finally {
      this.exports.arena_free(ptr, bytes.length);
    }
  }

  setCommand(slot: number, command: Uint8Array): void {
    if (command.length !== 10) throw new Error('Command must contain ten bytes');
    const ptr = this.reserve(INITIAL_SCRATCH_BYTES);
    this.bytes(ptr, 10).set(command);
    if (this.exports.arena_set_human_cmd(this.handle, slot, ptr) !== 0) {
      throw new Error(`Arena rejected command for slot ${slot}`);
    }
  }

  ping(order: number, x: number, y: number): void {
    if (this.exports.arena_set_smart_ping(this.handle, order, x, y) !== 0) throw new Error('Arena rejected ping');
  }

  step(): number {
    return this.exports.arena_step(this.handle) >>> 0;
  }

  terrain(): Terrain {
    if (this.fullTerrain) return this.fullTerrain;
    const len = this.exports.arena_terrain_len(this.handle);
    if (len !== TERRAIN_BYTES) throw new Error('Invalid arena terrain length');
    const ptr = this.reserve(INITIAL_SCRATCH_BYTES);
    if (this.exports.arena_terrain_copy(this.handle, ptr, len) !== len) throw new Error('Could not copy arena terrain');
    const bytes = this.bytes(ptr, len);
    const size = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint16(0, true);
    const biome = bytes[2];
    if (size !== GRID_SIZE || !isBiome(biome) || bytes[3] !== 0) throw new Error('Invalid arena terrain header');
    return {
      size, biome,
      heights: bytes.slice(4, 4 + TERRAIN_CELLS),
      hazards: bytes.slice(4 + TERRAIN_CELLS),
    };
  }

  snapshot(viewer: number): ArenaSnapshot {
    let ptr = this.reserve(INITIAL_SCRATCH_BYTES);
    let len = this.exports.arena_snapshot_json(this.handle, viewer, ptr, this.scratchSize);
    if (len > this.scratchSize) {
      ptr = this.reserve(len);
      len = this.exports.arena_snapshot_json(this.handle, viewer, ptr, this.scratchSize);
    }
    if (len < 1 || len > this.scratchSize) throw new Error('Invalid arena snapshot length');
    const snapshot = JSON.parse(decoder.decode(this.bytes(ptr, len))) as ArenaSnapshot | null;
    if (!snapshot || !isBiome(snapshot.biome) || snapshot.viewer_slot !== viewer ||
        (snapshot.mode !== 'coop' && snapshot.mode !== 'pvp') ||
        !Number.isInteger(snapshot.tick) || !Number.isInteger(snapshot.digest) ||
        snapshot.digest < 0 || snapshot.digest > 0xffffffff || typeof snapshot.done !== 'boolean' ||
        !snapshot.ping || !Array.isArray(snapshot.wizards) || !Array.isArray(snapshot.castles) ||
        !Array.isArray(snapshot.spheres) || !Array.isArray(snapshot.creatures) || !Array.isArray(snapshot.projectiles)) {
      throw new Error('Invalid arena snapshot');
    }
    return snapshot;
  }

  destroy(): void {
    if (this.destroyed) return;
    if (this.scratch) this.exports.arena_free(this.scratch, this.scratchSize);
    this.scratch = this.scratchSize = 0;
    this.exports.arena_destroy(this.handle);
    this.destroyed = true;
  }
}
