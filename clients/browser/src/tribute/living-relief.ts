import { outcrop } from './outcrop';
import * as THREE from 'three';
import type { TerrainPlanes } from '../original-world-data';
import { mineralLayers, MATERIAL_SIZE } from './mineral-surfaces';

const SUB=8, SAMPLES=(SUB+1)*(SUB+2)/2;
// Dense clipped relief can stall Xe2 in a single large indexed draw,
// especially in the oblique sea reflection. Bound each submission in
// complete triangles. All groups share the same buffers and material.
export const RELIEF_BATCH_TRIANGLES=1024;
const cell=(x:number,z:number)=>(x&255)|((z&255)<<8);
const natural=(t:number)=>t<7 || t>=35;

// A shared grid vertex gets the same amplitude from every incident face.
// Lock the perimeter of structures and the waterline to the original mesh.
function amplitude(x:number,z:number,p:TerrainPlanes) {
  const h=p.heights;
  const center=h[cell(x,z)]!;
  if(center<=1) return 0;
  let rise=0;
  for(let j=-1;j<=1;j++) for(let i=-1;i<=1;i++){
    const k=cell(x+i,z+j);
    if(i<=0 && j<=0 && !natural(p.types[k]!)) return 0;
    rise=Math.max(rise,Math.abs(h[k]!-center));
  }
  return Math.min(1,Math.max(0,(rise-3)/17)) * Math.min(1,(center-1)*.22);
}

export interface RockRelief { stone: Uint8Array; strata: Int8Array }

// Preserve the published triangle diagonal and UV gradients. Only nearby
// cells with a genuine change of grade need a finer relief mesh.
export function cragGeometry(source:THREE.BufferGeometry,cx:number,cz:number,p:TerrainPlanes,volcanic=false,relief?:RockRelief) {
  const pos=source.getAttribute('position'), normal=source.getAttribute('normal');
  const tile=source.getAttribute('tileUv'), map=source.getAttribute('mapUv');
  const strengths=new Float32Array(17*17);
  for(let z=0;z<=16;z++) for(let x=0;x<=16;x++)
    strengths[z*17+x]=amplitude(cx*16+x,cz*16+z,p);
  const weight=(i:number)=>strengths[pos.getZ(i)*4.25+pos.getX(i)*.25]!;
  const fine=(i:number)=>weight(i)+weight(i+1)+weight(i+2)>0;
  let faces=0;
  for(let i=0;i<pos.count;i+=3) if(fine(i)) faces++;
  if(!faces) return source;
  const n=pos.count+faces*(SAMPLES-3);
  const xyz=new Float32Array(n*3), normals=new Float32Array(n*3);
  const tiles=new Float32Array(n*2), field=new Float32Array(n*2);
  const offset=new Float32Array(n);
  const index=new Uint16Array(pos.count+faces*3*(SUB*SUB-1));
  const stone=relief?.stone ?? mineralLayers(), strata=relief?.strata ?? outcrop(volcanic).relief, mask=MATERIAL_SIZE-1;
  let vertex=0,k=0;
  for(let i=0;i<pos.count;i+=3) {
    const sub=fine(i)?SUB:1;
    const sa=weight(i),sb=weight(i+1),sc=weight(i+2);
    for(let j=0;j<=sub;j++) for(let l=0;l<=sub-j;l++){
      const b=l/sub,c=j/sub,a=1-b-c;
      const v=vertex++;
      for(let d=0;d<3;d++){
        const from=3*i+d;
        xyz[3*v+d]=a*pos.array[from]!+b*pos.array[from+3]!+c*pos.array[from+6]!;
        normals[3*v+d]=a*normal.array[from]!+b*normal.array[from+3]!+c*normal.array[from+6]!;
      }
      for(let d=0;d<2;d++) {
        const from=2*i+d;
        tiles[2*v+d]=a*tile.array[from]!+b*tile.array[from+2]!+c*tile.array[from+4]!;
        field[2*v+d]=map.array[from]!;
      }
      if(sub>1) {
        const x=xyz[3*v]!+cx*64,y=xyz[3*v+1]!,z=xyz[3*v+2]!+cz*64;
        const u=(x+z*.375)*32, w=(.625*z-.25*x+y)*32;
        const at=4*((Math.floor(u)&mask)+(Math.floor(w)&mask)*MATERIAL_SIZE);
        const grain=4*((Math.floor(w*3)&mask)+(Math.floor(u*3)&mask)*MATERIAL_SIZE);
        const plate=stone[at+2]!*.0043+stone[at+3]!*.003;
        const jagged=plate-.982+(stone[grain+2]!-128)*.0016;
        // Sample the same dipping beds and vertical joints as bedrock().
        // Each point depends only on its world coordinates and smooth normal,
        // including shared diagonals, chunk edges and periodic copies.
        const row=(Math.floor((y+x/32+z/16)*16)&mask)*MATERIAL_SIZE;
        const side=strata[row+(Math.floor((z-x*.25)*16)&mask)]!;
        const front=strata[row+(Math.floor((x+z*.25)*16)&mask)]!;
        const ix=normals[3*v]!**2, iz=normals[3*v+2]!**2;
        const mass=(ix*side+iz*front)/128;
        const rough=jagged*(1.51-.75*(ix+iz))+.73*mass;
        offset[v]=(sa*a+sb*b+sc*c)*Math.max(-.76,Math.min(.72,rough));
      }
      if(j+l>=sub) continue;
      const below=v+sub+1-j;
      index[k++]=v; index[k++]=v+1; index[k++]=below;
      if(j+l+1<sub){
        index[k++]=v+1; index[k++]=below+1; index[k++]=below;
      }
    }
  }
  const geometry=new THREE.BufferGeometry();
  geometry.setAttribute('position',new THREE.BufferAttribute(xyz,3));
  geometry.setAttribute('normal',new THREE.BufferAttribute(normals,3));
  geometry.setAttribute('tileUv',new THREE.BufferAttribute(tiles,2));
  geometry.setAttribute('mapUv',new THREE.BufferAttribute(field,2));
  geometry.setAttribute('rock',new THREE.BufferAttribute(new Float32Array(n),1));
  geometry.setAttribute('crag',new THREE.BufferAttribute(offset,1));
  geometry.setIndex(new THREE.BufferAttribute(index,1));
  const batch=3*RELIEF_BATCH_TRIANGLES;
  for(let start=0;start<index.length;start+=batch) {
    geometry.addGroup(start,Math.min(batch,index.length-start),0);
  }
  geometry.computeBoundingSphere();
  geometry.boundingSphere!.radius+=1;
  return geometry;
}

export const reliefGlsl=`
  uniform vec3 eye;
  attribute float crag;
  vec4 raisedPoint() {
    vec4 p=modelMatrix*vec4(position,1.);
    float fade=1.-smoothstep(34.,52.,length(p.xyz-eye));
    p.xyz+=normal*crag*fade;
    return p;
  }
`;
