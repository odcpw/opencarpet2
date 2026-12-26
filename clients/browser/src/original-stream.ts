import { splitWorldPublication } from './original-world-data';

type Snapshot<S> = { publication: ReturnType<typeof splitWorldPublication>; state: S; terrain: Uint8Array };
type Reply = Record<string, unknown>;
type PublicationIdentity = {
  tick: string | number;
  sequence: string | number;
  session_generation: string | number;
  runtime_generation: string | number;
};

/** Browser press edges survive coalescing; held state follows physical buttons. */
export class MouseCastInput {
  private pressed = 0;
  private held = 0;

  press(button: number, locked: boolean, allowHold = true): boolean {
    const mask = button === 0 ? 1 : button === 2 ? 2 : 0;
    if (!mask || !locked || (this.held & mask)) return false;
    this.pressed |= mask;
    if (allowHold) this.held |= mask;
    return true;
  }

  release(button: number): boolean {
    return this.reconcile(button === 0 ? ~1 : button === 2 ? ~2 : ~0);
  }

  reconcile(buttons: number): boolean {
    const prior = this.held;
    this.held &= buttons;
    return prior !== this.held;
  }

  sample() {
    return { left: !!(this.pressed & 1), right: !!(this.pressed & 2),
      leftHeld: !!(this.held & 1), rightHeld: !!(this.held & 2) };
  }

  consumePresses(): void { this.pressed = 0; }
  clear(): void { this.pressed = this.held = 0; }
}

function restore(bytes: Uint8Array, previous?: Uint8Array): void {
  if (previous?.length === bytes.length)
    for (let i = 0; i < bytes.length; i++) bytes[i] = bytes[i]! ^ previous[i]!;
}

function mapRows(encoded: string, entities: boolean) {
  const bytes = Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
  const view = new DataView(bytes.buffer);
  const stride = entities ? 16 : 12;
  if (bytes.length % stride) throw new Error('Invalid minimap row length');
  const rows = [];
  for (let i = 0; i < bytes.length; i += stride) {
    const row = { source_order: view.getUint16(i, true), subject_entity_index: view.getUint16(i + 2, true),
      x: view.getInt16(i + 4, true), y: view.getInt16(i + 6, true) };
    rows.push(entities ? { ...row, selector: view.getUint16(i + 8, true), palette_index: bytes[i + 10],
      kind: bytes[i + 11], size: bytes[i + 12], anchor: bytes[i + 13], help_selector: bytes[i + 14], visible: bytes[i + 15] }
      : { ...row, palette_index: bytes[i + 8], kind: bytes[i + 9], help_selector: bytes[i + 10], visible: bytes[i + 11] });
  }
  return rows;
}

/** One ordered input lane and a latest-frame mailbox, shared by RAF and lifecycle reads. */
export class OriginalStream<S extends PublicationIdentity> {
  private latest?: Snapshot<S>;
  private state = {} as S;
  private minimap: Reply = {};
  private voices: unknown[] = [];
  private serial = 0;
  private decoder = new TextDecoder('utf-8', { fatal: true });
  private wake = new Set<() => void>();
  private pending = new Map<number, (value: Response | undefined) => void>();
  private socket: WebSocket;
  id = '';
  phaseChanged = false;
  ondisconnect?: () => void;

  private constructor(url: URL) {
    const endpoint = new URL(url);
    endpoint.searchParams.set('flow', '1');
    this.socket = new WebSocket(endpoint);
    this.socket.binaryType = 'arraybuffer';
  }

  static async open<S extends PublicationIdentity>(url: URL, handshakeMs = 3000) {
    const stream = new OriginalStream<S>(url);
    let queue = Promise.resolve();
    let queuedBytes = 0;
    let flowControl = false, decoded = 0;
    const opened = new Promise<boolean>(resolve => {
      const timeout = window.setTimeout(() => stream.close(), handshakeMs);
      stream.socket.onmessage = ({ data }) => {
        if (typeof data === 'string') {
          const msg = JSON.parse(data);
          if (typeof msg.stream === 'string') {
            stream.id = msg.stream;
            flowControl = msg.flow === 1;
            clearTimeout(timeout);
            resolve(true);
          } else if (msg.phase_changed) {
            stream.phaseChanged = true;
            stream.close();
          }
          else {
            stream.pending.get(msg.id)?.(Response.json(msg.result ?? { error: msg.error }, { status: msg.error ? 400 : 200 }));
            stream.pending.delete(msg.id);
          }
        } else if ((queuedBytes += data.byteLength) > 4 * 1024 * 1024) {
          // Keep a hard limit for legacy servers or oversized publications.
          stream.close('decoder backlog');
        } else {
          queue = queue.then(async () => {
            if (!stream.active) return;
            await stream.decode(data);
            // Receipt alone says nothing about decoder pressure. Return credit
            // only after applying the delta, outside the command sequence.
            if (flowControl && stream.active) stream.socket.send(JSON.stringify({decoded: ++decoded}));
          })
            .catch(error => { console.warn('Game stream decode failed', error); stream.close('invalid publication'); })
            .finally(() => { queuedBytes -= data.byteLength; });
        }
      };
      stream.socket.onclose = () => {
        clearTimeout(timeout);
        for (const finish of stream.pending.values()) finish(undefined);
        stream.pending.clear();
        stream.notify();
        stream.ondisconnect?.();
        resolve(false);
      };
    });
    return await opened ? stream : undefined;
  }

  private async decode(data: ArrayBuffer): Promise<void> {
    const bytes = new Blob([data]).stream().pipeThrough(new DecompressionStream('deflate'));
    const payload = await new Response(bytes).arrayBuffer();
    const terrainBytes = new DataView(payload).getUint32(0, true);
    let terrain = this.latest?.terrain;
    if (terrainBytes === 5 * 65536) {
      const delta = new Uint8Array(payload, 4, terrainBytes);
      restore(delta, terrain);
      terrain = delta;
    } else if (terrainBytes || !terrain) throw new Error('Invalid stream terrain');
    const publication = splitWorldPublication(payload.slice(4 + terrainBytes));
    restore(publication.frame, this.latest?.publication.frame);
    restore(publication.observation, this.latest?.publication.observation);
    const [changed, removed, map, voiceCount, appended] = JSON.parse(this.decoder.decode(publication.state));
    for (const key of ['entities', 'marks']) {
      if (key in map) map[key] = mapRows(map[key], key === 'entities');
    }
    if (typeof map.coverage === 'string') map.coverage = Array.from(atob(map.coverage), c => c.charCodeAt(0));
    this.minimap = { ...this.minimap, ...map };
    // Compact rows inherit the enclosing native identity. Each snapshot owns its
    // rows so an asynchronous terrain load can't observe a later tick.
    const stamp = { abi_version: 2, generation: changed.session_generation ?? this.state.session_generation,
      tick: changed.tick ?? this.state.tick };
    const stamped = (key: string) => (this.minimap[key] as object[]).map(row => ({ ...row, ...stamp, struct_size: key === 'entities' ? 56 : 48 }));
    changed.minimap = { ...this.minimap, entities: stamped('entities'), marks: stamped('marks') };
    if (appended.length || voiceCount !== this.voices.length)
      this.voices = voiceCount ? this.voices.concat(appended).slice(-voiceCount) : [];
    changed.gameplay_audio = this.voices;
    this.state = { ...this.state, ...changed };
    for (const key of removed as (keyof S)[]) delete this.state[key];
    this.latest = { publication, state: this.state, terrain };
    this.notify();
  }

  private notify(): void {
    for (const resolve of this.wake) resolve();
    this.wake.clear();
  }

  get active(): boolean { return this.socket.readyState === WebSocket.OPEN; }
  close(reason = 'leaving stream'): void { this.socket.close(1000, reason); }

  async next(after?: bigint, generation?: bigint): Promise<Snapshot<S> | undefined> {
    while (this.active) {
      if (this.latest && (BigInt(this.state.sequence) !== after || BigInt(this.state.runtime_generation) !== generation))
        return this.latest;
      await new Promise<void>(resolve => this.wake.add(resolve));
    }
    return undefined;
  }

  send(kind: 'input' | 'control', data: Reply): number {
    const id = ++this.serial;
    this.socket.send(JSON.stringify({ kind, data, id }));
    return id;
  }

  resetInput(): number {
    return this.send('control', { action: 'reset_input' });
  }

  control(data: Reply, timeout: number): Promise<Response | undefined> {
    const id = this.send('control', data);
    return new Promise(resolve => {
      const timer = window.setTimeout(() => {
        this.pending.delete(id);
        this.close();
        resolve(undefined);
      }, timeout);
      this.pending.set(id, response => { clearTimeout(timer); resolve(response); });
    });
  }
}
