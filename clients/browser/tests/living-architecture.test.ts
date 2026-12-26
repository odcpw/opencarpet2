import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import test from 'node:test';
import { Matrix4, Vector3, PerspectiveCamera, type InstancedMesh } from 'three';
import { buildingMaterials, openings } from '../src/tribute/building-materials.ts';

const hook = registerHooks({ resolve(specifier, context, next) {
  return next(/^\.{1,2}\/[\w/-]+$/.test(specifier) ? specifier+'.ts' : specifier,context);
} });
const { LivingArchitecture } = await import('../src/tribute/living-architecture.ts');
const { LivingRoofs } = await import('../src/tribute/living-roofs.ts');
hook.deregister();

function terrain() {
  const layer=() => new Uint8Array(65536);
  return {heights:layer(), types:layer(), angles:layer(), shades:layer(), secondary:layer()};
}

test('projecting trim follows mirrored and rotated panels at both world seams', () => {
  const groups = [
    [[0,1],[1,1],[0,0],[1,0]], [[1,1],[0,1],[1,0],[0,0]],
    [[0,0],[1,0],[0,1],[1,1]], [[1,0],[0,0],[1,1],[0,1]],
    [[0,1],[0,0],[1,1],[1,0]], [[0,0],[0,1],[1,0],[1,1]],
    [[1,1],[1,0],[0,1],[0,0]], [[1,0],[1,1],[0,0],[0,1]],
  ];
  for (const [i,uv] of groups.entries()) {
    const arch=new LivingArchitecture('day',groups,{});
    const [trim,rubble,,carvings]=arch.group.children as InstancedMesh[];
    const p=terrain(), eye=new Vector3(0,8,0);
    p.types[65535]=23;
    p.angles[65535]=i<<4;
    const indices=[65535,65280,255,0];
    for (const [j,coord] of uv.entries()) p.heights[indices[j]!]=24*coord[1]!;
    arch.update(.03,eye,p);
    assert.equal(rubble!.count,0);
    assert.equal(trim!.count,16+5); // Original trim plus supported canopy and step.
    const canopy=new Matrix4(),step=new Matrix4();
    trim!.getMatrixAt(10,canopy);
    trim!.getMatrixAt(12,step);
    assert.ok(canopy.elements[13]!>step.elements[13]!);
    assert.ok(Math.abs(canopy.determinant())>0 && Math.abs(step.determinant())>0);
    assert.ok(carvings!.count>50);
    const key=new Matrix4();
    carvings!.getMatrixAt(carvings!.count-1,key);
    const crown=new Vector3().setFromMatrixPosition(key);
    assert.ok(crown.y>4.8 && crown.y<5.5);
    assert.ok(Math.abs(key.determinant())>0);
    const sill=new Matrix4();
    trim!.getMatrixAt(6,sill);
    const pos=new Vector3().setFromMatrixPosition(sill);
    const u=(pos.x/4+1)*(uv[1]![0]!-uv[0]![0]!)+(pos.z/4+1)*(uv[2]![0]!-uv[0]![0]!)+uv[0]![0]!;
    assert.ok(Math.abs(u-9.5/32)<.001);
    const empty=terrain();
    for (const idx of indices) arch.change(idx,p,empty);
    arch.update(.03,eye,empty);
    assert.equal(trim!.count,0);
    assert.equal(carvings!.count,0);
    assert.equal(rubble!.count,10);
    const chip=new Matrix4();
    rubble!.getMatrixAt(0,chip);
    assert.ok(new Vector3().setFromMatrixPosition(chip).length()<16);
    arch.reset();
    arch.update(.03,eye,p);
    assert.equal(rubble!.count,0);
    arch.change(65535,empty,p);
    arch.update(.03,eye,p);
    assert.equal(rubble!.count,0,'building a new house does not throw rubble');
    const tilted=structuredClone(p);
    tilted.heights[0]++;
    arch.change(0,p,tilted);
    arch.update(.03,eye,tilted);
    assert.equal(trim!.count,0,'trim cannot float over a broken corner');
    arch.dispose();
  }
});

test('glazing belongs to the bank and the correct side of its corner panels', () => {
  for (const biome of ['day','night','cave'] as const) {
    const {paint,relief}=buildingMaterials(biome);
    const {width,height,data}=paint.image;
    for (let layer=0;layer<6;layer++) {
      const lit = data.subarray(layer*width*height*4,(layer+1)*width*height*4)
        .some((value,i) => (i&3)===3 && value>0);
      assert.equal(lit,biome!=='day' && openings(biome,layer+22).length>0);
    }
    assert.equal(openings(biome,27).length,biome==='cave'?0:1);
    assert.equal(paint.generateMipmaps,true);
    paint.dispose(); relief.dispose();
  }
});

test('terracotta follows rotated heights across the seam and retires on destruction', () => {
  const arch=new LivingArchitecture('day',[[[0,1],[0,0],[1,1],[1,0]]],{});
  const roof=arch.group.getObjectByName('Terracotta') as import('three').Mesh<import('three').InstancedBufferGeometry>;
  const g=roof.geometry, eye=new Vector3(0,4,0), p=terrain();
  p.types[65535]=21;
  p.heights[65535]=12;
  p.heights[65280]=4;
  p.heights[255]=7;
  p.heights[0]=4;
  arch.update(.03,eye,p);
  assert.equal(g.instanceCount,1);
  const vector=(id:string)=>Array.from({length:4},(_,i)=>g.getAttribute(id).getComponent(0,i));
  assert.deepEqual(vector('axes'),[0,1,1,0]);
  assert.deepEqual(vector('anchor').slice(0,3),[-4,-4,1]);
  assert.deepEqual(vector('corners'),[6,3.5,2,2]);
  const empty=terrain();
  arch.change(65535,p,empty);
  arch.update(.03,eye,empty);
  assert.equal(g.instanceCount,0);
  assert.equal(roof.visible,false);
  p.types.fill(22);
  arch.reset();
  arch.update(.03,eye,p);
  assert.equal(g.instanceCount,256);
  arch.dispose();
});

test('hip tiles and summit caps follow only the live roof edges across a world corner', () => {
  const arch=new LivingArchitecture('day',[[[0,1],[1,1],[0,0],[1,0]]],{});
  const p=terrain(), eye=new Vector3(0,12,0);
  const hips=arch.group.getObjectByName('Ridge tiles') as InstancedMesh;
  const tips=arch.group.getObjectByName('Copper caps') as InstancedMesh;
  p.heights.fill(24);
  p.heights[0]=32;
  for (const i of [0,255,65280,65535]) p.types[i]=21;
  arch.update(.03,eye,p);
  assert.equal(hips.count,4);
  assert.equal(tips.count,1);
  const m=new Matrix4(), corners=new Set<string>();
  for(let i=0;i<4;i++) {
    hips.getMatrixAt(i,m);
    const root=new Vector3().setFromMatrixPosition(m);
    const end=new Vector3(0,1,0).applyMatrix4(m);
    assert.ok(Math.abs(root.y-16.09)<.001);
    assert.ok(Math.abs(end.y-12.09)<.001);
    corners.add(end.x+','+end.z);
  }
  assert.deepEqual(corners,new Set(['4,4','4,-4','-4,4','-4,-4']));
  const next=structuredClone(p);
  next.heights[0]=24;
  arch.change(0,p,next);
  arch.update(.03,eye,next);
  assert.equal(hips.count,0);
  assert.equal(tips.count,0);
  assert.equal(tips.visible,false);
  arch.dispose();
});

test('the masonry corner bond follows the native diagonal and retires on damage', () => {
  const arch=new LivingArchitecture('day',[[[0,1],[1,1],[0,0],[1,0]]],{});
  const p=terrain(), eye=new Vector3();
  const quoins=arch.group.getObjectByName('Corner stones') as InstancedMesh;
  const m=new Matrix4();
  p.types[0]=27;
  p.heights[1]=24;
  arch.update(.03,eye,p);
  assert.equal(quoins.count,0);
  const intact=structuredClone(p);
  intact.heights[1]=0;
  intact.heights[0]=24;
  arch.change(0,p,intact);
  arch.update(.03,eye,intact);
  assert.ok(quoins.count>10);
  for(let i=0;i<quoins.count;i++){
    quoins.getMatrixAt(i,m);
    const p=new Vector3().setFromMatrixPosition(m);
    assert.ok(Math.abs(p.x-p.z)<.0001 && Math.abs(p.y-12+3*p.x)<.0001);
    assert.ok(Math.abs(m.determinant())>.0001);
  }
  const damaged=structuredClone(intact);
  damaged.heights[257]=12;
  arch.change(257,intact,damaged);
  arch.update(.03,eye,damaged);
  assert.equal(quoins.count,0);
  arch.dispose();
});

test('a straight ridge has one owner and needs a roof plane on either side', () => {
  const arch=new LivingArchitecture('day',[[[0,1],[1,1],[0,0],[1,0]]],{});
  const p=terrain(), eye=new Vector3(2,12,0);
  p.types[0]=p.types[65280]=22;
  p.heights.fill(20);
  p.heights[0]=p.heights[1]=24;
  const hips=arch.group.getObjectByName('Ridge tiles') as InstancedMesh;
  arch.update(.03,eye,p);
  assert.equal(hips.count,1);
  const next=structuredClone(p);
  next.heights[65281]=0;
  arch.change(65281,p,next);
  arch.update(.03,eye,next);
  assert.equal(hips.count,0);
  arch.dispose();
});

test('tile culling retains rotated roof edges and restores all off-camera casters after each pass', () => {
  const roofs=new LivingRoofs('day',{});
  const camera=new PerspectiveCamera(52,1,.1,100);
  camera.position.set(0,3,0);
  camera.updateMatrixWorld();
  roofs.add(0,-3,1,0,0,1,4,6,4,6);
  roofs.add(2,-3,-1,0,0,1,4,6,4,6);
  roofs.add(-2,3,0,-1,1,0,4,6,4,6);
  roofs.publish();
  const sector=roofs.mesh.geometry;
  assert.equal(sector.instanceCount,3);
  roofs.selectFlight(camera);
  const clipped=roofs.mesh.geometry;
  assert.equal(clipped.index,sector.index);
  assert.equal(clipped.instanceCount,2);
  assert.equal(clipped.getAttribute('anchor').getX(1),8);
  roofs.restoreBatch();
  assert.equal(roofs.mesh.geometry,sector);
  camera.rotation.y=Math.PI;
  camera.updateMatrixWorld();
  roofs.selectFlight(camera);
  assert.equal(clipped.instanceCount,1);
  assert.equal(clipped.getAttribute('anchor').getX(0),-8);
  roofs.restoreBatch();
  camera.position.y=50;
  camera.updateMatrixWorld();
  roofs.selectFlight(camera);
  assert.equal(roofs.mesh.visible,false);
  roofs.restoreBatch();
  assert.equal(roofs.mesh.visible,true);
  assert.equal(roofs.mesh.geometry.instanceCount,3);
  roofs.dispose();
});

test('a quake across two publications leaves one ruin until the site is rebuilt', () => {
  const arch=new LivingArchitecture('day',[
    [[0,1],[1,1],[0,0],[1,0]], [[0,0],[1,0],[0,1],[1,1]],
    [[0,0],[0,1],[1,0],[1,1]], [[0,1],[0,0],[1,1],[1,0]],
  ],{});
  const eye=new Vector3(1,25,1),p=terrain(),half=terrain(),gone=terrain();
  const at=(x:number,z:number)=>(x&255)|((z&255)<<8);
  for(let z=-1;z<=2;z++)for(let x=-1;x<=2;x++){
    const i=at(x,z),side=x<0||x===2,end=z<0||z===2;
    p.types[i]=side&&end?27:side||end?25:22;
    p.angles[i]=(z<0?1:x<0?2:x===2?3:0)<<4;
    p.heights[i]=x>=0&&z>=0?(x===1&&z===1?42:36):6;
    if(x>=1){
      half.types[i]=p.types[i]!;
      half.heights[i]=p.heights[i]!;
      half.angles[i]=p.angles[i]!;
    }
  }
  const publish=(old:typeof p,next:typeof p)=>{
    for(let z=-1;z<=2;z++)for(let x=-1;x<=2;x++){
      const i=at(x,z);
      if(old.types[i]!==next.types[i])arch.change(i,old,next);
    }
    arch.update(.04,eye,next);
  };
  arch.update(.04,eye,p);
  arch.houses.impact('quake',2,2);
  publish(p,half);
  assert.ok(arch.houses.skins.visible);
  publish(half,gone);
  const pose=new Matrix4();
  let spansSeam=false;
  for(let i=0;i<arch.houses.skins.count;i++){
    arch.houses.skins.getMatrixAt(i,pose);
    assert.ok(pose.determinant()>0);
    assert.ok(Math.abs(pose.elements[12]!)<20);
    if(pose.elements[12]!<0)spansSeam=true;
  }
  assert.ok(spansSeam);
  for(let i=0;i<70;i++)arch.update(.08,eye,gone);
  assert.ok(arch.houses.pieces.visible);
  assert.equal(arch.houses.skins.visible,false);
  publish(gone,p);
  assert.equal(arch.houses.pieces.visible,false);
  arch.dispose();
});
