import * as THREE from 'three';
import { WindField } from '../src/tribute/wind';
import { LivingScenery } from '../src/tribute/living-scenery';
import { LivingMushrooms } from '../src/tribute/living-mushrooms';
import { CaveLightField, SpellLights } from '../src/tribute/world-lighting';
import { applySourceProjection, type WorldAssetManifest, type WorldSprite } from '../src/original-world-data';
import { livingNights } from '../src/tribute/atmosphere';
import { RELIEF_BATCH_TRIANGLES } from '../src/tribute/living-relief';
import { LivingVisibility } from '../src/tribute/living-visibility';
import { TributeTerrain } from '../src/tribute/terrain';
import { TributeVfx } from '../src/tribute/vfx';
import { createTributeWater } from '../src/tribute/water';

// Generated terrain and palette. No bridge, game files, saves or flight inputs.
function coast() {
  const count=152, bytes=count*1024;
  const blob=new Uint8Array(bytes+768+65536);
  blob.fill(115,1024,bytes);
  for(let i=bytes;i<blob.length;i++)blob[i]=i&255;
  const manifest={
    terrain:{width:32,height:32,count,indices:{offset:0,length:bytes},
      uv_groups:Array(8).fill([[0,1],[1,1],[0,0],[1,0]])},
    palette:{rgb8:{offset:bytes,length:768},shade_lut:{offset:bytes+768,length:65536}},
  } as WorldAssetManifest;
  const plane=()=>new Uint8Array(65536);
  const grid={heights:plane(),types:plane(),angles:plane(),secondary:plane(),shades:plane().fill(128)};
  for(let z=0;z<=16;z++)for(let x=0;x<=16;x++){
    const i=x+80+z*256;
    grid.heights[i]=Math.round(30+12*Math.sin(x*.97)+6*Math.cos(z*1.16));
    grid.types[i]=1;
  }
  return {manifest,blob,grid};
}

// Repeatedly pass a dense ridge, looking through the reflection camera's
// oblique clip plane. Observe the real draws, including after a terrain edit.
export async function run(cycles:number){
  const renderer=new THREE.WebGLRenderer({antialias:false});
  renderer.setSize(1366,768,false);
  const gl=renderer.getContext();
  let losses=0;
  renderer.domElement.addEventListener('webglcontextlost',()=>losses++);
  const debug=gl.getExtension('WEBGL_debug_renderer_info');
  const gpu=debug?gl.getParameter(debug.UNMASKED_RENDERER_WEBGL):gl.getParameter(gl.RENDERER);
  const camera=new THREE.PerspectiveCamera(60,1366/768,.25,900);
  const palette=livingNights.night;
  const {manifest,blob,grid}=coast();
  const land=new TributeTerrain(palette,{manifest,blob,smooth:true});
  const vfx=new TributeVfx(true,land.waterData);
  const water=createTributeWater(palette,land.waterMask,land.heightTexture,land);
  land.bindWorldLayers(water.shoreTexture,vfx.getScorchUniforms());
  const scene=new THREE.Scene(), light=new LivingVisibility(true);
  scene.add(land.group);
  light.register(land.group,true);
  land.updatePlanes(grid);
  water.updateShore();
  let mirror=0,shadow=0,eye=0,largest=0;
  const draw=renderer.renderBufferDirect;
  renderer.renderBufferDirect=function(cam,world,g,m,obj,group){
    if(g.getAttribute('crag') && g.index && g.index.count>3*RELIEF_BATCH_TRIANGLES){
      const n=(group?.count??g.index.count)/3;
      if(n>RELIEF_BATCH_TRIANGLES)throw Error('Refined ground submitted in an oversized draw');
      largest=Math.max(largest,n);
      if(cam===camera)eye+=n;
      else if(cam instanceof THREE.OrthographicCamera)shadow+=n;
      else mirror+=n;
    }
    draw.call(this,cam,world,g,m,obj,group);
  };
  const sun=new THREE.Vector3(...palette.sunDir).normalize();
  for(let pass=0;pass<cycles;pass++){
    grid.types[88+8*256]=pass%2?8:1;
    land.updatePlanes(grid);
    for(let i=0;i<35;i++){
      const time=(pass*35+i)*.125;
      camera.position.set(280+i,6+Math.max(0,i-12)*.31,20+i*.61);
      applySourceProjection(camera,128,655+i*3.6,3,24+11*Math.sin(i*.15),false,40,1366/768,true);
      land.update(.033,camera.position,palette,'laptop',time);
      water.update(time,camera.position,palette,'laptop');
      const before=mirror;
      water.updateReflection(renderer,scene,camera,time);
      if(i%8===0){
        light.update(renderer,scene,camera,sun,pass,0,time,true,false);
        renderer.render(scene,camera);
        await new Promise(done=>requestAnimationFrame(done));
      }
      if(losses||gl.isContextLost()||gl.getError()!==gl.NO_ERROR)throw Error('WebGL failed during ridge approach');
      if(before===mirror)throw Error('Reflection did not draw the ridge');
    }
  }
  // Force the final submitted frame through the driver before teardown.
  gl.readPixels(0,0,1,1,gl.RGBA,gl.UNSIGNED_BYTE,new Uint8Array(4));
  if(gl.isContextLost()||gl.getError()!==gl.NO_ERROR)throw Error('Final frame failed');
  land.dispose();water.dispose();light.dispose();vfx.dispose();
  renderer.dispose();
  return {gpu,mirror,eye,shadow,largest,losses,poses:cycles*35};
}

// Isolate lava motion from camera movement and the lamp on the ground
// from the geometry of its emitter. Read back real WebGL pixels. The
// dense bank also exercises the second instanced upload after a revision.
export function cavern(){
  const renderer=new THREE.WebGLRenderer({antialias:false});
  const width=384,height=216;
  renderer.setSize(width,height,false);
  const gl=renderer.getContext();
  const camera=new THREE.PerspectiveCamera(62,width/height,.11,270);
  const {manifest,blob,grid}=coast();
  const cave=new CaveLightField(), lights=new SpellLights();
  const palette=livingNights.cave;
  const land=new TributeTerrain(palette,{manifest,blob,smooth:true,caveLighting:cave,spellLights:lights});
  const water=createTributeWater(palette,land.waterMask,land.heightTexture,land,undefined,lights,cave);
  const vfx=new TributeVfx(true,land.waterData);
  const scene=new THREE.Scene();
  const fungi=new LivingMushrooms(scene,lights,cave);
  land.material.uniforms.contacts!.value=fungi.colonies.texture;
  cave.uniforms.lavaShore.value=water.shoreTexture;
  land.bindWorldLayers(water.shoreTexture,vfx.getScorchUniforms());
  const rocks=land.talus!;
  scene.add(land.group,rocks.mesh,rocks.pendants,water.mesh);
  grid.heights.fill(0);
  grid.types.fill(0);
  grid.secondary.fill(42);
  function draw(time:number) {
    cave.uniforms.lightingTime.value=time;
    land.update(.033,camera.position,palette,'laptop',time);
    water.update(time,camera.position,palette,'laptop');
    renderer.render(scene,camera);
    const pixels=new Uint8Array(width*height*4);
    gl.readPixels(0,0,width,height,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
    if(gl.isContextLost() || gl.getError()!==gl.NO_ERROR) throw Error('Cavern render failed');
    return pixels;
  }
  const apply=()=>{land.updatePlanes(grid);cave.update(grid);water.updateShore();};
  try {
    camera.position.set(136,6,149);
    camera.lookAt(136,0,143);
    apply();
    const initial=draw(3),still=draw(3),later=draw(5);
    let moved=0,stable=0,lit=0;
    for(let i=0;i<initial.length;i+=4) {
      if(Math.abs(still[i]!-later[i]!)>20)moved++;
      if(initial[i]===still[i])stable++;
    }
    // Expose both the shallow fringe and a fully covered lake. Opaque
    // lake depth must not change the colour of a frozen frame.
    for(let z=0;z<256;z++) for(let x=0;x<34;x++) grid.types[z*256+x]=1;
    apply();
    const occluder=water.mesh.getObjectByName('Lake depth');
    if(!occluder)throw Error('Missing lava depth pass');
    const bank=draw(5);
    occluder.visible=false;
    const reference=draw(5);
    occluder.visible=true;
    let mismatches=0;
    for(let i=0;i<bank.length;i+=4) {
      if(Math.abs(bank[i]!-reference[i]!)>2 || Math.abs(bank[i+1]!-reference[i+1]!)>2 ||
        Math.abs(bank[i+2]!-reference[i+2]!)>2) mismatches++;
    }
    grid.types.fill(1);
    for(let i=0;i<65536;i++) grid.heights[i]=4+5*(i&1);
    apply();
    draw(5);
    grid.heights[34+35*256]=5;
    apply();
    draw(5);
    const count=rocks.mesh.count;
    grid.heights.fill(6);
    apply();
    const base=new THREE.Vector3(136,3,143);
    camera.lookAt(base);
    const before=draw(5);
    const lamp={entity:7,baseTmap:424,selector:424,renderParameter:327,drawOrder:1,
      pixelMode:1,x:base.x*64,y:base.z*64,z:base.y*64,height:250} as WorldSprite;
    fungi.colonies.update([lamp]);
    const after=draw(5);
    for(let i=0;i<before.length;i+=4) if(after[i]!>before[i]!+22)lit++;
    // Isolate one loose basalt fragment. Its upper facets receive the
    // same lamp as the floor even when it is outside the moving light list.
    land.group.visible=false;
    rocks.mesh.count=1;
    rocks.mesh.visible=true;
    const block=new THREE.Matrix4().makeScale(.83,.56,.65).setPosition(137.3,3.13,143);
    rocks.mesh.setMatrixAt(0,block);
    rocks.mesh.instanceMatrix.needsUpdate=true;
    const warm=draw(5);
    fungi.colonies.update([]);
    const cold=draw(5);
    let facets=0;
    for(let i=0;i<cold.length;i+=4) if(warm[i]!>cold[i]!+20)facets++;
    land.group.visible=true;
    fungi.colonies.update([lamp]);
    fungi.begin(palette);
    if(!fungi.place(lamp,base,camera.position,1.2))throw Error('Missing mushroom');
    fungi.finish();
    draw(5);
    return {moved,stable,lit,facets,mismatches,count,pixels:width*height};
  } finally {
    fungi.dispose(); cave.dispose(); land.dispose(); water.dispose(); vfx.dispose(); renderer.dispose();
  }
}

// Render just the vegetation. Neither a brighter floor nor a dark decal
// can pass this test if the plants ignore the light or the contact.
export function pasture() {
  const renderer=new THREE.WebGLRenderer({antialias:false});
  const width=384,height=216;
  renderer.setSize(width,height,false);
  const {manifest,blob,grid}=coast();
  grid.types.fill(3);
  grid.heights.fill(8);
  const gl=renderer.getContext(), scene=new THREE.Scene();
  const camera=new THREE.PerspectiveCamera(60,width/height,.25,900);
  camera.layers.enableAll();
  camera.position.set(0,6,3.8);
  camera.lookAt(0,4,0);
  camera.updateMatrixWorld();
  const palette=livingNights.day, lights=new SpellLights();
  const land=new TributeTerrain(palette,{manifest,blob,smooth:true,spellLights:lights});
  const vfx=new TributeVfx(true,land.waterData), marks=vfx.getScorchUniforms();
  const wind=new WindField();
  const plants=new LivingScenery(wind,lights,land.erosion,land);
  function draw() {
    land.update(.033,camera.position,palette,'laptop',1);
    renderer.render(scene,camera);
    const pixels=new Uint8Array(width*height*4);
    gl.readPixels(0,0,width,height,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
    if(gl.isContextLost() || gl.getError()!==gl.NO_ERROR) throw Error('Pasture render failed');
    return pixels;
  }
  try {
    land.bindWorldLayers(land.waterMask,marks);
    plants.bindGroundHeat(land.material);
    land.updatePlanes(grid);
    plants.begin(grid,camera.position,palette,'laptop');
    plants.finish(camera);
    for(const name of ['Meadow','Understory']) scene.add(plants.group.getObjectByName(name)!);
    wind.update(10,'day');
    const base=draw();
    wind.update(11.25,'day');
    const breeze=draw();
    wind.update(10,'day');
    lights.uniforms.spellLightPos.value[0]!.set(0,5,0);
    lights.uniforms.spellLightColor.value[0]!.set(1,.3,.055);
    lights.uniforms.activeLights.value=1;
    const passing=draw();
    lights.uniforms.activeLights.value=0;
    // Touch all four corners, then move the same impact to a higher plane.
    marks.scorchCount.value=1;
    marks.scorchCenters.value.set([1023.98,1023.98]);
    marks.scorchHeights.value[0]=4;
    marks.scorchRadii.value[0]=2.6;
    marks.scorchAlpha.value[0]=.87;
    const burned=draw();
    marks.scorchHeights.value[0]=12;
    const lifted=draw();
    marks.scorchCount.value=0;
    const clear=draw();
    let lit=0, left=0, right=0, wrongHeight=0, residual=0, swayed=0;
    for(let i=0;i<base.length;i+=4) {
      if(Math.abs(breeze[i+1]!-base[i+1]!)>18)swayed++;
      if(passing[i]!>base[i]!+16)lit++;
      if(burned[i+1]!<base[i+1]!-24) {
        if((i/4)%width<width/2)left++;else right++;
      }
      if(base[i+1]!==lifted[i+1])wrongHeight++;
      if(base[i+1]!==clear[i+1])residual++;
    }
    return {lit,left,right,wrongHeight,residual,swayed};
  } finally {
    plants.dispose();land.dispose();vfx.dispose();renderer.dispose();
  }
}
