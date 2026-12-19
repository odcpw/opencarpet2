import type { BiomeId } from './atmosphere';
import { paintGround, type RealmGround } from './realm-ground';
import { seaCurvature } from './sea-surface';
import { caveFloor } from './cave-floor';
import { outcrop } from './outcrop';
import { shingleField } from './beach-sediment';
import { MATERIAL_SIZE, mineralLayers } from './mineral-surfaces';
import * as THREE from 'three';

// Tile a single small, filterable field over the world. R is distance to a
// fracture, G is variation between plates, B/A are smooth and fine erosion.
const SIZE = 256;
const CELLS = 8;
let pixels: Uint8Array | undefined;

function sample(x: number, z: number, side: number, seed: number): number {
  const mask = side - 1;
  let n = Math.imul((z & mask) * side + (x & mask) + seed, 0x9e3779b1);
  n = Math.imul(n ^ (n >>> 16), 0x21f0aaad);
  return ((n ^ (n >>> 15)) >>> 0) / 4294967296;
}

function noise(u: number, v: number, side: number): number {
  const x = Math.floor(u * side), z = Math.floor(v * side);
  const a = THREE.MathUtils.smoothstep(u * side - x, 0, 1);
  const b = THREE.MathUtils.smoothstep(v * side - z, 0, 1);
  return THREE.MathUtils.lerp(
    THREE.MathUtils.lerp(sample(x,z,side,1), sample(x+1,z,side,1), a),
    THREE.MathUtils.lerp(sample(x,z+1,side,1), sample(x+1,z+1,side,1), a), b);
}

function bake(): Uint8Array {
  const data = new Uint8Array(SIZE * SIZE * 4);
  for (let z = 0; z < SIZE; z++) for (let x = 0; x < SIZE; x++) {
    const u = (x + .5) / SIZE, v = (z + .5) / SIZE;
    const grit = .57 * noise(u,v,32) + .28 * noise(u,v,64) + .15 * noise(u,v,128);
    const drift = .66 * noise(u,v,4) + .34 * noise(u,v,8);
    const px = u * CELLS + .20 * (grit - .5);
    const pz = v * CELLS + .28 * (noise(u,v,16) - .5);
    const cx = Math.floor(px), cz = Math.floor(pz);
    let first = Infinity, second = Infinity, plate = 0;
    for (let j = cz - 1; j <= cz + 1; j++) for (let i = cx - 1; i <= cx + 1; i++) {
      const dx = px - i - .11 - .78 * sample(i,j,CELLS,21);
      const dz = pz - j - .11 - .78 * sample(i,j,CELLS,377);
      const distance = dx * dx + dz * dz;
      if (distance < first) {
        second = first;
        first = distance;
        plate = sample(i,j,CELLS,87);
      } else second = Math.min(distance, second);
    }
    const at = 4 * (z * SIZE + x);
    data[at] = Math.min(255, (Math.sqrt(second) - Math.sqrt(first)) * 326);
    data[at+1] = 255 * plate;
    data[at+2] = 255 * drift;
    data[at+3] = 255 * grit;
  }
  return data;
}

export function surfaceField(): THREE.DataTexture {
  const map = new THREE.DataTexture(pixels ??= bake(), SIZE, SIZE);
  map.wrapS = map.wrapT = THREE.RepeatWrapping;
  map.minFilter = THREE.LinearMipmapLinearFilter;
  map.magFilter = THREE.LinearFilter;
  map.generateMipmaps = map.needsUpdate = true;
  return map;
}

// Slope, value and mineral mask for layered volcanic rock. Distort the
// bedding before differentiating so light follows the broken edges. One
// periodic field can cover walls, cave roof and floor without UV seams.
let basalt: Uint8Array | undefined;
function bakeBasalt(): Uint8Array {
  const data = new Uint8ClampedArray(SIZE*SIZE*4);
  const heights = new Float32Array(SIZE*SIZE);
  const plates = pixels ??= bake();
  for (let y=0; y<SIZE; y++) for (let x=0; x<SIZE; x++) {
    const i=y*SIZE+x, u=x/SIZE, v=y/SIZE;
    const drift = noise(u,v,4)-.5, chip = noise(u,v,32)-.5;
    const worn = noise(u,v,64)-.5, dust = sample(x,y,SIZE,918)-.5;
    const q = 13*v + 1.63*drift + .22*chip + .069*worn;
    const t = q-Math.floor(q);
    const strata = Math.min(1,t*9,(1-t)*21);
    const crack = Math.max(0,1-plates[i*4]!/48+.23*worn);
    const block = plates[i*4+1]!/255-.5;
    const bed = sample(0,((Math.floor(q)%13)+13)%13,16,128)-.5;
    const ridges = .39*strata-.16*t+bed*.21;
    heights[i] = ridges + .25*block + .27*chip + .12*worn + .035*dust - .28*crack;
    data[i*4+2] = 99+64*block+47*chip+81*ridges+29*worn+16*dust-55*crack;
    data[i*4+3] = 255*THREE.MathUtils.smoothstep(.44*block+.52*drift+.5*chip+.24*worn+.16*dust,-.09,.38);
  }
  const h = (x: number,y: number) => heights[(x&255)+((y&255)<<8)]!;
  for (let y=0; y<SIZE; y++) for (let x=0; x<SIZE; x++) {
    const i=(y*SIZE+x)*4;
    data[i] = 128+235*(h(x-1,y)-h(x+1,y));
    data[i+1] = 128+235*(h(x,y-1)-h(x,y+1));
  }
  return new Uint8Array(data.buffer);
}

// Overlapping strokes, scattered seed and soil. Bake coverage into the mip
// chain so the short grass resolves to its mean tone instead of flickering.
let turf: Uint8Array | undefined;
function bakeTurf(): Uint8Array {
  const data = new Uint8ClampedArray(SIZE*SIZE*4);
  for (let y=0; y<SIZE; y++) for (let x=0; x<SIZE; x++) {
    const i=(y*SIZE+x)*4;
    data[i] = data[i+1] = 128;
    data[i+2] = 62+noise(x/SIZE,y/SIZE,16)*84+sample(x,y,SIZE,42)*28;
    data[i+3] = 255*noise(x/SIZE,y/SIZE,16);
  }
  for (let j=0; j<13000; j++) {
    const r=(seed: number) => sample(j,j>>8,SIZE,seed);
    const cx=r(8)*SIZE, cy=r(715)*SIZE;
    const angle = (r(21)-.5)*2.8 + noise(cx/SIZE,cy/SIZE,4)*5;
    const c=Math.cos(angle),s=Math.sin(angle),length=1.4+r(523)*4.6;
    const tint=r(1023), width=.36+r(54)*.83;
    for (let y=Math.floor(cy)-6;y<=cy+6;y++) for (let x=Math.floor(cx)-6;x<=cx+6;x++) {
      const u=((x-cx)*c+(y-cy)*s)/length, v=((y-cy)*c-(x-cx)*s)/width;
      if (u*u+Math.abs(v)>1) continue;
      const i=((y&255)*SIZE+(x&255))*4;
      data[i]=128-82*s*v; data[i+1]=128+82*c*v;
      data[i+2]=data[i+2]!*.34+22+103*tint+29*u-18*v;
    }
  }
  return new Uint8Array(data.buffer);
}

// Pack all finishes in a single array sampler. The cave shader
// already uses the WebGL2 minimum texture-unit budget.
export function landscapePixels(biome: BiomeId, includeGround: boolean) {
  const cave=biome==='cave';
  const data = cave ? (basalt ??= bakeBasalt()) : (turf ??= bakeTurf());
  const area=MATERIAL_SIZE*MATERIAL_SIZE;
  const caustics=biome==='day';
  const layers=caustics ? (includeGround ? 7 : 6) : 5;
  const packed=new Uint8Array(layers*area*4);
  const pixels=new Uint32Array(packed.buffer);
  function repeat(layer:number,field:Uint8Array) {
    const source=new Uint32Array(field.buffer,field.byteOffset,field.length/4);
    for(let y=0;y<MATERIAL_SIZE;y++) for(let x=0;x<MATERIAL_SIZE;x++)
      pixels[layer*area+y*MATERIAL_SIZE+x]=source[(y%SIZE)*SIZE+(x%SIZE)]!;
  }
  repeat(0,data);
  packed.set(mineralLayers(),area*4);
  const rock = outcrop(cave);
  packed.set(cave ? rock.material : shingleField(),3*area*4);
  packed.set(cave ? caveFloor() : rock.material,4*area*4);
  if(caustics) repeat(5,seaCurvature());
  // The near mesh samples the same mineral layer as the shader. Reuse
  // its bytes and transfer the height field alongside the packed array.
  return {packed, relief: {stone: packed.subarray(area*4, 2*area*4), strata: rock.relief}};
}

export function landscapeField(biome: BiomeId, ground?: RealmGround, prepared?: ReturnType<typeof landscapePixels>): THREE.DataArrayTexture {
  const {packed} = prepared ?? landscapePixels(biome, !!ground);
  const area = MATERIAL_SIZE * MATERIAL_SIZE;
  const layers = packed.length / (area * 4);
  // The last daylight layer depends on the real terrain of this mission.
  if (biome === 'day' && ground) paintGround(packed.subarray(6*area*4),ground);
  const map = new THREE.DataArrayTexture(packed,MATERIAL_SIZE,MATERIAL_SIZE,layers);
  map.wrapS = map.wrapT = THREE.RepeatWrapping;
  map.minFilter = THREE.LinearMipmapLinearFilter;
  map.magFilter = THREE.LinearFilter;
  map.generateMipmaps = map.needsUpdate = true;
  return map;
}

let bark: Uint8Array | undefined;

// Longitudinal fissures break across smaller transverse plates. Differentiate
// the warped surface once to keep the relief stable as the camera passes it.
function bakeBark(): Uint8Array {
  const plates=pixels ??= bake();
  const data=new Uint8ClampedArray(SIZE*SIZE*4);
  const furrows=new Float32Array(SIZE*SIZE);
  const index=(x:number,y:number)=>(x&255)+((y&255)<<8);
  for (let y=0; y<SIZE; y++) for (let x=0; x<SIZE; x++) {
    const i=y*SIZE+x, u=x/SIZE, v=y/SIZE;
    const grit=plates[i*4+3]!/255-.5;
    const shift=13*noise(u,v,4)+5*noise(u,v,16)+3*grit;
    const groove=4*index(Math.floor(4*x+shift*3),y);
    const flake=4*index(Math.floor(8*x+shift*6),3*y);
    const cut=plates[groove]!/255, chip=plates[flake]!/255;
    const plate=plates[groove+1]!/255, ridge=plates[flake+1]!/255;
    const dust=sample(x,y,SIZE,715)-.5;
    const relief=.41*Math.sqrt(cut)+.21*plate+.19*chip+.13*ridge+.17*grit+.07*dust;
    furrows[i]=relief;
    data[i*4+2]=6+245*relief;
    data[i*4+3]=255*THREE.MathUtils.smoothstep(
      .54*plates[4*i+2]!/255+.32*noise(u,v,16)+.14*ridge+.26*grit+.19*dust,.67,.82);
  }
  for (let y=0; y<SIZE; y++) for (let x=0; x<SIZE; x++) {
    const i=4*(y*SIZE+x);
    data[i]=128+424*(furrows[index(x-1,y)]!-furrows[index(x+1,y)]!);
    data[i+1]=128+468*(furrows[index(x,y-1)]!-furrows[index(x,y+1)]!);
  }
  return new Uint8Array(data.buffer);
}

export function barkField(): THREE.DataTexture {
  const texture=new THREE.DataTexture(bark ??= bakeBark(),SIZE,SIZE);
  texture.minFilter=THREE.LinearMipmapLinearFilter;
  texture.magFilter=THREE.LinearFilter;
  texture.wrapS=texture.wrapT=THREE.RepeatWrapping;
  texture.anisotropy=4;
  texture.generateMipmaps=texture.needsUpdate=true;
  return texture;
}
