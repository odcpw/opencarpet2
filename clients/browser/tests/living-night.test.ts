import assert from 'node:assert/strict';
import test from 'node:test';
import { lunarSurface } from '../src/tribute/living-night.ts';

test('the moon keeps the same relief and dark basins across restarts',()=>{
  const a=lunarSurface(),b=lunarSurface();
  const {data,width,height}=a.image;
  assert.deepEqual(data,b.image.data);
  assert.equal(a.generateMipmaps,true);
  assert.equal(data.length,4*width*height);
  let highlands=0,basins=0,rims=0;
  for(let i=0;i<data.length;i+=4){
    if(data[i+2]!>200) highlands++;
    if(data[i+2]!<165) basins++;
    if(Math.abs(data[i]!-128)+Math.abs(data[i+1]!-128)>32)rims++;
  }
  assert.ok(highlands>.1*width*height);
  assert.ok(basins>.01*width*height);
  assert.ok(rims>.01*width*height);
  a.dispose();b.dispose();
});
