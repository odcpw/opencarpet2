import * as THREE from 'three';

const size=256, mask=size-1;
let optics: Uint8Array | undefined;
let waves: { long: Float32Array; full: Float32Array } | undefined;

// Two independently advected samples of this surface form the long swell
// and oblique wind chop. Keep all wave vectors on the integer lattice so
// the height and first derivative meet at each edge of the ocean.
function spectrum() {
  if(waves) return waves;
  const swell=new Float32Array(size*size);
  const long=new Float32Array(size*size);
  const sine=Float32Array.from({length:size},(_,i)=>Math.sin(i*2*Math.PI/size));
  let seed=87413;
  const random=()=>((seed=Math.imul(seed,48271)>>>0)/4294967296);
  for(let i=0;i<72;i++) {
    if(i===36) long.set(swell);
    const length=6*Math.pow(10,i/72);
    const angle=.43+(random()-.5)*(1.62+i*.013);
    const kx=Math.round(length*Math.cos(angle)), kz=Math.round(length*Math.sin(angle));
    const phase=Math.floor(random()*size);
    const weight=(.66+random()*.67)/Math.pow(length,1.05);
    for(let y=0;y<size;y++) {
      let at=phase+y*kz;
      for(let x=0;x<size;x++,at+=kx) swell[y*size+x]!+=weight*sine[at&mask]!;
    }
  }
  return waves={long,full:swell};
}

// A band-limited height Hessian for refracted daylight. Omit the short
// capillary waves that would flicker below the footprint of a pixel.
// The entries are xx, xz, zz and height on the periodic wave lattice.
export function seaCurvature() {
  if(optics) return optics;
  const {long}=spectrum();
  const h=(x:number,y:number)=>long[(y&mask)*size+(x&mask)]!;
  const data=new Uint8ClampedArray(size*size*4);
  for(let y=0;y<size;y++) for(let x=0;x<size;x++) {
    const p=h(x,y), i=(y*size+x)*4;
    const xz=(h(x+1,y+1)-h(x-1,y+1)-h(x+1,y-1)+h(x-1,y-1))*.25;
    data[i]=128+2200*(h(x-1,y)+h(x+1,y)-2*p);
    data[i+1]=128+2200*xz;
    data[i+2]=128+2200*(h(x,y-1)+h(x,y+1)-2*p);
    data[i+3]=128+109*p;
  }
  return optics=new Uint8Array(data.buffer);
}

export function seaSurface() {
  const {full}=spectrum();
  const h=(x:number,y:number)=>full[(y&mask)*size+(x&mask)]!;
  const bytes=new Uint8ClampedArray(size*size*4);
  for(let y=0;y<size;y++) for(let x=0;x<size;x++) {
    const at=(y*size+x)*4, p=h(x,y);
    const dx=h(x+1,y)-h(x-1,y), dz=h(x,y+1)-h(x,y-1);
    // Sharper windward faces, broader troughs. Store curvature separately
    // so aeration follows crest lines rather than a height threshold alone.
    const slope=238*(1+.29*p);
    bytes[at]=127.5+dx*slope;
    bytes[at+1]=127.5+dz*slope;
    bytes[at+2]=127.5+p*109;
    bytes[at+3]=104+853*(4*p-h(x+1,y)-h(x-1,y)-h(x,y-1)-h(x,y+1));
  }
  const texture=new THREE.DataTexture(new Uint8Array(bytes.buffer),size,size);
  texture.wrapS=texture.wrapT=THREE.RepeatWrapping;
  texture.minFilter=THREE.LinearMipmapLinearFilter;
  texture.magFilter=THREE.LinearFilter;
  texture.generateMipmaps=texture.needsUpdate=true;
  return texture;
}
