import { test } from 'node:test';
import assert from 'node:assert/strict';
import { inTerrainPatch, sourceChunkData, voxelColumnHeight, voxelChunkData } from '../src/tribute/voxel-terrain.ts';

const group = [[0,1],[1,1],[0,0],[1,0]];
const terrain = {width:32,height:32,count:152,indices:{offset:0,length:0},map_colors:{offset:0,length:0},sine:{offset:0,length:0},uv_groups:Array.from({length:8},()=>group)};
const planes = () => ({heights:new Uint8Array(65536),types:new Uint8Array(65536),angles:new Uint8Array(65536),shades:new Uint8Array(65536),secondary:new Uint8Array(65536)});

test('column samples source diagonals and wraps on both axes', () => {
  const p = planes(); p.heights[0] = 20; p.heights[1] = 8; p.heights[256] = 12;
  assert.equal(voxelColumnHeight(p.heights, 0, 0), 7.5);
  assert.equal(voxelColumnHeight(p.heights, -512, -512), 7.5);
  assert.equal(voxelColumnHeight(p.heights, 512, 512), 7.5);
});

test('wrapped chunk borders produce one outward wall with the actual neighbor height', () => {
  const p = planes();
  for (let z=0; z<256; z++) for (let x=0; x<256; x++) p.heights[z*256+x] = x < 128 ? 4 : 0;
  const left = voxelChunkData(0, 0, p, terrain), right = voxelChunkData(15, 0, p, terrain);
  function seamWalls(g: ReturnType<typeof voxelChunkData>, x: number, nx: number) {
    const found: number[][] = [];
    for (let i=0;i<g.positions.length/3;i+=4) if (g.normals[i*3]===nx && g.positions[i*3]===x) {
      const ys = [0,1,2,3].map(j=>g.positions[(i+j)*3+1]!);
      const a = g.positions.slice(i*3,i*3+3), b=g.positions.slice((i+1)*3,(i+1)*3+3), c=g.positions.slice((i+2)*3,(i+2)*3+3);
      const crossX=(b[1]!-a[1]!)*(c[2]!-a[2]!)-(b[2]!-a[2]!)*(c[1]!-a[1]!);
      assert.equal(Math.sign(crossX), nx);
      found.push(ys);
    }
    return found;
  }
  const walls = seamWalls(left, 0, -1);
  assert.ok(walls.length > 0);
  assert.equal(seamWalls(right, 64, 1).length, 0);
  assert.ok(walls.every(v => Math.min(...v) < Math.max(...v)));
  assert.ok(left.indices.length / 3 <= 1024 * 10);
});

test('native patch removes only its columns, including across world wrap', () => {
  const p=planes(), patch={minX:1020,maxX:1028,minZ:0,maxZ:4};
  assert.equal(inTerrainPatch(1023,1,patch), true);
  assert.equal(inTerrainPatch(1,1,patch), true);
  assert.equal(inTerrainPatch(5,1,patch), false);
  const whole=voxelChunkData(0,0,p,terrain), cut=voxelChunkData(0,0,p,terrain,patch);
  assert.equal(whole.indices.length-cut.indices.length, 4*6);
});

test('each source tile maps to its own pixels and respects source orientation', () => {
  const p=planes(); p.types[0]=17;
  const g=voxelChunkData(0,0,p,terrain);
  assert.deepEqual(g.tileUvs.slice(0,2), [(32.5)/512,(32.5)/320]);
  assert.deepEqual(g.tileUvs.slice(6,8), [(48)/512,(32.5)/320]);
});

test('all source angle groups use the native top-down tile rows', () => {
  // Independently transcribed from the native mode-5 rows for yaw quadrant 0,
  // reordered from native [lower-left, lower-right, upper-right, upper-left].
  const expected = [
    [[0,0],[1,0],[0,1],[1,1]], [[1,0],[0,0],[1,1],[0,1]],
    [[0,1],[1,1],[0,0],[1,0]], [[1,1],[0,1],[1,0],[0,0]],
    [[0,0],[0,1],[1,0],[1,1]], [[0,1],[0,0],[1,1],[1,0]],
    [[1,0],[1,1],[0,0],[0,1]], [[1,1],[1,0],[0,1],[0,0]],
  ];
  const groups = [
    [[0,1],[1,1],[0,0],[1,0]], [[1,1],[0,1],[1,0],[0,0]],
    [[0,0],[1,0],[0,1],[1,1]], [[1,0],[0,0],[1,1],[0,1]],
    [[0,1],[0,0],[1,1],[1,0]], [[0,0],[0,1],[1,0],[1,1]],
    [[1,1],[1,0],[0,1],[0,0]], [[1,0],[1,1],[0,0],[0,1]],
  ];
  for (let angle=0; angle<8; angle++) {
    const p=planes(); p.angles[0]=angle<<4;
    const g=sourceChunkData(0,0,p,{...terrain,uv_groups:groups});
    const actual=[0,5,1,2].map(i=>[Math.round((g.tileUvs[i*2]!*512-.5)/31),
      Math.round((g.tileUvs[i*2+1]!*320-.5)/31)]);
    assert.deepEqual(actual,expected[angle],`angle group ${angle}`);
  }
});

test('steep source facade retains its source triangles and full tile UVs', () => {
  const p=planes(); p.types[0]=17; p.heights[0]=0; p.heights[1]=20; p.heights[256]=0; p.heights[257]=20;
  const g=voxelChunkData(0,0,p,terrain);
  assert.deepEqual(g.positions.slice(0,18),[0,0,0, 0,0,4, 4,10,4, 0,0,0, 4,10,4, 4,10,0]);
  assert.deepEqual(g.tileUvs.slice(0,12),[32.5/512,32.5/320, 32.5/512,63.5/320, 63.5/512,63.5/320, 32.5/512,32.5/320, 63.5/512,63.5/320, 63.5/512,32.5/320]);
});

test('voxel-to-steep seams meet the original edge without holes or inverted faces', () => {
  const p=planes();
  for (let z=0; z<256; z++) {
    p.heights[z*256+1] = z === 1 ? 12 : 8;
    p.heights[z*256+2] = z === 1 ? 12 : 8;
  }
  const g=voxelChunkData(0,0,p,terrain), seam: { normal:number; ys:number[]; zs:number[] }[] = [];
  const before=voxelChunkData(0,0,p,terrain,null,false);
  assert.ok(g.indices.length>before.indices.length,'the prior unstitched boundary omitted joining faces');
  for (let i=0;i<g.indices.length;i+=6) {
    const verts=g.indices.slice(i,i+6), first=verts[0]!, normal=g.normals[first*3]!;
    if (Math.abs(normal)!==1 || !verts.every(v=>g.positions[v*3]===4)) continue;
    const ys=verts.map(v=>g.positions[v*3+1]!), zs=verts.map(v=>g.positions[v*3+2]!);
    if (Math.min(...zs) >= 2 || Math.max(...zs) <= 0) continue;
    for (let j=0;j<6;j+=3) {
      const [a,b,c]=verts.slice(j,j+3).map(v=>g.positions.slice(v*3,v*3+3));
      const cross=(b![1]!-a![1]!)*(c![2]!-a![2]!)-(b![2]!-a![2]!)*(c![1]!-a![1]!);
      assert.ok(cross===0 || Math.sign(cross)===normal,'seam triangle faces the open side');
    }
    seam.push({normal,ys,zs});
  }
  assert.ok(seam.length>=2,'crossing seam is split');
  assert.ok(seam.some(s=>s.normal===-1) && seam.some(s=>s.normal===1));
  assert.ok(seam.some(s=>s.ys.includes(4)),'native boundary starts at height 4');
  assert.ok(seam.some(s=>s.ys.includes(5)),'native boundary ends at height 5');
});
