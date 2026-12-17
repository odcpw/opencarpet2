/** Native voxel coordinates are x/y horizontal and z vertical. */
export type Volume = {kind:number;slot:number;origin_x:number;origin_y:number;origin_z:number;cell_size:number;dimensions:number[];terrain_columns:number[];building_bytes:number[]};
export type Cell = {kind:number;slot:number;x:number;y:number;z:number};
export type Projection = {revision:string;volumes:Volume[];removed:Cell[]};

export function voxelFaces(v:Volume, allRemoved:Cell[]):{positions:number[];normals:number[]} {
  const [width,depth,height]=v.dimensions as [number,number,number], size=v.cell_size/64;
  const index=(x:number,y:number,z:number)=>(z*depth+y)*width+x;
  const removedCells=allRemoved.filter(c=>c.kind===v.kind&&c.slot===v.slot);
  const removed=new Set(removedCells.map(c=>index(c.x,c.y,c.z)));
  const occupied=(x:number,y:number,z:number):boolean=>{
    if(x<0||y<0||z<0||x>=width||y>=depth||z>=height)return false;
    const exists=v.kind===0 ? z<(v.terrain_columns[y*width+x]??0) : !!((v.building_bytes[index(x,y,z)>>3]??0)&(1<<(index(x,y,z)&7)));
    return exists&&!removed.has(index(x,y,z));
  };
  const positions:number[]=[],normals:number[]=[];
  const face=(x:number,y:number,z:number,dx:number,dy:number,dz:number)=>{
    const X=(v.origin_x+x*v.cell_size)/64,Y=(v.origin_z+z*v.cell_size)/64,Z=(v.origin_y+y*v.cell_size)/64,s=size;
    let corners:number[][];
    if(dx) corners=[[X+(dx>0?s:0),Y,Z],[X+(dx>0?s:0),Y+s,Z],[X+(dx>0?s:0),Y+s,Z+s],[X+(dx>0?s:0),Y,Z+s]];
    else if(dy) corners=[[X,Y,Z+(dy>0?s:0)],[X+s,Y,Z+(dy>0?s:0)],[X+s,Y+s,Z+(dy>0?s:0)],[X,Y+s,Z+(dy>0?s:0)]];
    else corners=[[X,Y+(dz>0?s:0),Z],[X+s,Y+(dz>0?s:0),Z],[X+s,Y+(dz>0?s:0),Z+s],[X,Y+(dz>0?s:0),Z+s]];
    const reverse=dx<0||dy<0||dz>0;
    for(const i of reverse?[0,2,1,0,3,2]:[0,1,2,0,2,3]) {positions.push(...corners[i]!);normals.push(dx,dz,dy);}
  };
  const directions=[[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]] as const;
  const extra=new Map<number,Set<number>>();
  if(v.kind===0)for(const c of removedCells)for(const [dx,dy,dz] of directions){
    const x=c.x+dx,y=c.y+dy,z=c.z+dz;if(x<0||x>=width||y<0||y>=depth||z<0||z>=height)continue;
    const column=y*width+x;let levels=extra.get(column);if(!levels){levels=new Set();extra.set(column,levels);}levels.add(z);
  }
  const drawCell=(x:number,y:number,z:number)=>{
    if(!occupied(x,y,z))return;
    for(const [dx,dy,dz] of directions) if(!occupied(x+dx,y+dy,z+dz))face(x,y,z,dx,dy,dz);
  };
  for(let y=0;y<depth;y++)for(let x=0;x<width;x++){
    const top=v.kind===0 ? (v.terrain_columns[y*width+x]??0) : height;
    const neighbor=(nx:number,ny:number)=>nx<0||ny<0||nx>=width||ny>=depth?0:(v.terrain_columns[ny*width+nx]??0);
    const start=v.kind===0?Math.max(0,Math.min(top-1,neighbor(x-1,y),neighbor(x+1,y),neighbor(x,y-1),neighbor(x,y+1))):0;
    if(start>0)drawCell(x,y,0);
    for(let z=start;z<top;z++)drawCell(x,y,z);
    if(v.kind===0)for(const z of extra.get(y*width+x)??[])if(z<start&&z!==0)drawCell(x,y,z);
  }
  return {positions,normals};
}
