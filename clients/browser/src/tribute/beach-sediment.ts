import { MATERIAL_SIZE as SIZE } from './mineral-surfaces';
import { hash } from './scenery-shape';

const mask=SIZE-1;
const index=(x:number,y:number)=>(x&mask)+(y&mask)*SIZE;
let field: Uint8Array | undefined;

// Roll rounded clasts of several sizes into a bed of rippled sand. The
// exposed envelope supplies the slopes. Large pebbles shade smaller ones
// even where the height gradient is zero. Everything wraps before baking.
function deposit() {
  const height=new Float32Array(SIZE*SIZE);
  const data=new Uint8ClampedArray(SIZE*SIZE*4);
  const phase=2*Math.PI/SIZE;
  for(let y=0;y<SIZE;y++) {
    const t=y*phase;
    for(let x=0;x<SIZE;x++) {
      const i=index(x,y), u=x*phase;
      const ripple=11*t+2*u+1.4*Math.sin(4*u+2*t)+.48*Math.sin(7*u-6*t);
      const grit=hash(i+15635)-.5;
      height[i]=.51*Math.sin(ripple)+.27*Math.sin(2*ripple)+.26*grit;
      data[i*4+2]=122+67*grit+11*Math.sin(ripple);
    }
  }
  for(let n=0;n<9400;n++) {
    const key=1829+n*9;
    const x=hash(key)*SIZE, y=hash(key+1)*SIZE;
    const angle=hash(key+2)*Math.PI;
    const c=Math.cos(angle), s=Math.sin(angle);
    const r=1.45+14*hash(key+3)**6, width=r*(.45+.54*hash(key+4));
    const depth=.59+.37*hash(key+5);
    const tone=hash(key+6);
    const lip=hash(key+7)*.27;
    for(let j=Math.floor(y-r);j<=y+r;j++) for(let i=Math.floor(x-r);i<=x+r;i++) {
      const u=((i-x)*c+(j-y)*s)/r, v=((j-y)*c-(i-x)*s)/width;
      const p=index(i,j), grain=hash(p+1231)-.5;
      const shape=1-u*u*(1+lip*v)-v*v+.048*grain;
      if(shape<=0) continue;
      const cap=Math.sqrt(shape);
      const z=width*(depth*cap-.21+lip*u);
      if(z<=height[p]!) continue;
      height[p]=z;
      data[4*p+2]=41+112*tone+38*cap+38*grain;
      data[4*p+3]=96+159*hash(key+8);
    }
  }
  const h=(x:number,y:number)=>height[index(x,y)]!;
  for(let j=0;j<SIZE;j++) for(let i=0;i<SIZE;i++) {
    const p=index(i,j)*4;
    const a=h(i-1,j), b=h(i+1,j), c=h(i,j-1), d=h(i,j+1);
    data[p]=128+79*(a-b);
    data[p+1]=128+79*(c-d);
    const blocked=Math.max(0,.25*(a+b+c+d)-h(i,j))+
      .16*Math.max(0,Math.max(h(i+4,j),h(i-4,j),h(i,j+4),h(i,j-4))-h(i,j));
    data[p+2]=data[p+2]!/(1+.95*blocked);
  }
  return new Uint8Array(data.buffer);
}

export function shingleField(): Uint8Array {
  return field ??= deposit();
}

// This is an exposure estimate, not a second shoreline. Use the same liquid
// distance and light field as the water renderer. The sediment changes only
// the existing bank's surface and never advances or retreats the water.
export const beachGlsl=`
  void beach(vec3 pos,vec3 dx,vec3 dy,vec3 normal,vec3 view,float inland,
      float openWater,vec4 pattern,inout vec3 albedo,inout vec3 n) {
    float edge=(1.-smoothstep(.6,2.2,inland))*(1.-smoothstep(1.4,4.2,pos.y));
    edge*=smoothstep(.55,.91,normal.y);
    if (edge<=.005) return;
    vec2 uv=pos.xz*.25;
    vec4 grains=textureGrad(landscape,vec3(uv.yx*3.,3.),dx.zx*.75,dy.zx*.75);
    vec4 clasts=textureGrad(landscape,vec3(uv+.125,3.),dx.xz*.25,dy.xz*.25);
    float wash=smoothstep(.23,.76,pattern.b+.33*(pattern.a-.5)+.31*openWater);
    float rough=smoothstep(.14,.68,clasts.a)*(.21+.79*wash);
    float coarse=mix(.11,.95,rough);
    float value=mix(.25+.51*grains.b,clasts.b,coarse);
    vec3 sand=mix(vec3(.485,.383,.253),vec3(.748,.65,.48),pattern.a);
    vec3 flint=mix(vec3(.393,.291,.206),vec3(.467,.511,.504),smoothstep(.36,.85,clasts.a));
    vec3 deposits=mix(sand,flint,rough)*(.26+1.64*value);
    // The damp organic fringe stays above the wash. Light falling on the
    // wet stones comes from the existing sun and caustic pass.
    float damp=smoothstep(.6,1.55,pos.y)*smoothstep(.47,.75,pattern.b+grains.a*.24);
    deposits*=mix(vec3(1.),vec3(.53,.69,.49),damp);
    vec2 slope=mix(.47*(grains.gr-.5),clasts.rg-.5,coarse);
    float light=max(0.,dot(reflect(-sunDir,normalize(n+vec3(slope.x,0.,slope.y))),view));
    deposits+=sunColor*rough*pow(light,24.)*.27;
    #ifdef MOONLIT
      deposits*=vec3(.55,.64,.81);
    #endif
    albedo=mix(albedo,deposits,.88*edge);
    n=normalize(n+vec3(slope.x,0.,slope.y)*edge*1.23);
  }
`;
