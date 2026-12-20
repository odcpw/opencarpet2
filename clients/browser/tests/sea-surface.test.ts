import assert from 'node:assert/strict';
import test from 'node:test';
import { RepeatWrapping } from 'three';
import { seaCurvature, seaSurface } from '../src/tribute/sea-surface.ts';

test('ocean slope and curvature follow the same wrapped height on both axes', () => {
  const texture=seaSurface(), {width,height,data}=texture.image;
  assert.equal(texture.wrapS,RepeatWrapping);
  assert.equal(texture.wrapT,RepeatWrapping);
  assert.equal(texture.generateMipmaps,true);
  const h=(x:number,z:number)=>data[((x+width)%width+width*((z+height)%height))*4+2]!;
  let tests=0;
  for(let z=0;z<height;z++) for(let x=0;x<width;x++){
    if(x!==0 && z!==0) continue;
    const at=4*(x+width*z), a=h(x-1,z), b=h(x+1,z), c=h(x,z-1), d=h(x,z+1);
    if([a,b,c,d,h(x,z)].some(v=>v===0||v===255)) continue;
    for(const [i,delta] of [b-a,d-c].entries()) {
      if(Math.abs(delta)<2) continue;
      assert.equal(Math.sign(data[at+i]!-127.5),Math.sign(delta));
      tests++;
    }
    const curvature=4*h(x,z)-a-b-c-d;
    if(Math.abs(curvature)>4) assert.equal(Math.sign(data[at+3]!-104),Math.sign(curvature));
  }
  assert.ok(tests>600);
  texture.dispose();
});

test('orbital waves close on the world seam and leave a positive water column and Jacobian',async()=>{
  const { registerHooks }=await import('node:module');
  const hook=registerHooks({resolve(spec,context,next){
    return next(spec==='./shore-distance'?spec+'.ts':spec,context);
  }});
  const { swells,swellGeometry }=await import('../src/tribute/living-swell.ts');
  hook.deregister();
  let height=0,strain=0;
  for(const [kx,kz,a] of swells){
    assert.ok(Number.isInteger(kx)&&Number.isInteger(kz));
    height+=a;
    strain+=a*Math.hypot(kx,kz)*2*Math.PI/1024;
  }
  assert.ok(height<.24);
  assert.ok((1-strain)**2>.45);
  const g=swellGeometry(),p=g.getAttribute('position'),indices=g.index!.array;
  let at=0;
  for(const group of g.groups){
    assert.equal(group.start,at);
    assert.ok(group.count<=3*1024);
    at+=group.count;
  }
  assert.equal(at,indices.length);
  const edges=new Map<number,number>();
  for(let i=0;i<indices.length;i+=3){
    const a=indices[i]!,b=indices[i+1]!,c=indices[i+2]!;
    const area=(p.getZ(b)-p.getZ(a))*(p.getX(c)-p.getX(a))-
      (p.getX(b)-p.getX(a))*(p.getZ(c)-p.getZ(a));
    assert.ok(area>0);
    for(const [u,v] of [[a,b],[b,c],[c,a]] as const){
      const edge=Math.min(u,v)*p.count+Math.max(u,v);
      edges.set(edge,(edges.get(edge)??0)+1);
    }
  }
  // The only open edges must form the outer loop beyond the fog horizon.
  for(const [edge,count] of edges){
    if(count===2) continue;
    assert.equal(count,1);
    for(const v of [Math.floor(edge/p.count),edge%p.count]){
      assert.ok(Math.hypot(p.getX(v),p.getZ(v))>900);
    }
  }
  g.dispose();
});

test('wrapped wave curvature follows the long waves through edges and saddles', () => {
  const data=seaCurvature();
  const sample=(x:number,z:number,channel:number)=>data[4*((x&255)+((z&255)<<8))+channel]!;
  const height=(x:number,z:number)=>sample(x,z,3);
  let axes=0, mixed=0;
  for(let z=0;z<256;z++) for(let x=0;x<256;x++) {
    if(x!==0 && z!==0 && (x+z)%31) continue;
    const dx=height(x+1,z)+height(x-1,z)-2*height(x,z);
    const dz=height(x,z+1)+height(x,z-1)-2*height(x,z);
    const dxz=(height(x+1,z+1)+height(x-1,z-1)-height(x+1,z-1)-height(x-1,z+1))*.25;
    for(const [c,d] of [dx,dxz,dz].entries()) {
      if(Math.abs(d)<(c===1?1:3) || Math.abs(height(x,z)-128)>80)continue;
      assert.equal(Math.sign(sample(x,z,c)-128),Math.sign(d));
      if(c===1) mixed++; else axes++;
    }
  }
  assert.ok(axes>250 && mixed>200);
});
