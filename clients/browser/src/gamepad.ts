import type { FlightInput } from './flight-input';

/** Xbox, DualSense and Steam Deck use the browser's standard layout. */
export const padButton = {
  a: 0, b: 1, x: 2, y: 3, lb: 4, rb: 5, lt: 6, rt: 7,
  view: 8, start: 9, l3: 10, r3: 11, up: 12, down: 13, left: 14, right: 15,
} as const;
type Button = keyof typeof padButton;

export type JoystickPreferences = {
  input_device?: string;
  joystick_response?: 'analogue' | 'digital';
  joystick_dead_zone?: number;
  joystick_calibration?: { minimum: number[]; center: number[]; maximum: number[] };
};

function radial(x: number, y: number, dead = .15): [number, number] {
  const radius = Math.hypot(x, y);
  if (radius <= dead) return [0, 0];
  const factor = Math.min(1, (radius - dead) / (1 - dead)) / radius;
  return [x * factor, y * factor];
}

export class GamepadPoller {
  private pad: Gamepad | null = null;
  private buttons = 0;
  private blocked = 0;
  private rawFlight = false;
  private edges = 0;
  private releases = 0;
  private chord = false;
  private stickDirection = '';
  left: [number, number] = [0, 0];
  right: [number, number] = [0, 0];
  rightAim: [number, number] = [0, 0];
  consolePressed = false;

  private profile: JoystickPreferences = {};
  private stick: [number, number] = [0, 0];
  axes: readonly number[] = [];

  configure(prefs: JoystickPreferences): void {
    this.profile = prefs.input_device === 'joystick' ? prefs : {};
  }

  get deadZone(): number { return this.profile.joystick_dead_zone ?? 15; }
  get digital(): boolean { return this.profile.joystick_response === 'digital'; }
  get standard(): boolean { return this.pad?.mapping === 'standard' && this.pad.axes.length >= 4; }

  // The calibration scroll needs the unfiltered steering stick, even while
  // the previous profile still has a mouse or a different centre selected.
  sample() {
    return { connected: this.connected(), roll: this.stick[0], pitch: this.stick[1], down: this.held('a') };
  }

  private axis(index: 0 | 1): number {
    if (!this.pad) return 0;
    const v = this.stick[index], c = this.profile.joystick_calibration;
    if (!c) return v / 32767;
    const delta = v - c.center[index]!;
    const range = delta < 0 ? c.center[index]! - c.minimum[index]! : c.maximum[index]! - c.center[index]!;
    return Math.max(-1, Math.min(1, delta / range));
  }

  private activePad(): Gamepad | null {
    if (!document.hasFocus() || typeof navigator.getGamepads !== 'function') return null;
    try {
      const pads = Array.from(navigator.getGamepads()).filter((pad): pad is Gamepad =>
        !!pad?.connected && pad.axes.length >= 2 && pad.buttons.length > 0);
      return pads.find(p => p.index === this.pad?.index) ?? pads.find(p => p.mapping === 'standard') ?? pads[0] ?? null;
    } catch {
      // A host may deny Gamepad access. Keyboard and mouse must still work.
      return null;
    }
  }

  poll(flight?: FlightInput, inFlight = false): void {
    const previous = this.pad;
    this.pad = this.activePad();
    const pad = this.pad, axes = pad?.axes ?? [];
    const offset = this.standard ? 2 : 0;
    this.stick = [Math.round((axes[offset] ?? 0) * 32767), Math.round((axes[offset + 1] ?? 0) * 32767)];
    const u = this.axis(0), v = this.axis(1);
    this.axes = this.standard ? [axes[0]!, axes[1]!, u, v] : [0, 0, u, v];
    this.left = this.standard ? radial(axes[0]!, axes[1]!) : radial(u, v, this.deadZone / 100);
    const [x, y] = radial(u, v, this.deadZone / 100);
    this.rightAim = [x, y];
    const curve = (value: number) => value * Math.abs(value) ** .4;
    this.right = [curve(x), curve(y)];

    // A two-axis USB joystick has no standard trigger layout. The first
    // two buttons select/back in menus and cast left/right in flight.
    const rawFlight = !!pad && !this.standard && inFlight;
    const held = pad?.buttons.slice(0, 16).reduce((mask, button, index) => {
      const trigger = index === padButton.lt || index === padButton.rt;
      return button.pressed || (trigger && button.value > .2) ? mask | (1 << index) : mask;
    }, 0) ?? 0;
    // The press that reveals a pad to Firefox must not also accept/cancel
    // the scroll. Likewise, a held menu button must not fire on takeoff.
    if (pad && (!previous || previous.index !== pad.index || previous.id !== pad.id)) this.blocked = held;
    if (rawFlight !== this.rawFlight) this.blocked |= held & 3;
    this.rawFlight = rawFlight;
    this.blocked &= held;
    let buttons = held & ~this.blocked;
    if (rawFlight) buttons &= ~3;
    const value = (i: number) => (this.blocked & (1 << i)) ? 0 : pad?.buttons[i]?.value ?? 0;
    const trigger = flight?.triggers(value(rawFlight ? 0 : padButton.lt), value(rawFlight ? 1 : padButton.rt));
    const triggerMask = 3 << padButton.lt;
    if (trigger) buttons = (buttons & ~triggerMask) | (trigger.held << padButton.lt);
    this.edges = buttons & ~this.buttons;
    if (trigger) this.edges = (this.edges & ~triggerMask) | (trigger.pressed << padButton.lt);
    this.releases = this.buttons & ~buttons;
    this.buttons = buttons;
    const chord = this.held('l3') && this.held('r3');
    this.consolePressed = chord && !this.chord;
    this.chord = chord;
  }

  held(button: Button): boolean { return (this.buttons & (1 << padButton[button])) !== 0; }
  connected(): boolean { return this.pad !== null; }
  pressed(button: Button): boolean { return (this.edges & (1 << padButton[button])) !== 0; }
  released(button: Button): boolean { return (this.releases & (1 << padButton[button])) !== 0; }

  direction(includeStick = false): 'left' | 'right' | 'up' | 'down' | undefined {
    for (const direction of ['left', 'right', 'up', 'down'] as const) if (this.pressed(direction)) return direction;
    if (!includeStick) { this.stickDirection = ''; return; }
    const [x, y] = this.left;
    const dir = Math.max(Math.abs(x), Math.abs(y)) < .45 ? undefined :
      Math.abs(x) > Math.abs(y) ? (x > 0 ? 'right' : 'left') : (y > 0 ? 'down' : 'up');
    const previous = this.stickDirection;
    this.stickDirection = dir ?? '';
    return dir !== previous ? dir : undefined;
  }

  rumble(strongMagnitude: number, weakMagnitude: number, duration: number): void {
    const actuator = this.pad?.vibrationActuator;
    if (actuator?.playEffect) void actuator.playEffect('dual-rumble', {
      startDelay: 0, duration, strongMagnitude, weakMagnitude,
    }).catch(() => {});
  }
}

/** Move focus among real menu controls in document order. */
export function gamepadMenu(gamepad: GamepadPoller, root: ParentNode): void {
  const items = Array.from(root.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')).filter(button => button.getClientRects().length > 0);
  if (!items.length) return;
  const focus = items.findIndex(button => button === document.activeElement);
  const direction = gamepad.direction(true);
  if (direction) {
    const offset = direction === 'left' || direction === 'up' ? -1 : 1;
    const next = focus < 0 ? 0 : (focus + offset + items.length) % items.length;
    items[next]?.focus({preventScroll: true});
  }
  if (gamepad.pressed('a')) items[Math.max(0, focus)]?.click();
}
