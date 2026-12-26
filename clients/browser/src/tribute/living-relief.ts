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

// Every smooth source triangle has a fixed address in a prepared chunk.
// Its index list still visits only the actual triangles, in source order.
// Keep the same diagonal and subdivision pattern in both storage layouts.
const triangles = 16*16*2;
// Store the coarse grid contiguously after the refined slots. Removing
// a roof then costs a small grid copy instead of a nearly empty upload
// of 45 vertices per flat face. Coarse data doubles as the last snapshot.
const coarse = triangles*SAMPLES, capacity = coarse+triangles*3;
const refinedIndices = new Uint16Array(triangles*SUB*SUB*3);
for(let f=0,k=0,v=0;f<triangles;f++){
  for(let j=0;j<=SUB;j++)for(let l=0;l<=SUB-j;l++,v++){
    if(j+l>=SUB)continue;
    const below=v+SUB+1-j;
    refinedIndices[k++]=v;refinedIndices[k++]=v+1;refinedIndices[k++]=below;
    if(j+l+1<SUB){
      refinedIndices[k++]=v+1;refinedIndices[k++]=below+1;refinedIndices[k++]=below;
    }
  }
}

// Only nearby architecture gets spare slots. Prepare a band at a time
// before any edits, with the original mesh still on screen. A cold hit
// uses the ordinary compact path and never waits for this work.
export class ReliefBuffer {
  readonly geometry=new THREE.BufferGeometry();
  readonly xyz=new Float32Array(capacity*3);
  readonly normals=new Float32Array(capacity*3);
  readonly tiles=new Float32Array(capacity*2);
  readonly field=new Float32Array(capacity*2);
  readonly offset=new Float32Array(capacity);
  readonly axes=new Float32Array(capacity*4);
  readonly index=new Uint16Array(refinedIndices.length);
  readonly weights=new Float32Array(triangles*3);
  prepared=0;
  ready=false;

  constructor(){
    const g=this.geometry;
    for(const [name,array,size] of [
      ['position',this.xyz,3],['normal',this.normals,3],['tileUv',this.tiles,2],
      ['mapUv',this.field,2],['rock',new Float32Array(capacity),1],
      ['crag',this.offset,1],['wallAxes',this.axes,4],
    ] as const)g.setAttribute(name,new THREE.BufferAttribute(array,size).setUsage(THREE.DynamicDrawUsage));
    g.setIndex(new THREE.BufferAttribute(this.index,1).setUsage(THREE.DynamicDrawUsage));
  }

  publish(spans:number[],indices:number){
    const g=this.geometry;
    // WebGL owns its updateRanges and may clear them independently of
    // WebGPU. The resident renderer also checks for skipped revisions.
    g.userData.reliefRange={spans,indices,coarse};
    const first=spans[0]??0,end=spans[spans.length-1]??0;
    for(const attr of Object.values(g.attributes)) {
      if(!(attr instanceof THREE.BufferAttribute))continue;
      // Keep one outstanding range even if GL is inactive for many edits.
      const old=attr.updateRanges[0];
      const from=Math.min(old?.start??Infinity,first*attr.itemSize);
      const to=Math.max(old?old.start+old.count:0,end*attr.itemSize);
      attr.clearUpdateRanges();
      if(to>from)attr.addUpdateRange(from,to-from);
      attr.needsUpdate=true;
    }
    if(indices){
      g.index!.clearUpdateRanges();
      g.index!.addUpdateRange(0,indices);
      g.index!.needsUpdate=true;
    }
  }
}

// Preserve the published triangle diagonal and UV gradients. Only nearby
// cells with a genuine change of grade need a finer relief mesh.
export function cragGeometry(source:THREE.BufferGeometry,cx:number,cz:number,p:TerrainPlanes,volcanic=false,
  relief?:RockRelief,focus?:{x:number;z:number},cache?:ReliefBuffer) {
  const pos=source.getAttribute('position'), normal=source.getAttribute('normal');
  const tile=source.getAttribute('tileUv'), map=source.getAttribute('mapUv');
  const strengths=new Float32Array(17*17);
  // Editing rebuilds the mesh repeatedly. Leave out only vertices beyond
  // the shader fade (52), one whole cell diagonal and 11 units of travel.
  for(let z=0;z<=16;z++) for(let x=0;x<=16;x++) {
    if(focus && (4*x-focus.x)**2+(4*z-focus.z)**2>70*70) continue;
    strengths[z*17+x]=amplitude(cx*16+x,cz*16+z,p);
  }
  const weight=(i:number)=>strengths[pos.getZ(i)*4.25+pos.getX(i)*.25]!;
  const fine=(i:number)=>weight(i)+weight(i+1)+weight(i+2)>0;
  const warming=cache && cache.prepared<triangles;
  let faces=0;
  if(!warming){
    for(let i=0;i<pos.count;i+=3) if(fine(i)) faces++;
    if(!faces){
      if(cache)cache.ready=true;
      return source;
    }
  }
  const n=pos.count+faces*(SAMPLES-3);
  const xyz=cache?.xyz??new Float32Array(n*3), normals=cache?.normals??new Float32Array(n*3);
  const tiles=cache?.tiles??new Float32Array(n*2), field=cache?.field??new Float32Array(n*2);
  const offset=cache?.offset??new Float32Array(n);
  const index=cache?.index??new Uint16Array(pos.count+faces*3*(SUB*SUB-1));
  const stone=relief?.stone ?? mineralLayers(), strata=relief?.strata ?? outcrop(volcanic).relief, mask=MATERIAL_SIZE-1;
  let vertex=0,k=0;
  const pa=pos.array,na=normal.array,ta=tile.array,ma=map.array;
  const wa=source.getAttribute('wallAxes')?.array;
  const begin=warming?cache.prepared:0,end=warming?Math.min(triangles,begin+64):pos.count/3;
  const spans:number[]=[];
  for(let face=begin;face<end;face++) {
    const i=3*face;
    const sa=weight(i),sb=weight(i+1),sc=weight(i+2);
    const sub=sa+sb+sc>0?SUB:1;
    if(cache){
      vertex=face*SAMPLES;
      if(warming){
        // Map coordinates never change, even when a face gains relief.
        for(let v=vertex;v<vertex+SAMPLES;v++){
          field[2*v]=ma[2*i]!;field[2*v+1]=ma[2*i+1]!;
        }
      }
      if(sub===1){
        cache.weights.fill(0,i,i+3);
        if(!warming){
          index[k++]=coarse+i;index[k++]=coarse+i+1;index[k++]=coarse+i+2;
        }
        continue;
      }
      if(!warming){
        const size=3*SUB*SUB;
        index.set(refinedIndices.subarray(face*size,(face+1)*size),k);
        k+=size;
      }
      // Source X/Z, map UVs and the diagonal never move on a smooth grid.
      // Compare the remaining inputs, including normals across chunk seams
      // and strength changes when the observer leaves the guard band.
      if(!warming && cache.weights[i]===sa && cache.weights[i+1]===sb && cache.weights[i+2]===sc){
        let same=true;
        for(let j=i;j<i+3;j++){
          const v=coarse+j;
          if(xyz[3*v+1]!==pa[3*j+1]||tiles[2*v]!==ta[2*j]||tiles[2*v+1]!==ta[2*j+1]||
            normals[3*v]!==na[3*j]||normals[3*v+1]!==na[3*j+1]||normals[3*v+2]!==na[3*j+2]){
            same=false;break;
          }
        }
        if(same)continue;
      }
      cache.weights[i]=sa;cache.weights[i+1]=sb;cache.weights[i+2]=sc;
      // Batch neighbouring edits. Skip longer gaps without issuing
      // individual GPU writes for every face of a damaged building.
      if(!warming){
        const last=vertex+SAMPLES;
        if(spans.length && vertex-spans[spans.length-1]!<12*SAMPLES)spans[spans.length-1]=last;
        else spans.push(vertex,last);
      }
    }
    writeFace(i,vertex,sub,sa,sb,sc);
    if(!cache){
      if(sub===1){
        index[k++]=vertex;index[k++]=vertex+1;index[k++]=vertex+2;
        vertex+=3;
      }else{
        for(let j=0;j<3*SUB*SUB;j++)index[k++]=vertex+refinedIndices[j]!;
        vertex+=SAMPLES;
      }
    }
  }
  // Keep the hot interpolation independent of the storage layout. In
  // particular, the first destruction must use the already exercised
  // inner loop, including when a previously flat face becomes a slope.
  function writeFace(i:number,vertex:number,sub:number,sa:number,sb:number,sc:number){
    for(let j=0;j<=sub;j++) for(let l=0;l<=sub-j;l++){
      const b=l/sub,c=j/sub,a=1-b-c;
      const v=vertex++;
      const p=3*i,q=3*v;
      xyz[q]=a*pa[p]!+b*pa[p+3]!+c*pa[p+6]!;
      xyz[q+1]=a*pa[p+1]!+b*pa[p+4]!+c*pa[p+7]!;
      xyz[q+2]=a*pa[p+2]!+b*pa[p+5]!+c*pa[p+8]!;
      normals[q]=a*na[p]!+b*na[p+3]!+c*na[p+6]!;
      normals[q+1]=a*na[p+1]!+b*na[p+4]!+c*na[p+7]!;
      normals[q+2]=a*na[p+2]!+b*na[p+5]!+c*na[p+8]!;
      tiles[2*v]=a*ta[2*i]!+b*ta[2*i+2]!+c*ta[2*i+4]!;
      tiles[2*v+1]=a*ta[2*i+1]!+b*ta[2*i+3]!+c*ta[2*i+5]!;
      field[2*v]=ma[2*i]!;
      field[2*v+1]=ma[2*i+1]!;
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
    }
  }
  if(cache){
    if(warming){
      spans.push(begin*SAMPLES,end*SAMPLES);
    }
    if(end===triangles){
      xyz.set(pa,coarse*3);
      normals.set(na,coarse*3);
      tiles.set(ta,coarse*2);
    }
    if(!warming){
      spans.push(coarse,capacity);
      field.set(ma,coarse*2);
      // Only coarse faces can be walls. Clear stale projections when
      // the last building in a chunk falls and it becomes open terrain.
      if(wa)cache.axes.set(wa,coarse*4);
      else cache.axes.fill(0,coarse*4);
    }
    cache.prepared=end;
    cache.ready=!warming;
    cache.publish(spans,k);
    if(warming)return source;
  }
  const geometry=cache?.geometry??new THREE.BufferGeometry();
  if(!cache){
    geometry.setAttribute('position',new THREE.BufferAttribute(xyz,3));
    geometry.setAttribute('normal',new THREE.BufferAttribute(normals,3));
    geometry.setAttribute('tileUv',new THREE.BufferAttribute(tiles,2));
    geometry.setAttribute('mapUv',new THREE.BufferAttribute(field,2));
    geometry.setAttribute('rock',new THREE.BufferAttribute(new Float32Array(n),1));
    geometry.setAttribute('crag',new THREE.BufferAttribute(offset,1));
    geometry.setIndex(new THREE.BufferAttribute(index,1));
  }else{
    geometry.clearGroups();
    geometry.setDrawRange(0,k);
  }
  const batch=3*RELIEF_BATCH_TRIANGLES;
  for(let start=0;start<k;start+=batch) {
    geometry.addGroup(start,Math.min(batch,k-start),0);
  }
  // Every refined vertex is a convex combination of the source triangle.
  // Its existing sphere already encloses them all, prior to shader relief.
  if (!source.boundingSphere) source.computeBoundingSphere();
  geometry.boundingSphere=source.boundingSphere!.clone();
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
