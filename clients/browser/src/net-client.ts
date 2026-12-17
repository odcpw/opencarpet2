/** sim-net protocol v1. Ticks use bigint; JSON lobby first_tick stays decimal text. */
export const PROTOCOL_VERSION = 1;
export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };
export type NetMessage =
  | { tag: 1 | 2 | 3 | 4 | 5 | 9 | 14; value: JsonValue }
  | { tag: 6; tick: bigint; slot: number; command: Uint8Array }
  | { tag: 7; tick: bigint; commands: (Uint8Array | null)[]; digest?: Uint8Array }
  | { tag: 8; tick: bigint; digest: Uint8Array }
  | { tag: 10 | 11; slot: number }
  | { tag: 12 | 13 };
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });
function slot(n: number): void { if (!Number.isInteger(n) || n < 0 || n > 7) throw Error('invalid slot'); }
function sized(b: Uint8Array, n: number): void { if (b.length !== n) throw Error('invalid byte length'); }
function tickBytes(tick: bigint): Uint8Array {
  if (tick < 0n || tick > 0xffffffffffffffffn) throw Error('invalid tick');
  const b = new Uint8Array(8); new DataView(b.buffer).setBigUint64(0, tick); return b;
}
export function encodeMessage(message: NetMessage): Uint8Array {
  let body: Uint8Array;
  switch (message.tag) {
    case 1: case 2: case 3: case 4: case 5: case 9: case 14:
      body = encoder.encode(JSON.stringify(message.value)); break;
    case 6:
      slot(message.slot); sized(message.command, 10);
      body = new Uint8Array(19); body.set(tickBytes(message.tick)); body[8] = message.slot; body.set(message.command, 9); break;
    case 7: {
      if (message.commands.length !== 8) throw Error('expected eight slots');
      const commands = message.commands.filter((c): c is Uint8Array => c !== null);
      commands.forEach(c => sized(c, 10)); if (message.digest) sized(message.digest, 32);
      body = new Uint8Array(9 + 10 * commands.length + (message.digest ? 32 : 0));
      body.set(tickBytes(message.tick)); let offset = 9; let mask = 0;
      message.commands.forEach((c, i) => { if (c) { mask |= 1 << i; body.set(c, offset); offset += 10; } });
      body[8] = mask;
      if (message.digest) body.set(message.digest, offset); break;
    }
    case 8:
      sized(message.digest, 32); body = new Uint8Array(40); body.set(tickBytes(message.tick)); body.set(message.digest, 8); break;
    case 10: case 11: slot(message.slot); body = Uint8Array.of(message.slot); break;
    case 12: case 13: body = new Uint8Array(); break;
  }
  const bytes = new Uint8Array(9 + body.length);
  if (bytes.length > 65536) throw Error('frame too large');
  bytes.set([77, 67, 78, PROTOCOL_VERSION]); new DataView(bytes.buffer).setUint32(4, body.length + 1);
  bytes[8] = message.tag; bytes.set(body, 9); return bytes;
}
export function decodeMessage(input: ArrayBuffer | Uint8Array): NetMessage {
  const b = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (b.length < 9 || b.length > 65536 || b[0] !== 77 || b[1] !== 67 || b[2] !== 78 || b[3] !== 1 || new DataView(b.buffer, b.byteOffset, b.byteLength).getUint32(4) !== b.length - 8) throw Error('invalid frame');
  const body = b.subarray(9), tag = b[8];
  const readTick = () => { if (body.length < 8) throw Error('truncated tick'); return new DataView(body.buffer, body.byteOffset, body.byteLength).getBigUint64(0); };
  switch (tag) {
    case 1: case 2: case 3: case 4: case 5: case 9: case 14: return { tag, value: JSON.parse(decoder.decode(body)) as JsonValue };
    case 6: { if (body.length !== 19) throw Error('invalid command'); const s = body[8]!; slot(s); return { tag, tick: readTick(), slot: s, command: body.slice(9) }; }
    case 7: {
      const tick = readTick(); if (body.length < 9) throw Error('truncated turn');
      const mask = body[8]!;
      const commands: (Uint8Array | null)[] = Array(8).fill(null); let offset = 9;
      for (let i = 0; i < 8; i++) if (mask & (1 << i)) { if (offset + 10 > body.length) throw Error('truncated command'); commands[i] = body.slice(offset, offset + 10); offset += 10; }
      if (body.length !== offset && body.length !== offset + 32) throw Error('invalid digest');
      return body.length === offset ? { tag, tick, commands } : { tag, tick, commands, digest: body.slice(offset) };
    }
    case 8: if (body.length !== 40) throw Error('invalid digest'); return { tag, tick: readTick(), digest: body.slice(8) };
    case 10: case 11: { if (body.length !== 1) throw Error('invalid slot frame'); const s = body[0]!; slot(s); return { tag, slot: s }; }
    case 12: case 13: if (body.length) throw Error('invalid heartbeat'); return { tag };
    default: throw Error('unknown tag');
  }
}
export class SimNetClient {
  readonly socket: WebSocket;
  onmessage: (message: NetMessage) => void = () => {};
  constructor(url: string) {
    this.socket = new WebSocket(url); this.socket.binaryType = 'arraybuffer';
    this.socket.addEventListener('message', event => { if (!(event.data instanceof ArrayBuffer)) throw Error('expected binary frame'); this.onmessage(decodeMessage(event.data)); });
  }
  send(message: NetMessage): void {
    const bytes = encodeMessage(message);
    const buffer = new ArrayBuffer(bytes.length);
    new Uint8Array(buffer).set(bytes);
    this.socket.send(buffer);
  }
  close(): void { this.socket.close(); }
}
