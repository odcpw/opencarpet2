import { DataArrayTexture, LinearFilter, LinearMipmapLinearFilter } from 'three';
import type { BiomeId } from './atmosphere';

// Living World uses the source bank's 32 × 32 panel coordinates from the top left.
// The panel UVs carry the orientation, including mirrored street fronts.
export type Opening = readonly [center: number, top: number, width: number, bottom: number, door?: boolean];
// A street front and its folded right return read as a single arcade.
// Use the same spacing, spring line and sill for the paint and stonework.
const lancet = (center: number): Opening => [center,17.5,9,24.5];
const street: Opening[][] = [
  [[9.5,7,6,12],[9.5,18.5,6,24.5],[23,19,12,32,true]],
  [[16,6.5,10,12],[16,17,21,32,true]],
  [[16,5.5,8,11.5],lancet(8),lancet(24)],
  [], [lancet(8)],
];
const cave: Opening[][] = [
  [[17.5,7,4,10.5],[22,17,5,20.5],[8.5,21,8,30,true]],
  [[18,7,4,10.5],[8,19,4,22],[23,23,10,31,true]],
  [[17.5,7,4,10.5],[22,17,5,20.5],[7,19,4,22]],
  [[15.5,4,4,9]],
];
const blank: Opening[] = [];
export function openings(biome: BiomeId, tile: number): readonly Opening[] {
  return (biome === 'cave' ? cave : street)[tile-23] ?? blank;
}

// Impacts advance the shuttered wall (26) through the three native
// material states. Derive wear from the published tile even on save reload.
export const wallDamage = (tile:number) => tile>=10 && tile<=12 ? tile-9 : 0;
export const masonry = (tile: number) => tile===8 || tile===9 || wallDamage(tile)>0 || (tile>=21 && tile<=27);
const LAYERS = 9;
const WIDTH = 256, HEIGHT = 512, AREA = WIDTH * HEIGHT;
const fract = (x: number) => x-Math.floor(x);
const clamp = (x: number) => Math.min(1,Math.max(0,x));
function grain(i: number): number {
  let n = Math.imul(i ^ (i >>> 16),0x21f0aaad);
  n = Math.imul(n ^ (n >>> 15),0x735a2d97);
  return ((n ^ (n >>> 15)) >>> 0) / 4294967296;
}

// Broken edges in the limewash need several scales of wear. Evaluate
// these once, before making the material's normal map and mip chain.
const WEATHER_STRIDE = 419;
function weather(noise: Float64Array, x: number, y: number) {
  const u=Math.floor(x),v=Math.floor(y),key=u+v*WEATHER_STRIDE;
  let a=x-u,b=y-v;
  a*=a*(3-2*a); b*=b*(3-2*b);
  const below = key + WEATHER_STRIDE;
  return (1-b)*(noise[key]!*(1-a) + noise[key+1]!*a)
    + b*(noise[below]!*(1-a) + noise[below+1]!*a);
}

/** Bake pigment, glass coverage and tangent-space relief once on load. Keep
 * fine detail in a mip chain so it integrates into the surface during flight. */
export function buildingPixels(biome: BiomeId) {
  // The four stain bands and drip field revisit the same lattice corners.
  // Cache their exact values just for this bake. The finest band reaches
  // (32 + 5 layer offsets) * 7.9 across and 32 * 9.8 down, rounded out.
  const noise = new Float64Array(Math.ceil(32*9.8)*WEATHER_STRIDE + Math.ceil((32+5*49)*7.9) + 1);
  for (let i=0; i<noise.length; i++) noise[i] = grain(i);
  const paint = new Uint8Array(LAYERS*AREA*4);
  const relief = new Uint8Array(paint.length);
  const height = new Float32Array(AREA);
  const warm = biome !== 'day';
  for (let layer=0; layer<LAYERS; layer++) {
    const damage = Math.max(0,layer-5);
    const windows = openings(biome,layer+22);
    for (let j=0; j<HEIGHT; j++) for (let i=0; i<WIDTH; i++) {
      const u=(i+.5)*32/WIDTH, v=(j+.5)*32/HEIGHT;
      const pixel = j*WIDTH+i, at = (layer*AREA+pixel)*4;
      const grit = grain(pixel+9021)-.5;
      let color: number, lift: number, tone: number, glaze=0, glass=0;
      if (layer===0) {
        // Overlapping barrel tiles. Match the eight painted clay ribs.
        const rib = u/4, arc = Math.cos(rib*Math.PI*2);
        const course = v/4 + arc*.07;
        const t = fract(course);
        const lip = clamp((t-.91)*14);
        const pot = grain(Math.floor(rib+.5)+Math.floor(course)*97+31);
        color = warm ? 0x815449 : pot>.71 ? 0xcf794d : 0xb9603e;
        tone = (.84+.22*pot+.12*arc+.08*grit)*(.62+.38*clamp(t*4)) + .13*lip;
        lift = .36*arc+.42*t-.12*lip;
        glaze = .32+.19*arc;
      } else {
        // A broken lime wash over staggered courses. Rain collects under
        // sills and the plinth wicks moisture up into the lowest stones.
        const course = v*.5+.022*grit, row=Math.floor(course);
        const block = u/10.667+.5*(row&1)+.22*grain(row+459);
        const ashlar = grain(row*97+Math.floor(block)+394);
        const joint = Math.min((.5-Math.abs(fract(block)-.5))*10,(.5-Math.abs(fract(course)-.5))*5);
        const foot = clamp((v-25)*.55);
        const cut = clamp(1-joint*3+.36*grit)*(.43+.57*foot);
        color = biome==='cave' ? 0x506569 : foot>.7 ? 0xb49068 : 0xffdfa6;
        tone = .95+.092*grit+(ashlar-.5)*(.095+.22*foot)-.36*cut-.30*foot;
        lift = -.28*cut+.033*grit+.06*ashlar;
        const px=u+(damage ? 4 : layer)*49;
        const stain=weather(noise,px*.24,v*.52)*.41+weather(noise,px*1.03,v*2.28)*.27
          +weather(noise,px*4.7,v*4.2)*.19+weather(noise,px*7.9,v*9.8)*.13;
        const drip=weather(noise,px*2.84+stain,.39*v);
        const run=clamp(1-Math.min(Math.abs(v-14.7),Math.abs(v-2.5))*.14);
        const breakage=stain+.088*grit+.079*run*drip+.14*clamp(1-Math.min(u,32-u)*.44)+.08*foot;
        if (breakage>.755) {
          color=biome==='cave'?0x455056:ashlar<.6?0xbb8c5f:0xbf9e81;
          tone*=.79+.22*ashlar+.16*grit-.29*cut;
          lift-=.071+.33*cut;
        } else {
          lift+=stain*.194+.05*drip*run;
          tone*=1.03+.37*(stain-.5)-.17*run*drip*drip-.19*clamp((breakage-.70)*22);
        }
        tone *= .41+.59*clamp(v/5);
        if (v<2.25) {
          // Glazed lozenges below a stepped cornice.
          const border = Math.abs(v-1.45);
          const d = Math.abs(fract(u/4)-.5)+border*.62;
          color = border>.62 ? 0x653829 : border>.49 || d<.115 ? 0xfcc167 :
            Math.abs(d-.41)<.062 ? 0x83d7c5 : 0x15606a;
          lift = border>.49 ? .34 : .13;
          tone = .86+grit*.09;
          glaze = .83;
        }
        // A pair of eight-point glazed rosettes flanks the upper light.
        // Bake into the normal and pigment maps so they filter away at range.
        if (layer===3 && biome!=='cave' && v>6 && v<11) {
          const x=Math.abs(Math.abs(u-16)-10.5), y=Math.abs(v-8.5)*2;
          const star=Math.min(Math.max(x,y), (x+y)*Math.SQRT1_2);
          if (star<2.45) {
            const brass=star>2.12 || star<.56 || Math.abs(star-1.31)<.13;
            color=brass ? 0xf8bb68 : (x>y)!==(x+y>1.8) ? 0x258d89 : 0x255470;
            tone=.87+.11*grit;
            lift=brass ? .32 : .14;
            glaze=.81;
          }
        }
        for (let k=0; k<windows.length; k++) {
          const w=windows[k]!, cx=w[0], top=w[1], width=w[2], bottom=w[3], door=w[4];
          const x=u-cx, q=Math.abs(x), radius=width*.5;
          if (q>radius+1.7 || v<top-1.25) continue;
          if (v>bottom+.44) {
            const runoff = clamp(1-Math.abs(q-radius)*1.55+.28*grit)*clamp(1-(v-bottom)*.17);
            tone *= 1-.32*runoff-.38*clamp(1-(v-bottom-.44)*1.72);
            continue;
          }
          // Intersect two arcs. Distances to the arch spring line, jambs
          // and threshold drive stone, reveal shadow and the inner grille.
          const spring = top+Math.min(radius*.65,(bottom-top)*.49);
          const y = Math.max(0,(spring-v)/(spring-top));
          const dist = Math.max((Math.sqrt((q/radius+.3)**2+1.6*y*y)-1.3)*Math.min(radius,2.7),
            (v-bottom)*2);
          if (dist>1.06) continue;
          if (dist>0) {
            const angle = Math.atan2(y*radius,q+.3*radius);
            const wedge = fract(v<spring ? angle*6 : (v-spring)*.69);
            color = dist>.84 ? 0x9e633b : wedge<.056 ? 0x664730 :
              Math.floor(angle*6)%2===0 ? 0xf4d9ae : 0xc7935f;
            lift = dist>.84 ? .18 : .34+.28*clamp(dist*3);
            tone = .89+.13*grit;
            continue;
          }
          color = 0x251921; tone = .83; lift = -.6; glaze = .05;
          if (dist>-.26) continue;
          const inner = clamp(-dist-.28);
          const wood = door && (v>spring || biome==='day');
          if (wood) {
            const iron = Math.abs(v-bottom+1.6)<.15 || Math.abs(v-spring-1.1)<.15;
            const plank = fract(x/1.9);
            const stud = Math.abs(q-.96)<.25 && Math.abs(v-(bottom+spring)*.5)<.24;
            color = stud || (iron && plank<.17) ? 0xf3bd5b : iron ? 0x302124 :
              plank<.097 || q<.15 ? 0x261821 : 0x91442a;
            tone = (.42+.58*inner)*(.92+.13*grit+.13*grain(i+41));
            lift = iron || stud ? -.12 : -.38;
            glaze = iron || stud ? .85 : .16;
          } else {
            const columns = width>8 ? 3 : 2;
            const mullion = Math.abs(fract((x/width+.5)*columns+.5)-.5)<.043;
            const fret = Math.min(Math.abs(fract((x+v*2)/3)-.5),Math.abs(fract((x-v*2)/3)-.5));
            if (mullion || fret<.033) {
              color = mullion ? 0x593720 : 0xb58542;
              tone = .8; lift = -.28; glaze = .62;
            } else {
              glass = warm ? (.40+.60*inner)*(.68+.32*clamp((v-top)/(bottom-top))) : 0;
              color = warm ? 0xffa733 : 0x264050;
              tone = warm ? .92 : .42+.5*inner+.2*fract((u+2*v)/12);
              glaze = 1;
            }
          }
        }
      }
      if (damage) {
        // Anchor cracks to the same brick courses at every stage. Erode the
        // lime first, then the mortar, exposing charred laths under the arch.
        const warp = weather(noise,u*.61,v*.91)-.5;
        const x=u-16+.93*warp+.16*grit, y=v-19+.71*warp;
        const radius=Math.hypot(x,1.42*y);
        const angle=Math.atan2(y*1.42,x);
        const crack=Math.abs(Math.sin(angle*3.5+warp*.52+radius*.12))*radius;
        const scar=damage*4.1-radius+3.24*warp+.42*grit;
        const split=clamp((.16+.12*damage-crack)*6)*clamp(scar+6);
        if (scar>0) {
          const row=Math.floor(v*.51);
          const seam=Math.min(fract(v*.51),fract(u*.18+.5*(row&1)));
          const joint=clamp(1-12*seam);
          color=biome==='cave'?0x7a7974:grain(row*47+Math.floor(u*.18+.5*(row&1)))>.4 ? 0xad6846 : 0xc79268;
          tone=(.94+.18*grit-.5*joint)*(.58+.42*clamp(scar*3));
          lift=-.14-.24*joint+.08*warp;
          if (scar>3.2 && Math.abs(x)<6.5 && Math.abs(y-2)<4) {
            const beam=Math.abs(x+y*.78)<.65 || Math.abs(y-3)<.42;
            color=beam?0x77432b:0x37201a;
            tone=.76+.26*grit+.14*Math.sin(u*29+v*23);
            lift=beam?-.24:-.66;
          }
          glaze=0;
        }
        tone*= (1-.78*split)*(1-.32*clamp((scar+2)*.29));
        lift-=.28*split;
      }
      height[pixel] = lift;
      paint[at] = Math.min(255,(color>>16)*tone);
      paint[at+1] = Math.min(255,((color>>8)&255)*tone);
      paint[at+2] = Math.min(255,(color&255)*tone);
      paint[at+3] = 255*glass;
      relief[at+2] = 255*glaze;
      relief[at+3] = 255*clamp(.5+lift*.61);
    }
    for (let j=0; j<HEIGHT; j++) for (let i=0; i<WIDTH; i++) {
      const p = j*WIDTH+i, at = (layer*AREA+p)*4;
      const dx = height[i===0?p:p-1]! - height[i===WIDTH-1?p:p+1]!;
      const dy = height[j===0?p:p-WIDTH]! - height[j===HEIGHT-1?p:p+WIDTH]!;
      relief[at] = 255*clamp(.5+dx*1.13);
      relief[at+1] = 255*clamp(.5+dy*1.12);
    }
  }
  return { paint, relief };
}

export function buildingMaterials(biome: BiomeId, prepared?: ReturnType<typeof buildingPixels>) {
  const { paint, relief } = prepared ?? buildingPixels(biome);
  function array(bytes: Uint8Array) {
    const texture = new DataArrayTexture(bytes,WIDTH,HEIGHT,LAYERS);
    texture.minFilter = LinearMipmapLinearFilter;
    texture.magFilter = LinearFilter;
    texture.generateMipmaps = texture.needsUpdate = true;
    return texture;
  }
  return { paint:array(paint), relief:array(relief) };
}
