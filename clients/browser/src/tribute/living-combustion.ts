import type { WorldSprite } from '../original-world-data';

// Authored hearths own their source. Unrelated spell animations can also
// publish 41/54, so sampling the texture number alone would set them alight.
export function standingFire(s: WorldSprite): boolean {
  return (s.renderParameter===41 && s.baseTmap===54 && s.source===s.entity) ||
    (s.renderParameter>=228 && s.renderParameter<=235 && s.baseTmap===77);
}

export function explosion(s: WorldSprite): boolean {
  return s.renderParameter===7 && s.baseTmap===38;
}

// The eight expanding checkpoint frames have a different bank and pixel
// mode from the much denser column of overlapping village smoke sprites.
export function checkpointSmoke(s: WorldSprite): boolean {
  return s.baseTmap===57 && s.renderParameter>=67 && s.renderParameter<=74;
}

// Single-pass, premultiplied radiance within the native sprite extent.
// All three materials share the same small periodic field as the particles.
export const combustionGlsl=`
  uniform sampler2D billows;
  vec3 incandescence(float heat) {
    vec3 orange=mix(vec3(.65,.087,.004),vec3(1.36,.38,.026),smoothstep(.04,.47,heat));
    vec3 hot=mix(vec3(1.59,.62,.043),vec3(1.81,1.49,.83),smoothstep(.6,.98,heat));
    return mix(orange,hot,smoothstep(.39,.65,heat));
  }
  float turbulence(vec2 p) { return texture2D(billows,p).r-.5; }

  vec4 hearth(vec2 uv,float seed,float time) {
    vec2 p=vec2(2.*uv.x-1.,1.-uv.y);
    float t=time*(.38+.09*seed);
    vec2 flow=vec2(.29*p.x,.38*p.y-t)+seed;
    float wave=turbulence(flow*.61);
    float curl=turbulence(flow+vec2(wave*.18,-.17*t));
    float fine=turbulence(flow*2.76+vec2(.43*curl,.12*t));
    float ember=turbulence(flow*5.59+fine*.23);
    float bend=p.y*(.38*wave+.64*curl+.105*sin(11.*p.y-9.*t+seed*38.));
    float x=p.x+bend;
    float fold=turbulence(vec2(1.47*x+seed,.57*p.y-t+curl*.31));
    float edge=abs(x)+.68*p.y+.21*p.y*p.y;
    float heat=.79-edge+.43*wave+.45*curl+.32*fine+.17*ember+.56*fold;
    float fork=.23-abs(abs(x)-.44)-.37*p.y+curl*.59+fine*.37-fold*.31;
    heat=max(heat,fork);
    float shape=(1.-smoothstep(.77,1.,abs(p.x)))*(1.-smoothstep(.8,1.,p.y))*smoothstep(0.,.079+.14*abs(p.x)+.061*fold,p.y);
    float gas=smoothstep(-.021,.097,heat)*shape;
    float halo=exp(-3.1*dot(p-vec2(0.,.32),p-vec2(0.,.32)))*shape;
    vec3 rgb=incandescence(heat*1.36+.24*fold)*gas+vec3(.42,.072,.008)*halo;
    return vec4(rgb,gas+.13*halo*(1.-gas));
  }

  vec4 detonation(vec2 uv,float seed,float age) {
    vec2 p=uv*2.-1.;
    float radius=length(p);
    float shock=.21+.68*(1.-exp(-age*7.));
    vec2 outward=p/(.14+shock);
    float pockets=turbulence(outward*.26+seed);
    float eddies=turbulence(outward*.67+.36*pockets+vec2(age*.37,0.));
    float soot=turbulence(outward*1.52+.28*eddies);
    float surface=radius-.36*pockets-.23*eddies-.18*soot;
    float heat=1.-.93*surface-1.16*age+.32*eddies;
    float light=1.-smoothstep(.17,.9,age);
    float fire=1.-smoothstep(shock*.56,shock+.07,surface);
    float alpha=fire*(1.-smoothstep(.37,1.,age));
    float front=1.-smoothstep(.0,.109,abs(surface-shock));
    float flash=light*light*(.55*front+exp(-2.5*radius*radius));
    vec3 ash=mix(vec3(.082,.067,.061),vec3(.43,.29,.163),.49+pockets);
    vec3 color=mix(ash,incandescence(heat),smoothstep(-.075,.19,heat))*alpha;
    return vec4(color+vec3(1.15,.43,.057)*flash,alpha)*(1.-smoothstep(.79,1.,radius));
  }

  vec4 chimney(vec2 uv,float seed,float time,float phase) {
    vec2 p=uv*2.-1.;
    vec2 drift=.19*p+vec2(seed-.023*time,.062*time);
    float curl=turbulence(drift);
    float rolls=turbulence(drift*2.31+vec2(curl*.36,.07*time));
    float soot=turbulence(drift*5.39+rolls*.27);
    float d=length(p)-.62*curl-.34*rolls-.21*soot;
    float depth=(1.-smoothstep(.02,.91,d))*(1.-smoothstep(.74,.99,length(p)));
    float light=clamp(.37-.21*p.y+.64*rolls+.33*soot,0.,1.);
    vec3 ash=mix(vec3(.061,.072,.098),vec3(.395,.419,.48),light);
    float alpha=depth*(.16+.092*light);
    if(phase>=0.) {
      float cooling=1.-smoothstep(.34,1.12,phase);
      alpha=depth*(.39+.33*light)*(.49+.51*cooling);
      #ifdef CAVE_LIGHTING
        // A warm underside above the lava, cooling as the smoke expands.
        #ifdef LOCAL_LIGHT
          ash+=vec3(.64,.145,.031)*(.3+.7*cooling)*localLight.b*max(0.,.61+p.y);
        #endif
      #endif
    }
    return vec4(ash*alpha,alpha);
  }
`;
