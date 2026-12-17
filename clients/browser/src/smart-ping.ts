export const PING_HOLD_MS = 200;
export const DOUBLE_TAP_MS = 250;

export const pingOrders = {
  attack_target: { label: 'Attack Target', icon: '⚔', direction: 'up' },
  escort: { label: 'Form Up / Escort', icon: '➶', direction: 'down' },
  gather_mana: { label: 'Gather Mana', icon: '◆', direction: 'left' },
  defend_castle: { label: 'Defend Castle', icon: '♜', direction: 'right' },
} as const;

export type SquadOrder = keyof typeof pingOrders;
export type PingTarget = { targetX: number; targetY: number };
export type PingContext = PingTarget & { kind: 'enemy' | 'castle' | 'ground' | 'sky' | 'downed' };
export type SmartPing = PingTarget & { order: SquadOrder };
export type PingInput = 'mouse' | 'keyboard' | 'gamepad';

const contextualOrders: Record<PingContext['kind'], SquadOrder> = {
  enemy: 'attack_target', castle: 'defend_castle', ground: 'gather_mana', sky: 'escort', downed: 'escort',
};

export class SmartPingController {
  private held: { input: PingInput; since: number } | null = null;
  private tap: { at: number; context: PingContext } | null = null;
  private downed = false;
  private selection: SquadOrder = 'escort';
  private readonly emit: (ping: SmartPing, revive: boolean) => void;
  private readonly drawWheel: (selection: SquadOrder | null) => void;
  wheelOpen = false;

  constructor(
    emit: (ping: SmartPing, revive: boolean) => void,
    drawWheel: (selection: SquadOrder | null) => void = () => {},
  ) {
    this.emit = emit;
    this.drawWheel = drawWheel;
  }

  press(input: PingInput, now: number): void {
    if (this.held) return;
    this.update(now);
    this.held = { input, since: now };
  }

  isHeld(input: PingInput): boolean {
    return this.held?.input === input;
  }

  update(now: number): void {
    if (this.tap && now - this.tap.at >= DOUBLE_TAP_MS &&
        (!this.held || now - this.held.since >= PING_HOLD_MS)) {
      const { context } = this.tap;
      this.tap = null;
      this.send(contextualOrders[context.kind], context, context.kind === 'downed');
    }
    if (this.held && !this.wheelOpen && now - this.held.since >= PING_HOLD_MS) {
      this.wheelOpen = true;
      this.selection = 'escort';
      this.drawWheel(this.selection);
    }
  }

  aim(x: number, y: number): void {
    if (!this.wheelOpen || Math.hypot(x, y) < 0.25) return;
    const order = Math.abs(x) > Math.abs(y)
      ? (x < 0 ? 'gather_mana' : 'defend_castle')
      : (y < 0 ? 'attack_target' : 'escort');
    if (order === this.selection) return;
    this.selection = order;
    this.drawWheel(order);
  }

  release(input: PingInput, now: number, context: PingContext, player: PingTarget): void {
    if (input !== this.held?.input) return;
    this.update(now);
    this.held = null;
    if (this.wheelOpen) {
      this.wheelOpen = false;
      this.drawWheel(null);
      this.send(this.selection, this.selection === 'escort' ? player : context);
    } else if (context.kind === 'downed') {
      this.tap = null;
      this.send('escort', context, true);
    } else if (this.tap) {
      this.send('escort', player);
      this.tap = null;
    } else {
      this.tap = { at: now, context };
    }
  }

  setDowned(downed: boolean, player: PingTarget): void {
    if (downed && !this.downed) {
      this.cancel();
      this.send('escort', player, true);
    }
    this.downed = downed;
  }

  send(order: SquadOrder, { targetX, targetY }: PingTarget, revive = false): void {
    this.emit({ order, targetX, targetY }, revive);
  }

  cancel(): void {
    this.held = null;
    this.tap = null;
    if (this.wheelOpen) {
      this.wheelOpen = false;
      this.drawWheel(null);
    }
  }
}
