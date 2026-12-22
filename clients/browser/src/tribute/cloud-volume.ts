import { DataTexture, LinearFilter, LinearMipmapLinearFilter, RepeatWrapping } from 'three';

// A single periodic field for the broad cloud mass, rolled edges, small
// billows and high ice. The vertical density profile is evaluated in flight.
const SIZE=1024;
let field: Uint8Array | undefined;

export function cloudPixels() {
  const values=new Float32Array(SIZE*SIZE);
  const packed=new Uint8ClampedArray(SIZE*SIZE*4);
  let seed=7827643;
  for (let i=0;i<values.length;i++) {
    seed=(Math.imul(1664525,seed)+1013904223)>>>0;
    values[i]=seed/4294967296;
  }
  function noise(x: number,y: number,period: number): number {
    x*=period; y*=period;
    const u=Math.floor(x), v=Math.floor(y), mask=period-1;
    const a=u&mask,b=(u+1)&mask,c=(v&mask)*SIZE,d=((v+1)&mask)*SIZE;
    const fx=x-u,fy=y-v,s=fx*fx*(3-2*fx),t=fy*fy*(3-2*fy);
    return (1-t)*(values[c+a]!*(1-s)+s*values[c+b]!)+t*(values[d+a]!*(1-s)+s*values[d+b]!);
  }
  for(let j=0;j<SIZE;j++) for(let i=0;i<SIZE;i++) {
    const u=i/SIZE,v=j/SIZE,at=4*(i+j*SIZE);
    const x=u+.03*noise(v,u,16)+.003*noise(u,v,128);
    const y=v+.024*noise(u,v,16)+.002*noise(v,u,128);
    const wide=noise(x,y,8), bank=noise(y,x,16), puff=noise(x,y,32), curl=noise(y,x,64);
    const small=noise(x,y,128), fine=noise(y,x,256), grain=noise(u,v,512);
    const billow=1-Math.abs(2*curl-1);
    packed[at]=255*(.31*wide+.26*bank+.20*puff+.11*billow+.063*small+.037*fine+.02*grain);
    packed[at+1]=255*(.44*curl+.27*puff+.16*small+.09*fine+.04*grain);
    packed[at+2]=255*(.47*small+.29*fine+.14*grain+.10*values[i+j*SIZE]!);
    packed[at+3]=255*(.34*bank+.26*curl+.19*small+.12*fine+.09*grain);
  }
  return new Uint8Array(packed.buffer);
}

export function cloudVolume(prepared?: Uint8Array) {
  const map=new DataTexture(field ??= prepared ?? cloudPixels(), SIZE, SIZE);
  map.wrapS=map.wrapT=RepeatWrapping;
  map.minFilter=LinearMipmapLinearFilter;
  map.magFilter=LinearFilter;
  map.generateMipmaps=map.needsUpdate=true;
  return map;
}

// Project the low bank into world space once per terrain vertex. Crossing
// the torus adds a whole UV period to both the sky and its shadows.
export const cloudProjection=`
  uniform sampler2D weather;
  uniform vec2 cloudTravel;
  // Slowly advected, periodic storm cells shared by the sky and its
  // projected shadows. No random changes between camera or reflection passes.
  float squall(vec2 uv) {
    vec2 p=uv*6.2831853;
    return smoothstep(.04,.92,.56*sin(p.x*3.+p.y*2.)+.44*cos(p.y*4.-p.x));
  }
  vec2 cloudBase(vec3 d,vec2 location) {
    float h=max(0.,d.y);
    return .121*d.xz*inversesqrt(h*h+.042)-cloudTravel+vec2(-.014,-.201)+location/1024.;
  }
`;

// Vertex footprint at light-map scale. Land and water sample the same
// bank and penumbra, including the moonlit variants.
export const cloudShadow=`
  ${cloudProjection}
  uniform float cloudDensity;
  float bankShadow(vec3 light,vec2 p) {
    vec2 uv=cloudBase(light,p);
    vec4 mass=textureLod(weather,uv,3.);
    float broad=textureLod(weather,uv,5.).r+.16*squall(uv);
    return smoothstep(.584,.767,mix(mass.r,broad,.28)+.145*cloudDensity+.064*(mass.g-.5));
  }
`;

export const cloudGlsl=`
  ${cloudProjection}
  uniform vec2 skyOrigin;
  // A curved layer keeps grazing rays finite. Integrate front to back, with
  // a lightward density sample for each occupied segment of the ray.
  vec3 atmosphere(vec3 d,vec3 sky,float alignment,float disc) {
    float h=max(0.,d.y);
    float day=1.-max(moonCrescent,fireNight);
    float sunward=max(alignment,0.);
    float gold=pow(sunward,7.);
    float lowSun=1.-smoothstep(.15,.53,sunDir.y);
    float glow=pow(sunward,62.);
    if(day>.5){
      float air=exp(-h*6.);
      vec3 blue=mix(vec3(.07,.278,.458),vec3(.565,.715,.805),exp(-h*2.53));
      vec3 dust=mix(vec3(.98,.78,.603),vec3(1.,.617,.29),gold*lowSun);
      sky=mix(sky,mix(blue,dust,air),.89*smoothstep(-.15,.014,d.y));
      sky+=vec3(.31,.122,.028)*gold+vec3(.66,.315,.064)*glow;
      sky+=vec3(.55,.51,.29)*pow(sunward,530.);
      sky=mix(sky,vec3(1.8,1.59,1.21),disc);
    }
    if(d.y<.001 || cloudDensity<=0.) return sky;
    vec2 slope=d.xz*inversesqrt(h*h+.042);
    vec2 high=slope*vec2(.062,.176)-cloudTravel*vec2(.5,1.5);
    vec4 ice=texture2D(weather,high);
    float veil=smoothstep(.45,.76,ice.a+.068*(ice.b-.5));
    vec3 highColor=mix(cloudTint,vec3(1.,.833,.671),day*lowSun);
    sky=mix(sky,highColor,veil*smoothstep(.025,.23,h)*(.14+.28*day));

    vec2 base=cloudBase(d,skyOrigin);
    float storm=squall(base);
    // Deepen towers above wet cells. March through a wind-sheared
    // profile with a flat base and a softer, spreading cap.
    vec2 path=(.0048+.0041*storm)*slope;
    vec2 dx=dFdx(base),dy=dFdy(base);
    vec2 beam=sunDir.xz*.011;
    vec3 shadow=mix(cloudTint*.48,vec3(.372,.426,.514),day);
    vec3 amber=mix(sunColor*.36,vec3(1.13,.751,.457),day);
    vec3 scattering=vec3(0.);
    float transmittance=1.;
    float cutoff=.63-.145*cloudDensity;
    float opticalDepth=(.71+.23*storm)/(h+.52);
    cutoff-=.045*storm;
    vec2 stormPhase=base*6.2831853;
    float pulse=sin(.32*time+sin(stormPhase.x*2.)+cos(stormPhase.y*3.));
    float sheet=storm*smoothstep(.984,1.,pulse)*(1.-day*.88);
    vec4 curl=textureGrad(weather,base*3.+cloudTravel*.5,dx*3.,dy*3.);
    base+=.0025*(curl.gb-.5);
    for(int i=0;i<10;i++){
      float t=(float(i)+.5)/10.;
      vec2 p=base+path*t+storm*t*t*vec2(.0031,-.0024);
      vec4 air=textureGrad(weather,p,dx,dy);
      float boundary=.16*pow(abs(t-.37)*1.59,2.);
      float detail=.095*(air.g-.5)+.056*(air.b-.5)+.062*(curl.b-.5);
      boundary-=storm*.039*smoothstep(.31,.89,t);
      float density=smoothstep(-.049,.144,air.r+detail-cutoff-boundary);
      if(density<.003) continue;
      vec4 front=textureGrad(weather,p+beam*(1.-.49*t),dx,dy);
      float shade=max(0.,front.r+.12*(front.g-.5)-cutoff+.064-.115*t);
      float direct=exp(-9.4*shade-1.24*density);
      float absorbed=1.-exp(-density*opticalDepth);
      float rim=pow(1.-density,2.)*(.21+.82*gold);
      vec3 ambient=shadow*(.69+.56*t+.12*air.g)+vec3(.137,.082,.052)*day*gold;
      vec3 key=mix(amber,vec3(1.,.963,.904),day*(1.-lowSun));
      vec3 lit=ambient+key*(direct*(.73+.48*gold)+.53*rim+.38*glow);
      // Re-scattered skylight carries a cool rim into the shadowed side.
      lit*=1.-storm*density*.26;
      lit+=vec3(.23,.37,.65)*rim*(.16+.41*moonCrescent)*direct;
      lit+=vec3(.24,.35,.59)*sheet*density*(1.-abs(t-.46));
      scattering+=transmittance*absorbed*lit;
      transmittance*=1.-absorbed;
    }
    float horizon=smoothstep(.008,.136,h);
    // Wind-streaked rain shafts below the cloud base, masked by
    // integrated optical thickness. Do not lay rain over clear sky.
    float shaft=storm*(1.-transmittance)*(1.-smoothstep(.031,.24,h));
    vec3 result=mix(sky,sky*transmittance+scattering,horizon*mix(.58,.965,day));
    if(shaft>.008) {
      vec2 falling=base*vec2(5.,2.)+vec2(.19,-.63)*h;
      vec4 streak=textureGrad(weather,falling,dx*vec2(5.,2.),dy*vec2(5.,2.));
      float rain=horizon*shaft*(.21+.54*streak.g);
      result=mix(result,mix(vec3(.082,.117,.19),vec3(.369,.424,.48),day),rain);
    }
    return result;
  }
`;
