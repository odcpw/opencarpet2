import { drawConnectionError } from './crash-overlay';
import type { GamepadPoller, JoystickPreferences } from './gamepad';
import type { SpeechSegment } from './original-speech';
/** Browser transport for the desktop-owned 640x480 frontend compositor. */
type PointerInput = { type: 'move' | 'down' | 'up'; x: number; y: number; button?: 1 | 3 };
type FrontendEvent = PointerInput | ({type: 'joystick'} & ReturnType<GamepadPoller['sample']>) | { type: 'navigate'; dx: number; dy: number } | { type: 'click_cursor'; button: 1 | 3 } | { type: 'key'; code: number } | { type: 'text'; text: string } | { type: 'wheel'; dy: number };
type MapPatch = { dx: number; dy: number; keyframe: boolean; rgba?: string };
export interface NativeFrontendReply {
  joystick?: JoystickPreferences & { setup: number };
  briefing?: SpeechSegment; soundVolume?: number; command?: number; music?: boolean; volume?: number;
  phase?: string; running?: boolean; paused?: boolean; abandon_open?: boolean;
  asset_revision?: number | null; level_id?: string | null;
  frontend?: { rgba?: Uint8ClampedArray<ArrayBuffer>; sound?: Uint8Array<ArrayBuffer>; idle?: boolean; png?: string; map?: MapPatch; x: number; y: number; pcm?: string; quit?: boolean };
}

function base64Bytes(encoded: string): Uint8Array<ArrayBuffer> {
  const raw = atob(encoded), bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

/** SDL2 physical scancodes; key events are independent of keyboard layout. */
export function sdlScancode(code: string): number | null {
  if (/^Key[A-Z]$/.test(code)) return code.charCodeAt(3) - 65 + 4;
  if (/^Digit[1-9]$/.test(code)) return code.charCodeAt(5) - 49 + 30;
  if (code === 'Digit0') return 39;
  if (/^F([1-9]|1[0-2])$/.test(code)) return Number(code.slice(1)) + 57;
  const codes: Record<string, number> = { Enter: 40, Escape: 41, Backspace: 42, Tab: 43, Space: 44,
    Minus: 45, Equal: 46, BracketLeft: 47, BracketRight: 48, Backslash: 49, Semicolon: 51,
    Quote: 52, Backquote: 53, Comma: 54, Period: 55, Slash: 56, CapsLock: 57,
    PrintScreen: 70, ScrollLock: 71, Pause: 72, Insert: 73, Home: 74, PageUp: 75,
    Delete: 76, End: 77, PageDown: 78, ArrowRight: 79, ArrowLeft: 80, ArrowDown: 81, ArrowUp: 82,
    NumLock: 83, NumpadDivide: 84, NumpadMultiply: 85, NumpadSubtract: 86, NumpadAdd: 87,
    NumpadEnter: 88, Numpad1: 89, Numpad2: 90, Numpad3: 91, Numpad4: 92, Numpad5: 93,
    Numpad6: 94, Numpad7: 95, Numpad8: 96, Numpad9: 97, Numpad0: 98, NumpadDecimal: 99,
    ControlLeft: 224, ShiftLeft: 225, AltLeft: 226, MetaLeft: 227,
    ControlRight: 228, ShiftRight: 229, AltRight: 230, MetaRight: 231 };
  return codes[code] ?? null;
}

export class NativeFrontend {
  private readonly ctx: CanvasRenderingContext2D;
  private events: FrontendEvent[] = [];
  private active = false;
  private inflight = false;
  private epoch = 0;
  private full = true;
  private idle = false;
  private setup = 0;
  private readonly hint = document.getElementById('joystick-help')!;
  private readonly marker = this.hint.querySelector('b')!;
  private readonly device = this.hint.querySelector('strong')!;
  private readonly instructions = this.hint.querySelector('span')!;
  private quit = false;
  private lastTime = 0;
  private audioNext = 0;
  private audioNodes = new Set<AudioBufferSourceNode>();
  private timer = 0;
  private mapPixels?: Uint32Array<ArrayBuffer>;
  private pointer = {x: 320, y: 240};
  constructor(private readonly canvas: HTMLCanvasElement,
    private readonly send: (elapsedUs: number, events: FrontendEvent[], full: boolean) => Promise<NativeFrontendReply>,
    private readonly changed: (reply: NativeFrontendReply) => Promise<void>,
    private readonly unlock: () => void, private readonly audioContext: () => AudioContext | null,
    private readonly onError: (error: unknown) => void) {
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Native menu canvas is unavailable');
    this.ctx = ctx;
    canvas.addEventListener('pointermove', e => { if (this.active && !this.quit) this.pushMove(e); });
    canvas.addEventListener('pointerdown', e => {
      if (!this.active) return;
      e.preventDefault(); e.stopPropagation(); this.unlock();
      if (this.quit) { location.reload(); return; }
      const button = e.button === 2 ? 3 : 1;
      canvas.setPointerCapture(e.pointerId); this.events.push({type: 'down', ...this.point(e), button});
      canvas.focus();
    });
    canvas.addEventListener('pointerup', e => {
      if (!this.active || this.quit) return;
      e.preventDefault(); this.events.push({type: 'up', ...this.point(e), button: e.button === 2 ? 3 : 1});
    });
    canvas.addEventListener('pointercancel', e => {
      if (this.active && !this.quit) this.events.push({type: 'up', ...this.point(e), button: e.button === 2 ? 3 : 1});
    });
    canvas.addEventListener('contextmenu', e => e.preventDefault());
    canvas.addEventListener('wheel', e => {
      if (!this.active || this.quit) return;
      e.preventDefault(); this.events.push({type: 'wheel', dy: Math.sign(-e.deltaY)});
    }, {passive: false});
    window.addEventListener('keydown', e => {
      if (!this.active || e.target instanceof HTMLButtonElement) return;
      e.preventDefault(); e.stopImmediatePropagation(); this.unlock();
      if (this.quit) { location.reload(); return; }
      const code = sdlScancode(e.code);
      if (code !== null) this.events.push({type: 'key', code});
      if (!e.ctrlKey && !e.altKey && !e.metaKey && [...e.key].length === 1) this.events.push({type: 'text', text: e.key});
    }, true);
    window.addEventListener('keyup', e => { if (this.active) e.stopImmediatePropagation(); }, true);
  }
  private point(e: PointerEvent): {x: number; y: number} {
    const r = this.canvas.getBoundingClientRect();
    return {x: Math.max(0, Math.min(639, Math.floor((e.clientX-r.left)*640/r.width))),
      y: Math.max(0, Math.min(479, Math.floor((e.clientY-r.top)*480/r.height)))};
  }
  private pushMove(e: PointerEvent): void {
    this.pointer = this.point(e);
    const value: FrontendEvent = {type: 'move', ...this.point(e)};
    if (this.events.at(-1)?.type === 'move') this.events[this.events.length-1] = value;
    else this.events.push(value);
  }
  private joystick(pad: GamepadPoller): void {
    const sample = pad.sample();
    this.events.push({type: 'joystick', ...sample});
    const calibrating = this.setup === 2;
    const label = !sample.connected ? 'Connect a controller and press a button' :
      pad.standard ? 'Gamepad · right stick to steer' : 'USB joystick · buttons 1 and 2 cast spells';
    const help = !sample.connected ? 'Keep this tab in focus. Esc to go back.' :
      calibrating ? `Circle the ${pad.standard ? 'right stick' : 'stick'} fully, let it centre, then press and release ${pad.standard ? 'A / ✕' : 'button 1'}.` :
      '↑ ↓ to choose · Enter to confirm · Esc to cancel · F2 for settings';
    if (this.device.textContent !== label) this.device.textContent = label;
    if (this.instructions.textContent !== help) this.instructions.textContent = help;
    this.marker.parentElement!.hidden = !sample.connected || calibrating;
    this.marker.style.left = (50 + 42 * sample.roll / 32767) + '%';
    this.marker.style.top = (50 + 42 * sample.pitch / 32767) + '%';
    this.marker.style.background = sample.down ? '#9fe889' : '';
    this.hint.hidden = false;
    if (pad.pressed('b') || pad.pressed('start')) this.events.push({type: 'key', code: 41});
    else if (!calibrating) {
      const direction = pad.direction(true);
      if (direction) this.events.push({type: 'key', code: sdlScancode(direction === 'up' || direction === 'left' ? 'ArrowUp' : 'ArrowDown')!});
      if (pad.pressed('a')) this.events.push({type: 'key', code: 40});
    }
  }
  gamepad(pad: GamepadPoller): void {
    if (!this.active || this.quit) return;
    if (this.setup) return this.joystick(pad);
    const [x, y] = pad.left;
    if (x || y) {
      this.pointer.x = Math.max(0, Math.min(639, this.pointer.x + x * 7));
      this.pointer.y = Math.max(0, Math.min(479, this.pointer.y + y * 7));
      const event = {type: 'move' as const, x: Math.round(this.pointer.x), y: Math.round(this.pointer.y)};
      if (this.events.at(-1)?.type === 'move') this.events[this.events.length - 1] = event;
      else this.events.push(event);
    }
    for (const [key, button] of [['a', 1], ['x', 3]] as const) {
      if (pad.pressed(key)) {
        this.unlock();
        this.events.push({type: 'click_cursor', button});
      }
    }
    const direction = pad.direction();
    if (direction) {
      const dx = direction === 'left' ? -1 : direction === 'right' ? 1 : 0;
      const dy = direction === 'up' ? -1 : direction === 'down' ? 1 : 0;
      this.events.push({type: 'navigate', dx, dy});
    } else if (pad.pressed('b') || pad.pressed('start')) this.events.push({type: 'key', code: 41});
    if (this.idle && this.events.length) void this.tick();
  }
  isActive(): boolean { return this.active; }
  show(): void {
    if (this.active) return;
    this.epoch++; this.active = true; this.full = true; this.idle = false; this.lastTime = performance.now(); this.canvas.hidden = false;
    this.ctx.clearRect(0, 0, 640, 480);
    this.canvas.focus({preventScroll: true}); void this.tick();
  }
  hide(): void {
    this.setup = 0;
    this.hint.hidden = true;
    this.epoch++; this.active = false; this.canvas.hidden = true; this.events = []; window.clearTimeout(this.timer);
    this.mapPixels = undefined;
    for (const node of this.audioNodes) { try { node.stop(); } catch {} }
    this.audioNodes.clear(); this.audioNext = 0;
  }
  error(message: string, campaign = false): void {
    this.hide();
    this.canvas.hidden = false;
    this.canvas.dataset.phase = 'error';
    drawConnectionError(this.ctx, message, campaign);
    this.quit = true; this.active = true;
  }
  private audio(bytes: Uint8Array<ArrayBuffer>): void {
    const context = this.audioContext();
    if (!context || context.state !== 'running') return;
    if (bytes.length % 4) throw new Error('Invalid native menu audio');
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength); const frames = bytes.length / 4;
    if (!frames) return;
    const buffer = context.createBuffer(2, frames, 44100);
    for (let i=0; i<frames; i++) for (let ch=0; ch<2; ch++) buffer.getChannelData(ch)[i] = view.getInt16(i*4+ch*2, true)/32768;
    const node = context.createBufferSource(); node.buffer = buffer; node.connect(context.destination);
    this.audioNodes.add(node); node.onended = () => { this.audioNodes.delete(node); node.disconnect(); };
    // Menu PCM arrives one UI tick at a time. Leave two map ticks of lead
    // at onset to keep the click continuous across a late frame.
    const now = context.currentTime;
    const start = this.audioNext > now ? this.audioNext : now + 2 / 60;
    if (start > now + 1) { node.disconnect(); this.audioNodes.delete(node); this.audioNext = 0; return; }
    node.start(start); this.audioNext = start + buffer.duration;
  }

  private async drawMap(patch: MapPatch, epoch: number): Promise<void> {
    const width = 640, height = 480;
    const { dx, dy, keyframe, rgba } = patch;
    const previous = this.mapPixels;
    if (!Number.isInteger(dx) || Math.abs(dx) >= width || !Number.isInteger(dy) || Math.abs(dy) >= height)
      throw new Error('Invalid native map offset');
    if ((!keyframe && !previous) || (keyframe && !rgba)) throw new Error('Missing native map base frame');
    if (!rgba && dx === 0 && dy === 0) return;
    const bytes = rgba ? await new Response(
      new Blob([base64Bytes(rgba)]).stream().pipeThrough(new DecompressionStream('deflate')),
    ).arrayBuffer() : new ArrayBuffer(width * height * 4);
    if (!this.active || epoch !== this.epoch) return;
    if (bytes.byteLength !== width * height * 4) throw new Error('Invalid native map frame');
    const pixels = new Uint32Array(bytes);
    if (!keyframe && previous) {
      const shift = (dx + width) % width;
      for (let y = 0; y < height; y++) {
        const source = ((y + dy + height) % height) * width;
        const dest = y * width;
        for (let x = 0; x < width - shift; x++) pixels[dest + x] = pixels[dest + x]! ^ previous[source + x + shift]!;
        for (let x = width - shift; x < width; x++) pixels[dest + x] = pixels[dest + x]! ^ previous[source + x + shift - width]!;
      }
    }
    this.mapPixels = pixels;
    this.ctx.putImageData(new ImageData(new Uint8ClampedArray(bytes), width, height), 0, 0);
  }

  private async tick(): Promise<void> {
    if (!this.active || this.inflight || this.quit) return;
    this.inflight = true; const epoch = this.epoch;
    const now = performance.now(), elapsed = Math.max(0, Math.min(250000, Math.round((now-this.lastTime)*1000)));
    this.lastTime = now; const events = this.events.splice(0), full = this.full; this.full = false;
    let mapFrame = false;
    try {
      const reply = await this.send(elapsed, events, full);
      if (!this.active || epoch !== this.epoch) return;
      const image = reply.frontend;
      this.setup = reply.joystick?.setup ?? 0;
      if (!this.setup) this.hint.hidden = true;
      this.idle = image?.idle === true;
      mapFrame = image?.map !== undefined || !!image?.rgba;
      if (image?.rgba) {
        this.ctx.putImageData(new ImageData(image.rgba, 640, 480), 0, 0);
        this.canvas.dataset.phase = reply.phase;
      }
      if (image?.map) {
        await this.drawMap(image.map, epoch);
        if (!this.active || epoch !== this.epoch) return;
      } else {
        this.mapPixels = undefined;
      }
      if (image?.png) {
        const bitmap = await createImageBitmap(new Blob([base64Bytes(image.png)], {type: 'image/png'}));
        try {
          if (!this.active || epoch !== this.epoch) return;
          if (!Number.isInteger(image.x) || !Number.isInteger(image.y) || image.x < 0 || image.y < 0 ||
              image.x + bitmap.width > 640 || image.y + bitmap.height > 480) throw new Error('Invalid native menu patch');
          this.ctx.clearRect(image.x, image.y, bitmap.width, bitmap.height);
          this.ctx.drawImage(bitmap, image.x, image.y);
        } finally { bitmap.close(); }
      }
      if (image?.pcm) this.audio(base64Bytes(image.pcm));
      if (image?.sound) this.audio(image.sound);
      if (image?.quit) { this.quit = true; return; }
      await this.changed(reply);
    } catch (error) { if (this.active && epoch === this.epoch) this.onError(error); }
    finally {
      this.inflight = false;
      if (this.active && !this.quit && (!this.idle || this.events.length)) {
        const period = 1000 / (mapFrame ? 60 : 15);
        this.timer = window.setTimeout(() => void this.tick(), Math.max(0, period - (performance.now() - now)));
      }
    }
  }
}
