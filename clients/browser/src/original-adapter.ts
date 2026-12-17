/** Browser presentation boundary for the shared native Original renderer. */
export const ORIGINAL_WIDTH = 320;
export const ORIGINAL_HEIGHT = 200;
export const ORIGINAL_PIXELS = ORIGINAL_WIDTH * ORIGINAL_HEIGHT;
export const ORIGINAL_HEADER_BYTES = 56;
export const ORIGINAL_PACKET_BYTES = ORIGINAL_HEADER_BYTES + ORIGINAL_PIXELS + 768;

export interface OriginalFrame {
  readonly kind: 'scene' | 'map';
  readonly flags: number;
  readonly runtimeGeneration: bigint;
  readonly sessionGeneration: bigint;
  readonly tick: bigint;
  readonly sequence: bigint;
  readonly sceneRevision: bigint;
  readonly blurMode: number;
  readonly exitTables: boolean;
  readonly indices: Uint8Array;
  readonly palette: Uint8Array;
}

/** Copy before retaining: no caller-owned memory survives this boundary. */
export function decodeOriginalFrame(input: ArrayBuffer | Uint8Array, kind: 'scene' | 'map' = 'scene'): OriginalFrame {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (bytes.byteLength !== ORIGINAL_PACKET_BYTES) throw new Error('Original frame has an invalid byte length');
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (view.getUint32(0, true) !== (kind === 'scene' ? 0x3146434d : 0x314d434d) || view.getUint16(4, true) !== 1 ||
      view.getUint16(6, true) !== ORIGINAL_HEADER_BYTES) throw new Error('Unsupported Original frame contract');
  if (view.getUint16(8, true) !== ORIGINAL_WIDTH || view.getUint16(10, true) !== ORIGINAL_HEIGHT)
    throw new Error('Original frame dimensions do not match its source renderer');
  const flags = view.getUint32(12, true);
  const blurMode = (flags >>> 1) & 3;
  if (kind === 'map' ? flags !== 0 : (flags & ~15) !== 0 || (blurMode !== 0 && blurMode !== 2) || (flags & 1) === 0)
    throw new Error('Original frame has unsupported flags or incomplete source sprites');
  return {
    kind,
    flags,
    runtimeGeneration: view.getBigUint64(16, true),
    sessionGeneration: view.getBigUint64(24, true),
    tick: view.getBigUint64(32, true),
    sequence: view.getBigUint64(40, true),
    sceneRevision: view.getBigUint64(48, true),
    blurMode,
    exitTables: (flags & 8) !== 0,
    indices: bytes.slice(ORIGINAL_HEADER_BYTES, ORIGINAL_HEADER_BYTES + ORIGINAL_PIXELS),
    palette: bytes.slice(ORIGINAL_HEADER_BYTES + ORIGINAL_PIXELS),
  };
}

export interface IndexedBlendTables { readonly normal: Uint8Array; readonly exit: Uint8Array }

/** Source LABEL_33 history, applied once per native scene revision, before HUD. */
export class OriginalSceneHistory {
  private prior = new Uint8Array(ORIGINAL_PIXELS);
  private next = new Uint8Array(ORIGINAL_PIXELS);
  private identity = '';
  private revision: bigint | null = null;

  reset(): void { this.identity = ''; this.revision = null; }

  compose(frame: OriginalFrame, tables?: IndexedBlendTables): Uint8Array {
    if (frame.kind !== 'scene') throw new Error('Map frames do not enter flight-scene history');
    const identity = `${frame.runtimeGeneration}:${frame.sessionGeneration}`;
    if (identity === this.identity && frame.sceneRevision === this.revision) return this.prior;
    if (identity === this.identity && this.revision !== null && frame.blurMode === 2) {
      const lut = frame.exitTables ? tables?.exit : tables?.normal;
      if (!lut || lut.length !== 65536) throw new Error('Missing Original indexed history table');
      for (let i = 0; i < ORIGINAL_PIXELS; i++) this.next[i] = lut[(frame.indices[i]! << 8) | this.prior[i]!]!;
    } else this.next.set(frame.indices);
    [this.prior, this.next] = [this.next, this.prior];
    this.identity = identity; this.revision = frame.sceneRevision;
    return this.prior;
  }
}

export interface OriginalInput {
  longitudinal: 'coast' | 'accelerate' | 'decelerate';
  lateral: 'neutral' | 'negative' | 'positive';
  roll_axis: number;
  pitch_axis: number;
  cast_selected: boolean;
  cast_left: boolean;
  cast_right: boolean;
  show_objective: boolean;
}

export const PREFERENCE_KEY_SLOTS = [
  'Forward',
  'Backward',
  'Strafe left',
  'Strafe right',
  'Map',
  'Spells',
  'Player info',
  'Mark spell',
  'Next marked spell',
  'Previous marked spell',
] as const;

export const DEFAULT_PREFERENCE_KEYS = [
  'UpArrow',
  'DownArrow',
  'LeftArrow',
  'RightArrow',
  'Return',
  'LeftControl',
  'LeftAlt',
  'RightShift',
  'RightShift',
  'LeftAlt',
] as const;

const NAMED_PREFERENCE_KEY_CODES: Record<string, string> = {
  Minus: 'Minus', Equals: 'Equal', Semicolon: 'Semicolon', Backslash: 'Backslash',
  Comma: 'Comma', Period: 'Period', Slash: 'Slash', UpArrow: 'ArrowUp',
  DownArrow: 'ArrowDown', LeftArrow: 'ArrowLeft', RightArrow: 'ArrowRight',
  Return: 'Enter', Space: 'Space', LeftControl: 'ControlLeft', RightControl: 'ControlRight',
  LeftShift: 'ShiftLeft', RightShift: 'ShiftRight', LeftAlt: 'AltLeft', RightAlt: 'AltRight',
};

const NAMED_DOM_CODE_TO_PREFERENCE_KEY: Record<string, string> = Object.fromEntries(
  Object.entries(NAMED_PREFERENCE_KEY_CODES).map(([key, code]) => [code, key]),
);

/** Translate the native preference's portable physical key names to DOM codes. */
export function preferenceKeyCode(key: unknown): string | null {
  if (typeof key !== 'string') return null;
  if (/^[A-OQSTU-Z]$/.test(key)) return `Key${key}`;
  return Object.hasOwn(NAMED_PREFERENCE_KEY_CODES, key) ? NAMED_PREFERENCE_KEY_CODES[key]! : null;
}

/** Exact inverse of preferenceKeyCode, matching Rust's InputKey enum (excluding P/R). */
export function domCodeToPreferenceKey(code: string): string | null {
  if (typeof code !== 'string') return null;
  const letter = /^Key([A-OQSTU-Z])$/.exec(code);
  if (letter) return letter[1]!;
  return Object.hasOwn(NAMED_DOM_CODE_TO_PREFERENCE_KEY, code) ? NAMED_DOM_CODE_TO_PREFERENCE_KEY[code]! : null;
}

/** Scale and optionally invert a raw mouse movement axis using sensitivity (10..=400, default 100). */
export function mouseAxisDelta(movement: number, sensitivity: number, invert: boolean, baseScale: number): number {
  if (!Number.isFinite(movement) || !Number.isFinite(baseScale)) return 0;
  const clamped = Number.isFinite(sensitivity) ? Math.max(10, Math.min(400, sensitivity)) : 100;
  const delta = movement * (clamped / 100) * baseScale * (invert ? -1 : 1);
  return delta === 0 ? 0 : delta;
}

/**
 * Accumulates pointer-lock steering deltas and decays only the portion already
 * consumed by an acknowledged simulation tick, eliminating both dropped
 * sub-tick flicks and multi-tick exponential drift after stopping.
 */
export class FlightMouseAccumulator {
  private readonly decay: number;
  private readonly snapThreshold: number;
  private readonly maxAxis: number;
  private activeX = 0;
  private activeY = 0;
  private pendingX = 0;
  private pendingY = 0;
  private inFlight = false;
  private awaitingConsume = false;
  private sentTick: bigint | null = null;
  private sentAtMs = 0;

  constructor(decay = 0.2, snapThreshold = 0.75, maxAxis = 64) {
    this.decay = decay;
    this.snapThreshold = snapThreshold;
    this.maxAxis = maxAxis;
  }

  private clamp(value: number): number {
    return Math.max(-this.maxAxis, Math.min(this.maxAxis, value));
  }

  private decayAxis(value: number): number {
    const next = value * this.decay;
    return Math.abs(next) < this.snapThreshold ? 0 : next;
  }

  add(dx: number, dy: number): boolean {
    if (!Number.isFinite(dx) || !Number.isFinite(dy)) return false;
    if (dx === 0 && dy === 0) return false;
    const prevX = this.activeX + this.pendingX;
    const prevY = this.activeY + this.pendingY;
    const nextX = this.clamp(prevX + dx);
    const nextY = this.clamp(prevY + dy);
    this.pendingX = nextX - this.activeX;
    this.pendingY = nextY - this.activeY;
    return nextX !== prevX || nextY !== prevY;
  }

  peek(): { x: number; y: number } {
    return {
      x: this.clamp(this.activeX + this.pendingX),
      y: this.clamp(this.activeY + this.pendingY),
    };
  }

  hasActiveOrPending(): boolean {
    return this.activeX !== 0 || this.activeY !== 0 || this.pendingX !== 0 || this.pendingY !== 0;
  }

  beginSend(): { x: number; y: number } {
    this.activeX = this.clamp(this.activeX + this.pendingX);
    this.activeY = this.clamp(this.activeY + this.pendingY);
    this.pendingX = 0;
    this.pendingY = 0;
    this.inFlight = true;
    this.awaitingConsume = false;
    return { x: this.activeX, y: this.activeY };
  }

  finishSend(currentTick: bigint | null, nowMs: number): void {
    this.inFlight = false;
    if (this.activeX !== 0 || this.activeY !== 0) {
      this.awaitingConsume = true;
      this.sentTick = currentTick;
      this.sentAtMs = nowMs;
    } else {
      this.awaitingConsume = false;
      this.sentTick = null;
    }
  }

  abortSend(): void {
    this.inFlight = false;
    if (this.activeX !== 0 || this.activeY !== 0) {
      this.awaitingConsume = true;
    }
  }

  onTickAdvanced(tick: bigint): boolean {
    if (!this.awaitingConsume || this.inFlight) return false;
    if (this.sentTick !== null && tick <= this.sentTick) return false;
    this.activeX = this.decayAxis(this.activeX);
    this.activeY = this.decayAxis(this.activeY);
    this.awaitingConsume = false;
    return true;
  }

  onFallbackTimer(nowMs: number, maxHoldMs = 42): boolean {
    if (!this.awaitingConsume || this.inFlight) return false;
    if (nowMs - this.sentAtMs < maxHoldMs) return false;
    this.activeX = this.decayAxis(this.activeX);
    this.activeY = this.decayAxis(this.activeY);
    this.awaitingConsume = false;
    return true;
  }

  clear(): void {
    this.activeX = 0;
    this.activeY = 0;
    this.pendingX = 0;
    this.pendingY = 0;
    this.inFlight = false;
    this.awaitingConsume = false;
    this.sentTick = null;
    this.sentAtMs = 0;
  }
}

/** PlayerInput's physical aliases and the six saved menu/modifier slots. */
export function sourceMenuKeys(held: ReadonlySet<string>, bindings: readonly (string | null)[]) {
  const down = (slot: number, fallback: string) => held.has(bindings[slot] ?? fallback);
  const previous = held.has('AltLeft') || down(9, 'AltLeft');
  return {
    // The default Ctrl shortcut works on either side of the keyboard.
    // An explicit remap, including a separate right Ctrl action, wins.
    spells: down(5, 'ControlLeft') || ((bindings[5] ?? 'ControlLeft') === 'ControlLeft' &&
      held.has('ControlRight') && !bindings.includes('ControlRight')),
    information: previous || down(6, 'AltLeft'),
    mark: held.has('ShiftLeft') || down(7, 'ShiftRight'),
    next: held.has('ShiftLeft') || down(8, 'ShiftRight'),
    previous,
  };
}

/** Tab is a convenience alias only for the original Return map binding. */
export function sourceMapKey(code: string, binding: string | null): boolean {
  return code === binding || (code === 'Tab' && binding === 'Enter');
}

export function sourceKeyChoices(...names: string[]): string { return [...new Set(names)].join(' or '); }

export interface MapGestureContext {
  mapOpen: boolean;
  spellsOpen: boolean;
  controlHeld: boolean;
  cycleHeld: boolean;
}

/** Source menu ordering: spell menu first, then map close, then flight modifiers. */
export function mapGestureAdmitted(context: MapGestureContext): boolean {
  return !context.spellsOpen && (context.mapOpen || (!context.controlHeld && !context.cycleHeld));
}

/** Physical mouse edges survive a menu command clearing the outgoing input state. */
export class MapMouseChord {
  private readonly held = new Set<number>();
  private readonly consumed = new Set<number>();

  press(button: number, context: MapGestureContext): boolean {
    if (button !== 0 && button !== 2) return false;
    const bothBefore = this.held.has(0) && this.held.has(2);
    this.held.add(button);
    if (!bothBefore && this.held.has(0) && this.held.has(2) && mapGestureAdmitted(context)) {
      this.consumed.add(0); this.consumed.add(2);
      return true;
    }
    return false;
  }

  release(button: number): void { this.held.delete(button); this.consumed.delete(button); }
  isConsumed(button: number): boolean { return this.consumed.has(button); }
  clear(): void { this.held.clear(); this.consumed.clear(); }
}

/** Source modifier plus a physical casting-button edge; Alt takes precedence. */
export function markedSpellCycle(button: number, shift: boolean, alt: boolean):
  { hand: 'left' | 'right'; direction: 'next' | 'previous' } | null {
  if ((button !== 0 && button !== 2) || (!shift && !alt)) return null;
  return { hand: button === 0 ? 'left' : 'right', direction: alt ? 'previous' : 'next' };
}

/** Shift-click in the source spell menu toggles the selected hand's mark. */
export function markedSpellHand(button: number, marked: string): 'none' | 'left' | 'right' | null {
  if (button !== 0 && button !== 2) return null;
  const hand = button === 0 ? 'left' : 'right';
  return marked === hand ? 'none' : hand;
}

/** Source bare F5/F6; Alt and Shift select other source actions. */
export function sourceAudioShortcut(code: string, shift: boolean, alt: boolean, repeat: boolean):
  'toggle_sound' | 'toggle_music' | null {
  if (shift || alt || repeat) return null;
  return code === 'F5' ? 'toggle_sound' : code === 'F6' ? 'toggle_music' : null;
}

export type SourceDisplayShortcut =
  | 'toggle_player_names'
  | 'toggle_reflections'
  | 'toggle_sky'
  | 'toggle_shadows'
  | 'toggle_dynamic_lighting'
  | 'toggle_icons_map'
  | 'toggle_panel_transparency'
  | 'toggle_flat_shading';

/** Source F8 (player names) and Shift+F1..F7 display toggles from PlayerInput.cpp. */
export function sourceDisplayShortcut(code: string, shift: boolean, alt: boolean, repeat: boolean):
  SourceDisplayShortcut | null {
  if (alt || repeat) return null;
  if (!shift) return code === 'F8' ? 'toggle_player_names' : null;
  switch (code) {
    case 'F1': return 'toggle_reflections';
    case 'F2': return 'toggle_sky';
    case 'F3': return 'toggle_shadows';
    case 'F4': return 'toggle_dynamic_lighting';
    case 'F5': return 'toggle_icons_map';
    case 'F6': return 'toggle_panel_transparency';
    case 'F7': return 'toggle_flat_shading';
    default: return null;
  }
}

export type SourceViewportDirection = 'enlarge' | 'shrink';

/** Source viewport sizing shortcuts (-/=, Numpad -/+, and source [/]), yielding to rebound preference keys. */
export function sourceViewportShortcut(
  code: string,
  alt: boolean,
  ctrl: boolean,
  repeat: boolean,
  configuredKeys: readonly (string | null)[] = [],
): SourceViewportDirection | null {
  if (alt || ctrl || repeat) return null;
  if (configuredKeys.includes(code)) return null;
  if (code === 'Equal' || code === 'NumpadAdd' || code === 'BracketLeft') return 'enlarge';
  if (code === 'Minus' || code === 'NumpadSubtract' || code === 'BracketRight') return 'shrink';
  return null;
}

export function originalInput(keys: ReadonlySet<string>, mouseX = 0, mouseY = 0,
  casts: { selected?: boolean; left?: boolean; right?: boolean } = {},
  flightKeys?: readonly (string | null)[]): OriginalInput {
  const axis = (value: number) => Math.max(-64, Math.min(64, Math.round(Number.isFinite(value) ? value : 0)));
  const held = (slot: number, shortcut: string, sourceDefault: string) => {
    if (!flightKeys) return keys.has(shortcut);
    const code = flightKeys[slot];
    return Boolean(code && keys.has(code)) ||
      (code === sourceDefault && !flightKeys.includes(shortcut) && keys.has(shortcut));
  };
  const forward = held(0, 'KeyW', 'ArrowUp') || keys.has('TouchForward');
  const backward = held(1, 'KeyS', 'ArrowDown') || keys.has('TouchBackward');
  const left = held(2, 'KeyA', 'ArrowLeft'), right = held(3, 'KeyD', 'ArrowRight');
  const steer = (action: string, arrow: string) => keys.has(action) || (!flightKeys && keys.has(arrow));
  return {
    longitudinal: forward ? 'accelerate' : backward ? 'decelerate' : 'coast',
    lateral: flightKeys ? (right ? 'positive' : left ? 'negative' : 'neutral')
      : (left ? 'negative' : right ? 'positive' : 'neutral'),
    roll_axis: axis(mouseX + (steer('TouchTurnRight', 'ArrowRight') ? 28 : 0)
      - (steer('TouchTurnLeft', 'ArrowLeft') ? 28 : 0)),
    pitch_axis: axis(mouseY + (!flightKeys && keys.has('ArrowDown') ? 22 : 0)
      - (!flightKeys && keys.has('ArrowUp') ? 22 : 0)),
    cast_selected: casts.selected === true,
    cast_left: casts.left === true,
    cast_right: casts.right === true,
    show_objective: keys.has('KeyO'),
  };
}
