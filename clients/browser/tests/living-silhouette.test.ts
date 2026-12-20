import assert from 'node:assert/strict';
import test from 'node:test';
import { SilhouetteField, SilhouetteFrames } from '../src/tribute/living-silhouette.ts';

test('animated normals match a fresh solve through palette changes and eviction', () => {
  const field = new SilhouetteField(), frames = new SilhouetteFrames(2 * 34 * 17 * 4);
  const poses = [0, 1, 2].map(n => Uint8Array.from({ length: 34 * 17 },
    (_, i) => Math.hypot(i % 34 - 10 - n, Math.floor(i / 34) - 8) < 7 ? 9 : 0));
  const data = new Uint8Array(34 * 17 * 4);
  for (const i of [0, 1, 0, 2, 0]) {
    const mask = poses[i]!;
    const fresh = new Uint8Array(data.length);
    new SilhouetteField().write(mask, 34, 17, fresh);
    assert.equal(field.write(mask, 34, 17, data, frames), true);
    assert.deepEqual(data, fresh);
    assert.equal(field.write(mask.map(b => b ? 18 : 0), 34, 17, data, frames), false);
  }
  assert.equal(frames.restore(poses[0]!, 34, data), undefined);
  assert.equal(typeof frames.restore(poses[1]!, 34, data), 'number', 'least recent pose was evicted');
  assert.equal(typeof frames.restore(poses[0]!, 17, data), 'number', 'shape depends on row stride');
});

test('a hash match alone cannot replace a different silhouette', () => {
  const field = new SilhouetteField(), frames = new SilhouetteFrames();
  const pixels = Uint8Array.of(1, 0, 1, 0, 0, 0);
  const data = new Uint8Array(24);
  const key = frames.restore(pixels, 3, data)!;
  // Simulate a different outline in the same hash bucket.
  frames.remember(key, 3, new Uint8Array(24).fill(255));
  assert.equal(field.write(pixels, 3, 2, data, frames), true);
  const fresh = new Uint8Array(24);
  field.write(pixels, 3, 2, fresh);
  assert.deepEqual(data, fresh);
});

test('a circular mask produces hemispherical normals across small and large creatures', () => {
  const field=new SilhouetteField();
  for(const size of [81,15,127,31,51]) {
    const center=(size-1)/2, radius=center+.3;
    const mask=Uint8Array.from({ length:size*size },(_,i)=>
      Math.hypot(i%size-center,Math.floor(i/size)-center)<radius ? 5 : 0);
    const data=new Uint8Array(size*size*4);
    assert.equal(field.write(mask,size,size,data),true);
    let total=0, count=0;
    for (let i=0;i<mask.length;i++) {
      assert.equal(data[4*i+3],mask[i]?255:0);
      if (!mask[i]) continue;
      const nx=data[4*i]!/127.5-1, ny=data[4*i+1]!/127.5-1, nz=data[4*i+2]!/127.5-1;
      assert.ok(nz>=0 && Math.abs(Math.hypot(nx,ny,nz)-1)<.008);
      const x=i%size-center, y=Math.floor(i/size)-center;
      if (Math.hypot(x,y)>center-1) continue;
      total+=Math.hypot(nx-x/radius,ny+y/radius);
      count++;
    }
    assert.ok(total/count<.03);
  }
});

test('each limb has two curved sides and palette changes do not invalidate the mask', () => {
  const field=new SilhouetteField();
  const pixels=Uint8Array.of(3,4,5,0,1,2,1,0,3,4,5,0,1,2,1,0,3,4,5,0,1,2,1,0);
  const rgba=new Uint8Array(4*pixels.length);
  assert.equal(field.write(pixels,8,3,rgba),true);
  for(const x of [0,4]) {
    assert.ok(rgba[4*(8+x)]!<80);
    assert.ok(rgba[4*(10+x)]!>175);
    assert.equal(rgba[4*(11+x)+3],0);
  }
  pixels[4]=149;
  assert.equal(field.write(pixels,8,3,rgba),false);
  pixels.fill(0);
  assert.equal(field.write(pixels,8,3,rgba),true);
  assert.ok(rgba.every(v=>v===0));
});
