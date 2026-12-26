import { ElementalPhysics } from './elemental.mjs';
import { Whirlwind } from './whirlwind';
import type { WindField } from './wind';
import { Lightning } from './lightning';
import { EarthEffects } from './earth-effects';
import type { BiomeId } from './atmosphere';
import type { Fracture } from './fracture';
import { BlastField } from './blast-field';
import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldFrame } from '../original-world-data';
import { WATER_HEIGHT, type SpellLights } from './world-lighting';
import type { TributeVfx } from './vfx';

const TAU = Math.PI * 2,
  LIMIT = 2048;
// Linear radiance. Values above unity feed the existing HDR bloom pyramid.
type Light = readonly [number, number, number];
const white: Light = [1.65, 1.65, 1.65];
const amber: Light = [1.72, 0.58, 0.09],
  ice: Light = [0.28, 0.86, 1.62],
  gold: Light = [1.58, 1.16, 0.36];
const violet: Light = [0.78, 0.27, 1.38],
  ruby: Light = [1.6, 0.12, 0.19],
  mint: Light = [0.18, 1.27, 0.8];
const colors: Light[] = [
  amber,
  violet,
  gold,
  ice,
  mint,
  ruby,
  ice,
  ice,
  gold,
  amber,
  violet,
  ice,
  mint,
  violet,
  ruby,
  gold,
  amber,
  gold,
  amber,
  amber,
  violet,
  ice,
  ruby,
  ice,
  gold,
  ice,
];
const lava: Light = [2.64, 0.36, 0.025], fire: Light = [0.98, 0.19, 0.02],
  steam: Light = [0.51, 0.76, 0.85];
const spindrift: Light = [1.16, 1.45, 1.57];
const ash: Light = [0.59, 0.38, 0.22], dust: Light = [0.39, 0.33, 0.27], copper: Light = [2.68, 0.81, 0.13];
const tide: Light = [0.065, 1.32, 1.48], frost: Light = [0.47, 1.11, 1.58],
  foam: Light = [0.65, 1.54, 2.05], pearl: Light = [2.24, 1.92, 1.02];

// A zero coverage premultiplied fragment adds light. Opaque fragments use
// the same draw to occlude the trail behind the rock and shade the smoke.
const vertexShader = `
  attribute vec4 anchor, tail, pigment;
  varying vec2 st;
  varying vec4 tint;
  varying vec3 detail;
  varying float columnDepth;
  uniform float cycloneTime;
  varying float shape;
  void main(){
    vec3 a=(modelViewMatrix*vec4(anchor.xyz,1.)).xyz;
    vec2 p=position.xy;
    vec3 v=a;
    detail=tail.xyz;
    columnDepth=0.;
    if(tail.w==-1.){
      // Four strips per sector span the outward sheet. The second sheet
      // has a narrow foot and rises after the displaced water converges.
      vec2 f=p*.5+.5;
      float sectorId=mod(anchor.w,192.);
      float jet=step(192.,anchor.w);
      float h=(floor(sectorId/48.)+f.x)*.25;
      float theta=(mod(sectorId,48.)+f.y)*.130899694;
      float phase=tail.z;
      float t=tail.x;
      float spread=tail.y;
      float scallop=.49*sin(5.*theta+phase)+.27*sin(9.*theta-phase)+.24*cos(17.*theta+phase);
      float top=max(.0,(1.+scallop*.37)*t*(2.-t));
      float lip=pow(h,2.6);
      float fold=sin(theta*7.-h*8.+phase+3.7*t)*sin(theta*4.+h*7.-phase);
      float foot=pow(1.-h,3.);
      float radial=mix(2.5+4.*t+lip*(1.7+3.4*t),1.55+4.3*foot+lip*2.3*t,jet);
      radial+=foot*1.8+.47*fold+jet*(.3+.72*h)*sin(3.*theta+phase+6.*h+2.*t);
      float r=spread*radial*(1.+.13*scallop+.068*sin(11.*theta+5.*h+phase));
      vec2 dir=vec2(cos(theta),sin(theta));
      vec3 q=anchor.xyz;
      q.xz+=dir*r+jet*h*t*spread*vec2(.91,-.43);
      q.y+=spread*(h*top*mix(7.4,12.9,jet)*(1.+.23*fold)-foot*.31);
      v=(modelViewMatrix*vec4(q,1.)).xyz;
      detail=vec3(dir,h);
      columnDepth=dot(mat3(modelViewMatrix)*vec3(dir.x,0.,dir.y),normalize(-v));
    }else if(tail.w>=10.){
      // Each instance joins two rings. The tag contains the ring and
      // sector numbers, with the upper radius in its fractional part.
      float cell=floor(tail.w)-10.;
      vec2 f=p*.5+.5;
      float a=(mod(cell,16.)+f.x)*.3926990817;
      vec2 dir=vec2(cos(a),sin(a));
      float t=(floor(cell/16.)+f.y)/16.;
      float radius=mix(anchor.w,fract(tail.w)*16.,f.y);
      vec3 q=mix(anchor.xyz,tail.xyz,f.y);
      q.xz+=dir*radius*(1.+.084*sin(3.*a-8.*t+cycloneTime*5.));
      v=(modelViewMatrix*vec4(q,1.)).xyz;
      // Chord length fades at grazing angles. Interpolate the signed
      // cosine so even a sector straddling the silhouette has a soft rim.
      vec3 normal=mat3(modelViewMatrix)*vec3(dir.x,0.,dir.y);
      columnDepth=dot(normal,normalize(-v));
      detail=vec3(dir,t);
    }else if(tail.w==1. || tail.w==9. || tail.w==-2.){
      vec3 b=(modelViewMatrix*vec4(tail.xyz,1.)).xyz;
      vec2 axis=b.xy*max(.01,-a.z)-a.xy*max(.01,-b.z);
      axis=dot(axis,axis)>.00000001?normalize(axis):vec2(1.,0.);
      // A small overlap closes cracks where adjacent strands turn.
      float overlap=tail.w==-2.?.038:tail.w==9.?min(.12,.15*anchor.w/max(.01,length(b-a))):0.;
      v=mix(a,b,p.y*(.5+overlap)+.5);
      v.xy+=vec2(axis.y,-axis.x)*anchor.w*p.x;
      if(tail.w==-2.)detail=mix(anchor.xyz,tail.xyz,p.y*.5+.5);
    }else if(tail.w==8. || tail.w==-3. || tail.w==-4.){
      // One native cell, with the signed width selecting its diagonal.
      // Matching all four heights lets the liquid coat steep faces.
      vec2 f=p*.5+.5;
      float y=mix(mix(anchor.y,tail.x,f.x),mix(tail.y,tail.z,f.x),f.y);
      detail=vec3(anchor.x+f.x*anchor.w,y+.12,anchor.z+4.*f.y);
      v=(modelViewMatrix*vec4(detail,1.)).xyz;
      if(tail.w==-4.)columnDepth=abs(dot(normalize(v),mat3(modelViewMatrix)*vec3(0.,1.,0.)));
    }else if(tail.w==6. || tail.w==7.){
      // Ground ribbons use a world-space width and two sampled elevations.
      vec2 dir=tail.xz-anchor.xz;
      vec2 side=vec2(dir.y,-dir.x)/max(.001,length(dir));
      detail=mix(anchor.xyz,tail.xyz,p.y*.53+.5);
      detail.xz+=side*anchor.w*p.x;
      v=(modelViewMatrix*vec4(detail,1.)).xyz;
    }else if(tail.w==5.){
      // Standing sheet between adjacent samples of the moving terrain.
      detail=mix(anchor.xyz,tail.xyz,p.y*.5+.5);
      vec3 top=detail;
      top.y+=anchor.w*(p.x*.5+.5);
      v=(modelViewMatrix*vec4(top,1.)).xyz;
    }else v.xy+=p*anchor.w;
    gl_Position=projectionMatrix*vec4(v,1.);
    st=p;tint=pigment;shape=tail.w;
    if(tail.w==-1.)tint.a*=smoothstep(1.2,4.1,-v.z);
  }`;
const fragmentShader = `
  varying vec2 st;
  varying vec4 tint;
  varying vec3 detail;
  varying float columnDepth;
  uniform float cycloneTime;
  varying float shape;

  vec2 grain(vec2 p){
    vec3 v=fract(p.xyx*vec3(.1031,.1030,.0973));
    v+=dot(v,v.yzx+33.33);
    return fract((v.xx+v.yz)*v.zy);
  }
  float mist(vec2 p){
    vec2 g=floor(p),f=fract(p);
    f=f*f*(3.-2.*f);
    return mix(mix(grain(g).x,grain(g+vec2(1.,0.)).x,f.x),
               mix(grain(g+vec2(0.,1.)).x,grain(g+1.).x,f.x),f.y);
  }
  // Difference between distances to the two nearest cell centres opens narrow hot
  // seams between dark plates. The whole pattern rolls with the rock.
  vec4 basalt(vec2 q){
    float c=cos(detail.x),s=sin(detail.x);
    vec2 p=mat2(c,s,-s,c)*q;
    float r=length(p);
    float rim=r+.068*sin(p.x*6.+p.y*2.)*sin(7.*p.y)+.036*sin(p.y*11.-4.*p.x);
    float cover=1.-smoothstep(.84,.89,rim);
    if(cover<=0.) return vec4(0.);
    float z=sqrt(max(0.,1.-r*r));
    // Tiny slivers use two fracture planes instead of the full stone.
    if(detail.z<.5){
      vec2 f=grain(vec2(detail.y,7.));
      float edge=max(abs(p.x+.32*p.y)-.52-.27*f.x,abs(p.y-.24*p.x)-.35-.37*f.y);
      float cut=max(edge,abs(p.y+.7*p.x)-.68);
      float side=smoothstep(-.12,.02,cut);
      float facet=step(p.x*.4,p.y)*.13;
      vec3 chip=vec3(.045,.026,.022)+vec3(.74,.55,.37)*facet;
      chip+=vec3(3.6,.72,.04)*detail.z*(.48+1.9*side+.4*facet);
      return vec4(chip,1.)*((1.-smoothstep(-.09,.02,cut))*cover*tint.a);
    }
    vec2 uv=p*(4.15-1.32*z)+detail.y;
    uv+=.065*vec2(sin(5.*uv.y+uv.x),cos(5.*uv.x-uv.y));
    float first=8.,second=8.,tone=0.;
    for(int j=-1;j<=1;j++)for(int i=-1;i<=1;i++){
      vec2 cell=floor(uv)+vec2(float(i),float(j));
      vec2 h=grain(cell);
      vec2 d=cell+.18+.64*h-uv;
      float ds=dot(d,d);
      if(ds<first){second=first;first=ds;tone=h.x;}
      else second=min(second,ds);
    }
    float edge=second-first;
    float melt=(1.-smoothstep(.006,.115,edge))*(.22+.78*tone);
    float relief=mist(uv*4.6);
    float facet=(.22+.76*tone)*(.32+.68*relief)*(.6+.54*q.y);
    float heat=smoothstep(.57,.90,rim);
    vec3 stone=vec3(.45,.29,.21)*facet;
    vec3 light=vec3(1.24,.12,.007)*(heat+max(0.,.32-edge))+
      vec3(3.4,.88,.08)*(melt+heat*heat*.62);
    return vec4(stone+detail.z*light,1.)*(cover*tint.a);
  }
  vec4 plume(vec2 q){
    vec2 p=3.1*q+detail.xy;
    float f=mist(p)*.59+mist(p*2.31)*.27+mist(p*5.1)*.14;
    float d=dot(q,q)+.74*(f-.5);
    float density=1.-smoothstep(-.12,.85,d);
    float hot=detail.z<=0.?0.:smoothstep(.0,.88,detail.z-.61*d+1.17*(.5-f)-.145);
    vec3 lit=tint.rgb*(.18+.64*f+1.4*hot)+vec3(.94,.62,.09)*hot*hot;
    if(detail.z>=0.) lit=mix(vec3(.072,.051,.04)*(.42+f),lit,smoothstep(.0,.52,detail.z+.26-.56*f));
    return vec4(lit,.77-.48*hot)*(density*tint.a);
  }
  void main(){
    float r=dot(st,st);
    // The per-instance tag is constant, but perspective interpolation on
    // a tilted quad can move it a few ULPs either side of its integer.
    float kind=floor(shape+.5);
    float opacity=0.;
    vec3 color=tint.rgb;
    if(kind==-4.){
      // Thin, broken wet film. The last pools survive in low spots and
      // catch grazing light. Radius shrinks as the surface dries.
      float n=mist(detail.xz*1.57);
      float d=length(detail.xz-tint.xy)/tint.z;
      float a=tint.a*(1.-smoothstep(.42,.97,d+.28*n+max(0.,detail.y-.36)*.21));
      float glint=pow(1.-min(1.,columnDepth),4.)*smoothstep(.27,.83,n);
      gl_FragColor=vec4(vec3(.035,.063,.085)*a+vec3(.42,.58,.72)*a*glint,a);return;
    }else if(kind==-3.){
      // Stratification follows elevation, even across neighbouring cells.
      vec2 q=detail.xz*.52;
      float strata=detail.y*1.41+.83*mist(q*.49)+.22*mist(q*3.3);
      float grain=mist(vec2(q.x+q.y,strata)*4.8);
      float seam=smoothstep(.12,.35,abs(fract(strata)-.5)+.12*grain);
      float ledge=.56+.31*sin(floor(strata)*3.76)+.56*grain+.18*seam;
      float edge=1.-smoothstep(.79,1.,max(abs(st.x),abs(st.y)));
      float a=tint.a*edge;
      gl_FragColor=vec4(tint.rgb*ledge*a,a);return;
    }else if(kind==-2.){
      vec2 q=vec2(dot(detail.xz,vec2(.81,.69))*2.8+st.x,detail.y*.41-cycloneTime*5.7);
      float n=.68*mist(q)+.32*mist(2.91*q+1.73);
      float froth=smoothstep(.39,.82,n)+.5*(1.-smoothstep(.0,2.,detail.y));
      float alpha=tint.a*(1.-smoothstep(.48,1.,abs(st.x)+.47*(n-.5)))*(.27+.71*n);
      vec3 wet=mix(vec3(.075,.34,.46),vec3(1.69,1.77,1.73),min(1.,froth));
      gl_FragColor=vec4(tint.rgb*wet*alpha,alpha);return;
    }
    if(kind==-1.){
      // Dark transmitted water in the thick foot, entrained air above it.
      // Noise lives on the moving sheet so the holes travel with the spray.
      float h=detail.z;
      vec2 dir=detail.xy;
      float t=tint.g;
      vec2 uv=dir*6.1+vec2(.54,.93)*(4.8*h-2.3*t)+tint.r;
      uv+=vec2(.45,-.76)*mist(dir*5.+h*9.-t*3.);
      float ridge=mist(uv*1.37);
      float n=.47*mist(uv*2.3)+.33*mist(uv*4.81+h*9.)+.2*mist(uv*8.27+h*17.);
      float age=smoothstep(.44,1.65,t);
      float lace=n+.46*(ridge-.5)+.22*sin(18.*h+ridge*9.);
      float holes=smoothstep(.09,.54,lace+.28-h*.48-age*.26);
      float base=smoothstep(.0,.28,h+.27*(n-.48));
      float cap=smoothstep(.61,1.,h+.23*(ridge-.5));
      float froth=clamp(.17+cap*.6+.8*h*n+.38*age+.42*(lace-.37),0.,1.);
      float sun=.68+.28*dir.x-.16*dir.y+.28*n;
      vec3 water=mix(vec3(.027,.17,.24),vec3(.16,.49,.54),ridge);
      vec3 bubbles=mix(vec3(.48,.79,.89),vec3(1.64,1.77,1.79),n);
      vec3 lit=mix(water,bubbles,froth)*sun*tint.b;
      float rim=max(0.,1.-abs(columnDepth));
      lit+=vec3(.52,.72,.87)*pow(rim,3.)*(.24+.54*n);
      float alpha=tint.a*(.47+.33*froth)*holes*base*(1.-smoothstep(.64,1.,h+.28*(n-.5)));

      gl_FragColor=vec4(lit*alpha,alpha);return;
    }else if(shape>9.5){
      // Continuous cylindrical coordinates. Rotating, rising sheets of
      // condensation open and close to expose the far wall of the funnel.
      float h=detail.z;
      float phi=6.7*h-cycloneTime*3.65+.74*sin(4.*h+cycloneTime);
      vec2 q=mat2(cos(phi),sin(phi),-sin(phi),cos(phi))*normalize(detail.xy);
      vec2 coord=q*1.78+vec2(.42,1.48)*(h*5.+cycloneTime*1.24);
      vec2 warp=vec2(mist(coord*.83),mist(coord*.86+17.))-.5;
      coord+=warp*1.54;
      float n=.57*mist(coord)+.28*mist(2.18*coord+q)+.15*mist(coord*5.21);
      // Thin streamers shear out of the dense, rolling inner wall.
      float vein=mist(vec2(q.x+q.y+warp.y*.48,h*.85-cycloneTime*.36)*vec2(8.,2.1));
      float vapor=smoothstep(.18,.85,n+.17*warp.x+.26*(vein-.5));
      float depth=(.12+1.53*vapor)*(.42+.68*smoothstep(.0,.69,abs(columnDepth)+.21*warp.y))*tint.a*(1.-smoothstep(.62,1.,h+.19*warp.y));
      float density=1.-exp(-depth);
      float edge=1.-abs(columnDepth);
      float light=.56+.29*dot(detail.xy,vec2(-.81,.55))+.45*n+.29*edge*edge*vein;
      vec3 shade=mix(tint.rgb,vec3(.63,.71,.74),.21+.16*h)*light;
      gl_FragColor=vec4(shade*density,density);return;
    }else if(kind==9.){
      float d=abs(st.x);
      float core=1.-smoothstep(.018,.145+min(.38,fwidth(st.x)*.48),d);
      float corona=exp2(-7.*d)*(1.-smoothstep(.73,1.,d));
      vec3 plasma=vec3(3.65,3.81,3.97)*core+tint.rgb*(corona*1.34+.19*exp(-5.*d*d));
      gl_FragColor=vec4(plasma*tint.a,0.);
      return;
    }else if(kind==1.){
      float d=abs(st.x);
      opacity=(1.-smoothstep(.0,1.,d))*(.42+.58*exp(-23.*d*d));
    }else if(kind==2.){
      float edge=abs(r-.79);
      opacity=(1.-smoothstep(.012,.20,edge))*.86+.09*(1.-smoothstep(.12,1.,r));
    }else if(kind==3.){
      gl_FragColor=basalt(st);return;
    }else if(kind==4.){
      gl_FragColor=plume(st);return;
    }else if(kind==8.){
      vec2 delta=detail.xz-tint.xy;
      float d=length(delta);
      float age=tint.z;
      float skin=1.-exp(-.41*age);
      // Radial fingers are warped by mineral grain. Slow the surface as
      // it cools, keeping the last incandescent cracks between dark rafts.
      vec2 uv=delta*.48+detail.y*vec2(.19,.31);
      float bank=mist(uv*.57);
      float stone=mist(uv*2.8+bank);
      float flow=mist(uv*1.34+vec2(0.,skin*6.5)+stone*.42);
      float a=atan(delta.y,delta.x+.0001);
      float runoff=sin(5.*a+bank*3.9+.15*d)+.45*sin(11.*a+3.*flow+.12*d);
      float pools=1.-smoothstep(2.,6.1,d-2.5*bank);
      float seam=1.-smoothstep(.015,.145,abs(flow-.51));
      float channels=smoothstep(.21,1.03,runoff+stone*.4);
      float reach=min(22.,age*10.+2.);
      float margin=1.-smoothstep(reach-4.,reach+1.,d+2.3*stone-2.*bank);
      float depth=max(pools,channels)*margin;
      float heat=tint.a;
      float heatMask=depth*heat*(.29+.94*seam+.84*flow+.39*pools);
      float cover=smoothstep(.0,.44,depth)*smoothstep(.0,.26,heat);
      vec3 coal=vec3(.047,.028,.022)*(.26+stone);
      vec3 red=vec3(2.73,.143,.008)*smoothstep(.16,.87,heatMask);
      vec3 white=vec3(1.8,1.49,.18)*smoothstep(.75,1.59,heatMask);
      vec3 bounce=vec3(.74,.12,.016)*margin*(.06+.62*depth)*heat;
      gl_FragColor=vec4((coal+red+white)*cover+bounce,cover);
      return;
    }else if(kind==6.){
      // Molten seams stay luminous while the outer skin cools to basalt.
      vec2 p=detail.xz*.93+vec2(.26,.49)*detail.y;
      float heat=tint.r;
      float drift=.17*tint.g+1.-exp(-.67*tint.g);
      float stone=mist(p*1.67+drift*2.3);
      float vein=abs(mist(p+stone*.62+drift)-.49);
      float inner=1.-smoothstep(.11,.97,abs(st.x));
      float crack=1.-smoothstep(.0,.078,vein);
      float rib=mist(vec2(st.x*2.71,st.y*.5-tint.b+stone*.38));
      float shell=smoothstep(.32,.71,rib+.48*(1.-heat));
      float liquid=heat*(crack+.83*inner+.45*stone)*(1.-.81*shell*(1.-crack));
      vec3 crust=vec3(.034,.024,.024)*(.41+stone);
      vec3 glow=vec3(2.1,.13,.007)*smoothstep(.18,.96,liquid)
               +vec3(1.4,1.17,.11)*smoothstep(.64,1.55,liquid);
      float mask=(1.-smoothstep(.57,1.,abs(st.x)+.45*(stone-.5)))*tint.a;
      gl_FragColor=vec4((crust+glow)*mask,mask);
      return;
    }else if(kind==7.){
      vec2 p=detail.xz*.54+detail.y*.61;
      float grit=mist(p*6.)*.41+mist(p*2.)*.59;
      float band=fract(detail.y*1.63+.39*grit+.15*p.y);
      float mask=tint.a*(1.-smoothstep(.56,1.,abs(st.x)+.46*(grit-.5)));
      gl_FragColor=vec4(tint.rgb*(.32+.61*grit+.39*smoothstep(.1,.17,band))*mask,mask);
      return;
    }else if(kind==5.){
      float h=st.x*.5+.5;
      float n=mist(detail.xz*1.6+vec2(0.,h*1.6))+.3*mist(detail.xz*4.7-h);
      float crest=.18+.54*n;
      color=mix(color,vec3(.36,.75,1.55),.36*h);
      float lace=1.-smoothstep(.01,.076,abs(h-crest));
      opacity=(1.-smoothstep(.0,crest,h))*(.15+.76*n)+.35*lace*n;
    }else {
      opacity=max(0.,1.-r)*(.2*exp(-4.*r)+.8*exp(-19.*r));
    }
    gl_FragColor=vec4(color*(tint.a*opacity),0.);
  }`;

interface Carrier {
  rank?: number;
  blast?: BlastField;
  cycle?: number;
  id: number;
  owner: number;
  family: number;
  phase: number;
  strength: number;
  x: number;
  y: number;
  z: number;
  dx: number;
  dy: number;
  dz: number;
  since: number;
  tick: bigint;
}
interface Burst {
  shore?: Float32Array;
  rebound?: boolean;
  blast?: BlastField;
  x: number;
  y: number;
  z: number;
  family: number;
  start: number;
  seed: number;
  water: boolean;
  grounded: boolean;
  rank: number;
  reach: number;
}

// One depth-tested batch shared by cores, strands, fragments and halos.
// No frame history textures or per-effect scene nodes.
export class SpellEffects {
  readonly environment = new ElementalPhysics();
  private readonly climate: BiomeId;
  readonly lens = new THREE.Vector4();
  readonly pressure = { value: 0 };
  readonly blastEast = new THREE.Vector4();
  readonly blastSouth = new THREE.Vector3();
  private readonly geom = new THREE.InstancedBufferGeometry();
  private readonly mat = new THREE.ShaderMaterial({
    vertexShader,
    fragmentShader,
    uniforms:{cycloneTime:{value:0}},
    transparent: true,
    depthWrite: false,
    premultipliedAlpha: true,
    side: THREE.DoubleSide,
    toneMapped: false,
  });
  readonly mesh = new THREE.Mesh(this.geom, this.mat);
  private readonly data = new Float32Array(LIMIT * 12);
  private readonly buffer = new THREE.InstancedInterleavedBuffer(this.data, 12).setUsage(THREE.DynamicDrawUsage);
  private readonly carriers = new Map<number, Carrier>();
  private readonly bursts: Burst[] = [];
  private readonly contacts:{owner:number,start:number,normal:THREE.Vector3,rebound:boolean}[]=[];
  private readonly spheres=new Map<number,number>();
  private readonly claims:{id:number,start:number}[]=[];
  private readonly cords:{id:number,target:number,family:number,start:number}[]=[];
  private viewerMana?: number;
  private readonly auraOrigin=new THREE.Vector3();
  private readonly tangent=new THREE.Vector3();
  private readonly bitangent=new THREE.Vector3();
  private readonly center = new THREE.Vector3();
  private camera!: THREE.PerspectiveCamera;
  private planes!: TerrainPlanes;
  private count = 0;
  private time = 0;
  private dt = 0;
  private tick?: bigint;
  private lights!: SpellLights;
  private lightLimit = 4;
  private readonly vfx: TributeVfx;

  readonly arc: Lightning;
  readonly twister: Whirlwind;
  readonly earth?: EarthEffects;

  constructor(vfx: TributeVfx,debris?:Fracture,biome:BiomeId='day',wind?:WindField) {
    this.climate=biome;
    this.twister=new Whirlwind(vfx,biome,this.mark.bind(this),this.light.bind(this),debris,wind);
    this.arc=new Lightning(vfx,biome,this.mark.bind(this),this.light.bind(this),debris,this.shieldRay.bind(this));
    this.arc.contact=(x,y,z)=>this.environment.flash(this.arc,x,y,z);
    if(debris)this.earth=new EarthEffects(vfx,debris,biome,this.mark.bind(this),this.light.bind(this),wind);
    if(this.earth)this.earth.onHeave=(x,z,r)=>this.environment.heave(x,z,r);
    this.vfx = vfx;
    this.geom.setAttribute('position', new THREE.Float32BufferAttribute([-1, -1, 0, 1, -1, 0, -1, 1, 0, 1, 1, 0], 3));
    this.geom.setIndex([0, 1, 2, 2, 1, 3]);
    for (const [i, key] of ['anchor', 'tail', 'pigment'].entries())
      this.geom.setAttribute(key, new THREE.InterleavedBufferAttribute(this.buffer, 4, i * 4));
    this.mat.forceSinglePass = true;
    this.mesh.frustumCulled = false;
    this.mesh.visible = false;
    this.mesh.renderOrder = 6;
    this.geom.instanceCount = 0;
  }

  // Some drivers defer the instanced program until the first actual draw.
  // Submit one zero-area quad to the bound flight target before its clear.
  // Reuse the real buffer and leave any already queued cast untouched.
  prepare(renderer: THREE.WebGLRenderer, camera: THREE.Camera) {
    if (this.geom.instanceCount) return;
    const visible = this.mesh.visible;
    this.geom.instanceCount = 1;
    this.mesh.visible = true;
    try {
      renderer.render(this.mesh, camera);
    } finally {
      this.mesh.visible = visible;
      this.geom.instanceCount = 0;
    }
  }

  replacements(frame:WorldFrame,prev:ReadonlyMap<number,{x:number;y:number;z:number}>,t:number,eye:THREE.Vector3){
    return this.twister.replacements(frame,prev,t,eye,this.arc.replacements(frame));
  }

  reset() {
    this.twister.reset();
    this.arc.reset();
    this.earth?.reset();
    this.environment.clear(this);
    this.spheres.clear();
    this.claims.length=this.cords.length=0;
    this.viewerMana=undefined;
    this.carriers.clear();
    this.bursts.length = this.contacts.length = 0;
    this.tick = undefined;
    this.time = 0;
    this.mesh.visible = false;
    this.lens.set(0, 0, 0, 0);
    this.pressure.value = 0;
  }
  dispose() {
    this.twister.reset();
    this.arc.reset();
    this.arc.audio.connect(null);
    this.mesh.removeFromParent();
    this.geom.dispose();
    this.mat.dispose();
  }

  private mark(x: number, y: number, z: number, r: number, color: Light, alpha: number, shape = 0, bx = x, by = y, bz = z) {
    if (this.count >= LIMIT || alpha <= 0.002) return;
    const a = this.data,
      i = this.count++ * 12;
    a[i] = x;
    a[i + 1] = y;
    a[i + 2] = z;
    a[i + 3] = r;
    a[i + 4] = bx;
    a[i + 5] = by;
    a[i + 6] = bz;
    a[i + 7] = shape;
    a[i + 8] = color[0];
    a[i + 9] = color[1];
    a[i + 10] = color[2];
    a[i + 11] = Math.min(1, alpha);
  }

  private light(x: number, y: number, z: number, color: Light, power: number, radius: number) {
    const u = this.lights.uniforms;
    let i = u.activeLights.value;
    if (i >= this.lightLimit) {
      const eye = this.camera.position;
      let far = (x - eye.x) ** 2 + (y - eye.y) ** 2 + (z - eye.z) ** 2;
      i = -1;
      for (let j = 0; j < this.lightLimit; j++) {
        const d = eye.distanceToSquared(u.spellLightPos.value[j]!);
        if (d > far) {
          far = d;
          i = j;
        }
      }
      if (i < 0) return;
    } else u.activeLights.value++;
    u.spellLightPos.value[i]!.set(x, y, z);
    u.spellLightColor.value[i]!.set(...color).multiplyScalar(power);
    u.spellLightRadius.value[i] = radius;
    this.lights.trailDirections[i]!.set(0, 0, 0);
  }

  private refract(x: number, y: number, z: number, r: number, pressure = 0, layer = -1) {
    const p = this.center.set(x, y, z).applyMatrix4(this.camera.matrixWorldInverse);
    if (p.z < -0.1 && (!this.lens.w || -p.z < -this.lens.z)) {
      this.lens.set(p.x, p.y, p.z, r);
      this.pressure.value = pressure;
      const e = this.camera.matrixWorld.elements;
      this.blastEast.set(e[0]!, e[4]!, e[8]!, layer);
      this.blastSouth.set(e[2]!, e[6]!, e[10]!);
    }
  }

  private burst(family: number, x: number, y: number, z: number, seed: number, strength: number) {
    // Meteor packs the rank and peak native half-width into one sample.
    // Older players and scripted impacts may have no strength metadata.
    const rank = Math.max(1, Math.min(3, strength & 255));
    const wet = this.vfx.liquidAt(this.planes, x, z);
    const floor = wet ? WATER_HEIGHT : terrainHeight(this.planes, x, z);
    const grounded = family === 15 || Math.abs(y - floor) < 4;
    const water = grounded && wet;
    if (family === 15) {
      y = floor;
      this.vfx.shockFront(x, y, z, water);
    }
    if (family === 9 && grounded) {
      y = floor;
      this.vfx.meteorStrike(this.planes, x, y, z, water, rank);
    }
    if (this.bursts.length === 24) this.bursts.shift();
    const burst = { family, x, y, z, start: this.time, seed, water, grounded, rank, reach: strength >>> 8 };
    this.bursts.push(burst);
    this.environment.blast(this,burst);
  }

  // Only respond to a nearby hostile projectile ending at a ward or
  // actually turning around. The ward never intercepts a projectile here.
  // A ray can terminate in a shield in one tick with no intermediate
  // velocity. Light the face toward its source once. Rebound still
  // requires a measured reversal in the ordinary projectile path.
  private shieldRay(owner:number,from:THREE.Vector3Like,to:THREE.Vector3Like){
    for(const ward of this.carriers.values()){
      if(ward.phase!==3 || ward.family!==6 || ward.owner===owner)continue;
      if(Math.hypot(wrappedDelta(to.x,ward.x),to.y-ward.y,wrappedDelta(to.z,ward.z))>2.1)continue;
      if(this.contacts.some(c=>c.owner===ward.owner && !c.rebound && this.time-c.start<.12))return true;
      const normal=new THREE.Vector3(wrappedDelta(from.x,ward.x),from.y-ward.y,wrappedDelta(from.z,ward.z));
      if(normal.lengthSq()<.01)return false;
      if(this.contacts.length>=12)this.contacts.shift();
      this.contacts.push({owner:ward.owner,start:this.time,normal:normal.normalize(),rebound:false});
      return true;
    }
    return false;
  }

  private contact(shot:Carrier,turned:boolean) {
    if(shot.phase!==1)return;
    for(const ward of this.carriers.values()){
      if(ward.phase!==3 || ward.owner===shot.owner || ward.family!==(turned?8:6))continue;
      const x=wrappedDelta(shot.x,ward.x),y=shot.y-ward.y,z=wrappedDelta(shot.z,ward.z);
      if(x*x+y*y+z*z>5.5**2 || x*shot.dx+y*shot.dy+z*shot.dz>=0)continue;
      const normal=new THREE.Vector3(x,y,z).normalize();
      if(this.contacts.length>=12)this.contacts.shift();
      this.contacts.push({owner:ward.owner,start:this.time,normal,rebound:turned});
      return;
    }
  }

  private ward(c:Carrier,x:number,y:number,z:number) {
    for(const hit of this.contacts){
      if(hit.owner!==c.owner || hit.rebound!==(c.family===8))continue;
      const t=(this.time-hit.start)/.51,n=hit.normal, hue=hit.rebound?gold:ice;
      const a=this.tangent.set(Math.abs(n.y)>.9?1:0,Math.abs(n.y)>.9?0:1,0).cross(n).normalize();
      const b=this.bitangent.crossVectors(n,a);
      const reach=1.87-.51*Math.exp(-t*8);
      const u=x+reach*n.x,h=y+reach*n.y,w=z+reach*n.z;
      this.light(u,h,w,hue,.93*(1-t),8);
      this.mark(u,h,w,1.9,hue,(1-t)**3);
      if(!this.lens.w && t<.4)this.refract(u,h,w,.24+t*.64);
      for(let j=0;j<2;j++){
        const angle=t*1.75-j*.34;
        if(angle<=0)continue;
        const radius=reach*Math.sin(angle);
        let px=0,py=0,pz=0;
        for(let k=0;k<=21;k++){
          const theta=k*TAU/21;
          const p=this.center.set(x,y,z).addScaledVector(n,reach*Math.cos(angle))
            .addScaledVector(a,radius*Math.cos(theta)).addScaledVector(b,radius*Math.sin(theta));
          if(k)this.mark(px,py,pz,.052,hue,(1-t)*.68,1,p.x,p.y,p.z);
          px=p.x;py=p.y;pz=p.z;
        }
      }
    }
  }

  private observe(frame: WorldFrame) {
    const rows = frame.spellVisuals ?? [];
    for (let i = 0; i < rows.length; i += 8) {
      const id = rows[i]!,
        owner = rows[i + 1]!,
        family = rows[i + 2]!,
        phase = rows[i + 3]!,
        strength = rows[i + 7]!;
      if (family > 25 || phase < 1 || phase > 3) continue;
      let x = rows[i + 4]! / 64,
        y = ((rows[i + 6]! << 16) >> 16) / 64,
        z = rows[i + 5]! / 64;
      if (phase === 3) {
        if (!owner) continue;
        if (owner === frame.spellViewer) {
          const p = this.camera.position;
          x = p.x;
          y = p.y;
          z = p.z;
        } else {
          const actor = frame.sprites.find((s) => s.entity === owner && s.drawOrder !== 0xffffffff);
          if (!actor || family === 11) continue;
          x = actor.x / 64;
          y = actor.z / 64 + actor.height / 128;
          z = actor.y / 64;
        }
      }
      let c = this.carriers.get(id);
      if(c?.phase===1 && phase===1 && c.family===family) {
        const vx=wrappedDelta(x,c.x),vy=y-c.y,vz=wrappedDelta(z,c.z);
        if(vx*c.dx+vy*c.dy+vz*c.dz<-.25 && vx*vx+vy*vy+vz*vz<32*32)this.contact(c,true);
      }
      if (!c || c.family !== family || c.phase !== phase || c.owner !== owner || strength > c.strength) {
        c = { id, owner, family, phase, strength, x, y, z, dx: 0, dy: 0, dz: 0, since: this.time, tick: frame.tick };
        if(owner===frame.spellViewer) {
          const hand=frame.windHands?.find(h=>h?.model===family && (phase!==3 || h.holder_entity_index===id));
          if(hand?.tier!==undefined)c.rank=hand.tier+1;
        }
        this.carriers.set(id, c);
        if(family===0 && phase===1)this.environment.track(this,c);
        if (phase === 2 && family !== 7 && family !== 21 && family !== 22) this.burst(family, x, y, z, id, strength);
      } else {
        c.dx = wrappedDelta(x, c.x);
        c.dy = y - c.y;
        c.dz = wrappedDelta(z, c.z);
        if (Math.hypot(c.dx, c.dy, c.dz) > 32) c.dx = c.dy = c.dz = 0;
        c.x = x;
        c.y = y;
        c.z = z;
        c.tick = frame.tick;
        c.strength = strength;
      }
    }
    // Only consume hits strictly between draws. The current tick already
    // used the live spell samples above. Retiring the missed flyer here
    // prevents the sprite fallback below from firing a second time.
    const hits = frame.recentMeteorHits;
    if (hits && this.tick !== undefined && frame.tick > this.tick + 1n) {
      for (let i = 0; i < hits.length; i += 6) {
        const age = hits[i]!, id = hits[i + 1]!, owner = hits[i + 2]!, rank = hits[i + 5]!;
        if (age < 1 || age > 4 || frame.tick - BigInt(age) <= this.tick || rank < 1 || rank > 3) continue;
        const c = this.carriers.get(id);
        if (c?.family === 9 && c.owner === owner) {
          if (c.phase === 2) continue;
          if (c.phase === 1 && c.tick < frame.tick) this.carriers.delete(id);
        }
        const x = hits[i + 3]! / 64, z = hits[i + 4]! / 64;
        if (this.vfx.liquidAt(this.planes, x, z)) this.burst(9, x, WATER_HEIGHT, z, id, rank);
      }
    }
    for (const [id, c] of this.carriers) {
      if (c.tick === frame.tick) continue;
      if (c.family === 9 && c.phase === 1 && frame.tick > c.tick + 1n && Math.abs(c.y - WATER_HEIGHT) < 8) {
        // A launch followed by two missed ticks has no velocity sample.
        // Allow two normal steps (384 / 64 each) to a confirmed splash.
        const missedFlight = frame.tick - c.tick >= 3n && c.dx === 0 && c.dz === 0;
        const s = this.vfx.freshSplash(frame, this.planes, c.owner, c.x + c.dx, c.z + c.dz, missedFlight ? 12 : 8);
        if (s) this.burst(9, s.x / 64, WATER_HEIGHT, s.y / 64, id, c.strength);
      }
      if(c.phase===1)this.contact(c,false);
      if(c.phase===1 && (c.family===19||c.family===24||c.family===23)){
        const h=this.surface(c.x,c.z);
        if(Math.abs(h-c.y)<4 && Math.abs(c.dy)<8)
          this.burst(c.family,c.x,h,c.z,c.id,0);
      }
      this.carriers.delete(id);
      if(c.family===0 && c.phase===1)this.environment.fire(this,c);
    }
    this.ownership(frame);
    this.tick = frame.tick;
  }

  private ownership(frame:WorldFrame) {
    // Native mana changes colour in place. Confirm that the same sphere
    // changed its art, and leave both its colour and its destination alone.
    let possession=false;
    for(const c of this.carriers.values()){
      if(c.family===1 && c.phase!==3)possession=true;
      if(c.phase!==2 || (c.family!==13 && c.family!==14) || c.owner!==frame.spellViewer)continue;
      // Rank III can also fall back to a small direct transfer without a
      // valid castle pair. A castle spill alone does not raise viewer mana.
      if(c.family===13 && (frame.viewerMana??0)<=(this.viewerMana??Infinity))continue;
      for(const actor of frame.visibleWizards??[]){
        if(actor.entity===c.owner || this.cords.some(q=>q.id===c.id))continue;
        const target=frame.sprites.find(s=>s.entity===actor.entity && s.drawOrder!==0xffffffff);
        if(!target || Math.hypot(wrappedDelta(target.x/64,c.x),wrappedDelta(target.y/64,c.z),target.z/64-c.y)>6)continue;
        if(this.cords.length<6)this.cords.push({id:c.id,target:target.entity,family:c.family,start:this.time});
      }
    }
    this.viewerMana=frame.viewerMana;
    if(!possession){this.spheres.clear();return;}
    for(const s of frame.sprites){
      if(s.baseTmap!==58 && (s.baseTmap<67||s.baseTmap>74))continue;
      const old=this.spheres.get(s.entity);
      if(old!==undefined && old!==s.baseTmap && s.baseTmap!==58 && this.claims.length<12 && s.drawOrder!==0xffffffff){
        for(const c of this.carriers.values()){
          if(c.family!==1 || c.phase===3)continue;
          if(Math.hypot(wrappedDelta(s.x/64,c.x),wrappedDelta(s.y/64,c.z),s.z/64-c.y)>24)continue;
          this.claims.push({id:s.entity,start:this.time});
          break;
        }
      }
      this.spheres.set(s.entity,s.baseTmap);
    }
  }

  private bonds(frame:WorldFrame){
    const eye=this.camera.position;
    for(let j=this.claims.length-1;j>=0;j--){
      const c=this.claims[j]!,age=this.time-c.start;
      if(age>.54){this.claims.splice(j,1);continue;}
      const s=frame.sprites.find(r=>r.entity===c.id && r.drawOrder!==0xffffffff);
      if(!s || s.baseTmap<67 || s.baseTmap>74)continue;
      const x=eye.x+wrappedDelta(s.x/64,eye.x),z=eye.z+wrappedDelta(s.y/64,eye.z);
      const h=s.z/64+s.height/128;
      // A pair of fine white threads closes over the sphere itself.
      // Leave the original ownership colour visible between the threads.
      const t=age/.54,r=(.45+s.height/135)*(1.25-.65*t);
      for(let side=-1;side<=1;side+=2){
        let u=x,v=h,w=z;
        for(let i=0;i<=7;i++){
          const a=t*6-i*.27+c.id;
          const nx=x+side*r*Math.cos(a),nz=z+r*Math.sin(a);
          const ny=h+side*(.49*Math.sin(a)+t-.5)*r;
          if(i)this.mark(u,v,w,.063+.06*(1-t),white,(1-t*t)*(1-i/9),1,nx,ny,nz);
          else this.mark(nx,ny,nz,.47,white,1-t);
          u=nx;v=ny;w=nz;
        }
      }
    }
    for(let i=this.cords.length-1;i>=0;i--){
      const c=this.cords[i]!,duel=c.family===14,t=(this.time-c.start)/(duel?1.28:.78);
      if(t>=1){this.cords.splice(i,1);continue;}
      const target=frame.sprites.find(s=>s.entity===c.target && s.drawOrder!==0xffffffff);
      if(!target)continue;
      const dx=wrappedDelta(target.x/64,eye.x),dz=wrappedDelta(target.y/64,eye.z);
      const dy=target.z/64+target.height/128-eye.y;
      if(dx*dx+dy*dy+dz*dz>96**2)continue;
      const length=Math.hypot(dx,dz)||1;
      for(let k=0;k<2;k++){
        let x=eye.x,y=eye.y-1,z=eye.z;
        for(let j=1;j<=24;j++){
          const u=j/24,flow=duel && k?-1:1;
          const a=u*13+flow*t*11+k*Math.PI;
          const r=Math.sin(Math.PI*u)*(.32+.17*Math.cos(a*.5));
          const nx=eye.x+dx*u+r*Math.cos(a)*dz/length;
          const ny=eye.y+dy*u-(1-u)+r*Math.sin(a);
          const nz=eye.z+dz*u-r*Math.cos(a)*dx/length;
          const head=Math.max(0,1-5*Math.abs((flow<0?1-u:u)+t*1.5-1.16-k*.11));
          const hue=duel?(k?ice:ruby):(k?gold:violet);
          if(j>1)this.mark(x,y,z,.048+.12*head,hue,(.36+.64*head)*(1-t*t),1,nx,ny,nz);
          if(head>.35)this.mark(nx,ny,nz,.37*head,pearl,head*(1-t));
          x=nx;y=ny;z=nz;
        }
      }
    }
  }

  update(
    frame: WorldFrame,
    planes: TerrainPlanes,
    camera: THREE.PerspectiveCamera,
    t: number,
    dt: number,
    lights: SpellLights,
    ultra: boolean,
    pose?: { x:number; y:number; z:number },
  ) {
    if (this.tick !== undefined && (frame.tick < this.tick || frame.tick - this.tick > 15n)) this.reset();
    this.planes = planes;
    this.camera = camera;
    this.lights = lights;
    this.lightLimit = ultra ? 8 : 4;
    this.dt=dt;
    this.time += dt;
    this.count = 0;
    this.lens.set(0, 0, 0, 0);
    this.pressure.value = 0;
    if (this.tick !== frame.tick) this.observe(frame);
    while(this.contacts.length && this.time-this.contacts[0]!.start>=.51)this.contacts.shift();
    const eye = camera.position;
    for (let i = this.bursts.length - 1; i >= 0; i--) {
      const b = this.bursts[i]!,
        age = this.time - b.start;
      const seaImpact = b.family === 9 && b.water && this.climate !== 'cave';
      if (age > (seaImpact ? 3.35 : 1.5)) {
        this.bursts.splice(i, 1);
        continue;
      }
      const x = eye.x + wrappedDelta(b.x, eye.x),
        z = eye.z + wrappedDelta(b.z, eye.z);
      if ((x - eye.x) ** 2 + (z - eye.z) ** 2 < 180 ** 2) this.impact(b, x, z, age);
    }
    for (const c of this.carriers.values()) {
      if(c.family===7 || (c.family===21 && c.phase===2))continue;
      if(c.family===2 && c.phase===1)this.earth?.castle(c.id,c.x,c.z,this.time);
      const x = eye.x + wrappedDelta(c.x, eye.x) - c.dx * (1 - t),
        z = eye.z + wrappedDelta(c.z, eye.z) - c.dz * (1 - t);
      if ((x - eye.x) ** 2 + (z - eye.z) ** 2 > 180 ** 2) continue;
      this.draw(c, x, c.y - c.dy * (1 - t), z, c.owner === frame.spellViewer);
    }
    this.arc.update(frame,planes,camera,this.time,this.carriers,pose);
    this.mat.uniforms.cycloneTime!.value=-this.time;
    this.twister.update(frame,this.carriers,planes,camera,this.time,dt);
    this.bonds(frame);
    this.earth?.update(planes,eye,this.time,dt);
    this.environment.step(this,planes,camera,dt);
    this.geom.instanceCount = this.count;
    this.mesh.visible = this.count > 0;
    if (this.count) {
      this.buffer.clearUpdateRanges();
      this.buffer.addUpdateRange(0, this.count * 12);
      this.buffer.needsUpdate = true;
    }
  }

  private surface(x: number, z: number) {
    return this.vfx.liquidAt(this.planes, x, z) ? WATER_HEIGHT : terrainHeight(this.planes, x, z);
  }

  // Keep the leading edge on the same clock as the wind and refraction.
  // The lifted curtain and trailing ripples each sample the live terrain.
  private shock(b: Burst, x: number, z: number, age: number) {
    const tremor = b.family === 15;
    const duration = tremor ? 0.9 : 0.52 + 0.19 * b.rank;
    if (age >= duration) return;
    const progress = age / duration;
    const reach = tremor ? 11.42 : b.reach || 6;
    const field = b.blast ??= new BlastField(this.planes, x, z, reach);
    const radius = tremor ? 0.62 + 12 * age
      : 0.62 + (reach - 0.62) * progress * (1.8 - 0.8 * progress);
    const fade = (1 - progress) ** 0.72;
    const crest = b.water ? foam : tremor ? frost : lava;
    const force = Math.min(1, fade * 1.65);
    this.environment.front(b,radius,force);
    const layer = this.vfx.pressureFront(x, z, radius, force, field);
    if (layer >= 0) this.refract(x, b.y, z, radius, force * (tremor ? .45 : .65 + .15 * b.rank), layer);
    this.light(x, b.y + 1, z, crest, fade * (tremor ? 0.95 : 1.15 + 0.32 * b.rank), radius + 7);

    // Use the local normal for entrained dust. Only emit particles when
    // the contour crosses a fixed bearing, independent of segment length.
    const sectors = tremor ? 64 : 36 + 12 * b.rank;
    field.trace(radius, (aX, aZ, uX, uZ, power, dx, dz) => {
      const ax = x+aX, az = z+aZ, u = x+uX, v = z+uZ;
      const ay = this.surface(ax, az);
      const a = Math.atan2(uZ, uX);
      const i = Math.floor(a * sectors / TAU) + sectors;
      const crossing = i !== Math.floor(Math.atan2(aZ, aX) * sectors / TAU) + sectors;
      const intensity = fade * power;
      const wet = this.vfx.liquidAt(this.planes, u, v);
      const h = wet ? WATER_HEIGHT : terrainHeight(this.planes, u, v);
      if (Math.abs(ay - h) < 2.5) {
        const body = wet ? foam : tremor ? tide : lava;
        const edge = wet ? frost : tremor ? pearl : amber;
        const ripple = Math.sin(11 * a + age * 14 + b.seed);
        const height = (tremor ? (wet ? 2.8 : 2.78) : wet
          ? (3.2 + 1.17 * b.rank) * (1 + 0.19 * ripple) : 0.85 + 0.28 * b.rank) * (0.62 + fade) * Math.sqrt(power);
        this.mark(ax, ay + 0.04, az, height, body, intensity * 0.87, 5, u, h + 0.04, v);
        this.mark(ax, ay + 0.18, az, 0.17 + 0.05 * ripple, edge, intensity, 1, u, h + 0.18, v);
        this.mark(ax, ay + 0.26, az, 0.97, body, 0.38 * intensity, 1, u, h + 0.26, v);
        if (crossing && i % 2 === 0) {
          if (!tremor) {
            // Roll behind the leading edge. Use world-space positions and
            // stable angular seeds so neither the grit nor the spray swims.
            const roll = age * 8 + i * 2.4 + b.seed;
            const lag = Math.min(radius, (wet ? 1.35 : 1.95) + 0.83 * Math.cos(roll));
            const px = u - lag * dx, pz = v - lag * dz;
            const lift = 0.72 + 0.42 * Math.sin(roll);
            const size = (0.75 + 0.28 * b.rank + 0.35 * ripple) * (0.6 + progress);
            const py = this.surface(px, pz) + lift * (wet ? 0.47 * height : size);
            const power = Math.min(1, intensity * 1.65) * Math.min(1, age * 11);
            this.mark(px, py, pz, size * (wet ? 1.38 : 2.05), wet ? steam : ash, (wet ? 0.72 : 0.94) * power,
              4, b.seed % 13 + i, i * 1.76 - age * 2.6, -1);
            if (wet) {
              this.mark(u, py + height * 0.22, v, 0.1, foam, power, 1,
                px, py - height * 0.27, pz);
            } else {
              this.mark(px, py + size * 0.65, pz, 0.16 + 0.09 * lift, amber, power,
                3, roll, i, 0.28 * fade);
            }
          }
          // Stones and water droplets lag the travelling crest.
          const phase = (age * 2.8 + i * 0.618) % 1;
          const arc = phase * (1 - phase);
          const lag = Math.min(radius, 2.43) * phase;
          const px = u - lag * dx, pz = v - lag * dz;
          const py = this.surface(px, pz) + 0.17 + arc * height * (2.8 + ripple);
          const power = intensity * Math.min(1, age * 12) * arc * 4;
          if (tremor && i % 4 === 0) {
            const dustY = py - 0.58 * arc * height;
            this.mark(px, dustY, pz, 0.95 + arc * 2.7, wet ? steam : dust, power * 0.82,
              4, i, 5.3 * i - age * 2, -1);
          }
          if (wet || i % 4) {
            this.mark(px, py, pz, 0.084, wet ? foam : pearl, power * 1.6, 1,
              px - dx * 0.48, py - height * (0.5 - phase) * 0.94, pz - dz * 0.48);
          } else {
            this.mark(px, py, pz, 0.22 + 0.13 * (1 + ripple), amber, power, 3, a + age * 6, i, tremor ? 0.015 : 0.17);
          }
        }
      }
    });
    if (tremor && age >= .12) this.ripple(field, x, z, radius - 1.38, fade, crest);
  }

  private ripple(field: BlastField, x: number, z: number, echo: number, fade: number, crest: Light) {
    field.trace(echo, (aX, aZ, uX, uZ, energy) => {
      const ax=x+aX, az=z+aZ, u=x+uX, v=z+uZ;
      const ay=this.surface(ax,az), h=this.surface(u,v);
      if (Math.abs(ay - h) >= 2.5) return;
      const power = fade * energy * (0.62 + 0.27 * Math.cos(Math.atan2(uZ,uX) * 7 + echo * 0.2));
      this.mark(ax, ay + 0.14, az, 0.16, crest, power, 1, u, h + 0.14, v);
      if (echo > 4)
        this.mark(ax, ay + 0.04, az, Math.min(1.65, (echo - 4) * 0.45), tide, power, 5, u, h + 0.04, v);
    });
  }

  private meteor(c: Carrier, x: number, y: number, z: number) {
    const speed = Math.hypot(c.dx, c.dy, c.dz);
    const length = Math.min(4, 13 / Math.max(0.1, speed));
    const phase = this.time * 2.18 + c.id % 31;
    const distance = Math.hypot(x - this.camera.position.x, y - this.camera.position.y, z - this.camera.position.z);
    const visible = Math.min(1, Math.max(0, (distance - 1.6) / 3));
    this.light(x, y, z, amber, 1.22, 27);
    if (!visible) return;
    // Build up from the cooling end so the opaque crust can eclipse the
    // fire, even when the rider is looking directly along the trajectory.
    for (let i = speed > 0.01 ? 17 : 0; i > 0; i--) {
      const t = i / 18, f = t * length;
      // Fade the wake as it approaches the rider instead of filling the lens.
      const near = Math.max(0, Math.min(1, (distance - f * speed - 1.8) * 0.29));
      if (near === 0) continue;
      const a = 2.4 * i + phase, reach = 0.23 + t * 0.65;
      const u = x - c.dx * f + reach * Math.cos(a);
      const v = z - c.dz * f + reach * Math.sin(a);
      const h = y - c.dy * f + t * (0.95 + 0.46 * Math.sin(2 * a));
      const heat = (1 - t) ** 2;
      const intensity = near * (1 - t);
      this.mark(u, h, v, 1.62 + 0.61 * Math.sin(a) + t * 0.5, fire, intensity * 0.74,
        4, i + phase * 0.36, i * 3.7, heat);
      this.mark(u, h, v, 1.2 + heat, lava, intensity * 0.62);
      const side = 1.32 + 1.85 * t;
      const sx = u + side * Math.sin(a), sy = h + side * Math.cos(a);
      this.mark(sx, sy, v, 0.048 + 0.042 * heat, i % 3 ? amber : pearl, intensity, 1,
        sx - c.dx * 0.26, sy - c.dy * 0.26 + 0.12, v - c.dz * 0.26);
    }
    this.mark(x, y, z, 5.2, lava, 0.57 * visible);
    this.mark(x, y, z, 1.61, amber, visible, 3, phase, c.id % 23, 1);
  }

  shoreline(x:number,z:number,limit:number){
    const wet=(u:number,v:number)=>this.vfx.liquidAt(this.planes,u,v);
    const edge=new Float32Array(48);
    for(let i=0;i<48;i++){
      const a=(i+.5)*TAU/48,dx=Math.cos(a),dz=Math.sin(a);
      for(let r=1;r<=limit && wet(x+dx*r,z+dz*r);r++)edge[i]=r;
    }
    return edge;
  }

  private sheet(x:number,z:number,t:number,alpha:number,scale:number,seed:number,jet:number,shore:Float32Array){
    const root=WATER_HEIGHT;
    const pigment:Light=[seed+jet*3,t,this.climate==='day'?1:.58];
    for(let i=0;i<48;i++){
      const reach=shore[i]!;
      const outer=jet ? 7.65 : 4.2+7.4*t;
      const visible=alpha*Math.min(1,(reach+1-outer*scale)*.52);
      if(visible<=0)continue;
      for(let h=0;h<4;h++)this.mark(x,root,z,jet*192+h*48+i,pigment,visible,-1,t,scale,seed+jet);
    }
  }

  // Share Meteor's water geometry. Fireballs only throw a small outward
  // crown. They cannot generate the secondary jet or the blast field.
  fireCrown(x:number,z:number,age:number,scale:number,seed:number,shore:Float32Array){
    const t=age/(.48*Math.sqrt(scale));
    if(t>0&&t<2 && this.count+192<=LIMIT)
      this.sheet(x,z,t,Math.min(1,t*6,(2-t)*1.4),scale,seed,0,shore);
  }

  // Ballistic spray surrounds the two moving water sheets. Their shared
  // origin is the observed impact, never a second gameplay explosion.
  private waterImpact(b:Burst,x:number,z:number,age:number) {
    const rank=b.rank, scale=.62+.21*rank, speedScale=Math.sqrt(scale), root=WATER_HEIGHT;
    const day=this.climate==='day', seed=(b.seed%173)*.23;
    const spray = day ? spindrift : steam;
    const wet=(u:number,v:number)=>this.vfx.liquidAt(this.planes,u,v);
    if(!wet(x,z))return;
    const delay=.26+.052*rank;
    if(!b.shore){
      b.shore=this.shoreline(x,z,22);
    }
    // A second, smaller impulse marks the cavity closing. One per hit,
    // independent of how many render frames crossed the initial splash.
    if(age>=delay && !b.rebound){
      b.rebound=true;
      this.vfx.sea.strike(x,z,0,wet,.73+.23*rank);
      this.vfx.vent(x,root+.57,z,1.7*scale,true);
    }
    if(age<1.54){
      const radius=.7+age*21.5;
      const field=b.blast??=new BlastField(this.planes,x,z,23);
      const force=Math.max(0,1-age/.95)*scale;
      if(force>0){
        this.environment.front(b,radius,force);
        const layer=this.vfx.pressureFront(x,z,radius,force,field);
        if(layer>=0)this.refract(x,root,z,radius,force*.68,layer);
      }
      this.light(x,root+2,z,age<.28?pearl:foam,(1-age/1.54)*1.64*scale,15+radius*.48);
    }
    for(let jet=0;jet<2;jet++){
      const t=(age-jet*delay)/((jet ? .69 : .48)*speedScale);
      if(t<=0 || t>=2)continue;
      const alpha=Math.min(1,t*5,(2-t)*1.4);
      this.sheet(x,z,t,alpha,scale,seed,jet,b.shore);
    }

    // The fastest spray escapes the lip. Coarse, bright clusters separate
    // into fine droplets and fall back through the drifting mist.
    const count=56+rank*24;
    for(let i=0;i<count;i++){
      const jet=i%3===0;
      const q=(i*.61803399+seed)%1, k=(i*.3817+i*i*.0731)%1;
      const a=i*2.399963+seed,dx=Math.cos(a),dz=Math.sin(a);
      const t=age-(jet?delay:0)-k*.138;
      if(t<=0)continue;
      const speed=speedScale*(jet ? 3.6+k*5.7 : 6.8+10.1*k);
      const rise=speedScale*(jet ? 24+q*15 : 13+q*17);
      const h=t*(rise-17.5*t);
      if(h<=0)continue;
      const r=(jet ? .8 : 2.8)*scale+t*speed;
      const margin=b.shore[Math.floor((a%TAU)*48/TAU)]!+.5-r;
      if(margin<=0)continue;
      const u=x+dx*r,w=z+dz*r;
      const power=Math.min(1,h*.41,t*12,margin*.75);
      const dt=Math.min(t,.012+.026*k);
      const size=(.036+.085*q)*scale;
      const sy=root+h;
      this.mark(u,sy,w,size,steam,power*.87,1,u-speed*dx*dt,
        root+(t-dt)*(rise-17.5*(t-dt)),w-speed*dz*dt);
      if(i%3===1 || jet)this.mark(u,sy,w,(.41+k*1.03)*scale,spray,
        .49*power,4,seed+i,t*.85,-1);
    }
    // Aerated water rolls off the rising lip and hides its intersection
    // with the foam below. The rebound breaks into smaller clouds.
    for(let i=0;i<27;i++){
      const jet=i>=16;
      const a=seed+i*2.4,k=(i*.737)%1;
      const t=age-(jet?delay:0)-k*.13;
      if(t<=0 || t>1.8)continue;
      const r=scale*(jet?1.25+t*2.2:3.5+t*5.6);
      const u=x+Math.cos(a)*r,w=z+Math.sin(a)*r;
      if(!wet(u,w))continue;
      const height=scale*t*(jet ? 10+k*10 : 1.5+k*5.3)/(1+t*.84);
      const fade=Math.min(1,t*6,(1.8-t)*1.3);
      this.mark(u,root+height,w,(1.12+1.32*k+t*.88)*scale,spray,.45*fade,4,i-seed,k+1.2*t,-1);
    }
    // The white boil stays low enough for the darker sheets to read.
    for(let i=0;i<19;i++){
      const t=age-.031*i;
      if(t<0 || t>=2.75)continue;
      const a=i*2.4+seed,dx=Math.cos(a),dz=Math.sin(a);
      const r=scale*(1.6+Math.min(1.1,t)*(4+i%5));
      const u=x+dx*r,w=z+dz*r;
      if(!wet(u,w))continue;
      const fade=Math.min(1,t*4,Math.max(0,2.75-t)*.68);
      this.mark(u,root+.37+t*(1.73+i%4*.53),w,(1.38+t*1.53)*scale,
        spray,.33*fade,4,seed+i*1.7,i-.65*t,-1);
    }
  }

  private ejecta(b: Burst, x: number, z: number, age: number) {
    const fade = 1 - age / 1.5;
    const heat = Math.exp(-3.5 * age);
    const color = b.water ? foam : lava;
    const y = b.y + 0.28, scale = 0.78 + 0.2 * b.rank;
    // A short local white-hot core, never a full-screen exposure kick.
    const flash = Math.max(0, 1 - age / 0.16) ** 2;
    if (flash > 0) {
      this.mark(x, y + 1, z, (10 + 37 * age) * scale, pearl, flash);
      this.mark(x, y + 1, z, (17 + 46 * age) * scale, color, flash * 0.67);
      this.light(x, y + 2, z, pearl, flash * scale * 3.4, 25 * scale);
    }
    if (b.water) {
      if(this.climate!=='cave')this.waterImpact(b,x,z,age);
      return;
    }
    if (b.grounded) this.shock(b, x, z, age);
    else this.light(x, b.y, z, amber, fade, 21);
    // Staggered lobes of incandescent gas roll upward, cooling into ash.
    for (let i = 0; i < 12; i++) {
      const t = age - (i % 4) * 0.045;
      if (t <= 0) continue;
      const a = i * 2.4 + b.seed;
      const r = (i % 3 === 0 ? 0.76 : 1.98) * (1 - Math.exp(-6 * t)) * (1 + 0.41 * t);
      const rise = (i % 3 === 0 ? 9.6 : 3.1) + 0.8 * Math.cos(a);
      const h = y + scale * t * rise / (1 + t * 0.7);
      const warmth = Math.max(0, 1.02 - t * (1.66 + 0.42 * Math.cos(a)));
      const size = scale * (0.51 + Math.min(t * 5.6, 1.48) + t * 0.69);
      this.mark(x + Math.sin(a) * r, h, z + Math.cos(a) * r, size,
        fire, fade * 0.79, 4, i * 2.31, b.seed % 17 - t * 1.85, warmth);
    }
    this.mark(x, y + 0.88, z, 7 + age * 9, color, heat);
    for (let i = 0; i < 32 + b.rank * 12; i++) {
      const a = 2.39996 * i + b.seed;
      const v = scale * (2 + ((17 * i) % 31) * 0.32);
      const dx = Math.cos(a) * v, dz = Math.sin(a) * v;
      const rise = 5 + ((13 * i) % 19) * 0.63;
      const u = x + dx * age, w = z + dz * age;
      const h = y + age * (rise - age * 11);
      if (h < this.surface(u, w)) continue;
      const dt = Math.min(age, 0.21 - 0.052 * (i % 4));
      this.mark(u, h, w, 0.064 + 0.043 * (i % 3), i % 4 ? copper : gold, fade, 1,
        u - dx * dt, h - (rise - 22 * age + 11 * dt) * dt, w - dz * dt);
      this.mark(u, h, w, 0.9, color, fade * 0.62);
      if (i % 3 === 0)
        this.mark(u, h, w, 0.13 + 0.072 * (i % 5), amber, Math.min(1, fade * 2), 3, a + age * 7, i, fade * 0.4);
    }
  }

  private impact(b: Burst, x: number, z: number, age: number) {
    if((b.family===19||b.family===24||b.family===23) && age<.85){
      const fade=1-age/.85;
      const mine=b.family===23;
      if(!mine)this.light(x,b.y+1,z,colors[b.family]!,.65*fade,11);
      const summon=b.family===19;
      const life=1-fade;
      for(let i=0;i<18;i++){
        const a=i*2.4+life*(summon?1.2:3.7);
        const r=mine?.85*fade:summon?1.1+life*(i%3+1):.48+4*Math.sin(life*Math.PI);
        const u=x+Math.sin(a)*r,w=z+Math.cos(a)*r;
        const h=this.surface(u,w)+(mine?.17+.64*fade:summon?life*(2+i%6):.61+life*2);
        const hue=mine?ice:i%2?gold:summon?amber:mint;
        this.mark(u,h,w,mine?.19:.46,hue,fade);
        if(!mine){
          const lean=summon?.17:.78;
          this.mark(u,h,w,.1,hue,fade*.76,1,u-lean*Math.cos(a),h-(summon?.92:.22),w+lean*Math.sin(a));
        }
      }
    }
    if (b.family === 9) this.ejecta(b, x, z, age);
    if (b.family === 15) this.shock(b, x, z, age);
    const power = Math.max(0, 1 - age * 2.4);
    if (power > 0) this.mark(x, b.y + 0.35, z, 2 + age * 7, b.water ? ice : colors[b.family]!, power * 0.68);
  }

  // Place short strokes at the edge of the viewer's frustum or around a
  // visible world actor. A radial line through the eye would project to a dot.
  private stroke(local:boolean,u:number,v:number,endU:number,endV:number,
      width:number,hue:Light,alpha:number) {
    if(alpha<=.002)return;
    const p=this.center,c=this.auraOrigin;
    if(local)p.set(u,v,.82).unproject(this.camera);
    else p.set(c.x+u*1.9,c.y+v*1.65,c.z+1.4*Math.sin(2*u+v));
    const x=p.x,y=p.y,z=p.z;
    const w=width*(local?p.distanceTo(this.camera.position):4);
    if(local)p.set(endU,endV,.82).unproject(this.camera);
    else p.set(c.x+endU*1.9,c.y+endV*1.65,c.z+1.4*Math.sin(2*endU+endV));
    this.mark(x,y,z,w,hue,alpha,1,p.x,p.y,p.z);
  }

  private aura(c: Carrier, x: number, y: number, z: number, local: boolean) {
    const f=c.family;
    if(f<3 || f===7 || f===9 || f>=13 || (f===11 && !local))return;
    // Use the interpolated copy on the viewer's side of the world seam.
    if(!local)this.auraOrigin.set(x,y,z);
    const age=this.time-c.since,rank=c.rank??1,color=colors[f]!;
    const flare=Math.exp(-age*4.7);
    const power=(.28+.57*flare)*(local?.56:1);
    if(f===6 || f===8){
      this.ward(c,x,y,z);
      const mirror=f===8;
      // A glass rim catches light in passing. Rebound has two returning
      // highlights travelling in opposite directions instead of a solid disc.
      for(let k=0;k<2;k++){
        const drift=(mirror?.92:.39)*age*(k?-1:1);
        let u=0,v=0;
        const n=mirror?27:34;
        for(let j=0;j<=n;j++){
          const a=TAU*j/n+drift+k*1.73;
          const glint=Math.pow(.5+.5*Math.cos(a*3-drift*5),3);
          const r=(local?1.02:.86)-.26*flare-.036*k+.038*Math.sin(4*a+age*2+k);
          const nx=r*Math.cos(a),ny=r*Math.sin(a);
          if(j){
            const light=power*(mirror?glint*1.27:.26+glint);
            this.stroke(local,u,v,nx,ny,k?.033:.008,k?color:mirror?pearl:frost,light*(k?.45:1));
          }
          u=nx;v=ny;
        }
      }
    }else if(f===5){
      // Growing tendrils rise from below, with a wave of warmth following
      // them. The native holder sets the lifetime, even at full health.
      for(let i=0;i<25;i++){
        const t=(age*.86+i*.618034)%1,a=i*1.71+t*5.2;
        const u=(i%2?1:-1)*(.56+.38*Math.cos(i*7)**2+.09*Math.sin(a));
        const v=-1.12+1.98*t,glow=Math.sin(t*Math.PI)*(.21+.4*flare);
        this.stroke(local,u,v,u+.035*Math.cos(a),v+.112,.009,i%3?mint:pearl,glow);
        this.stroke(local,u,v,u+.023*Math.cos(a),v+.077,.049,mint,glow*.38);
      }
      this.light(x,y+.42,z,mint,.18+.43*flare,9);
    }else if(f===11 || f===12){
      // Do not draw a silhouette on anyone using invisibility or derive
      // targets from Beyond Sight. Visibility belongs to the native player.
      const sight=f===12;
      for(let side=-1;side<=1;side+=2){
        let u=0,v=0;
        for(let i=0;i<=23;i++){
          const t=i/23,swirl=age*1.42+side*2+t*8;
          const nx=side*((sight?.63:.89)+.31*Math.cos(Math.PI*t-.5*Math.PI)
            *(sight?1:.21)+.041*Math.sin(swirl)-.32*flare);
          const ny=t*2-1;
          const glint=Math.sin(t*Math.PI)*(.5+.5*Math.cos(swirl))**2;
          if(i)this.stroke(local,u,v,nx,ny,sight?.026:.013,sight?mint:ice,power*glint);
          if(i && sight)this.stroke(local,u,v,nx,ny,.006,pearl,power*glint);
          u=nx;v=ny;
        }
      }
      if(!sight && !this.lens.w){
        const p=this.center.set(.92*Math.cos(age*1.22),.93*Math.sin(age*1.22),.82).unproject(this.camera);
        this.refract(p.x,p.y,p.z,.16);
      }
    } else if(f===3){
      if(local){
        const speed=Math.min(1,Math.hypot(c.dx,c.dy,c.dz)/4);
        for(let i=0;i<28;i++){
          const t=(age*(1.1+.76*speed)+i*.618034)%1;
          const a=i*2.4+.11*Math.sin(age*1.3+i);
          const r=.49+.69*t*t, reach=r+.04+(.12+.19*speed)*t;
          const u=Math.cos(a),v=Math.sin(a),alpha=(.11+.18*speed)*Math.sin(t*Math.PI);
          this.stroke(true,u*r,v*r,u*reach,v*reach,.005,i%4?frost:pearl,alpha);
          if(!(i%3))this.stroke(true,u*r,v*r,u*reach,v*reach,.021,ice,alpha*.37);
        }
      }else{
        for(let i=0;i<14;i++){
          const a=i*2.4,u=x+Math.cos(a),v=y+Math.sin(a);
          const trail=.6+.47*Math.sin(i+age*6);
          this.mark(u,v,z,.057,ice,.39,1,u-c.dx*trail,v-c.dy*trail,z-c.dz*trail);
        }
      }
    }else if(f===4){
      const fade=Math.max(0,1-age/1.06);
      if(!fade)return;
      const shape=rank===1?gold:rank===2?mint:amber;
      for(let side=-1;side<=1;side+=2){
        const wing=Math.sin(age*(rank===1?24:rank===2?7:10));
        for(let i=0;i<19;i++){
          const t=i/19,a=3.4*t+age*3;
          const u=side*(.45+t*.53+.1*Math.cos(a)),v=.5*Math.sin(a)+t*.36*wing;
          this.stroke(local,u,v,u+.09*side,v+.24*wing*(1-t),.015,i%4?shape:pearl,fade*.41);
        }
      }
    }else if(f===10){
      const t=Math.min(1,age/.39);
      if(t===1)return;
      for(let i=0;i<33;i++){
        const a=i*2.4+t*.47,r=.34+.59*t+.17*Math.cos(i*1.26);
        const u=r*Math.cos(a),v=r*Math.sin(a);
        this.stroke(local,u,v,(r+.24)*Math.cos(a+.16),(r+.24)*Math.sin(a+.16),
          i%3?.016:.033,i%4?violet:pearl,.54*Math.sin(Math.PI*t));
      }
    }
    if(f===3 && c.dx*c.dx+c.dz*c.dz>.0001 && y-this.surface(x,z)<3.7){
      const cycle=Math.floor(age*8);
      if(this.dt && cycle!==c.cycle){
        const u=x-2*c.dx,w=z-2*c.dz;
        this.vfx.debrisContact(this.planes,u,this.surface(u,w),w,.79,this.vfx.liquidAt(this.planes,u,w));
        c.cycle=cycle;
      }
    }
    if(!local && f!==5)this.light(x,y,z,color,.5*power,8);
  }

  private field(c: Carrier, x: number, y: number, z: number) {
    const f = c.family,
      age = this.time - c.since,
      color = colors[f]!;
    if (f === 9) return;
    if (f === 15) {
      // Only a live Tremor controller can sustain aftershocks. Let the
      // initial, wind-linked front lead, then wash across the changing ground.
      if (age > 0.62) {
        const t = ((age - 0.62) / 1.18) % 1;
        const cycle = Math.floor((age - .62) / 1.18);
        if (!c.blast || cycle !== c.cycle) {
          c.blast = new BlastField(this.planes, x, z, 26);
          c.cycle = cycle;
        }
        this.ripple(c.blast, x, z, 1 + t * 25, Math.sin(t * Math.PI) * 0.87, frost);
      }
      return;
    }
    const phase = age * 4 + c.id * 1.3;
    if (f === 20) {
      const cycle=Math.floor(age*11);
      this.earth?.sink(this.planes,x,y,z,phase,this.dt,c.cycle!==cycle);
      if(this.dt)c.cycle=cycle;
      // Short independent paths pick up angular speed as they descend.
      // The vortex in earth.sink still owns the physical debris.
      for(let i=0;i<22;i++){
        const t=(age*.79+i*.618034)%1;
        let u=x,h=y,w=z;
        for(let k=0;k<4;k++){
          const v=Math.max(0,t-.039*k),a=i*2.4+v*(2.6+5.2*v);
          const r=(5.3+1.31*Math.sin(i*7))*(1-v)+.25;
          const nx=x+r*Math.sin(a),nz=z+r*Math.cos(a);
          const ny=y+.24+(1-v*v)*(1.3+.73*Math.cos(i*13));
          const alpha=Math.sin(t*Math.PI);
          if(k)this.mark(u,h,w,.12-.023*k,i%4?violet:frost,alpha*(1-k*.23),1,nx,ny,nz);
          else this.mark(nx,ny,nz,.63,pearl,.49*alpha);
          u=nx;h=ny;w=nz;
        }
      }
      this.mark(x,y+.32,z,2.8,violet,.43+.15*Math.sin(phase));
      this.refract(x, y, z, 3 + 0.37 * Math.sin(phase));
    } else if (f === 18 && this.earth) {
      this.earth.vent(c.id,x,z,this.time);
      return;
    } else if (f === 25) {
      const fall=Math.floor(age*14);
      if(c.cycle!==fall){
        c.cycle=fall;
        this.earth?.caveIn(this.planes,x,z,((c.id+fall)*.61803399)%1,age);
      }
      return;
    } else if (f === 16 || f === 17) {
      this.earth?.excavate(this.planes,x,z,this.time,f===17);
      // The controller travels along the native fault. Join its consecutive
      // positions, and only throw material at actual changes of grade.
      if(f===17 && c.dx*c.dx+c.dz*c.dz>.01){
        const u=x-c.dx,w=z-c.dz;
        this.mark(u,this.surface(u,w)+.15,w,.29,[.039,.023,.011],.87,7,x,this.surface(x,z)+.15,z);
      }
      return;
    } else {
      if(f===1 || f===13 || f===14){
        // Inward eddies at impact are independent of any confirmed transfer.
        const strength=Math.max(0,1-age*1.55);
        const radius=f===1?2.3+.72*(c.rank??1):2.4;
        for(let i=0;i<18 && strength>0;i++){
          const t=(age*1.8+i*.38197)%1,angle=i*2.4+t*3.4;
          const r=radius*(1-t*t),u=x+r*Math.sin(angle),w=z+r*Math.cos(angle);
          const h=y+.32+Math.sin(t*Math.PI)*(1+i%4*.34);
          const hue=f===1?(i%3?violet:pearl):f===13?(i%2?gold:violet):i%2?ice:ruby;
          this.mark(u,h,w,.095,hue,strength*Math.sin(t*Math.PI),1,
            x+(r+.31)*Math.sin(angle-.24),h-.12,z+(r+.31)*Math.cos(angle-.24));
        }
        if(strength)this.light(x,y+1,z,color,.55*strength,10);
        return;
      }
      if(f!==22 || age>.42)return;
      this.decoy(x,y,z,age);
    }
    if (f===20)this.light(x,y+1,z,color,.51+.14*Math.cos(phase),12);
  }

  private decoy(x:number,y:number,z:number,age:number){
    const t=age/.42;
    for(let i=0;i<11;i++){
      const a=i*2.4+t*3,r=1.42*(1-t)+.2;
      this.mark(x+r*Math.cos(a),y+Math.sin(a*2)*r,z+r*Math.sin(a),.36,pearl,(1-t)*.79);
    }
  }

  private draw(c: Carrier, x: number, y: number, z: number, local: boolean) {
    const f = c.family,
      color = colors[f]!;
    // The holder is often the only published event for Fool's Mana.
    // A private casting glint fades without marking the decoy for rivals.
    if(f===22 && c.phase===3 && local){
      const t=(this.time-c.since)/.42;
      if(t<1)for(let i=0;i<16;i++){
        const a=i*2.4+t*1.6,r=1-t*.52;
        this.stroke(true,r*Math.cos(a),r*Math.sin(a),r*.89*Math.cos(a),r*.89*Math.sin(a),
          .013,pearl,.43*(1-t*t));
      }
      return;
    }
    if (c.phase === 3) return this.aura(c, x, y, z, local);
    if (f===22 && !local)return;
    if (c.phase === 2) return this.field(c, x, y, z);
    if (f === 9) return this.meteor(c, x, y, z);
    const speed = Math.hypot(c.dx, c.dy, c.dz);
    if(f===13 || f===1 || f===14){
      // Follow the shot, including misses. Only bonds() can draw a return path.
      for(let side=-1;side<=1;side+=2){
        let u=x,h=y,w=z;
        for(let k=1;k<=12;k++){
          const t=k/12,a=t*9+c.id+this.time*10;
          const back=t*Math.min(2.5,7/Math.max(.01,speed)),r=Math.sin(Math.PI*t)*.53*side;
          const nx=x-c.dx*back+r*Math.cos(a),ny=y-c.dy*back+r*Math.sin(a),nz=z-c.dz*back;
          const hue=side>0?color:f===13?gold:f===1?pearl:ice;
          this.mark(u,h,w,.18-.12*t,hue,.87*(1-t*t),1,nx,ny,nz);
          u=nx;h=ny;w=nz;
        }
      }
      this.light(x,y,z,color,.6,12);
      this.mark(x,y,z,1.75,color,.62);
      this.mark(x,y,z,.74,pearl,.84);
      return;
    }
    if(f===23){
      const t=this.time-c.since;
      // Fold the facets around the travelling mine, never the buried one.
      for(let i=0;i<6;i++){
        const a=i*TAU/6+t*5,r=.69+.14*Math.sin(t*13);
        const u=x+r*Math.cos(a),w=z+r*Math.sin(a);
        this.mark(u,y,w,.064,ice,.91,1,x,y+.82,z);
        this.mark(u,y,w,.058,pearl,.76,1,x,y-.82,z);
      }
    }
    const length = Math.min(2.5, 6 / Math.max(0.01, speed));
    if (f !== 0) this.light(x, y, z, color, 0.61, 14);
    this.mark(x, y, z, 1.65, color, 0.56);
    const n = f === 0 ? 9 : 12;
    for (let i = 1; i <= n; i++) {
      const t = i / n,
        a = t * 9 + this.time * 9 + c.id;
      const r = (f === 0 ? 0.42 : f === 23 ? 0.69 : 0.28) * Math.sin(t * Math.PI);
      const u = x - c.dx * t * length + r * Math.cos(a),
        v = z - c.dz * t * length + r * Math.sin(a);
      const h = y - c.dy * t * length + r * Math.sin(a * 2) + (f === 18 || f === 0 ? t * t * 0.66 : 0);
      if (f === 19 || f === 24) {
        // Summon casts leave a hot, forked wake. Alliance interlaces.
        const weave=f===19?t*.89:.63*Math.sin(a);
        for(let side=-1;side<=1;side+=2){
          const reach=side*weave;
          this.mark(u+reach,h,v,.31,side===1?gold:f===19?amber:mint,1-t);
          this.mark(u+reach,h,v,.11,color,(1-t)*.67,1,u+reach-c.dx*.18,h-c.dy*.18,v-c.dz*.18);
        }
      } else if (f === 23) {
        this.mark(u, h, v, 0.56, i % 2 ? gold : color, 1 - t, i % 3 === 0 ? 2 : 0);
      } else if (f !== 7) {
        this.mark(u, h, v, f === 0 ? 1.04 : 0.65, i % 3 || f !== 0 ? color : gold, (1 - t) * 0.64);
      }
    }
  }
}
