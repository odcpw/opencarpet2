import { MATERIAL_SIZE as SIZE } from './mineral-surfaces';

const mask=SIZE-1;
const cell=(x:number,y:number)=>(x&mask)+(y&mask)*SIZE;
const clamp=(v:number)=>Math.max(0,Math.min(1,v));
const smooth=(v:number)=>v*v*(3-2*v);
const fract=(v:number)=>v-Math.floor(v);
const ridge=(v:number)=>Math.abs(fract(v)-.5);

interface Outcrop {
  relief: Int8Array;
  material: Uint8Array;
}
let sediment: Outcrop | undefined, igneous: Outcrop | undefined;

// A 32-unit rock face. In the shader and in the close mesh, two vertical
// projections share a dipping datum. A bed carries through a corner instead
// of ending at a change of tile. The image stores slopes, light and stain.
function weatherRock(volcanic:boolean): Outcrop {
  const random=new Float32Array(SIZE*SIZE);
  let seed=1246191;
  for(let i=0;i<random.length;i++) {
    seed=(Math.imul(seed,1664525)+1013904223)>>>0;
    random[i]=seed/4294967296-.5;
  }
  function noise(u:number,v:number,cols:number,rows:number) {
    const x=u*cols,y=v*rows,i=Math.floor(x),j=Math.floor(y);
    const a=i&(cols-1),b=(i+1)&(cols-1);
    const c=(j&(rows-1))*SIZE,d=((j+1)&(rows-1))*SIZE;
    const s=smooth(x-i), t=smooth(y-j);
    return (1-t)*((1-s)*random[a+c]!+s*random[b+c]!)+t*((1-s)*random[a+d]!+s*random[b+d]!);
  }

  const height=new Float32Array(SIZE*SIZE);
  const relief=new Int8Array(SIZE*SIZE);
  const data=new Uint8ClampedArray(SIZE*SIZE*4);
  for(let y=0;y<SIZE;y++) for(let x=0;x<SIZE;x++) {
    const i=x+SIZE*y,u=x/SIZE,v=y/SIZE;
    const fold=noise(u,v,4,4), lens=noise(u,v,8,16);
    const chip=noise(u,v,32,32), grit=noise(u,v,64,128);
    const splinter=noise(u,v,128,64), dust=noise(v,u,256,256);
    const wear=.32*chip+.18*splinter+.14*grit+.081*dust+.039*random[i]!;
    if(volcanic) {
      // Cooling joints mostly run across the original cooling surface.
      // Offset neighbouring faces. Cross breaks end against the joints.
      const bend=noise(u,v,4,2), run=noise(u,v,32,4), rake=noise(u,v,128,8);
      const column=19*u+1.7*bend+.39*fold+.28*lens+.19*run+.18*wear;
      const id=(Math.floor(column)%19+19)%19;
      const split=fract(column);
      const plane=random[2318+id]!, slope=random[571+id]!;
      const corner=.39+.35*slope;
      const faces=Math.min(split/corner,(1-split)/(1-corner));
      const side=1-smooth(clamp(faces*(6+plane*3)));
      const breaks=(6+(id%5))*v+plane*6+.57*lens+.35*fold+.19*chip+.29*wear;
      const notch=1-smooth(clamp(9*ridge(breaks)));
      const loose=smooth(clamp(.54+.98*lens+.48*grit));
      const seams=.372*side+.285*loose*notch;
      const jointed=faces*.29+plane*.42+slope*(split-.5)*.34;
      // Receding molten levels leave irregular curbs across the tube.
      const line=4*v+1.41*noise(0,v,1,4)+.23*bend+.19*lens+.14*wear;
      const ledge=1-smooth(clamp(8.2*ridge(line)));
      const skirt=smooth(clamp(.32+1.24*fold+.37*chip))*ledge;
      const stain=clamp(.43+.46*fold+.7*run+.27*rake+.34*grit+.38*loose-.38*side);
      const face=jointed-seams+.22*skirt+.3*fold+.27*lens+.11*run+.058*rake;
      const rise=face+.62*wear;
      height[i]=rise;
      relief[i]=Math.round(254*(clamp(.42+.82*rise)-.5));
      data[4*i+2]=117+67*face+27*plane+39*dust+124*wear-115*seams+34*skirt;
      data[4*i+3]=255*stain;
      continue;
    }
    // Soft beds recede between ledges of more resistant stone. Oblique
    // laminae terminate at the larger breaks in deposition.
    const bed=11*v+1.14*fold+.49*lens+.38*wear+.84*noise(0,v,1,8);
    const course=(Math.floor(bed)%11+11)%11;
    const strength=.5+random[664+course]!;
    const t=fract(bed), jointDistance=Math.min(t,1-t);
    const ledge=smooth(clamp(.52+1.66*noise(u,v,4,8)+.87*chip+.74*lens));
    const undercut=ledge*(1-smooth(clamp(jointDistance*(9+12*strength))));
    const sill=smooth(clamp(t*7))*(1-smooth(clamp((t-.78)*4.55)));
    const cross=ridge((4+course%3)*t+u*(course%2 ? 3 : -4)+.57*fold+.24*wear);
    const lamina=(1-smooth(clamp(cross*5.6)))*(.57+.65*chip)*sill;

    // Long cooling joints and runoff vary independently of the beds. Use
    // different horizontal and vertical wavelengths to keep a gravity axis.
    const drift=noise(u,v,8,2), run=noise(u,v,32,4);
    const furrow=noise(u+.0025*grit,v,128,8);
    const breakLine=22*u+1.09*drift+.48*run+.34*lens+.39*wear+.23*fold;
    const fissure=(1-smooth(clamp(ridge(breakLine)*9.7)))*smooth(clamp(.48+1.7*lens+chip));
    const streak=clamp(.43+.44*run+.41*furrow+.57*drift+.33*wear);
    const stain=clamp(.3+.59*streak+.17*fold+.18*chip-.32*strength);
    const recess=.225*undercut+.29*fissure+.078*lamina;
    const bedFace=((.14+.29*strength)*sill-.13*t-.12)*ledge;
    const body=.17+bedFace+.39*lens+.28*run+.23*fold+.16*chip;
    const rise=body-recess+.74*wear+.059*furrow;
    height[i]=rise;
    relief[i]=Math.round(254*(clamp(.37+.75*rise)-.5));
    data[i*4+2]=135+49*body-138*recess+119*wear+32*dust-47*streak;
    data[i*4+3]=255*stain;
  }

  const h=(x:number,y:number)=>height[cell(x,y)]!;
  for(let y=0;y<SIZE;y++) for(let x=0;x<SIZE;x++) {
    const k=cell(x,y)*4;
    data[k]=128+334*(h(x-1,y)-h(x+1,y));
    data[k+1]=128+362*(h(x,y-1)-h(x,y+1));
    const center=h(x,y);
    let cavity=0;
    for(let d=2;d<=16;d*=2) {
      const a=h(x-d,y)+h(x+d,y), b=h(x,y-d)+h(x,y+d);
      cavity+=Math.max(0,.25*(a+b)-center)/d;
    }
    data[k+2]=data[k+2]!/(1+1.6*cavity);
  }
  return {material:new Uint8Array(data.buffer),relief};
}

export function outcrop(volcanic=false): Outcrop {
  if(volcanic) return igneous ??= weatherRock(true);
  return sediment ??= weatherRock(false);
}
