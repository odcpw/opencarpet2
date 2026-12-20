/** Relay frames carry the digest of the state immediately before their tick. */
export const COMMAND_SIZE = 10;
export const FRAME_SIZE = 23;
export type CommandFrame = { tick: number; slot: number; command: Uint8Array; digest: number };
export type ChatFrame = { slot: number; text: string };
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });

export function encodeFrame(frame: CommandFrame): Uint8Array {
  if (frame.command.length !== COMMAND_SIZE || !Number.isInteger(frame.slot) || frame.slot < 0 || frame.slot > 255 || !Number.isInteger(frame.tick) || frame.tick < 0 || frame.tick > 0xffffffff) throw new Error('Invalid command frame');
  const bytes = new Uint8Array(FRAME_SIZE);
  bytes.set([77, 67, 76, 49]);
  const view = new DataView(bytes.buffer);
  view.setUint32(4, frame.tick, true); bytes[8] = frame.slot;
  bytes.set(frame.command, 9); view.setUint32(19, frame.digest >>> 0, true);
  return bytes;
}
export function decodeFrame(bytes: Uint8Array): CommandFrame | null {
  if (bytes.length !== FRAME_SIZE || bytes[0] !== 77 || bytes[1] !== 67 || bytes[2] !== 76 || bytes[3] !== 49) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return { tick: view.getUint32(4, true), slot: bytes[8]!, command: bytes.slice(9, 19), digest: view.getUint32(19, true) };
}
export function encodeChat(slot: number, text: string): Uint8Array {
  if (!Number.isInteger(slot) || slot < 0 || slot > 255) throw new Error('Invalid chat slot');
  const message = encoder.encode(text);
  if (message.length > 2000) throw new Error('Chat message too long');
  const bytes = new Uint8Array(5 + message.length); bytes.set([77, 67, 72, 49, slot]); bytes.set(message, 5); return bytes;
}
export function decodeChat(bytes: Uint8Array): ChatFrame | null {
  if (bytes.length < 5 || bytes.length > 2005 || bytes[0] !== 77 || bytes[1] !== 67 || bytes[2] !== 72 || bytes[3] !== 49) return null;
  try { return { slot: bytes[4]!, text: decoder.decode(bytes.subarray(5)) }; } catch { return null; }
}

/** A timeout keeps the simulation moving, but cannot guarantee agreement on an
 * asynchronous relay. Any substituted command makes the state suspect. */
export class LockstepCoordinator {
  readonly humanCount: number;
  readonly slot: number;
  tick = 0;
  syncState: 'ok' | 'desync' = 'ok';
  private frames = new Map<number, Map<number, CommandFrame>>();
  private last: Uint8Array[];
  private waitingSince: number | null = null;
  readonly timeoutMs: number;
  constructor(humanCount: number, slot: number, timeoutMs = 250) {
    if (!Number.isInteger(humanCount) || humanCount < 1 || humanCount > 255 || !Number.isInteger(slot) || slot < 0 || slot >= humanCount) throw new Error('Invalid lockstep participants');
    this.humanCount = humanCount; this.slot = slot; this.timeoutMs = timeoutMs;
    this.last = Array.from({ length: humanCount }, () => new Uint8Array(COMMAND_SIZE));
  }
  receive(bytes: Uint8Array): boolean {
    const frame = decodeFrame(bytes);
    if (!frame || frame.slot >= this.humanCount || frame.tick < this.tick || frame.tick > this.tick + 64) return false;
    let bucket = this.frames.get(frame.tick);
    if (!bucket) { bucket = new Map(); this.frames.set(frame.tick, bucket); }
    const existing = bucket.get(frame.slot);
    if (existing) {
      if (existing.digest !== frame.digest || existing.command.some((v, i) => v !== frame.command[i])) this.syncState = 'desync';
      return false;
    }
    bucket.set(frame.slot, frame); return true;
  }
  submit(command: Uint8Array, digest: number, now: number): Uint8Array {
    const frame = encodeFrame({ tick: this.tick, slot: this.slot, command, digest });
    this.receive(frame); this.waitingSince ??= now; return frame;
  }
  ready(): boolean { return (this.frames.get(this.tick)?.size ?? 0) === this.humanCount; }
  advance(now: number): Uint8Array[] | null {
    const bucket = this.frames.get(this.tick);
    if (!bucket?.has(this.slot) || this.waitingSince === null) return null;
    if (bucket.size < this.humanCount && now - this.waitingSince < this.timeoutMs) return null;
    if (bucket.size < this.humanCount) this.syncState = 'desync';
    const digests = new Set(Array.from(bucket.values(), frame => frame.digest));
    if (digests.size > 1) this.syncState = 'desync';
    const commands = this.last.map((previous, slot) => (bucket.get(slot)?.command ?? previous).slice());
    this.last = commands.map(c => { const copy = c.slice(); copy.fill(0, 6); return copy; }); this.frames.delete(this.tick); this.tick++; this.waitingSince = null;
    return commands;
  }
}
