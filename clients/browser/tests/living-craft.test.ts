import assert from 'node:assert/strict';
import test from 'node:test';
import { flightProp } from '../src/tribute/living-craft.ts';

test('all owners and both sets of arrow views include the day and underground extents', () => {
  for (let i=88; i<=95; i++) {
    for (const height of [84,85]) assert.equal(flightProp(i,58,height),'balloon');
  }
  const arrows = [[18,24],[35,14],[50,12],[38,18],[40,31]];
  for (const [base, rows] of [
    [105,arrows],
    [116,[[18,24],[36,14],[50,12],[38,17],[34,31]]],
    [116,[[18,24],[35,14],[50,12],[38,18],[33,31]]],
  ] as const) {
    for (const [view, [width,height]] of rows.entries()) {
      assert.equal(flightProp(base+view,width!,height!), base===105 ? 'arrow' : 'flaming');
    }
  }
  for (let i=0; i<504; i++) assert.equal(flightProp(i,32,32),undefined);
  assert.equal(flightProp(96,58,85),undefined);
  assert.equal(flightProp(111,18,24),undefined);
});
