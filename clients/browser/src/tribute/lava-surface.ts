import * as THREE from 'three';
import { hash } from './scenery-shape';

const SIDE=512, mask=SIDE-1;
const at=(x:number,y:number)=>(x&mask)+(y&mask)*SIDE;
const tau=2*Math.PI;
const smooth=(v:number)=>v*v*(3-2*v);
const clamp=(v:number)=>Math.min(1,Math.max(0,v));
let cooled:Uint8Array|undefined;

/**
 * A repeatable cast of pahoehoe. Compress a soft skin across the flow,
 * shearing its folds around slower lobes. Each asymmetric pleat carries a
 * second train of fine wrinkles. The result stores a filtered slope, relief
 * and the fraction of the skin torn open along the trailing side.
 */
function wrinkle() {
  const height=new Float32Array(SIDE*SIDE);
  const lattice=new Float32Array(height.length);
  const data=new Uint8ClampedArray(height.length*4);
  for(let i=0;i<height.length;i++) lattice[i]=hash(172617+i)-.5;
  function noise(u:number,v:number,cols:number,rows:number) {
    const x=u*cols,y=v*rows,i=Math.floor(x),j=Math.floor(y);
    const a=i&(cols-1),b=(i+1)&(cols-1);
    const c=(j&(rows-1))*SIDE,d=((j+1)&(rows-1))*SIDE;
    const s=smooth(x-i),t=smooth(y-j);
    return (1-t)*((1-s)*lattice[a+c]!+s*lattice[b+c]!)+t*((1-s)*lattice[a+d]!+s*lattice[b+d]!);
  }

  for(let j=0;j<SIDE;j++) for(let i=0;i<SIDE;i++) {
    const k=at(i,j), u=i/SIDE,v=j/SIDE;
    const lobe=noise(u,v,4,4), curl=noise(v,u,4,8);
    const x=u+.085*curl+.023*noise(u,v,16,8);
    const y=v+.17*lobe+.036*noise(x,v,8,8);
    const mouth=noise(x,y,16,8), wave=noise(x,y,4,16);
    const torn=noise(y,u,32,64), rubble=noise(v,x,128,128);
    const phase=19*y+1.32*mouth+.26*wave+.095*torn;
    const t=phase-Math.floor(phase);
    const q=t*t*(2-t);
    const roll=.5-.5*Math.cos(tau*q);
    const crest=Math.sqrt(roll);
    const shear=.5+.5*Math.cos(tau*(phase*3+1.79*curl+.73*wave+.04*torn));
    const fold=.36+.61*smooth(clamp(.52+1.56*curl+.63*mouth));
    const ridges=fold*(crest+.27*shear+.18*wave);
    const fissure=1-smooth(clamp(4.9*(Math.min(t,1-t)+.044*torn)));
    const rough=.45*rubble+.14*torn+.24*lattice[k]!;
    const open=fissure*smooth(clamp(.4+.86*wave+.83*torn+.73*rough));
    height[k]=ridges+.16*rough-.23*open;
    data[k*4+2]=48+148*ridges+117*rough+34*mouth-56*open;
    data[k*4+3]=255*open;
  }
  const h=(x:number,y:number)=>height[at(x,y)]!;
  for(let y=0;y<SIDE;y++) for(let x=0;x<SIDE;x++) {
    const k=at(x,y)*4;
    const a=h(x-1,y),b=h(x+1,y),c=h(x,y-1),d=h(x,y+1);
    data[k]=128+247*(a-b);
    data[k+1]=128+247*(c-d);
    data[k+2]!/=1+1.81*Math.max(0,.25*(a+b+c+d)-h(x,y));
  }
  return new Uint8Array(data.buffer);
}

export function lavaSkin() {
  const texture=new THREE.DataTexture(cooled ??= wrinkle(),SIDE,SIDE);
  texture.wrapS=texture.wrapT=THREE.RepeatWrapping;
  texture.minFilter=THREE.LinearMipmapLinearFilter;
  texture.magFilter=THREE.LinearFilter;
  texture.generateMipmaps=texture.needsUpdate=true;
  return texture;
}

const lavaDrift=`
  vec2 advection(vec2 a,vec2 b) {
    return .111*(a-.5)+.027*(b-.5);
  }
  vec2 foldsAt(vec2 base,vec2 shear,float t) {
    return mat2(3.,2.,-2.,3.)*base+vec2(-.0061,-.021)*t+.67*shear;
  }
`;

// Use the existing radial grid. Raise only folds the current spacing can
// resolve. Leave the edge, depth test and simulation liquid level intact.
export const lavaVertex=`
  uniform sampler2D shore,erosion,ripples;
  uniform float lightingTime;
  ${lavaDrift}
  void displaceLava(inout vec3 p,float radius) {
    if(radius>43.) return;
    float margin=smoothstep(.0,.064,texture2D(shore,p.xz/1024.).r);
    if(margin<=0.) return;
    vec2 base=p.xz/64.;
    float t=lightingTime;
    vec4 drift=textureLod(erosion,base+vec2(.0031,-.0038)*t,1.);
    vec4 eddy=textureLod(erosion,base.yx*2.+vec2(-.006,.003)*t,1.);
    vec2 path=foldsAt(base,advection(drift.ba,eddy.ba),t);
    vec4 skin=textureLod(ripples,path,3.+.091*radius);
    float swell=.38*(drift.b-.5)+.24*(eddy.b-.5);
    float fold=.31*(skin.b-.48)*(1.-smoothstep(4.,15.,radius));
    p.y+=clamp(swell+fold,-.147,.167)*margin*(1.-smoothstep(21.,43.,radius));
  }
`;

export const flowingLavaGlsl=`
  ${lavaDrift}
  // Display-referred heat ramp. The brightest points leave headroom
  // for the same bloom pass as the other light sources in this scene.
  vec3 incandescence(float t) {
    vec3 garnet=mix(vec3(.112,.012,.007),vec3(.83,.076,.004),smoothstep(.03,.54,t));
    vec3 orange=mix(garnet,vec3(1.34,.453,.024),smoothstep(.42,.82,t));
    return mix(orange,vec3(1.56,1.04,.486),smoothstep(.75,1.08,t));
  }

  vec3 flowingLava(vec2 p,float bankDepth,vec3 view,out vec3 n) {
    float t=lightingTime;
    vec2 base=p/64.;
    vec4 drift=texture2D(erosion,base+vec2(.0031,-.0038)*t);
    vec4 eddy=texture2D(erosion,base.yx*2.+vec2(-.006,.003)*t);
    vec2 shear=advection(drift.ba,eddy.ba);
    vec2 plates=base+shear+vec2(-.003,-.004)*t;
    vec4 crust=texture2D(erosion,plates);
    vec4 chip=texture2D(erosion,mat2(2.,-3.,3.,2.)*plates+.049*(eddy.ab-.5));

    // The buckling skin travels more slowly than liquid beneath it.
    // Local shearing stays bounded, even in a long-running campaign.
    vec2 path=foldsAt(base,shear,t);
    vec4 rope=texture2D(ripples,path);
    vec4 folds=texture2D(ripples,mat2(3.,-1.,1.,3.)*path+.044*eddy.ba);
    vec4 slag=texture(landscape,vec3(plates*16.,4.));
    float clinker=smoothstep(.44,.84,drift.b+.34*(chip.g-.5)+.24*eddy.a);
    float bank=1.-smoothstep(.02,1.1,bankDepth);
    clinker=mix(clinker,1.,.67*bank);
    vec2 slope=mix((rope.rg-.5)+.44*(folds.rg-.5),slag.rg-.5,clinker);
    n=normalize(vec3(dot(slope,vec2(.83,.55)),1.,dot(slope,vec2(-.55,.83))));
    float lamina=mix(.71*rope.b+.29*folds.b,slag.b,clinker);
    float tear=mix(rope.a+.37*folds.a,.73*(1.-slag.b),clinker);

    // Skin fractures intermittently. Neighbouring rafts near the bank
    // have colder edges, with glowing clinker between the blocks.
    float surge=smoothstep(.33,.76,eddy.b+.41*(drift.b-.5));
    float stress=.42*drift.b+.31*eddy.a+.21*crust.g+.24*surge;
    float tide=smoothstep(.33,.74,crust.b+.49*(drift.b-.5)+.31*(eddy.b-.5));
    float width=max(.011,.34*stress-.108+.116*tide+.17*(tear-.25));
    float line=1.-smoothstep(.0,width*1.67,crust.r+.137*(lamina-.47)+.068*(slag.b-.47));
    float vein=1.-smoothstep(.014,.205,chip.r+.15*(lamina-.45));
    float breakUp=smoothstep(.58,.87,stress+.33*(folds.a-.31)+.26*(chip.b-.5)+.21*(tide-.47));
    float core=max(line,breakUp);
    float mobile=(.16+.84*surge)*(.35+.65*vein);
    float heat=.016+.26*stress+.645*core+.32*vein*surge+.251*tear;
    heat+=.21*mobile+.17*(.52-lamina)+.094*bank;
    heat*=1.-.21*bank;
    // Cooler ridges reflect the moving strips of light across the lake.
    vec3 skin=vec3(.133,.115,.117)*(.17+1.51*lamina);
    float specular=pow(max(0.,dot(n,normalize(view+vec3(-.69,.14,.73)))),22.);
    skin+=vec3(.43,.128,.043)*specular*(.38+.83*tide);
    float skim=pow(1.-clamp(dot(n,view),0.,1.),3.);
    skin+=vec3(.111,.12,.134)*skim*(.22+rope.b);
    float side=max(0.,dot(n.xz,view.xz));
    skin+=vec3(.294,.117,.048)*side*(.24+surge);
    skin*=.65+.68*slag.b;
    vec3 melt=incandescence(heat)*lavaFlicker(p);
    return mix(skin,melt,smoothstep(.167,.52,heat));
  }
`;
