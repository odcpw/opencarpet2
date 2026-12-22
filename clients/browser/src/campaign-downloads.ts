import { readCampaignAsset } from './campaign-transfer';
import { entries, inflate, missionChanges, type OwnerFiles } from './owner-campaign';

/** Static campaign downloads live in the WASM worker. Store only compressed
 * mission files and the chosen look, and never start another game session. */
export type DownloadPlan = { sizes: Record<string, number>; living: boolean; saveData: boolean };
export type TransferProgress = { mission: number; loaded: number; total: number };
export type MissionArt = { mission: number; files: [string, ArrayBuffer][] };

export const wasmPath = '/play/campaign.wasm.gz?v=12';
const root = '/play/demo/';

function missionFiles(number: number, living: boolean): string[] {
  const base = root + number + '/';
  return [base + 'environment.gz', base + (living ? 'living.gz' : 'classic.gz')];
}

export class CampaignDownloads {
  private readonly plan: DownloadPlan;
  private readonly report: (progress: TransferProgress) => void;
  private readonly received = new Map<string, number>();
  private readonly files = new Map<string, Promise<Blob>>();
  private current: string[];
  private mission = 0;
  private lastUpdate = 0;
  private readonly began = performance.now();
  private readonly owner?: OwnerFiles;
  private requested = 0;

  constructor(plan: DownloadPlan, owner: OwnerFiles | undefined, report: (progress: TransferProgress) => void) {
    this.plan = plan;
    this.owner = owner;
    this.report = report;
    this.current = [wasmPath, root + 'menu.gz', ...(owner ? ['/play/owner/bootstrap']
      : [root + 'mission.json', root + 'mission-files.gz'])];
    this.update(true);
  }

  private size(path: string) { return this.plan.sizes[path.split('?')[0]!] ?? 0; }

  private update(force = false): void {
    const now = performance.now();
    if (!force && now - this.lastUpdate < 85) return;
    this.lastUpdate = now;
    let total = 0, loaded = 0;
    for (const file of this.current) {
      total += this.size(file);
      loaded += this.received.get(file) ?? 0;
    }
    this.report({ mission: this.mission, loaded, total });
  }

  read<T>(path: string, consume: (response: Response) => Promise<T>, priority: RequestPriority = 'auto') {
    return readCampaignAsset(path, priority, response => consume(this.tracked(path, response.body!)));
  }

  // Owner files are encrypted and must be read in full before decryption.
  async fetch(path: string): Promise<Response> {
    return new Response(await this.read(path, response => response.arrayBuffer()));
  }

  // Count compressed bytes without delaying streaming compilation.
  private tracked(path: string, stream: ReadableStream<Uint8Array>): Response {
    let loaded = 0;
    const amount = this.size(path);
    const record = (done: boolean) => {
      this.received.set(path, done ? amount : Math.min(loaded, amount));
      if (this.current.includes(path)) this.update(done);
    };
    return new Response(stream.pipeThrough(new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, controller) {
        loaded += chunk.byteLength;
        record(false);
        controller.enqueue(chunk);
      },
      flush() {
        if (amount && loaded !== amount) throw new TypeError('Incomplete download');
        record(true);
      },
    })));
  }

  private file(path: string, background: boolean): Promise<Blob> {
    const existing = this.files.get(path);
    if (existing) return existing;
    const pending = this.read(path, response => response.blob(), background ? 'low' : 'auto');
    this.files.set(path, pending);
    // A failed speculative transfer must never poison a later portal visit.
    void pending.catch(() => { this.files.delete(path); this.received.delete(path); });
    return pending;
  }

  /** Fill idle time with one mission at a time. Later islands are optional on
   * metered or slower connections. Foreground requests share in-flight bytes. */
  async warm(): Promise<void> {
    if (this.plan.saveData) return;
    const bytes = [...this.received.values()].reduce((total, n) => total + n, 0);
    // At 12 Mbit/s the remaining demo islands take roughly ten seconds.
    const fast = bytes / Math.max(1, performance.now() - this.began) > 1500;
    const last = !this.owner && fast ? 5 : 1;
    for (let number = 1; number <= last; number++) {
      const paths = missionFiles(number, this.plan.living);
      for (const file of paths) {
        // Let a pending transfer finish, but never start speculative work
        // while the player is flying. Selecting a portal takes priority.
        if (this.requested > 0) return;
        await this.file(file, true);
      }
    }
  }

  async level(number: number, shared: number, living: boolean) {
    this.requested = Math.max(this.requested, number);
    const needed = missionFiles(shared, living);
    const adapt = number > 5 ? this.owner : undefined;
    this.mission = number;
    this.current = adapt ? [...needed, '/play/owner/' + number] : needed;
    this.update(true);
    const assets = Promise.all(needed.map(async path => {
      const inFlight = this.files.has(path);
      try { return await this.file(path, false); }
      catch (error) {
        if (!inFlight) throw error;
        return this.file(path, false);
      }
    }));
    const [blobs, changes] = await Promise.all([
      assets, adapt ? missionChanges(adapt, number, this.fetch.bind(this)) : undefined,
    ]);
    const [bytes, art] = await Promise.all([
      inflate(new Response(blobs[0]!)), inflate(new Response(blobs[1]!)).then(entries),
    ]);
    // A local installation reuses the matching demo environment. Only
    // transfer the presentation entries, never the simulation patches.
    if (changes) {
      for (const [name, file] of entries(changes))
        if (name.startsWith('render/')) art.set(name, file);
    }
    const manifest = art.get('render/world-assets/manifest');
    if (!manifest) throw new Error('Missing campaign texture manifest');
    const atlas = await new Response(manifest).json() as {tmaps: {selector: number; width: number; height: number}[]};
    const textures = new Map(atlas.tmaps.map(row => [row.selector, row.width * row.height]));
    return { bytes, textures, files: [...art], changes };
  }
}
