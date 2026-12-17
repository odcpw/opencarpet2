import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';

const web = fileURLToPath(new URL('..', import.meta.url));
test('terrain changes rebuild seam neighbors, preserve water mask and cut out the native patch', async () => {
  const server = await createServer({root:web,configFile:false,server:{middlewareMode:true},appType:'custom',logLevel:'silent'});
  try {
    const { TributeTerrain } = await server.ssrLoadModule('/src/tribute/terrain.ts');
    const { ATMOSPHERE_PRESETS } = await server.ssrLoadModule('/src/tribute/atmosphere.ts');
    const tileBytes=152*1024, blob=new Uint8Array(tileBytes+768+65536); blob.fill(30,0,tileBytes);
    blob[35*1024]=3;
    for(let i=0;i<768;i++)blob[tileBytes+i]=i%256;
    const uv=[[0,1],[1,1],[0,0],[1,0]];
    const manifest={terrain:{width:32,height:32,count:152,indices:{offset:0,length:tileBytes},uv_groups:Array(8).fill(uv)},palette:{rgb8:{offset:tileBytes,length:768},shade_lut:{offset:tileBytes+768,length:65536}}};
    const p={heights:new Uint8Array(65536),types:new Uint8Array(65536),angles:new Uint8Array(65536),shades:new Uint8Array(65536),secondary:new Uint8Array(65536)};
    p.types[3]=35; p.types[4]=36;
    const terrain=new TributeTerrain(ATMOSPHERE_PRESETS.arabian_nights.biomes.day,{manifest,blob});
    const livePalette=terrain.material.uniforms.sourcePalette.value;
    const basePalette=terrain.material.uniforms.basePalette.value;
    const oldVersion=livePalette.version;
    const framePalette=new Uint8Array(768).fill(17);
    terrain.setSourcePalette(framePalette);
    assert.ok(livePalette.version>oldVersion);
    assert.equal(livePalette.image.data[4],17);
    assert.equal(basePalette.image.data[4],3, 'the baked atlas palette remains unchanged');
    const currentVersion=livePalette.version;
    terrain.setSourcePalette(framePalette);
    assert.equal(livePalette.version,currentVersion);
    assert.throws(()=>terrain.setSourcePalette(new Uint8Array(1)),/palette/);
    terrain.updatePlanes(p);
    const ground=terrain.group.children[0].geometry;
    assert.equal(ground.index.count,16*16*6,'intact ground uses the original two triangles per cell');
    assert.deepEqual(Array.from(ground.attributes.position.array.slice(0,18)),
      [0,0,0,0,0,4,4,0,4,0,0,0,4,0,4,4,0,0]);
    const shadeMap=terrain.material.uniforms.shadeMap.value, shadeVersion=shadeMap.version;
    p.shades[42]=57; terrain.updatePlanes(p);
    assert.equal(shadeMap.image.data[42],57);
    assert.ok(shadeMap.version>shadeVersion);
    assert.equal(terrain.waterMask.image.data[3],255);
    assert.equal(terrain.waterMask.image.data[4],0);
    const meshes=terrain.group.children;
    const original=meshes.map(m=>m.geometry), version=terrain.waterMask.version;
    terrain.updatePlanes(p);
    assert.equal(terrain.waterMask.version,version);
    assert.ok(meshes.every((m,i)=>m.geometry===original[i]));
    p.heights[0]=20;
    terrain.updatePlanes(p);
    assert.notEqual(meshes[0].geometry,original[0]);
    assert.notEqual(meshes[15].geometry,original[15]);
    assert.notEqual(meshes[240].geometry,original[240]);
    assert.equal(meshes[34].geometry,original[34]);
    const beforePatch=meshes.map(m=>m.geometry);
    terrain.setPatch({minX:0,maxX:4,minZ:0,maxZ:4});
    assert.notEqual(meshes[0].geometry,beforePatch[0]);
    assert.notEqual(meshes[15].geometry,beforePatch[15]);
    assert.equal(meshes[34].geometry,beforePatch[34]);
    terrain.setPatch(null);
    assert.equal(meshes[0].geometry.index.count,16*16*6,'clearing the cutout restores the source shell');
    const beforeArt=meshes.map(m=>m.geometry), previousMaskVersion=terrain.waterMask.version;
    p.types[3]=36; p.angles[32]=16;
    terrain.updatePlanes(p);
    assert.equal(terrain.waterMask.image.data[3],0);
    assert.ok(terrain.waterMask.version>previousMaskVersion);
    assert.notEqual(meshes[0].geometry,beforeArt[0]);
    assert.notEqual(meshes[2].geometry,beforeArt[2]);
    assert.equal(meshes[34].geometry,beforeArt[34]);
    terrain.dispose();
  } finally { await server.close(); }
});

test('native patch preserves every exposed face and merges uninterrupted vertical runs', async () => {
  const server = await createServer({root:web,configFile:false,server:{middlewareMode:true},appType:'custom',logLevel:'silent'});
  try {
    const { nativeTerrainData } = await server.ssrLoadModule('/src/tribute/native-terrain.ts');
    const { voxelFaces } = await server.ssrLoadModule('/src/voxel-mesh.ts');
    const group=[[0,1],[1,1],[0,0],[1,0]], terrain={count:152,uv_groups:Array(8).fill(group)};
    const p={heights:new Uint8Array(65536),types:new Uint8Array(65536),angles:new Uint8Array(65536),shades:new Uint8Array(65536),secondary:new Uint8Array(65536)};
    p.types[187*256+49]=17;
    const volume={kind:0,slot:38,origin_x:196*64,origin_y:748*64,origin_z:0,cell_size:128,dimensions:[16,20,8],terrain_columns:Array(320).fill(8),building_bytes:[]};
    const removed=[{kind:0,slot:38,x:2,y:2,z:6}];
    const raw=voxelFaces(volume,removed), mesh=nativeTerrainData(volume,removed,p,terrain);
    assert.ok(mesh);
    assert.ok(mesh.indices.length < raw.positions.length / 3 * .8);
    function areaByNormal(pos, normals, indices) {
      const areas=new Map();
      for(let i=0;i<indices.length;i+=3){
        const a=indices[i]*3,b=indices[i+1]*3,c=indices[i+2]*3;
        const u=[0,1,2].map(k=>pos[b+k]-pos[a+k]),v=[0,1,2].map(k=>pos[c+k]-pos[a+k]);
        const cross=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]],n=normals.slice(a,a+3);
        assert.ok(cross.reduce((sum,value,j)=>sum+value*n[j],0)>0,'outward winding');
        const key=n.join(',');areas.set(key,(areas.get(key)||0)+Math.hypot(...cross)/2);
      }
      return Object.fromEntries([...areas].sort());
    }
    assert.deepEqual(areaByNormal(mesh.positions,mesh.normals,mesh.indices),areaByNormal(raw.positions,raw.normals,Array.from({length:raw.positions.length/3},(_,i)=>i)));
    assert.deepEqual(mesh.tileUvs.slice(0,2),[32.5/512,32.5/320]);
    const side=mesh.normals.findIndex((_,i)=>i%3===0 && mesh.normals[i+1]===0);
    assert.ok(side>=0);
    const face=side/3;
    assert.notDeepEqual(mesh.tileUvs.slice(face*2,face*2+2),mesh.tileUvs.slice((face+3)*2,(face+3)*2+2));
    assert.equal(nativeTerrainData({...volume,kind:9},removed,p,terrain),null);
    const building={...volume,kind:1,origin_x:volume.origin_x+8,cell_size:8,dimensions:[1,1,1],building_bytes:[1]};
    assert.ok(nativeTerrainData(building,[],p,terrain));
  } finally { await server.close(); }
});

test('damage masks only removed cells near the authored surface and leaves interior material unmasked', async () => {
  const server = await createServer({root:web,configFile:false,server:{middlewareMode:true},appType:'custom',logLevel:'silent'});
  try {
    const { TributeTerrain } = await server.ssrLoadModule('/src/tribute/terrain.ts');
    const { ATMOSPHERE_PRESETS } = await server.ssrLoadModule('/src/tribute/atmosphere.ts');
    const { voxelDamageMask } = await server.ssrLoadModule('/src/tribute/voxel-damage.ts');
    const tileBytes=152*1024, blob=new Uint8Array(tileBytes+768+65536), uv=[[0,1],[1,1],[0,0],[1,0]];
    const manifest={terrain:{width:32,height:32,count:152,indices:{offset:0,length:tileBytes},uv_groups:Array(8).fill(uv)},palette:{rgb8:{offset:tileBytes,length:768},shade_lut:{offset:tileBytes+768,length:65536}}};
    const p={heights:new Uint8Array(65536).fill(20),types:new Uint8Array(65536),angles:new Uint8Array(65536),shades:new Uint8Array(65536),secondary:new Uint8Array(65536)};
    const v={kind:0,slot:38,origin_x:196*64,origin_y:748*64,origin_z:0,cell_size:128,dimensions:[16,20,8],terrain_columns:Array(320).fill(8),building_bytes:[]};
    const projection={world_generation:'1',revision:'1',content_hash:'a',base_hash:'b',volumes:[v],removed:[]};
    const terrain=new TributeTerrain(ATMOSPHERE_PRESETS.arabian_nights.biomes.night,{manifest,blob});
    terrain.updatePlanes(p); terrain.setVoxelDamage(projection);
    assert.equal(terrain.material.uniforms.damagePresent.value,false);
    projection.removed=[{kind:0,slot:38,x:0,y:0,z:4},{kind:0,slot:38,x:1,y:0,z:0},{kind:1,slot:38,x:2,y:0,z:4}];
    projection.revision='2'; projection.content_hash='c';
    const mask=voxelDamageMask(projection,p);
    const sample=(m,x,z) => m.data[Math.floor((z-m.centerZ)/m.worldSize*256+128)*256+Math.floor((x-m.centerX)/m.worldSize*256+128)];
    assert.equal(sample(mask,197,749),255);
    assert.equal(sample(mask,199,749),0,'an underground removal must not cut the facade');
    assert.equal(mask.data.reduce((a,b)=>a+(b!==0),0),64);
    terrain.setVoxelDamage(projection);
    assert.equal(terrain.material.uniforms.damagePresent.value,true);
    assert.equal(sample({data:terrain.material.uniforms.damageMap.value.image.data,centerX:terrain.material.uniforms.damageCenter.value.x,centerZ:terrain.material.uniforms.damageCenter.value.y,worldSize:terrain.material.uniforms.damageWorldSize.value},197,749),255);
    const faces={positions:[196,8,748,198,8,748,198,8,750,196,8,748,198,8,750,196,8,750],normals:Array(6).fill([0,-1,0]).flat()};
    const interior=terrain.buildNativeInterior(v,projection.removed,faces);
    assert.ok(interior);
    assert.equal(interior.material.uniforms.damageMaskEnabled.value,false);
    assert.equal(interior.material.uniforms.damagePresent,terrain.material.uniforms.damagePresent);
    interior.geometry.dispose();
    const building={...v,kind:1,origin_x:196*64,origin_y:748*64,cell_size:16,dimensions:[16,16,64],building_bytes:[]};
    const buildingDamage={...projection,revision:'3',content_hash:'d',volumes:[building],removed:[{kind:1,slot:38,x:0,y:0,z:28}]};
    const fine=voxelDamageMask(buildingDamage,p);
    assert.equal(fine.data.reduce((a,b)=>a+(b!==0),0),1,'quarter-unit building cell remains one pixel');
    const wrapVolume={...building,origin_x:1023*64,origin_y:0,cell_size:128,dimensions:[2,1,8]};
    const wrapped={...projection,volumes:[wrapVolume],removed:[{kind:1,slot:38,x:0,y:0,z:4},{kind:1,slot:38,x:1,y:0,z:4}]};
    const seam=voxelDamageMask(wrapped,p);
    assert.equal(seam.worldSize,64);
    assert.equal(sample(seam,1023.5,1),255);
    assert.equal(sample(seam,1025.5,1),255);
    terrain.setVoxelDamage(buildingDamage);
    assert.equal(terrain.material.uniforms.damagePresent.value,true);
    terrain.setVoxelDamage(null);
    assert.equal(terrain.material.uniforms.damagePresent.value,false);
    terrain.dispose();
  } finally { await server.close(); }
});
