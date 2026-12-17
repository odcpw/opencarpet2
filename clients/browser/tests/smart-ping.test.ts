import { deepStrictEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';
import { DOUBLE_TAP_MS, PING_HOLD_MS, SmartPingController, type PingContext, type SmartPing, type SquadOrder } from '../src/smart-ping.ts';

const player = { targetX: 11, targetY: 12 };
const target = { targetX: 21, targetY: 22 };

function fixture() {
  const pings: [SmartPing, boolean][] = [];
  const wheel: (SquadOrder | null)[] = [];
  const controller = new SmartPingController((ping, revive) => pings.push([ping, revive]), order => wheel.push(order));
  return { controller, pings, wheel };
}

const contexts: [PingContext['kind'], SquadOrder][] = [
  ['enemy', 'attack_target'], ['castle', 'defend_castle'], ['ground', 'gather_mana'],
  ['sky', 'escort'], ['downed', 'escort'],
];

for (const [kind, order] of contexts) {
  test(`tap infers ${order} from ${kind}`, () => {
    const { controller, pings, wheel } = fixture();
    controller.press('mouse', 0);
    controller.release('mouse', 199, { kind, ...target }, player);
    controller.update(199 + DOUBLE_TAP_MS);
    deepStrictEqual(pings, [[{ order, ...target }, kind === 'downed']]);
    deepStrictEqual(wheel, []);
  });
}

const directions: [number, number, SquadOrder][] = [
  [0, -1, 'attack_target'], [0, 1, 'escort'], [-1, 0, 'gather_mana'], [1, 0, 'defend_castle'],
];

for (const [x, y, order] of directions) {
  test(`200 ms hold selects ${order} on release`, () => {
    const { controller, pings, wheel } = fixture();
    controller.press('gamepad', 100);
    controller.update(100 + PING_HOLD_MS - 1);
    equal(controller.wheelOpen, false);
    controller.update(100 + PING_HOLD_MS);
    equal(controller.wheelOpen, true);
    controller.aim(x, y);
    equal(wheel.at(-1), order);
    deepStrictEqual(pings, []);
    controller.release('gamepad', 300, { kind: 'sky', ...target }, player);
    deepStrictEqual(pings, [[{ order, ...(order === 'escort' ? player : target) }, false]]);
    equal(wheel.at(-1), null);
  });
}

test('double tap issues only escort at the player', () => {
  const { controller, pings } = fixture();
  const context = { kind: 'enemy', ...target } as const;
  controller.press('keyboard', 0);
  controller.release('keyboard', 50, context, player);
  controller.press('keyboard', 110);
  controller.release('keyboard', 160, context, player);
  controller.update(1000);
  deepStrictEqual(pings, [[{ order: 'escort', ...player }, false]]);
});

test('each downed transition emits one revive beacon and cancels the wheel', () => {
  const { controller, pings, wheel } = fixture();
  controller.press('mouse', 0);
  controller.update(200);
  controller.setDowned(true, player);
  controller.setDowned(true, player);
  controller.release('mouse', 230, { kind: 'downed', ...player }, player);
  controller.setDowned(false, player);
  controller.setDowned(true, target);
  deepStrictEqual(wheel, ['escort', null]);
  deepStrictEqual(pings, [[{ order: 'escort', ...player }, true], [{ order: 'escort', ...target }, true]]);
});
