// Periodic displacement bakes. Store the tangent gradient, diffuse value
// and open sky fraction together so one filtered read supplies the finish.
export const MATERIAL_SIZE=512;
const side=MATERIAL_SIZE, mask=side-1;
const at=(x:number,y:number)=>(x&mask)+(y&mask)*side;
const fract=(x:number)=>x-Math.floor(x);
const clamp=(x:number)=>Math.max(0,Math.min(1,x));
const smooth=(x:number)=>x*x*(3-2*x);
const ramp=(x:number)=>smooth(clamp(x));
let mineral:Uint8Array|undefined;

function bake() {
  const lattice=new Float32Array(side*side);
  let seed=7323661;
  for(let i=0;i<lattice.length;i++){
    seed=(Math.imul(1664525,seed)+1013904223)>>>0;
    lattice[i]=seed/4294967296;
  }
  function noise(u:number,v:number,scale:number) {
    const m=scale-1, x=u*scale,y=v*scale, ix=Math.floor(x),iy=Math.floor(y);
    const a=ix&m,b=(ix+1)&m,c=(iy&m)*side,d=((iy+1)&m)*side;
    const s=smooth(x-ix), t=smooth(y-iy);
    return (1-t)*((1-s)*lattice[a+c]!+s*lattice[b+c]!)+t*((1-s)*lattice[a+d]!+s*lattice[b+d]!);
  }
  // The nearest and second-nearest crystal boundaries give individual
  // chipped ledges. Distort both axes before evaluating the fracture.
  const heights=new Float32Array(2*side*side);
  const field=new Uint8ClampedArray(4*heights.length);
  for(let j=0;j<side;j++) for(let i=0;i<side;i++){
    const p=i+j*side, u=i/side,v=j/side;
    const n4=noise(u,v,4)-.5,n8=noise(v,u,8)-.5,n16=noise(u,v,16)-.5;
    const n32=noise(v,u,32)-.5,n64=noise(u,v,64)-.5,n128=noise(v,u,128)-.5;
    const n256=noise(u,v,256)-.5,sand=lattice[p]!-.5;
    const folds=n4*1.42+n16*.26+n32*.141+n64*.063+n128*.029+n256*.014;
    const shear=n8*.94+n32*.17+n64*.092+n128*.055+n256*.018;
    const x=8*u+.64*shear+.17*folds, y=16*v+.73*folds;
    let first=10,second=10,plate=0;
    for(let dz=-1;dz<=1;dz++) for(let dx=-1;dx<=1;dx++){
      const q=Math.floor(x)+dx,r=Math.floor(y)+dz;
      const id=(q&7)+8*(r&15);
      const a=x-q-.13-.74*lattice[id+379]!+.23*(y-r-.5);
      const b=y-r-.16-.68*lattice[id+1847]!;
      const dist=a*a+b*b;
      if(dist<first) {
        second=first;
        first=dist;
        plate=lattice[id+2730]!-.5;
      } else if(dist<second) second=dist;
    }
    const grain=n128*.73+n256*.54+sand*.24;
    const ridge=Math.sqrt(second)-Math.sqrt(first);
    const bevel=ramp((ridge+grain*.042)*6.3), split=1-ramp(ridge*26);
    const seam=fract(27*v+folds*1.22+shear*.18+.19*n4);
    const bed=Math.min(seam,1-seam);
    const cleave=(1-ramp(bed*12))*ramp((.19+.57*plate+n8+.43*n64)*3);
    const shelf=.19*n8+.18*n16+.11*n32+.054*n64+.024*grain;
    const face=bevel*(.22+.154*plate)-.069*split-.083*cleave;
    const layer=side*side+p;
    heights[p]=face+shelf+.094*plate-.037*first;
    field[4*p+2]=98+93*plate+44*bevel-38*cleave+95*shelf+58*grain;
    // Lime wash with a network of shallow exposed edges, pitting and
    // granular mineral deposits. Use the same field for fired clay.
    const wear=.49*n8+.39*n16+.29*n32+.22*n64+.166*n128+.11*n256+.064*sand;
    const loss=ramp((wear-.13)*21);
    const chip=ramp((grain+.16*n64-.24)*13);
    const flake=ramp((.026-ridge)*52)*ramp((.175+n16)*4.8);
    heights[layer]=.048*wear+.014*grain-.044*loss-.019*chip-.044*flake;
    field[4*layer+2]=148+63*wear+48*grain-48*loss-28*chip-49*flake;
  }
  for(let l=0;l<2;l++) for(let j=0;j<side;j++) for(let i=0;i<side;i++){
    const base=l*side*side,p=base+at(i,j), h=heights[p]!;
    const west=heights[base+at(i-1,j)]!,east=heights[base+at(i+1,j)]!;
    const south=heights[base+at(i,j-1)]!,north=heights[base+at(i,j+1)]!;
    const slope=l===0?840:2310;
    field[4*p]=128+slope*(west-east);
    field[4*p+1]=128+slope*(south-north);
    let blocked=0;
    for(let r=1;r<=16;r*=2) {
      const dl=heights[base+at(i-r,j)]!-h,dr=heights[base+at(i+r,j)]!-h;
      const ds=heights[base+at(i,j-r)]!-h,dn=heights[base+at(i,j+r)]!-h;
      blocked+=Math.max(0,dl+dr)+Math.max(0,ds+dn);
    }
    field[4*p+3]=255/(1+blocked*(l===0?1.33:4.9));
  }
  return new Uint8Array(field.buffer);
}

export function mineralLayers() {
  return mineral??=bake();
}
