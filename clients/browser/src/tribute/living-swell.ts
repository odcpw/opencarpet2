import * as THREE from 'three';
import { SHORE_DISTANCE_STEPS_PER_TILE } from './shore-distance';

// Integer wave vectors close exactly across each 1024-unit world seam.
// Deep water dispersion gives the long waves a higher phase velocity.
// Last two columns give the phase origin and the end of the sampling band.
export const swells=[
  [ 28, 11,.053, .5,96],
  [ 54,-29,.073,2.1,54],
  [113, 36,.048, .1,32],
  [131,113,.029,3.6,21],
  [227,-81,.018,2.8,15],
] as const;

// Roughly constant projected spacing outside the inner disc. The outer
// rings cover the whole fog horizon even in the widest view. No per-frame
// mesh rebuilds and no T-junctions between levels of detail.
export function swellGeometry(){
  const spokes=96;
  const radii:number[]=[];
  for(let i=1;;i++){
    const r=7*Math.sinh(i*.069);
    if(r>=112)break;
    radii.push(r);
  }
  radii.push(112,128,160,208,288,512,1024);
  const vertex=new Float32Array((1+spokes*radii.length)*3);
  const index=new Uint16Array(3*spokes*(2*radii.length-1));
  let at=0;
  for(let row=0;row<radii.length;row++){
    const r=radii[row]!;
    for(let i=0;i<spokes;i++){
      const a=1+row*spokes+i,b=1+row*spokes+(i+1)%spokes;
      const angle=i*2*Math.PI/spokes;
      vertex[3*a]=Math.cos(angle)*r;
      vertex[3*a+2]=Math.sin(angle)*r;
      index[at++]=row===0?0:a-spokes; index[at++]=b; index[at++]=a;
      if(row){
        index[at++]=a-spokes; index[at++]=b-spokes; index[at++]=b;
      }
    }
  }
  const geo=new THREE.BufferGeometry();
  geo.setAttribute('position',new THREE.BufferAttribute(vertex,3));
  geo.setIndex(new THREE.BufferAttribute(index,1));
  // Start with the centre fan and four annuli, then five per draw.
  const span=3*2*spokes*5;
  const first=span-3*spokes;
  geo.addGroup(0,first,0);
  for(let start=first;start<index.length;start+=span)geo.addGroup(start,Math.min(span,index.length-start),0);
  return geo;
}

const waves=swells.map(([x,z,height,phase,end])=>{
  const k=Math.hypot(x,z)*2*Math.PI/1024;
  const frequency=Math.sqrt(9.81*k);
  return `wave(vec2(${x}.,${z}.),${height},${phase},${end}.,${frequency.toFixed(7)},base,r,amount,delta,slope,jacobian);`;
}).join('\n');

export const swellVertex=/* glsl */ `
  uniform sampler2D shore;
  uniform float time;
  varying vec3 waveShape;
  void wave(vec2 cycles,float height,float origin,float reach,float omega,
            vec2 base,float r,float amount,inout vec3 delta,inout vec2 slope,inout vec3 jacobian){
    float a=height*amount*(1.-smoothstep(.54*reach,reach,r));
    vec2 k=cycles*(6.28318530718/1024.);
    vec2 axis=normalize(k);
    float phase=6.28318530718*fract(dot(cycles,base/1024.))+origin-time*omega;
    vec2 orbit=a*vec2(cos(phase),sin(phase));
    delta.y+=orbit.x;
    delta.xz-=axis*orbit.y;
    slope-=k*orbit.y;
    jacobian-=orbit.x*axis.xxy*k.xyy;
  }
  void displaceSea(inout vec3 p,float r) {
    waveShape=vec3(0.);
    if(r>=96.)return;
    vec2 rg=textureLod(shore,p.xz/1024.,0.).rg;
    float depth=(rg.r-rg.g)*${(255/SHORE_DISTANCE_STEPS_PER_TILE).toFixed(3)};
    // Include the local triangle footprint so a coarse triangle at a
    // distant bank cannot lift an edge of the published shore.
    float amount=smoothstep(.36,2.35,depth-.027*r);
    if(amount<=0.)return;
    vec2 base=p.xz,slope=vec2(0.);
    vec3 delta=vec3(0.);
    vec3 jacobian=vec3(1.,0.,1.);
    ${waves}
    p+=delta;
    // J is symmetric. Transform the height derivative to displaced XZ
    // with inverse transpose J. Surface compression predicts the crests.
    float det=jacobian.x*jacobian.z-jacobian.y*jacobian.y;
    vec2 grad=(jacobian.zx*slope-jacobian.y*slope.yx)/max(.45,det);
    waveShape=vec3(grad,1.-det);
  }
`;
