import assert from 'node:assert/strict';
import test from 'node:test';
import * as THREE from 'three';
import { registerHooks } from 'node:module';
const hook=registerHooks({ resolve(specifier,context,next) {
  return next(/^\.{1,2}\/[\w/-]+$/.test(specifier)?specifier+'.ts':specifier,context);
} });
const { LivingVisibility } = await import('../src/tribute/living-visibility.ts');
const { sourceChunkData } = await import('../src/tribute/voxel-terrain.ts');
const { openTerrain } = await import('../src/tribute/living-bedrock.ts');
const { LivingAir } = await import('../src/tribute/living-air.ts');
const { cragGeometry, RELIEF_BATCH_TRIANGLES } = await import('../src/tribute/living-relief.ts');
const { landscapePixels } = await import('../src/tribute/surface-field.ts');
hook.deregister();

test('light camera caches static surfaces, tracks edits and restores materials on failure', () => {
  const pass=new LivingVisibility(true), scene=new THREE.Scene(), group=new THREE.Group();
  const mesh:THREE.Mesh=new THREE.Mesh(new THREE.BoxGeometry(),new THREE.ShaderMaterial());
  const original=mesh.material;
  group.add(mesh); scene.add(group);
  pass.register(group,true);
  let draws=0,fail=false;
  const previous=new THREE.WebGLRenderTarget(2,2);
  let target=previous;
  const renderer={
    getRenderTarget:()=>target,
    setRenderTarget:(next:THREE.WebGLRenderTarget)=>{target=next;},
    clear:()=>{},
    render:(world:THREE.Scene,cam:THREE.Camera)=>{
      draws++;
      assert.ok(cam.layers.test(mesh.layers));
      assert.equal(world,scene);
      assert.notEqual(mesh.material,original);
      assert.equal(target.depthTexture?.compareFunction,THREE.LessEqualCompare);
      if(fail) {
        assert.ok(Array.isArray(mesh.material));
        assert.notEqual(mesh.material[0],replaced[0]);
        throw Error('context lost');
      }
    }
  } as THREE.WebGLRenderer;
  const camera=new THREE.PerspectiveCamera(58,1.6,.25,900);
  const sun=new THREE.Vector3(.4,.13,-1).normalize();
  const draw=(rev=0,forest=0,now=0,enabled=true)=>pass.update(renderer,scene,camera,sun,rev,forest,now,enabled,true);
  draw(); draw();
  assert.equal(draws,1);
  camera.position.x+=9;
  draw(); draw(1); draw(1,10); draw(1,10,.01);
  assert.equal(draws,4);
  draw(1,10,.1);
  assert.equal(draws,5);
  draw(1,20,1,false);
  assert.equal(pass.uniforms.occlusion.value,0);
  assert.equal(draws,5);
  pass.invalidate();
  draw(1,10,.1);
  assert.equal(draws,6);
  const replaced=mesh.material=[new THREE.ShaderMaterial()];
  fail=true;
  assert.throws(()=>draw(2),/context lost/);
  assert.equal(mesh.material,replaced);
  assert.equal(target,previous);
  pass.dispose();
  assert.equal(mesh.layers.mask,1);
  previous.dispose(); original.dispose(); replaced[0]!.dispose(); mesh.geometry.dispose();
});

test('caves use view depth alone and honour the flight viewport within the canvas', () => {
  const pass=new LivingVisibility(false);
  const camera=new THREE.PerspectiveCamera(58,1.6,.25,900);
  const target=new THREE.WebGLRenderTarget(800,600,{depthTexture:new THREE.DepthTexture(800,600)});
  pass.update({} as THREE.WebGLRenderer,new THREE.Scene(),camera,new THREE.Vector3(),0,0,0,true,false);
  pass.bind(target,camera,{x:0,y:150,width:400,height:300});
  assert.equal(pass.uniforms.lightDepth.value,null);
  assert.equal(pass.uniforms.worldDepth.value,target.depthTexture);
  assert.deepEqual(pass.uniforms.depthRect.value.toArray(),[0,.25,.5,.5]);
  pass.dispose(); target.dispose();
});

test('cliff refinement preserves shared edges, map cells, flat ground and architecture', () => {
  const mesh=new THREE.BufferGeometry();
  const pos=[0,4,0, 0,14,4, 4,14,4, 0,4,0, 4,14,4, 4,4,0];
  mesh.setAttribute('position',new THREE.Float32BufferAttribute(pos,3));
  mesh.setAttribute('normal',new THREE.Float32BufferAttribute(Array(6).fill([0,1,0]).flat(),3));
  mesh.setAttribute('tileUv',new THREE.Float32BufferAttribute([0,0,0,1,1,1,0,0,1,1,1,0],2));
  mesh.setAttribute('mapUv',new THREE.Float32BufferAttribute(Array(12).fill(.25),2));
  const p={heights:new Uint8Array(65536).fill(8),types:new Uint8Array(65536).fill(1)} as Parameters<typeof cragGeometry>[3];
  assert.equal(cragGeometry(mesh,0,0,p),mesh);
  p.heights[256]=p.heights[257]=28;
  const result=cragGeometry(mesh,0,0,p);
  const xyz=result.getAttribute('position'), offsets=result.getAttribute('crag');
  assert.ok(xyz.count>6 && result.index!.count>6);
  assert.ok(result.index!.array.every(i=>i<xyz.count));
  assert.ok(offsets.array.some(x=>x!==0));
  const seen=new Map<number,number>();
  let shared=0;
  for(let i=0;i<xyz.count;i++){
    assert.equal(result.getAttribute('tileUv').getX(i),xyz.getX(i)/4);
    assert.equal(result.getAttribute('mapUv').getX(i),.25);
    if(xyz.getX(i)!==xyz.getZ(i)) continue;
    if(seen.has(xyz.getX(i))) {
      assert.equal(offsets.getX(i),seen.get(xyz.getX(i)));
      shared++;
    }
    seen.set(xyz.getX(i),offsets.getX(i));
  }
  assert.equal(shared,seen.size);
  // Exercise both vertical projections too. The mesh need not know which
  // copy of a wrapped world is being presented.
  mesh.setAttribute('normal',new THREE.Float32BufferAttribute(Array(6).fill([.48,.36,.8]).flat(),3));
  const bed=cragGeometry(mesh,0,0,p);
  assert.notDeepEqual(bed.getAttribute('crag').array,offsets.array);
  for (const [x,z] of [[16,0],[0,-16],[-16,16]]) {
    const wrapped=cragGeometry(mesh,x,z,p);
    assert.deepEqual(wrapped.getAttribute('crag').array,bed.getAttribute('crag').array);
    wrapped.dispose();
  }
  for (const biome of ['day', 'night', 'cave'] as const) {
    const volcanic = biome === 'cave';
    const original = cragGeometry(mesh,0,0,p,volcanic);
    // A worker owns its own module caches, so transfer a separate copy.
    const baked = structuredClone(landscapePixels(biome, true));
    const received = structuredClone(baked, {transfer: [baked.packed.buffer, baked.relief.strata.buffer]});
    assert.equal(received.relief.stone.buffer, received.packed.buffer);
    const prepared = cragGeometry(mesh,0,0,p,volcanic,received.relief);
    assert.deepEqual(prepared.getAttribute('crag').array, original.getAttribute('crag').array);
    original.dispose();
    prepared.dispose();
  }
  bed.dispose();
  p.types[0]=23;
  assert.equal(cragGeometry(mesh,0,0,p),mesh);
  mesh.dispose(); result.dispose();
});

test('aerial lighting uses the flight rect, follows the camera and leaves no active target on failure', () => {
  const pass=new LivingVisibility(true), air=new LivingAir(pass);
  const camera=new THREE.PerspectiveCamera(58,1.6,.25,900);
  camera.position.set(198,25,115);
  camera.rotation.set(-.36,.9,-.12);
  camera.updateMatrixWorld();
  const previous=new THREE.WebGLRenderTarget(2,2);
  let active=previous, fail=false;
  const sizes:number[][]=[];
  const renderer={
    getRenderTarget:()=>active,
    setRenderTarget:(target:THREE.WebGLRenderTarget)=>{active=target;},
    render:(mesh:THREE.Mesh<THREE.PlaneGeometry,THREE.RawShaderMaterial>)=>{
      assert.equal(mesh.material.uniforms.lightDepth,pass.uniforms.lightDepth);
      assert.equal(active.depthBuffer,false);
      sizes.push([active.width,active.height]);
      if(fail) throw Error('context lost');
    }
  } as unknown as THREE.WebGLRenderer;
  const sun=new THREE.Vector3(1,1,0).normalize();
  air.update(renderer,camera,sun,'day',1600,900,false);
  assert.equal(air.uniforms.airDensity.value,0);
  pass.uniforms.shadowStrength.value=1;
  air.update(renderer,camera,sun,'day',1600,900,false);
  assert.ok(air.uniforms.airDensity.value>0);
  assert.equal(air.uniforms.airUp.value.w,25);
  const up=new THREE.Vector3(0,1,0).transformDirection(camera.matrixWorldInverse);
  assert.ok(up.distanceTo(new THREE.Vector3().copy(air.uniforms.airUp.value))<1e-6);
  assert.equal(active,previous);
  air.update(renderer,camera,sun,'night',497,151,true);
  air.update(renderer,camera,sun,'cave',1600,900,true);
  assert.equal(air.uniforms.airDensity.value,0);
  assert.deepEqual(sizes,[[267,150],[125,38]]);
  fail=true;
  assert.throws(()=>air.update(renderer,camera,sun,'fire_night',800,600,false),/context lost/);
  assert.equal(active,previous);
  assert.equal(air.uniforms.airDensity.value,0);
  previous.dispose(); air.dispose(); pass.dispose();
});


test('the open terrain path tracks building and destruction at all four chunk boundaries', () => {
  const types=new Uint8Array(256*256).fill(6);
  for(const [cx,cz] of [[0,0],[15,15],[3,7]]) {
    for(const [dx,dz] of [[0,0],[15,0],[0,15],[15,15]]) {
      const offset=(cz*16+dz)*256+cx*16+dx;
      for(const id of [7,8,9,21,27,34]) {
        types[offset]=id;
        assert.equal(openTerrain(types,cx,cz),false);
        assert.equal(openTerrain(types,(cx+1)%16,cz),true);
        assert.equal(openTerrain(types,cx,(cz+1)%16),true);
      }
      types[offset]=35;
      assert.equal(openTerrain(types,cx,cz),true);
    }
  }
});


test('a densely refined ridge draws every triangle once, in bounded groups for the same material', () => {
  const planes={heights:Uint8Array.from({length:65536},(_,i)=>(i&1)?8:52),
    types:new Uint8Array(65536),angles:new Uint8Array(65536)} as Parameters<typeof cragGeometry>[3];
  const bank={count:16,uv_groups:[[[0,0],[1,0],[0,1],[1,1]]]} as Parameters<typeof sourceChunkData>[3];
  const src=sourceChunkData(15,15,planes,bank);
  const base=new THREE.BufferGeometry();
  base.setAttribute('position',new THREE.Float32BufferAttribute(src.positions,3));
  base.setAttribute('normal',new THREE.Float32BufferAttribute(src.normals,3));
  base.setAttribute('tileUv',new THREE.Float32BufferAttribute(src.tileUvs,2));
  base.setAttribute('mapUv',new THREE.Float32BufferAttribute(src.mapUvs,2));
  const ridge=cragGeometry(base,15,15,planes);
  assert.equal(ridge.index!.count,16*16*2*8*8*3);
  assert.ok(ridge.groups.length>1);
  let drawn=0;
  for(const range of ridge.groups){
    assert.equal(range.materialIndex,0);
    assert.equal(range.start,drawn);
    assert.equal(range.count%3,0);
    assert.ok(range.count>0&&range.count<=3*RELIEF_BATCH_TRIANGLES);
    drawn+=range.count;
  }
  assert.equal(drawn,ridge.index!.count);
  base.dispose();ridge.dispose();
});

test('cave air integrates the current light field without a solar shadow map',()=>{
  const lighting=new LivingVisibility(false),light=new THREE.DataTexture(),drift=new THREE.DataTexture();
  const air=new LivingAir(lighting,{light,drift});
  const camera=new THREE.PerspectiveCamera(62,1.6,.25,900);
  camera.position.set(12,8,455);
  camera.rotation.set(-.4,1.2,.7);
  camera.updateMatrixWorld();
  let target:THREE.WebGLRenderTarget|null=null;
  let calls=0;
  const renderer={
    getRenderTarget:()=>target,
    setRenderTarget:(v:THREE.WebGLRenderTarget|null)=>{target=v;},
    render:(mesh:THREE.Mesh<THREE.PlaneGeometry,THREE.RawShaderMaterial>)=>{
      calls++;
      const u=mesh.material.uniforms;
      assert.equal(u.energy!.value,light);
      assert.equal(u.drift!.value,drift);
      assert.equal(u.lensInverse,lighting.uniforms.lensInverse);
      assert.deepEqual(u.cameraWorld!.value,camera.matrixWorld);
      assert.equal(u.seconds!.value,14.2);
      assert.deepEqual([target!.width,target!.height],[227,128]);
    },
  } as unknown as THREE.WebGLRenderer;
  air.update(renderer,camera,new THREE.Vector3(),'cave',1361,768,false,14.2);
  assert.equal(calls,1);
  assert.equal(target,null);
  assert.equal(air.uniforms.airUp.value.w,8);
  air.dispose();light.dispose();drift.dispose();lighting.dispose();
});
