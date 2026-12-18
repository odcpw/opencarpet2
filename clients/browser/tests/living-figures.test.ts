import assert from 'node:assert/strict';
import test from 'node:test';
import { stepOffset } from '../src/tribute/living-figures.ts';

test('embroidery follows the top row of each walk frame and returns with the pose', () => {
  const pixels = new Uint8Array(24 * 53);
  pixels[24] = 43;
  assert.equal(stepOffset(pixels,24),1);
  pixels[23] = 43;
  assert.equal(stepOffset(pixels,24),0);
  pixels[23] = 0;
  assert.equal(stepOffset(pixels,24),1);
  pixels[0] = 253;
  assert.equal(stepOffset(pixels,24),0);
});
