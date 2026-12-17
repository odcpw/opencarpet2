import * as THREE from 'three';
import type { BiomeKind } from './atmosphere';
import type { LivingVisibility } from './living-visibility';
import { WATER_HEIGHT } from './world-lighting';

// A ray through the air can end on a leaf, the water, a building or infinity.
// Keep four intervals along *each* ray instead of blurring a depth-clipped
// fog image. Full-resolution depth chooses how much of each interval to use.
const ends = [0, 9, 23, 46, 80] as const;
const lengths = ends.slice(1).map((end, i) => end - ends[i]!);
const slices = `
  const vec4 start = vec4(${ends.slice(0,4).map(n=>n+'.').join(',')});
  const vec4 span = vec4(${lengths.map(n=>n+'.').join(',')});
`;

const volumeFragment = `
  precision highp float;
  uniform highp sampler2DShadow lightDepth;
  uniform mat4 lensInverse, eyeToLight;
  in vec2 ndc;
  out vec4 extinction;
  ${slices}

  float shade(vec3 q) {
    float border = max(abs(q.x-.5), abs(q.y-.5));
    float fade = 1. - smoothstep(.33,.497,border);
    return (1. - texture(lightDepth,q)) * fade;
  }

  void main() {
    vec3 dir = normalize((lensInverse * vec4(ndc,0.,1.)).xyz);
    // The light projection is orthographic. Transform origin and direction
    // just once, then walk the cached map in texture space.
    vec3 origin = eyeToLight[3].xyz*.5 + vec3(.5,.5,.49982);
    vec3 stepUV = mat3(eyeToLight)*dir*.5;
    // Stratify the samples, varying the phase across neighbouring rays.
    // Keep it fixed over time so a resting carpet never flickers.
    float phase = fract(52.982 * fract(dot(gl_FragCoord.xy,vec2(.06711,.00584))));
    vec4 shadow = vec4(0.);
    for (int i=0; i<7; ++i) {
      vec4 d = start + span*((float(i)+phase)/7.);
      shadow += vec4(shade(origin+stepUV*d.r),shade(origin+stepUV*d.g),
                     shade(origin+stepUV*d.b),shade(origin+stepUV*d.a));
    }
    extinction = shadow/7.;
  }
`;

interface CaveAir {
  light: THREE.DataTexture;
  drift: THREE.DataTexture;
}

// Integrate the irradiance of the lava and its hot banks along the ray.
// One value per interval lets a sprite in front of a plume occlude just the
// part behind it. All three colour channels use the same scattering field.
const caveFragment=/* glsl */`
  precision highp float;
  uniform sampler2D energy, drift;
  uniform mat4 lensInverse, cameraWorld;
  uniform float seconds;
  in vec2 ndc;
  out vec4 heat;
  ${slices}

  float ash(vec3 p) {
    float power=textureLod(energy,p.xz/1024.+.5/256.,0.).b;
    float altitude=1.-smoothstep(3.,30.,p.y);
    vec2 wind=vec2(.61,-1.13)*seconds;
    vec2 uv=vec2(p.x+.375*p.z,p.y-.25*p.x+.625*p.z);
    vec3 plume=textureLod(drift,(uv+wind)/38.,.7).rgb;
    float filament=textureLod(drift,(uv+wind*.83)/12.+.06*plume.gb,1.65).g;
    return power*altitude*(.21+.49*plume.b+.26*filament);
  }

  void main(){
    vec3 dir=mat3(cameraWorld)*normalize((lensInverse*vec4(ndc,0.,1.)).xyz);
    vec3 eye=cameraWorld[3].xyz;
    vec4 sum=vec4(0.);
    for(int i=0;i<5;i++){
      vec4 d=start+span*((float(i)+.5)/5.);
      sum+=vec4(ash(eye+d.x*dir),ash(eye+d.y*dir),ash(eye+d.z*dir),ash(eye+d.w*dir));
    }
    heat=sum*.2;
  }
`;

// The lava is transparent and has no depth write. Intersect the same
// horizontal plane as the liquid shader before weighting the intervals.
export const caveAirGlsl=/* glsl */`
  uniform sampler2D airShade;
  uniform vec4 airUp;
  ${slices}
  vec2 throughAsh(vec2 uv,out float warmth) {
    vec2 loc=(uv-depthRect.xy)/depthRect.zw;
    warmth=0.;
    if(any(lessThan(loc,vec2(0.)))||any(greaterThan(loc,vec2(1.)))) return uv;
    vec3 p=eyePoint(uv,textureLod(worldDepth,uv,0.).r);
    float len=max(.001,length(p));
    float dy=dot(airUp.xyz,p)/len;
    float path=min(80.,len);
    if(dy<-.001 && airUp.w>${WATER_HEIGHT})path=min(path,(airUp.w-${WATER_HEIGHT})/-dy);
    vec4 distanceInAir=clamp(vec4(path)-start,vec4(0.),span);
    vec4 weight=distanceInAir*vec4(.011,.012,.009,.005);
    vec4 light=textureLod(airShade,loc,0.);
    warmth=dot(light,weight)*smoothstep(.5,12.,path);
    if(warmth<.003)return uv;
    // Refract along the angular gradient of the heated air. Both taps use
    // the centre ray's endpoint, so depth edges don't bend silhouettes.
    vec2 texel=1./vec2(textureSize(airShade,0));
    vec2 slope=vec2(dot(weight,textureLod(airShade,loc+vec2(texel.x,0.),0.)-light),
                    dot(weight,textureLod(airShade,loc+vec2(0.,texel.y),0.)-light));
    vec2 bend=clamp(slope*28.,vec2(-.24),vec2(.24))*texel;
    return depthRect.xy+depthRect.zw*clamp(loc+bend,vec2(0.),vec2(1.));
  }
`;

// In-scattering and out-scattering are evaluated in the same display space
// as the terrain's far haze. The two terms have different angular profiles.
const optics = {
  day:        { ambient:[.28,.377,.483], direct:[.58,.368,.162], density:.00415 },
  night:      { ambient:[.064,.108,.175], direct:[.131,.206,.304], density:.0049 },
  fire_night: { ambient:[.146,.052,.048], direct:[.318,.111,.046], density:.0057 },
};

export class LivingAir {
  private readonly target = new THREE.WebGLRenderTarget(1,1,{depthBuffer:false});
  private readonly view = new THREE.Camera();
  private readonly screen: THREE.Mesh<THREE.PlaneGeometry,THREE.RawShaderMaterial>;
  readonly uniforms = {
    airShade: { value:this.target.texture },
    airUp: { value:new THREE.Vector4() },
    airSun: { value:new THREE.Vector3() },
    airFill: { value:new THREE.Vector3() },
    airDirect: { value:new THREE.Vector3() },
    airDensity: { value:0 },
  };
  private readonly visibility: LivingVisibility;
  private readonly thermal?: {
    energy:{value:THREE.DataTexture}, drift:{value:THREE.DataTexture},
    cameraWorld:{value:THREE.Matrix4}, seconds:{value:number},
  };
  constructor(visibility: LivingVisibility,cave?:CaveAir) {
    this.visibility=visibility;
    if(cave)this.thermal={
      energy:{value:cave.light},drift:{value:cave.drift},
      cameraWorld:{value:new THREE.Matrix4()},seconds:{value:0},
    };
    const {lightDepth,eyeToLight,lensInverse}=visibility.uniforms;
    this.screen = new THREE.Mesh(new THREE.PlaneGeometry(2,2),new THREE.RawShaderMaterial({
      glslVersion: THREE.GLSL3, depthTest:false, depthWrite:false,
      uniforms:this.thermal?{...this.thermal,lensInverse}:{lightDepth,eyeToLight,lensInverse},
      vertexShader:`precision highp float;
        in vec3 position;
        out vec2 ndc;
        void main() { ndc=position.xy; gl_Position=vec4(ndc,0.,1.); }`,
      fragmentShader:this.thermal?caveFragment:volumeFragment,
    }));
    this.screen.frustumCulled=false;
  }

  update(renderer: THREE.WebGLRenderer, camera: THREE.PerspectiveCamera, sun: THREE.Vector3,
    biome: BiomeKind, width:number, height:number, ultra:boolean,seconds=0) {
    const u=this.uniforms;
    u.airDensity.value=0;
    const e=camera.matrixWorld.elements;
    u.airUp.value.set(e[1]!,e[5]!,e[9]!,camera.position.y);
    if (biome==='cave') {
      if(!this.thermal)return;
      this.thermal.seconds.value=seconds;
      this.thermal.cameraWorld.value.copy(camera.matrixWorld);
    } else {
      if(this.thermal || !this.visibility.uniforms.shadowStrength.value)return;
      const o=optics[biome];
      u.airSun.value.copy(sun).transformDirection(camera.matrixWorldInverse);
      u.airFill.value.fromArray(o.ambient);
      u.airDirect.value.fromArray(o.direct);
    }

    const pitch=ultra ? 4 : 6;
    this.target.setSize(Math.ceil(width/pitch),Math.ceil(height/pitch));
    const old=renderer.getRenderTarget();
    try {
      renderer.setRenderTarget(this.target);
      renderer.render(this.screen,this.view);
      if(biome!=='cave')u.airDensity.value=optics[biome].density;
    } finally { renderer.setRenderTarget(old); }
  }

  dispose() {
    this.target.dispose();
    this.screen.geometry.dispose();
    this.screen.material.dispose();
  }
}

export const airGlsl=`
  uniform sampler2D airShade;
  uniform vec4 airUp;
  uniform vec3 airSun, airFill, airDirect;
  uniform float airDensity;
  ${slices}
  vec3 aerial(vec2 uv,vec3 eye,vec3 color) {
    if(airDensity<=0.) return color;
    float len=max(length(eye),.0001);
    vec3 ray=eye/len;
    float rising=dot(ray,airUp.xyz);
    float path=min(len,${ends[4]}.);
    // The sea is transparent in the depth pass. Do not integrate through
    // the sea floor or through the reflected landscape below the water.
    if (rising<-.0001 && airUp.w>${WATER_HEIGHT}) {
      path=min(path,(airUp.w-${WATER_HEIGHT})/-rising);
    }
    // Closed-form integral of exp(-height/H). Integrating from the lower
    // endpoint keeps both exponentials bounded even in a vertical dive.
    float dy=rising*path;
    float x=max(.001,abs(dy)/31.);
    float mass=exp(-max(0.,airUp.w+min(0.,dy))/31.)*((1.-exp(-x))/x);
    float opacity=1.-exp(-airDensity*path*mass);
    vec4 lengths=clamp(vec4(path)-start,vec4(0.),span);
    vec4 shade=textureLod(airShade,(uv-depthRect.xy)/depthRect.zw,0.);
    float lit=1.-dot(shade,lengths)/max(.001,path);
    // Henyey-Greenstein, g=.64. A narrow warm lobe toward the key and
    // a broad ambient component from light scattered by the whole sky.
    float mu=dot(ray,airSun);
    float inv=inversesqrt(max(.12,1.4096-1.28*mu));
    float phase=.5904*inv*inv*inv;
    vec3 light=airFill+airDirect*(lit*(.55+.190*phase));
    // Limit forward glare on a bright background so a backlit ridge
    // retains its silhouette against the sun.
    float bright=smoothstep(.43,1.,max(color.r,max(color.g,color.b)));
    return mix(color,light,opacity*(1.-.67*bright));
  }
`;
