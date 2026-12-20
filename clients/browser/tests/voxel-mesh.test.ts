import { test } from 'node:test';
import assert from 'node:assert/strict';
import { voxelFaces, type Cell, type Volume } from '../src/voxel-mesh.ts';

// Compare against an exhaustive occupied-cell oracle, including cavities.
test('surface matches exhaustive occupied-cell neighbors', () => {
  let seed=31; const rnd=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed;};
  for(let trial=0;trial<60;trial++)for(const kind of [0,1]){
    const width=4,depth=4,height=5,columns=Array.from({length:16},()=>rnd()%6);
    const bits=Array.from({length:10},()=>rnd()&255);
    const v:Volume={kind,slot:38,origin_x:0,origin_y:0,origin_z:0,cell_size:64,dimensions:[width,depth,height],terrain_columns:columns,building_bytes:bits};
    const removed:Cell[]=[];for(let z=0;z<height;z++)for(let y=0;y<depth;y++)for(let x=0;x<width;x++)if(rnd()%11===0)removed.push({kind,slot:38,x,y,z});
    const gone=new Set(removed.map(c=>`${c.x},${c.y},${c.z}`));
    const solid=(x:number,y:number,z:number)=>{
      if(x<0||y<0||z<0||x>=width||y>=depth||z>=height||gone.has(`${x},${y},${z}`))return false;
      const i=(z*depth+y)*width+x;
      return kind===0?z<columns[y*width+x]!:!!(bits[i>>3]!&(1<<(i&7)));
    };
    const expected:string[]=[];const directions=[[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]] as const;
    for(let z=0;z<height;z++)for(let y=0;y<depth;y++)for(let x=0;x<width;x++)if(solid(x,y,z))for(const [dx,dy,dz] of directions)if(!solid(x+dx,y+dy,z+dz))expected.push(`${x+.5+dx*.5},${z+.5+dz*.5},${y+.5+dy*.5}:${dx},${dz},${dy}`);
    const {positions,normals}=voxelFaces(v,removed); const actual:string[]=[];
    assert.equal(positions.length,normals.length);
    for(let i=0;i<positions.length;i+=18){
      const a=positions.slice(i,i+3),b=positions.slice(i+3,i+6),c=positions.slice(i+6,i+9);
      const n=normals.slice(i,i+3), center=[0,1,2].map(j=>(positions[i+j]!+positions[i+3+j]!+positions[i+6+j]!+positions[i+9+j]!+positions[i+12+j]!+positions[i+15+j]!)/6);
      const u=b.map((v,j)=>v-a[j]!),w=c.map((v,j)=>v-a[j]!);const cross=[u[1]!*w[2]!-u[2]!*w[1]!,u[2]!*w[0]!-u[0]!*w[2]!,u[0]!*w[1]!-u[1]!*w[0]!];
      assert.ok(cross.reduce((sum,value,j)=>sum+value*n[j]!,0)>0,'outward winding');
      actual.push(`${center.join(',')}:${n.join(',')}`);
    }
    assert.deepEqual(actual.sort(),expected.sort(),`trial ${trial}, kind ${kind}`);
  }
});
