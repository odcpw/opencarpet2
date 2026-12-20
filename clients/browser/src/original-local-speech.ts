import type { OriginalWasi } from './original-wasi';
import type { ObjectiveSpeechCue } from './original-speech';

const copyEffects = 'mc_native_campaign_presentation_events_copy_since_v1';
const querySize = 40, batchSize = 56, stride = 72, capacity = 256;

/** Read the native campaign presentation journal, independently of sound-effect voices.
 * Keep the newest line until playback acknowledges it, even if the player skips frames. */
export class LocalSpeech {
  private cursor = 0n;
  private generation?: bigint;
  private pending?: ObjectiveSpeechCue;
  readonly available: boolean;

  private readonly core: OriginalWasi;
  constructor(core: OriginalWasi) {
    this.core = core;
    this.available = core.has(copyEffects);
  }

  reset(): void {
    this.generation = undefined;
    this.pending = undefined;
  }

  complete(generation: string, sequence: string): void {
    if (this.pending?.generation === generation && this.pending.sequence === sequence)
      this.pending = undefined;
  }

  events(handle: bigint, generation: bigint, head: bigint): ObjectiveSpeechCue[] {
    if (!this.available) return [];
    if (this.generation !== generation) {
      this.generation = generation;
      this.cursor = head;
      this.pending = undefined;
      return [];
    }
    while (this.cursor < head) {
      const core = this.core, query = core.scratch(querySize + batchSize + capacity * stride);
      const batch = query + querySize, rows = batch + batchSize;
      core.bytes(query, querySize).fill(0);
      const request = core.view();
      request.setUint32(query, 2, true);
      request.setUint32(query + 4, querySize, true);
      request.setBigUint64(query + 8, generation, true);
      request.setBigUint64(query + 16, this.cursor, true);
      core.call(copyEffects, handle, query, rows, capacity, stride, batch, batchSize);
      const view = core.view();
      const next = view.getBigUint64(batch + 16, true), written = view.getUint32(batch + 32, true);
      if (view.getUint32(batch, true) !== 2 || view.getUint32(batch + 4, true) !== batchSize ||
          view.getBigUint64(batch + 8, true) !== generation || view.getBigUint64(batch + 24, true) !== head ||
          !written || written > capacity || next !== this.cursor + BigInt(written) || next > head ||
          view.getUint8(batch + 36) !== Number(next < head)) throw new Error('Invalid WASM campaign effect page');
      for (let i = 0; i < written; i++) {
        const row = rows + stride * i, sequence = view.getBigUint64(row + 16, true);
        if (view.getUint32(row, true) !== 2 || view.getUint32(row + 4, true) !== stride ||
            view.getBigUint64(row + 8, true) !== generation || sequence !== this.cursor + BigInt(i + 1))
          throw new Error('Invalid WASM campaign effect');
        if (view.getUint32(row + 32, true) !== 0x104) continue;
        const code = view.getUint32(row + 36, true), track = (code >>> 8) & 255;
        if (track) this.pending = { generation: String(generation), sequence: String(sequence),
          track, segment: (code >>> 16) & 255, duck: !!(code & 2),
          start_ms: view.getInt32(row + 44, true), length_ms: view.getInt32(row + 48, true) };
      }
      this.cursor = next;
    }
    return this.pending ? [this.pending] : [];
  }
}
