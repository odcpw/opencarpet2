import test from 'node:test';
import assert from 'node:assert/strict';
import { finish, surfaceFor } from '../src/tribute/living-finishes.ts';

test('every world selector has a finish independent of which slots a bank populates', () => {
  const used = new Set();
  for (const bank of [0,1,2]) {
    for (let selector=0;selector<504;selector++) {
      const kind = surfaceFor(selector,bank);
      assert.ok(kind && finish[kind],String(selector));
      used.add(kind);
    }
    assert.equal(surfaceFor(504,bank),undefined);
    assert.equal(surfaceFor(-1,bank),undefined);
  }
  assert.deepEqual(used,new Set(Object.keys(finish)));
});

test('player colors, directional poses and environment-specific art stay distinct', () => {
  for (let i=0;i<8;i++) {
    assert.equal(surfaceFor(88+i,1),'silk');
    assert.equal(surfaceFor(96+i,0),'pennant');
    assert.equal(surfaceFor(96+i,1),'energy');
    assert.equal(surfaceFor(96+i,2),'energy');
    assert.equal(surfaceFor(67+i,2),'pearl');
    assert.equal(surfaceFor(203+i,0),'rider');
  }
  for (const k of [8,11,123,132,137,140,143,155,180,184,201]) assert.equal(surfaceFor(k,0),'cloth');
  for (const k of [105,109,116,120]) assert.equal(surfaceFor(k,2),'feather');
});
