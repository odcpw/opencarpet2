import type { FlightInput } from './flight-input';

/** Xbox, DualSense and Steam Deck use the browser's standard layout. */
export const padButton = {
  a: 0, b: 1, x: 2, y: 3, lb: 4, rb: 5, lt: 6, rt: 7,
  view: 8, start: 9, l3: 10, r3: 11, up: 12, down: 13, left: 14, right: 15,
} as const;
type Button = keyof typeof padButton;

function radial(x: number, y: number): [number, number] {
  const radius = Math.hypot(x, y);
  if (radius <= .15) return [0, 0];
  const factor = Math.min(1, (radius - .15) / .85) / radius;
  return [x * factor, y * factor];
}

export class GamepadPoller {
  private pad: Gamepad | null = null;
  private buttons = 0;
  private edges = 0;
  private releases = 0;
  private chord = false;
  private stickDirection = '';
  left: [number, number] = [0, 0];
  right: [number, number] = [0, 0];
  rightAim: [number, number] = [0, 0];
  consolePressed = false;

  get axes(): readonly number[] { return this.pad?.axes ?? []; }

  poll(flight?: FlightInput): void {
    const standard = typeof navigator.getGamepads === 'function' ? Array.from(navigator.getGamepads()) : [];
    this.pad = document.hasFocus() ? standard.find(pad => pad?.connected && pad.mapping === 'standard') ?? null : null;
    let buttons = this.pad?.buttons.slice(0, 16).reduce((mask, button, index) =>
      ((index === padButton.lt || index === padButton.rt) ? button.value > .2 : button.pressed) ? mask | (1 << index) : mask, 0) ?? 0;
    const trigger = flight?.triggers(this.pad?.buttons[padButton.lt]?.value ?? 0, this.pad?.buttons[padButton.rt]?.value ?? 0);
    const triggerMask = 3 << padButton.lt;
    if (trigger) buttons = (buttons & ~triggerMask) | (trigger.held << padButton.lt);
    this.edges = buttons & ~this.buttons;
    if (trigger) this.edges = (this.edges & ~triggerMask) | (trigger.pressed << padButton.lt);
    this.releases = this.buttons & ~buttons;
    this.buttons = buttons;
    const axes = this.pad?.axes ?? [];
    this.left = radial(axes[0] ?? 0, axes[1] ?? 0);
    const [x, y] = radial(axes[2] ?? 0, axes[3] ?? 0);
    this.rightAim = [x, y];
    const curve = (value: number) => value * Math.abs(value) ** .4;
    this.right = [curve(x), curve(y)];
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
