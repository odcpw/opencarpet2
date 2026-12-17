import { strict as assert } from 'node:assert';
import test from 'node:test';
import { ScorchGrid } from '../src/tribute/living-scorch.ts';

test('impact broad phase includes all corners and both ends of the native burn list', () => {
  const grid=new ScorchGrid();
  const centers=new Float32Array(64).fill(104), radii=new Float32Array(32).fill(2);
  centers[0]=centers[1]=.5;
  centers[62]=centers[63]=1023.5;
  grid.update(32,centers,radii);
  const bits=grid.texture.image.data;
  for (const i of [0,63,63*64,4095]) assert.equal(bits[i],0x80000001);
  assert.equal(bits[6+6*64],0x7ffffffe);
  assert.equal(bits[7+6*64],0);
  const version=grid.texture.version;
  centers[4]=105;
  grid.update(32,centers,radii);
  assert.equal(grid.texture.version,version,'moving within a cell should not upload another grid');
  centers[4]=113;
  grid.update(32,centers,radii);
  assert.equal(bits[7+6*64],4,'overlap a second cell even when the list stays full');
  grid.update(0,centers,radii);
  assert.ok(bits.every(v=>!v));
  grid.texture.dispose();
});

test('the grid never rejects a point inside a mark as the carpet crosses the seam', () => {
  const grid=new ScorchGrid();
  const centers=Float32Array.from({length:64},(_,i)=>(i*i*4.6813)%1024);
  const radii=Float32Array.from({length:32},(_,i)=>1.65+(i/32)*1.3);
  grid.update(32,centers,radii);
  const bits=grid.texture.image.data;
  for(let i=0;i<32;i++) for(let a=0;a<6.28;a+=.08) {
    const x=centers[2*i]!+radii[i]!*Math.cos(a)-1024;
    const y=centers[2*i+1]!+radii[i]!*Math.sin(a)+1024;
    const cell=(Math.floor(x/16)&63)+(Math.floor(y/16)&63)*64;
    assert.ok((bits[cell]! & (1<<i))!==0);
  }
  grid.texture.dispose();
});
