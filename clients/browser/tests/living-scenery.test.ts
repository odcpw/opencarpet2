import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import test from 'node:test';
import { DataTexture, InstancedMesh, Matrix4, PerspectiveCamera, RedFormat, Scene, ShaderMaterial, Vector3 } from 'three';
import { ATMOSPHERE_PRESETS, initialQuality, FlightResolution, laptopScale, recordingScale } from '../src/tribute/atmosphere.ts';
import { WindField } from '../src/tribute/wind.ts';
import { terrainHeight, type TerrainPlanes, type WorldSprite } from '../src/original-world-data.ts';

const hook = registerHooks({ resolve(specifier, context, next) {
  return next(/^\.{1,2}\/[\w/-]+$/.test(specifier) ? specifier + '.ts' : specifier, context);
} });
const { surfaceField, landscapeField } = await import('../src/tribute/surface-field.ts');
const { CaveTalus } = await import('../src/tribute/cave-talus.ts');
const { LivingMeadow } = await import('../src/tribute/living-meadow.ts');
const { grassBlades } = await import('../src/tribute/grass-blades.ts');
const { realmGround, paintGround } = await import('../src/tribute/realm-ground.ts');
const { fieldPlants, BRUSH, ESPARTO, ROCKROSE, REED, SEDGE, FERN, DRY_REED, HEATHER, COTTON } = await import('../src/tribute/field-plants.ts');
const { LivingUnderstory } = await import('../src/tribute/living-understory.ts');
const { LivingRunoff } = await import('../src/tribute/living-runoff.ts');
const { colony, dampMargin } = await import('../src/tribute/living-habitat.ts');
const { LivingScenery } = await import('../src/tribute/living-scenery.ts');
const { BreakerFoam } = await import('../src/tribute/living-breaker.ts');
const { VoxelSprites } = await import('../src/tribute/voxel-sprites.ts');
const { SpellLights, CaveLightField, CaveDetails } = await import('../src/tribute/world-lighting.ts');
const { LivingBees } = await import('../src/tribute/living-bees.ts');
const { LivingWorms, wormPart } = await import('../src/tribute/living-worms.ts');
const { lavaSkin } = await import('../src/tribute/lava-surface.ts');
const { LivingMushrooms } = await import('../src/tribute/living-mushrooms.ts');
const { chartPoint, chartToTile, chartWidth } = await import('../src/tribute/living-chart.ts');
const { wrapCaption } = await import('../src/tribute/living-overlays.ts');
const { splitMapProjection, sourceSplitMap } = await import('../src/original-split-map.ts');
hook.deregister();

const day = ATMOSPHERE_PRESETS.arabian_nights.biomes.day;
function terrain(tile: number): TerrainPlanes {
  const plane = () => new Uint8Array(65536);
  return { types: plane().fill(tile), heights: plane().fill(6), angles: plane(), shades: plane(), secondary: plane() };
}

test('only admitted live tree rows replace cards, including across the world seam', () => {
  const blob = new Uint8Array(1 + 2*65536);
  blob[0] = 9;
  const manifest = {
    map_type: 0, unavailable_selectors: [],
    tmaps: [75,87,178].map(selector => ({ selector,width:1,height:1,animated:false,frames:[{ offset:0,length:1 }] })),
    palette: { shade_lut:{ offset:1,length:65536 },blend_lut:{ offset:65537,length:65536 } },
  };
  const scene = new Scene(), field = surfaceField();
  const scenery = new LivingScenery(new WindField(), new SpellLights(), field);
  const planes = terrain(3);
  const ground = new DataTexture(planes.heights,256,256,RedFormat);
  const water = new DataTexture(new Uint8Array(65536),256,256,RedFormat);
  const sprites = new VoxelSprites(scene,manifest,blob,{ relief:false, ground, water });
  sprites.setTerrain(planes);
  const shadows=scene.getObjectByName('Sprite ground contact') as import('three').Mesh<import('three').InstancedBufferGeometry>;
  const camera = new PerspectiveCamera(65,1,.1,500);
  camera.position.set(1023,6,20);
  const a = { entity:3,source:3,renderParameter:83,baseTmap:75,selector:75,drawOrder:1,
    x:64,y:0,z:192,height:800,controlFlags:0,mirrored:false,pixelMode:1,ownerColor:0,brightness:0 } as WorldSprite;
  const b = { ...a,entity:4,source:4,renderParameter:84,baseTmap:87,selector:87,controlFlags:0x20 };
  const near = scenery.group.getObjectByName('Broadleaf') as InstancedMesh;
  const far = scenery.group.getObjectByName('Distant broadleaf') as InstancedMesh;
  function draw(rows: WorldSprite[]) {
    sprites.observe({palette:new Uint8Array(768),sprites:rows});
    scenery.begin(planes,camera.position,day,'laptop');
    sprites.draw(camera,1,new Map(),undefined,undefined,scenery);
    scenery.finish();
    return scene.children.filter(m => m instanceof InstancedMesh && m.visible).length;
  }
  try {
    assert.equal(draw([]),0);
    assert.equal(near.count,0);
    assert.equal(draw([a,b]),0);
    assert.equal(near.count,2);
    const canopyCount=() => Array.from({length:shadows.geometry.instanceCount},
      (_,i)=>shadows.geometry.getAttribute('canopy').getX(i)).filter(h=>h>0).length;
    assert.equal(canopyCount(),2);
    sprites.setShadowsEnabled(false);
    draw([a,b]);
    assert.equal(canopyCount(),0);
    sprites.setShadowsEnabled(true);
    draw([a,b]);
    const flags = near.geometry.getAttribute('noReflection');
    assert.equal(flags.getX(0),0);
    assert.equal(flags.getX(1),1);
    const growth = (mesh: InstancedMesh, index: number) =>
      new Vector3().fromBufferAttribute(mesh.geometry.getAttribute('habit'),index).toArray();
    const shape = growth(near,0);
    assert.notDeepEqual(shape,growth(near,1),'neighbours have distinct crown outlines');
    assert.equal(sprites.metrics.visible,2);
    const matrix = new Matrix4();
    near.getMatrixAt(0,matrix);
    assert.deepEqual(new Vector3().setFromMatrixPosition(matrix).toArray(),[1025,3,0]);
    assert.equal(new Vector3().setFromMatrixScale(matrix).y,12.5);
    assert.equal(draw([{...a,renderParameter:226,baseTmap:178,selector:178},{...b,drawOrder:0xffffffff}]),1);
    assert.equal(near.count,0);
    assert.equal(canopyCount(),0,'burnt or hidden trees cast no canopy');
    assert.equal(draw([{...a,baseTmap:87}]),1);
    camera.position.z = 110;
    assert.equal(draw([a]),0);
    assert.equal(far.count,1);
    assert.deepEqual(growth(far,0),shape,'the same tree keeps its lean and spread at a distance');
    camera.position.x -= 1024;
    assert.equal(draw([a]),0);
    assert.deepEqual(growth(far,0),shape,'branch growth follows the source, including across the seam');
    camera.position.z = 275;
    assert.equal(draw([a]),1);
    assert.equal(far.count,0);
  } finally { sprites.dispose(); scenery.dispose(); ground.dispose(); water.dispose(); field.dispose(); }
});

test('shore plants need low wet ground and keep their elevation zone across the seam', () => {
  const p=terrain(37), water=new Uint8Array(65536);
  const bed=new LivingUnderstory({});
  const g=bed.mesh.geometry;
  const kinds=g.getAttribute('habit'), sites=g.getAttribute('plant');
  function plant() {
    bed.reset();
    for(let z=0; z<256; z++)
      bed.scatter(p,water,0,z,1,5,true,25);
    bed.retainFields();
    bed.publish();
  }
  try {
    for(let z=0; z<256; z++) {
      const index=z*256;
      p.heights[index]=1;
      p.heights[index+1]=5;
      p.heights[index+255]=0;
      assert.equal(colony(0,z,736),colony(256,z-256,736));
    }
    plant();
    assert.equal(g.instanceCount,0,'the reflective paint alone cannot support reeds');
    for(let z=0; z<256; z++) water[z*256+255]=255;
    assert.ok(dampMargin(p,water,0,0));
    plant();
    const species=new Set<number>();
    for(let i=0; i<g.instanceCount; i++) {
      const y=terrainHeight(p,sites.getX(i),sites.getZ(i));
      assert.ok(Math.abs(sites.getY(i)+.068-y)<.00001);
      const kind=kinds.getZ(i)===DRY_REED ? REED : kinds.getZ(i);
      assert.equal(kind,y<1.08 ? REED : SEDGE);
      species.add(kind);
    }
    assert.deepEqual(species,new Set([REED,SEDGE]));
    p.heights.fill(40);
    plant();
    assert.equal(g.instanceCount,0,'a raised face loses its wetland cover');
    assert.equal(bed.mesh.visible,false);
  } finally { bed.dispose(); }
});

test('only live trees contribute their shade plants and none appear on a wall', () => {
  const plants=new LivingUnderstory({}), pos=new Vector3(1,3,1);
  const g=plants.mesh.geometry;
  try {
    plants.begin();
    plants.belowTree(terrain(3),pos,13,35);
    plants.publish();
    assert.ok(g.instanceCount>0);
    assert.equal(g.getAttribute('habit').getZ(0),FERN);
    plants.begin();
    plants.publish();
    assert.equal(g.instanceCount,0);
    plants.begin();
    plants.belowTree(terrain(21),pos,13,35);
    plants.publish();
    assert.equal(g.instanceCount,0);
  } finally { plants.dispose(); }
});

test('Leviathan foam follows both native poses and clears on slot reuse', () => {
  const blob=new Uint8Array(16+2*65536).fill(1);
  const manifest={map_type:1,unavailable_selectors:[],
    tmaps:[311,318,319,326].map(selector=>({selector,width:4,height:3,animated:true,frames:[{offset:0,length:12}]})),
    palette:{shade_lut:{offset:16,length:65536},blend_lut:{offset:65552,length:65536}},
  };
  const billows=new DataTexture(new Uint8Array(4),2,2,RedFormat);
  const scene=new Scene(), breakers=new BreakerFoam();
  const sprites=new VoxelSprites(scene,manifest,blob,{relief:false,billows,breakers});
  const camera=new PerspectiveCamera(65,1,.1,500);
  camera.position.set(4,2,15);
  const row={entity:1,source:1,drawOrder:1,x:256,y:0,z:0,pixelMode:0,
    controlFlags:0,ownerColor:0,brightness:0} as WorldSprite;
  try {
    for (const [baseTmap,renderParameter,selector,height,active] of [
      [319,292,319,60,true],[319,292,326,60,true],[311,291,311,600,true],
      [311,291,318,600,true],[311,292,318,600,false],[319,292,318,60,false],
    ] as const) {
      sprites.observe({palette:new Uint8Array(768),sprites:[{...row,baseTmap,renderParameter,selector,height,
        pixelMode:baseTmap===319?1:0,mirrored:selector===318}]});
      sprites.draw(camera,1,new Map());
      const meshes=scene.children.filter(m=>m instanceof InstancedMesh && m.visible) as InstancedMesh[];
      assert.equal(meshes.length,1);
      const mesh=meshes[0]!, matrix=new Matrix4();
      mesh.getMatrixAt(0,matrix);
      assert.equal(Math.abs(matrix.elements[0]),height/64);
      assert.equal(matrix.elements[13],0);
      assert.equal(!!(mesh.material as import('three').ShaderMaterial).defines.BREAKER,active);
      assert.equal(breakers.uniforms.breakerCount.value,Number(active));
      assert.equal(sprites.drawnSelectors.has(selector),true);
    }
    assert.equal(sprites.metrics.cachedGeometries,4);
    breakers.begin();
    for(let i=0;i<10;i++) breakers.place(i,0,4,30-i);
    assert.equal(breakers.uniforms.breakerCount.value,4);
    assert.deepEqual(breakers.uniforms.breakers.value.map(v=>v.x).sort(),[6,7,8,9]);
    sprites.observe({palette:new Uint8Array(768),sprites:[]});
    sprites.draw(camera,1,new Map());
    assert.equal(breakers.uniforms.breakerCount.value,0);
  } finally { sprites.dispose(); billows.dispose(); }
});

test('a sprite follows the selected frame aspect and native height through size and direction changes', () => {
  const blob = new Uint8Array(16+2*65536).fill(1);
  const manifest = {
    map_type:0, unavailable_selectors:[],
    tmaps:[4,2].map((width,i)=>({selector:124+i,width,height:3,animated:false,frames:[{offset:0,length:3*width}]})),
    palette:{shade_lut:{offset:16,length:65536},blend_lut:{offset:65552,length:65536}},
  };
  const scene=new Scene(), sprites=new VoxelSprites(scene,manifest,blob,{relief:false});
  const camera=new PerspectiveCamera(65,1,.1,500);
  camera.position.set(4,6,40);
  const row={entity:3,source:3,baseTmap:124,renderParameter:207,drawOrder:1,x:256,y:0,z:128,
    pixelMode:1,controlFlags:0,ownerColor:0,brightness:0} as WorldSprite;
  try {
    for (const [selector,height,aspect] of [[124,1500,4/3],[125,1500,2/3],[124,60,4/3]] as const) {
      sprites.observe({palette:new Uint8Array(768),sprites:[{...row,selector,height,mirrored:selector===125}]});
      sprites.draw(camera,1,new Map());
      const visible=scene.children.filter(m=>m instanceof InstancedMesh && m.visible) as InstancedMesh[];
      assert.equal(visible.length,1);
      const mesh=visible[0]!, matrix=new Matrix4();
      mesh.getMatrixAt(0,matrix);
      mesh.geometry.computeBoundingBox();
      const box=mesh.geometry.boundingBox!.clone().applyMatrix4(matrix);
      assert.ok(Math.abs(box.max.x-box.min.x-height/64*aspect)<1e-5);
      assert.equal(box.min.y,2);
      assert.equal(box.max.y-box.min.y,height/64);
    }
  } finally { sprites.dispose(); }
});

test('surface detail respects materials, repeats across the seam and follows terrain revisions', () => {
  const field = surfaceField(), scenery = new LivingScenery(new WindField(),new SpellLights(),field);
  const planes = terrain(3);
  const herbs = scenery.group.getObjectByName('Scrub') as InstancedMesh;
  const grass=scenery.group.getObjectByName('Meadow') as import('three').Mesh<import('three').InstancedBufferGeometry>;
  const stones = scenery.group.getObjectByName('Scree') as InstancedMesh;
  const roots = () => Array.from({length:herbs.count},(_,i) => {
    const m = new Matrix4();
    herbs.getMatrixAt(i,m);
    const {x,y,z} = new Vector3().setFromMatrixPosition(m);
    return new Vector3((x+1024)%1024,y,z);
  });
  try {
    scenery.begin(planes,new Vector3(0,7,32),day,'laptop');
    const first = roots(), version = herbs.instanceMatrix.version;
    assert.ok(first.length>50);
    assert.ok(grass.geometry.instanceCount>100 && grass.geometry.instanceCount<=1024);
    const plots=grass.geometry.getAttribute('plot') as import('three').InterleavedBufferAttribute;
    const plotVersion=plots.data.version;
    assert.ok(scenery.contacts.image.data.some(v=>v>0));
    scenery.begin(planes,new Vector3(5,7,33),day,'laptop');
    assert.equal(herbs.instanceMatrix.version,version);
    assert.equal(plots.data.version,plotVersion);
    scenery.begin(planes,new Vector3(1024,7,32),day,'laptop');
    const wrapped = roots();
    assert.equal(wrapped.length,first.length);
    // Instance matrices are float32. Allow one ULP at the world seam.
    for (const [i,p] of first.entries()) assert.ok(p.distanceTo(wrapped[i]!) < 1/8192);
    scenery.begin(planes,new Vector3(1024,7,32),day,'ultra');
    assert.ok(herbs.count > first.length);
    for (const tile of [0,8,9,11,22,25,27,37]) {
      scenery.begin(terrain(tile),new Vector3(0,7,32),day,'ultra');
      assert.equal(herbs.count+stones.count,0,'no scatter on water or structures');
      assert.equal(grass.geometry.instanceCount,0);
      assert.ok(!scenery.contacts.image.data.some(v=>v>0),'removed roots leave no contact shadow');
    }
    scenery.begin({...planes,heights:new Uint8Array(65536)},new Vector3(0,7,32),day,'laptop');
    assert.equal(herbs.count+stones.count,0);
  } finally { scenery.dispose(); field.dispose(); }
});

test('conservative laptop world resolution has a 720p budget without upscaling small canvases', () => {
  assert.equal(initialQuality('Intel(R) Arc(TM) 140V GPU'),'laptop');
  assert.equal(initialQuality('ANGLE (AMD Radeon(TM) 780M Graphics)'),'laptop');
  assert.equal(initialQuality('SwiftShader'),'laptop');
  assert.equal(initialQuality('NVIDIA GeForce RTX 3090'),'ultra');
  assert.equal(laptopScale(3840,2160),1/3);
  assert.equal(laptopScale(640,480),1);
  assert.equal(laptopScale(1280,720),1);
});

test('bee bodies and wings follow published pose, visibility, animation admission and distance', () => {
  const scene = new Scene();
  const bees = new LivingBees(scene,new SpellLights());
  const body = scene.getObjectByName('Bee bodies') as InstancedMesh;
  const wings = scene.getObjectByName('Bee wings') as InstancedMesh;
  const blob = new Uint8Array(1+2*65536); blob[0]=1;
  const manifest = {
    map_type: 2, unavailable_selectors: [],
    tmaps: [{selector:284,width:1,height:1,animated:true,frames:[{offset:0,length:1}]}],
    palette: { shade_lut:{offset:1,length:65536},blend_lut:{offset:65537,length:65536} },
  };
  const sprites = new VoxelSprites(scene,manifest,blob,{relief:false});
  const camera = new PerspectiveCamera(65,1,.1,500);
  camera.position.set(1023,4,20);
  const bee = { entity:12,source:12,renderParameter:287,baseTmap:279,selector:284,drawOrder:2,
    x:64,y:0,z:128,yaw:512,height:200,controlFlags:0,mirrored:true,pixelMode:1,ownerColor:0,brightness:0 } as WorldSprite;
  const draw = (rows: WorldSprite[]) => {
    sprites.observe({palette:new Uint8Array(768),sprites:rows});
    bees.begin(day,.5);
    sprites.draw(camera,1,new Map(),undefined,undefined,undefined,bees);
    bees.finish();
    return scene.children.filter(o=>o instanceof InstancedMesh && o.visible && o!==body && o!==wings).length;
  };
  try {
    assert.equal(draw([bee]),0);
    assert.equal(body.count,1);
    assert.equal(wings.count,1);
    assert.equal(wings.instanceMatrix,body.instanceMatrix);
    assert.equal(sprites.drawnSelectors.has(284),true);
    const m=new Matrix4();body.getMatrixAt(0,m);
    assert.deepEqual(new Vector3().setFromMatrixPosition(m).toArray(),[1025,2,0]);
    assert.ok(new Vector3(0,0,-1).transformDirection(m).distanceTo(new Vector3(1,0,0))<1e-6);
    assert.equal(draw([{...bee,drawOrder:0xffffffff}]),0);
    assert.equal(sprites.drawnSelectors.size,0);
    assert.equal(wings.visible,false);
    assert.equal(draw([{...bee,renderParameter:288}]),1);
    assert.equal(body.count,0);
    camera.position.z=155;
    assert.equal(draw([bee]),1);
    assert.equal(body.visible,false);
    assert.equal(sprites.drawnSelectors.has(284),true);
  } finally { sprites.dispose(); bees.dispose(); }
});

test('all four cave mushrooms retain frame aspect and native size, with no hidden or broken variants', () => {
  const scene=new Scene(), field=new CaveLightField();
  const fungi=new LivingMushrooms(scene,new SpellLights(),field);
  const mesh=scene.getObjectByName('Cave mushrooms') as InstancedMesh;
  const base=new Vector3(12,4,16), eye=new Vector3(11,3,12);
  const row={entity:7,baseTmap:424,selector:424,renderParameter:324,drawOrder:0,pixelMode:1,height:100} as WorldSprite;
  const aspect=52/43;
  try {
    fungi.begin(day);
    for (let i=0;i<4;i++) {
      const height=100+i*50;
      assert.ok(fungi.place({...row,height,renderParameter:324+i},base,eye,aspect));
      const transform=new Matrix4();
      mesh.getMatrixAt(i,transform);
      assert.deepEqual(new Vector3().setFromMatrixPosition(transform).toArray(),base.toArray());
      const scale=new Vector3().setFromMatrixScale(transform);
      assert.equal(scale.y,height/64);
      assert.ok(Math.abs(scale.x-scale.y*aspect)<1e-6);
    }
    for (const change of [{selector:425},{height:0},{pixelMode:8},{drawOrder:0xffffffff},{renderParameter:328}])
      assert.equal(fungi.place({...row,...change},base,eye,aspect),false);
    assert.equal(fungi.place(row,base,new Vector3(200,4,16),aspect),false);
    fungi.finish();
    assert.equal(mesh.count,4);
    assert.equal(mesh.visible,true);
    fungi.begin(day); fungi.finish();
    assert.equal(mesh.visible,false);
  } finally { fungi.dispose(); field.dispose(); }
  assert.equal(mesh.parent,null);
});

test('mushroom gills reach the rock at all four sizes with only three nearby light pairs', () => {
  const scene = new Scene(), field = new CaveLightField(), other = new CaveLightField();
  const details = new CaveDetails(scene,field,true), legacy = new CaveDetails(scene,other);
  const eye = new Vector3(1023,3,0), lights = new SpellLights(), planes = terrain(3);
  const { livingLightCount, livingLightPos, gillRadius } = field.uniforms;
  const rows = [100,150,200,250].map((height,i)=>({
    entity:7+i,baseTmap:424,selector:424,renderParameter:324+i,drawOrder:1,pixelMode:1,height,
    x:64+i*64,y:0,z:192,
  } as WorldSprite));
  try {
    for (const row of rows) {
      details.update([row],planes,eye,lights);
      const pos=livingLightPos.value[0]!;
      assert.equal(livingLightCount.value,2);
      assert.equal(pos.x,1024+row.x/64);
      assert.equal(pos.y,3+.48*row.height/64);
      assert.ok(Math.abs(gillRadius.value[0]!-1.45*row.height/64)<1e-5);
      assert.ok(gillRadius.value[0]!>pos.y-3);
    }
    details.update([...rows].reverse(),planes,eye,lights);
    assert.equal(livingLightCount.value,6);
    assert.deepEqual([0,2,4].map(i=>livingLightPos.value[i]!.x),[1025,1026,1027]);
    assert.equal(lights.uniforms.activeLights.value,0);
    details.update([{...rows[0]!,drawOrder:0xffffffff},{...rows[1]!,x:30*64},{...rows[2]!,pixelMode:3}],
      planes,eye,lights);
    assert.equal(livingLightCount.value,0);
    assert.ok(gillRadius.value.every(v=>v===0));
    legacy.update(rows,planes,eye,lights);
    assert.equal(other.uniforms.livingLightCount.value,4);
    assert.ok(other.uniforms.gillRadius.value.every(v=>v===0));
  } finally { details.dispose(); legacy.dispose(); field.dispose(); other.dispose(); }
});

test('Tab chart samples match native terrain and cave masking through rotation and world seams', () => {
  const planes=terrain(0), sine=new DataView(new ArrayBuffer(2048*4));
  const colors=new Uint8Array(256), shades=new Uint8Array(65536);
  for (let i=0;i<2048;i++) sine.setInt32(i*4,Math.round(Math.sin(i*Math.PI/1024)*65536),true);
  for (let i=0;i<256;i++) colors[i]=i;
  for (let i=0;i<65536;i++) {
    planes.angles[i]=(i%5===0?8:0);
    planes.types[i]=(i*13+(i>>8)*7)%256;
    planes.shades[i]=(i>>8);
    shades[i]=(i+(i>>8))%255+1;
  }
  for (const yaw of [0,93,512,1155,2047]) {
    const camera={x:65502,y:5,yaw};
    const [a,b,c,d,e,f]=chartToTile(splitMapProjection(camera,sine)) as number[];
    const native=sourceSplitMap(camera,planes,sine,shades,colors,11,true);
    for (let y=0;y<200;y+=3) for (let x=0;x<191;x+=3) {
      const u=2*(x+.5), v=2.4*(y+.5);
      const tx=Math.floor(u*a!+v*c!+e!+1e-8)&255, ty=Math.floor(u*b!+v*d!+f!+1e-8)&255;
      const tile=tx+256*ty;
      assert.equal(native[x+y*320],planes.angles[tile]?0:shades[ty*256+planes.types[tile]!]);
    }
  }
});

test('Tab marker hit coordinates invert the pane at native, widescreen and narrow sizes', () => {
  for (const [w,h] of [[640,480],[1920,1080],[2560,1080],[390,800]] as const) {
    const width=chartWidth(w,h);
    const [x,y]=chartPoint(134*width/386,10*h/480,w,h);
    assert.ok(Math.abs(x-134)<1e-9 && Math.abs(y-10)<1e-9);
    assert.deepEqual(chartPoint(width+1,h/2,w,h),[-1,-1]);
  }
  assert.deepEqual(wrapCaption('  Fly here\n to exit  the level ',10,s=>s.length),['Fly here','to exit','the level']);
});

test('laptop recording preserves aspect, the world pixel budget and smaller windows', () => {
  assert.equal(recordingScale(1600,900),1);
  assert.equal(recordingScale(960,600),1);
  const factor = recordingScale(1920,1200);
  assert.equal(factor,.75);
  assert.equal(recordingScale(3840,2160),1600/3840);
  const world = (w: number,h: number) => Math.round(laptopScale(w,h)*w);
  assert.equal(world(1920,1200),world(1920*factor,1200*factor));
});

test('cave scree follows the near slope, clears on flooding and respects solid rock', () => {
  const scree=new CaveTalus({});
  const p=terrain(1), eye=new Vector3(0,8,0), water=new Uint8Array(65536);
  p.secondary.fill(42);
  p.heights[0]=11;
  try {
    scree.update(p,water,eye);
    assert.ok(scree.mesh.count>0);
    const version=scree.mesh.instanceMatrix.version;
    scree.update(p,water,eye);
    assert.equal(scree.mesh.instanceMatrix.version,version);
    for (const closed of [{angles:p.angles.slice().fill(8)},{secondary:p.heights},{types:p.types.slice().fill(22)}]) {
      scree.update({...p,...closed},water,eye);
      assert.equal(scree.mesh.count,0);
    }
    scree.update(p,water.fill(255),eye);
    assert.equal(scree.mesh.count,0);
  } finally { scree.dispose(); }
});

test('native combustion roles stay distinct and impacts advance only with simulation ticks', () => {
  const blob = new Uint8Array(16+2*65536).fill(1);
  const manifest = {
    map_type:0, unavailable_selectors:[],
    tmaps:[38,54,55,57,63,77].map(selector=>({selector,width:4,height:4,animated:false,frames:[{offset:0,length:16}]})),
    palette:{shade_lut:{offset:16,length:65536},blend_lut:{offset:65552,length:65536}},
  };
  const camera=new PerspectiveCamera(65,1,.1,500);
  camera.position.set(4,4,20);
  const scene=new Scene(), sprites=new VoxelSprites(scene,manifest,blob,{relief:false});
  const palette=new Uint8Array(768);
  function draw(tick:bigint,param:number,selector:number,source=3,session=1n) {
    const row={entity:3,source,baseTmap:selector,selector,renderParameter:param,drawOrder:1,x:256,y:0,z:128,
      pixelMode:selector===57?0:2,height:256,controlFlags:0,ownerColor:0,brightness:0} as WorldSprite;
    sprites.observe({palette,sprites:[row],tick,sessionGeneration:session,runtimeGeneration:1n});
    sprites.draw(camera,1,new Map());
    const visible=scene.children.filter(m=>m instanceof InstancedMesh && m.visible) as InstancedMesh[];
    assert.equal(visible.length,1);
    const params=visible[0]!.instanceColor!;
    return [Math.floor(params.getX(0))&~1,params.getZ(0)];
  }
  try {
    assert.equal(draw(1n,41,54,9)[0],0,'unrelated effect sharing a hearth texture');
    assert.equal(draw(2n,41,54)[0],64);
    assert.equal(draw(3n,235,77,9)[0],64);
    assert.deepEqual(draw(4n,12,63),[16,-1]);
    assert.equal(draw(4n,66,57)[0],0);
    assert.deepEqual(draw(4n,67,57),[16,0]);
    assert.deepEqual(draw(4n,74,57),[16,1]);
    assert.equal(draw(4n,75,57)[0],0);
    assert.equal(draw(5n,42,55,9)[0],32);
    assert.deepEqual(draw(6n,7,38),[128,0]);
    assert.deepEqual(draw(9n,7,38),[128,.5]);
    assert.deepEqual(draw(9n,7,38),[128,.5]);
    assert.deepEqual(draw(10n,7,38,3,2n),[128,0]);
    assert.deepEqual(draw(11n,7,38,4,2n),[128,0]);
    draw(12n,12,63,3,2n);
    assert.deepEqual(draw(13n,7,38,3,2n),[128,0]);
  } finally { sprites.dispose(); }
});

test('bedrock and lime share a tiled, mipmapped sampler across outdoor and cave banks', () => {
  const land=landscapeField('day'), cave=landscapeField('cave'), night=landscapeField('night');
  try {
    const {data,width,height,depth}=land.image;
    const area=width*height*4;
    assert.equal(depth,6);
    assert.equal(cave.image.depth,5);
    assert.equal(night.image.depth,5);
    assert.deepEqual(data.subarray(0,5*area),night.image.data);
    assert.ok(land.generateMipmaps && cave.generateMipmaps);
    assert.notDeepEqual(data.subarray(0,64),cave.image.data.subarray(0,64));
    assert.deepEqual(data.subarray(area,3*area),cave.image.data.subarray(area,3*area));
    assert.notDeepEqual(data.subarray(4*area,4*area+64),cave.image.data.subarray(3*area,3*area+64));
    assert.notDeepEqual(data.subarray(4*area,4*area+64),cave.image.data.subarray(4*area,4*area+64));
    for (let l=1;l<depth;l++) {
      let across=0,inside=0,min=255,max=0;
      for(let y=0;y<height;y++) {
        const row=l*area+width*y*4;
        const a=data[row+2]!;
        min=Math.min(a,min);max=Math.max(a,max);
        across+=Math.abs(a-data[row+width*4-2]!);
        inside+=Math.abs(data[row+254]!-data[row+258]!);
      }
      assert.ok(max-min>90);
      assert.ok(across<inside*1.65);
    }
  } finally { land.dispose(); cave.dispose(); night.dispose(); }
});

test('automatic detail adds pixels on hardware and backs off only after sustained misses', () => {
  const flight=new FlightResolution('Intel(R) Arc(TM) 140V GPU');
  assert.equal(laptopScale(1920,1200,flight.detail),1600/1920);
  assert.equal(laptopScale(1280,720,flight.detail),1);
  assert.equal(new FlightResolution('SwiftShader').detail,false);
  assert.equal(new FlightResolution('Adreno').detail,false);
  for(const fps of [38,40,60,60,48,48,48]) assert.equal(flight.observe(fps,510),false);
  assert.equal(flight.observe(20,3000),false);
  assert.equal(flight.observe(45,520),true);
  assert.equal(flight.detail,false);
  assert.equal(flight.observe(30,515),false);
});

test('meadow sprays have independent coverage, empty borders and filtered colours', () => {
  for (const [texture,layers] of [[grassBlades(),4],[fieldPlants(),8],[fieldPlants(true),11]] as const) {
    const {data,width,height,depth}=texture.image;
    const stride=width*height*4;
    assert.equal(depth,layers);
    assert.equal(texture.generateMipmaps,true);
    for(let k=0;k<depth;k++) {
      const bytes=data.subarray(k*stride,(k+1)*stride);
      assert.ok(bytes.some((x,i)=>(i&3)===3 && x>160));
      if(k>0) assert.notDeepEqual(bytes,data.subarray(0,stride));
      for(let j=0;j<height;j++) {
        assert.equal(bytes[j*width*4+3],0);
        assert.equal(bytes[(j+1)*width*4-1],0);
      }
    }
    texture.dispose();
  }
});

test('grass turns with the view while retaining the sector for a return flight', () => {
  const grass=new LivingMeadow({});
  const view=new PerspectiveCamera(60,1.6,.25,900);
  view.position.set(2,5,0);
  view.updateMatrixWorld();
  for(const z of [-6,5,-20]) grass.add(0,z,8,8,8,8,.5);
  grass.publish();
  const g=grass.mesh.geometry;
  const attr=g.getAttribute('plot') as import('three').InterleavedBufferAttribute;
  assert.equal(g.instanceCount,3);
  grass.faceCamera(view);
  assert.equal(g.instanceCount,1);
  assert.equal(attr.getY(0),-24);
  const version=attr.data.version;
  grass.faceCamera(view);
  assert.equal(attr.data.version,version);
  view.rotation.y=Math.PI;
  view.updateMatrixWorld();
  grass.faceCamera(view);
  assert.equal(g.instanceCount,1);
  assert.equal(attr.getY(0),20);
  g.instanceCount=0;
  grass.publish();
  grass.faceCamera(view);
  assert.equal(grass.mesh.visible,false);
  grass.dispose();
});

test('worm carapaces follow the published pieces, including gaps, turns and map seams', () => {
  const scene=new Scene(), texture=new DataTexture();
  const worms=new LivingWorms(scene,new SpellLights(),texture);
  const head=scene.getObjectByName('Worm heads') as InstancedMesh;
  const rings=scene.getObjectByName('Worm segments') as InstancedMesh;
  const eye=new Vector3(1023,4,20), point=new Vector3(1025,2,0);
  const row={entity:133,source:133,baseTmap:30,renderParameter:88,selector:32,yaw:512,
    pixelMode:1,height:180} as WorldSprite;
  const part={...row,entity:134,baseTmap:66,renderParameter:89,height:150,selector:66};
  const palette=new Uint8Array(768), source=Uint8Array.of(1,1,2,2);
  palette.set([7,73,119],3);
  const place=(r:WorldSprite,p=point)=>worms.place(r,p,eye,false,source,palette);
  assert.equal(wormPart({...row,baseTmap:66}),undefined);
  assert.equal(wormPart({...part,renderParameter:105}),undefined);
  worms.begin(day,.23);
  assert.equal(place(row),true);
  assert.equal(place(part),true);
  assert.equal(place({...part,renderParameter:104,height:60,entity:149}),true);
  assert.equal(place({...part,pixelMode:2}),false);
  assert.equal(place(part,new Vector3(860,0,0)),false);
  worms.finish();
  assert.equal(head.count,1);
  assert.equal(rings.count,2);
  const matrix=new Matrix4();
  head.getMatrixAt(0,matrix);
  assert.ok(new Vector3().setFromMatrixPosition(matrix).equals(point));
  assert.ok(new Vector3(0,0,-1).transformDirection(matrix).distanceTo(new Vector3(1,0,0))<1e-6);
  rings.getMatrixAt(1,matrix);
  assert.equal(new Vector3().setFromMatrixScale(matrix).y,60/64);
  for(const mesh of [head,rings]) {
    const g=mesh.geometry;
    assert.ok(g.index!.array.every(i=>i<g.attributes.position.count));
    assert.ok(g.attributes.normal.array.every(Number.isFinite));
  }
  worms.begin(day,.24);
  worms.finish();
  assert.equal(head.visible,false);
  assert.equal(rings.visible,false);
  worms.dispose(); texture.dispose();
  assert.equal(scene.children.length,0);
});

test('runoff converges on low ground and stops at barriers and changes in slope', () => {
  const p=terrain(3), water=new Uint8Array(65536);
  const at=(x:number,z:number)=>((z&255)<<8)|(x&255);
  const field=new LivingRunoff();
  try {
    // A short ravine runs east across the seam, then flattens.
    for(let x=-6;x<=5;x++) for(let z=-3;z<=3;z++) {
      p.heights[at(x,z)]=10+5*Math.abs(z)+Math.max(0,1-x)+(x<-1 ? 20 : 0);
    }
    field.update(p,water);
    assert.ok(field.pixels[4*at(0,0)]!>field.pixels[4*at(0,-2)]!);
    assert.ok(field.pixels[4*at(0,0)+1]!>0,'material below the drop');
    assert.equal(field.pixels[4*at(5,0)+1],0,'no long-range rock transport');
    const version=field.texture.version;
    assert.equal(field.update(p,water),0);
    assert.equal(field.texture.version,version);
    for(const index of [at(0,0),at(-1,-1),at(15,15),at(255,14)]) {
      p.types[index]=21;
      field.invalidate(index);
    }
    assert.ok(field.update(p,water)<65536);
    assert.deepEqual([...field.pixels.slice(0,4)],[0,0,0,0]);
    const rebuilt=new LivingRunoff();
    rebuilt.update(p,water);
    assert.deepEqual(field.pixels,rebuilt.pixels);
    rebuilt.dispose();
  } finally { field.dispose(); }
});

test('runoff after terrain and shoreline edits matches a new bake down to every byte', () => {
  const p=terrain(2), water=new Uint8Array(65536);
  const field=new LivingRunoff(), fresh=new LivingRunoff();
  let seed=4148;
  const rnd=()=>((seed=Math.imul(1664525,seed)+1013904223)>>>0);
  try {
    for(let i=0;i<65536;i++) p.heights[i]=5+((rnd()>>>20)&31);
    field.update(p,water);
    for(let i=0;i<19;i++) {
      const index=rnd()>>>16;
      p.heights[index]=i%2 ? 0 : 83;
      water[index]=i%2 ? 255 : 0;
      field.invalidate(index);
    }
    field.update(p,water);
    fresh.update(p,water);
    const mismatch=field.pixels.findIndex((value,i)=>value!==fresh.pixels[i]);
    assert.equal(mismatch,-1);
  } finally { fresh.dispose(); field.dispose(); }
});

test('a shared gilled profile joins across its skin seam and releases the material bake', () => {
  const scene=new Scene(), field=new CaveLightField();
  const fungi=new LivingMushrooms(scene,new SpellLights(),field);
  const mesh=scene.getObjectByName('Cave mushrooms') as InstancedMesh;
  const skin=(mesh.material as import('three').ShaderMaterial).uniforms.skin!.value as DataTexture;
  let released=0;
  skin.addEventListener('dispose',()=>released++);
  try {
    const geometry=mesh.geometry, pos=geometry.getAttribute('position'), n=geometry.getAttribute('normal');
    const tissue=geometry.getAttribute('tissue');
    const seam=new Map<number,number>();
    const bladeStarts=new Map<number,number>();
    for(let i=0;i<pos.count;i++) {
      const u=tissue.getX(i);
      assert.ok(Math.abs(Math.hypot(n.getX(i),n.getY(i),n.getZ(i))-1)<1e-5);
      if(u===0) seam.set(tissue.getY(i),i);
      if(u===1) {
        const first=seam.get(tissue.getY(i))!;
        for(const attr of [pos,n]) {
          assert.equal(attr.getX(first),attr.getX(i));
          assert.equal(attr.getY(first),attr.getY(i));
          assert.equal(attr.getZ(first),attr.getZ(i));
        }
      }
      if(tissue.getW(i)>0) {
        assert.equal(tissue.getZ(i),1);
        if(!bladeStarts.has(u)) bladeStarts.set(u,tissue.getY(i));
      }
    }
    assert.ok(bladeStarts.size>=32);
    assert.equal(new Set(bladeStarts.values()).size,2);
    assert.ok(geometry.getIndex()!.count/3<3400);
    assert.ok(skin.generateMipmaps);
    const pixels=skin.image.data as Uint8Array;
    assert.ok(pixels.some((x,i)=>i%4===3 && x>180));
    assert.ok(pixels.some((x,i)=>i%4===0 && x<68));
  } finally { fungi.dispose(); field.dispose(); }
  assert.equal(released,1);
});

test('overlapping gill lights follow every visible source through seams, culls and reordered frames', () => {
  const field=new CaveLightField(), fungi=new LivingMushrooms(new Scene(),new SpellLights(),field);
  const grid=fungi.colonies;
  const rows=Array.from({length:5},(_,i)=>({
    entity:20+i,baseTmap:424,selector:424,renderParameter:324+i%4,drawOrder:1,
    pixelMode:0,x:65520,y:17,z:443+7*i,height:100+50*(i%4),
  } as WorldSprite));
  const lamps=(x:number,z:number)=>{
    const values=grid.texture.image.data as Float32Array;
    const k=4*(z*256+x), start=values[k]!, count=values[k+1]!;
    return Array.from({length:count},(_,i)=>Array.from(values.subarray((start+i)*4,(start+i+1)*4)));
  };
  try {
    assert.equal(grid.update(rows),true);
    const all=rows.map(r=>[r.x/64,r.z/64,r.y/64,r.height/64]);
    for (const [x,z] of [[0,0],[255,255],[0,255],[255,0]] as const)
      assert.deepEqual(lamps(x,z),all);
    assert.deepEqual(lamps(2,0),[]);
    const version=grid.texture.version;
    assert.equal(grid.update(rows.slice().reverse()),false);
    assert.equal(grid.texture.version,version);
    assert.equal(grid.update([{...rows[0]!,drawOrder:0xffffffff}, {...rows[1]!,pixelMode:8}, rows[2]!]),true);
    assert.deepEqual(lamps(0,0),[all[2]]);
    assert.equal(grid.update([{...rows[2]!,x:100*256}]),true);
    assert.deepEqual(lamps(0,0),[]);
    assert.equal(lamps(100,0).length,1);
    assert.equal(grid.update([]),true);
    assert.deepEqual(lamps(100,0),[]);
  } finally { fungi.dispose(); field.dispose(); }
});

test('small lava pendants meet the real roof, stay near it and disappear in low or sealed passages',()=>{
  const cave=new CaveTalus({});
  const p=terrain(1), eye=new Vector3(1022,8,-2), wet=new Uint8Array(65536);
  for(let k=0;k<65536;k++) p.secondary[k]=42+Math.round(5*Math.sin((k&255)*Math.PI/32));
  const roof={...p,heights:p.secondary};
  const drops=cave.pendants, matrix=new Matrix4(), pos=new Vector3(), scale=new Vector3();
  const grade=drops.geometry.getAttribute('incline');
  try {
    cave.update(p,wet,eye);
    assert.ok(drops.count>0);
    const count=drops.count;
    for(let i=0;i<drops.count;i++) {
      drops.getMatrixAt(i,matrix);
      pos.setFromMatrixPosition(matrix);
      scale.setFromMatrixScale(matrix);
      assert.ok(Math.abs(pos.y-terrainHeight(roof,pos.x,pos.z))<.016);
      assert.ok(pos.y-scale.y>terrainHeight(p,pos.x,pos.z)+4);
      assert.ok(grade.getX(i)**2+grade.getY(i)**2<.78);
    }
    const old=drops.instanceMatrix.version;
    cave.update(p,wet,new Vector3(1021,10,-4));
    assert.equal(drops.instanceMatrix.version,old);
    cave.update(p,wet,new Vector3(-2,8,1022));
    assert.equal(drops.count,count);
    cave.update({...p,secondary:p.heights.slice().fill(14)},wet,eye);
    assert.equal(drops.count,0);
    cave.update({...p,types:p.types.slice().fill(24)},wet,eye);
    assert.equal(drops.count,0);
  } finally { cave.dispose(); }
});

test('a dense cave bank uploads only the per-instance incline buffer',()=>{
  const cave=new CaveTalus({});
  const planes=terrain(1);
  planes.secondary.fill(30);
  for(let i=0;i<65536;i++) planes.heights[i]=4+5*(i&1);
  try {
    cave.update(planes,new Uint8Array(65536),new Vector3(0,7,0));
    const base=cave.mesh.geometry.getAttribute('incline') as import('three').BufferAttribute;
    const roof=cave.pendants.geometry.getAttribute('incline') as import('three').BufferAttribute;
    assert.ok(cave.mesh.count>base.count);
    assert.deepEqual(base.updateRanges,[]);
    assert.ok(cave.pendants.count>0);
    assert.equal(roof.updateRanges[0]!.count,cave.pendants.count*2);
    for (const attr of [base,roof,cave.mesh.instanceMatrix,cave.pendants.instanceMatrix])
      for(const {start,count} of attr.updateRanges) assert.ok(start+count<=attr.array.length);
  } finally { cave.dispose(); }
});

test('lava folds tile on both axes and leave cooled skin between the tears',()=>{
  const texture=lavaSkin();
  try {
    const {width,height,data}=texture.image;
    const check=(x:number,y:number)=>
      data[4*(((x+width)%width)+((y+height)%height)*width)+2]!;
    let edge=0,inside=0,open=0,closed=0;
    assert.ok(texture.generateMipmaps);
    for(let i=0;i<width;i++) {
      edge+=Math.abs(check(-1,i)-check(0,i))+Math.abs(check(i,-1)-check(i,0));
      inside+=Math.abs(check(150,i)-check(151,i))+Math.abs(check(i,170)-check(i,171));
    }
    assert.ok(edge<1.35*inside);
    for(let i=3;i<data.length;i+=4) {
      if(data[i]!>97) open++;
      if(!data[i]) closed++;
    }
    assert.ok(open>width*height*.02 && closed>width*height*.48);
  } finally { texture.dispose(); }
});

test('heath, cotton grass and bare scree respond to local retention and slope at night',()=>{
  const plants=new LivingUnderstory({}), p=terrain(3);
  p.heights.fill(43);
  const soil=new Uint8Array(65536*4), water=new Uint8Array(65536);
  function types(inflow:number,stones:number,bowl:number) {
    plants.reset();
    for(let i=0;i<256;i++){
      soil.set([inflow,stones,bowl,255],i*4);
      plants.scatter(p,water,i,0,43,43,false,9,soil);
    }
    const g=plants.mesh.geometry;
    return new Set(Array.from({length:g.instanceCount},(_,i)=>g.getAttribute('habit').getZ(i)));
  }
  try {
    assert.deepEqual(types(42,0,101),new Set([HEATHER]));
    assert.deepEqual(types(162,0,189),new Set([COTTON]));
    assert.deepEqual(types(162,254,189),new Set());
    p.types.fill(5);
    assert.deepEqual(types(162,0,189),new Set());
  } finally {plants.dispose();}
});

// No campaign assets. Each of the seven base materials gets its own ink.
// Paint three transition plates and a building with some of those same inks.
function outdoorBank(offset:number) {
  const data=new Uint8Array(152*1024);
  for(let i=0;i<7;i++) data.fill(offset+i,1024*i,1024*(i+1));
  data.fill(offset+3,1024*8,1024*9);
  data.fill(offset+3,1024*48,1024*48+256);
  data.fill(offset+1,1024*48+256,1024*49);
  data.fill(offset+2,1024*60,1024*60+512);
  data.fill(offset+5,1024*60+512,1024*61);
  data.fill(offset+3,1024*90,1024*90+512);
  data.fill(offset+6,1024*90+512,1024*91);
  return data;
}

test('local pigments distinguish turf, snow and sand across a change of palette',()=>{
  const day=realmGround(outdoorBank(21)), night=realmGround(outdoorBank(197));
  for (const quantity of ['turf','sand','snow'] as const) assert.deepEqual(day[quantity],night[quantity]);
  const a=new Uint8Array(512*512*4), b=new Uint8Array(a.length);
  paintGround(a,day);
  paintGround(b,night);
  assert.ok(a.every((n,i)=>n===b[i]),'both palettes map to the same ground pattern');
  const read=(tile:number,row:number)=>{
    const i=4*((tile&15)*32+((tile>>4)*32+row)*512);
    return Array.from(a.subarray(i,i+4));
  };
  assert.deepEqual(read(5,15),[0,0,255,0],'sand cannot turn to snow under a highlight');
  assert.deepEqual(read(48,0),[255,0,0,0]);
  assert.deepEqual(read(48,9),[0,0,0,255]);
  assert.deepEqual(read(90,13),[255,0,0,0]);
  assert.deepEqual(read(90,18),[0,255,0,0]);
  assert.equal(day.turf[8],0,'paint on a house is never a pasture');
  assert.equal(day.turf[48],.25);
  assert.equal(day.turf[60],0);
  assert.equal(day.sand[60],1);
  assert.equal(day.turf[90],.5);
  assert.equal(day.snow[90],.5);
  const overlap=outdoorBank(19);
  overlap.fill(22,4*1024,5*1024);
  assert.equal(realmGround(overlap).turf[48],.125,'shared ink only counts in proportion');
});

test('repainting a mixed cell changes the four incident ground weights across both seams',()=>{
  const p=terrain(60), water=new Uint8Array(65536);
  const field=new LivingRunoff(realmGround(outdoorBank(21)));
  const cover=(i:number)=>field.pixels[4*i+3];
  try {
    field.update(p,water);
    assert.equal(cover(0),0);
    p.types[65535]=48;
    field.invalidate(65535);
    assert.ok(field.update(p,water)<65536);
    assert.deepEqual([0,255,65280,65535].map(cover),[16,16,16,16]);
    assert.equal(cover(1),0);
    p.types[65535]=1;
    field.invalidate(65535);
    field.update(p,water);
    assert.equal(cover(0),0);
  } finally {field.dispose();}
});

test('gardens on painted ground follow a doorway across the seam and disappear after demolition',()=>{
  const planes=terrain(1), waterData=new Uint8Array(65536);
  const material=new ShaderMaterial(), field=surfaceField();
  const runoff=new LivingRunoff(realmGround(outdoorBank(21)));
  const scenery=new LivingScenery(new WindField(),new SpellLights(),field,{runoff,waterData,material});
  const eye=new Vector3(0,6,0);
  const bed=scenery.group.getObjectByName('Understory') as import('three').Mesh<import('three').InstancedBufferGeometry>;
  const garden=()=>{
    scenery.invalidateTerrain();
    scenery.begin(planes,eye,day,'laptop');
    const g=bed.geometry,root=g.getAttribute('plant');
    return Array.from({length:g.instanceCount},(_,i)=>[root.getX(i),root.getZ(i)] as const)
      .filter(([x,z])=>x>0 && x<4 && z>0 && z<4);
  };
  try {
    planes.types[255]=24;
    planes.heights[255]=planes.heights[511]=32;
    const plants=garden();
    assert.ok(plants.length>0);
    for(const [,z] of plants) assert.ok(Math.abs(z-2)>1,'keep the entrance clear');
    planes.types[255]=1;
    planes.heights[255]=planes.heights[511]=6;
    assert.deepEqual(garden(),[]);
  } finally {scenery.dispose(); runoff.dispose(); field.dispose(); material.dispose();}
});

test('outdoor scrub uses the painted turf and leaves hardpan and snow clear, even in a hollow',()=>{
  const ground=realmGround(outdoorBank(21)), plants=new LivingUnderstory({},ground);
  const soil=new Uint8Array(65536*4), water=new Uint8Array(65536);
  function scatter(tile:number,day:boolean) {
    const p=terrain(tile);
    plants.reset();
    for(let i=0;i<256;i++) {
      soil.set([181,0,190,0],i*4);
      plants.scatter(p,water,i,0,6,6,day,9,soil);
    }
    const g=plants.mesh.geometry;
    return new Set(Array.from({length:g.instanceCount},(_,i)=>g.getAttribute('habit').getZ(i)));
  }
  try {
    for(const day of [true,false]){
      for(const tile of [1,2,4,5,6,60,90]) assert.equal(scatter(tile,day).size,0);
      assert.deepEqual(scatter(3,day),new Set(day ? [BRUSH,ESPARTO,ROCKROSE] : [BRUSH,ESPARTO]));
    }
  } finally {plants.dispose();}
});
