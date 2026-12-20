import { Vector4 } from 'three';
import type { WorldSprite } from '../original-world-data';

// Only the two published water-creature poses receive this material. A
// recycled image number by itself says nothing about the current actor.
export function isBreaker(row: WorldSprite): boolean {
  return row.pixelMode <= 1 && row.selector >= row.baseTmap && row.selector < row.baseTmap+8 &&
    ((row.renderParameter === 291 && row.baseTmap === 311) ||
     (row.renderParameter === 292 && row.baseTmap === 319));
}

// A small, per-draw set of contacts. Keep the largest apparent footprints
// when the horizon is crowded. World coordinates are already wrapped to the
// eye by the sprite pass. No wakes survive a rewind, death or change of map.
const CONTACTS=4;

export class BreakerFoam {
  readonly uniforms={
    breakerCount:{value:0},
    breakers:{value:Array.from({length:CONTACTS},()=>new Vector4())},
  };
  private readonly weights=new Float32Array(CONTACTS);

  begin() { this.uniforms.breakerCount.value=0; }

  place(x:number,z:number,width:number,distance:number) {
    if(distance>=52) return;
    const radius=.76+width*.53;
    const weight=radius/(distance+1);
    const count=this.uniforms.breakerCount;
    let index=count.value;
    if (index===CONTACTS) {
      index=0;
      for(let i=1;i<CONTACTS;i++) if(this.weights[i]!<this.weights[index]!) index=i;
      if(weight<=this.weights[index]!) return;
    } else count.value++;
    this.weights[index]=weight;
    const fade=Math.min(1,(52-distance)/24);
    this.uniforms.breakers.value[index]!.set(x,z,1/radius,fade*Math.min(1,.42+width*.057));
  }
}

// Evaluate the broad contact once per existing swell vertex. Fragment detail
// uses the ocean's own ripples, shore clipping and light.
export const breakerContactGlsl=`
  uniform vec4 breakers[${CONTACTS}];
  uniform int breakerCount;
  varying float churn;
  float surfaceContact(vec2 point) {
    float amount=0.;
    for(int i=0;i<${CONTACTS};i++) {
      if(i>=breakerCount) break;
      vec4 contact=breakers[i];
      vec2 d=(point-contact.xy)*contact.z;
      amount=max(amount,contact.w*(1.-smoothstep(.06,1.22,dot(d,d))));
    }
    return amount;
  }
`;

// The native mask, pose and colours still drive the surface. All detail
// follows the card through mirroring and uses the same clock as the spray.
export const breakerGlsl=`
  // Sample a band inside the current silhouette. Wind tears the lip into
  // filaments without filling the space between the jaw and the crest.
  float waveCoverage(vec2 uv, float alpha, float zoom) {
    if(zoom<=0. || alpha<.06) return alpha;
    vec2 d=spriteTexel*vec2(1.18,1.26);
    float sides=texture2D(shapeTexture,uv+d).a+texture2D(shapeTexture,uv-d).a
      +texture2D(shapeTexture,uv+vec2(d.x,-d.y)).a+texture2D(shapeTexture,uv+vec2(-d.x,d.y)).a;
    vec2 p=uv*vec2(1.9,1.)-smokeTime*vec2(.06,.093);
    float mist=turbulence(p*1.42)+.63*turbulence(p*4.2);
    float lip=1.-uv.y+.051*mist+.021*turbulence(p*8.3);
    float cut=smoothstep(.006,.055,lip);
    return mix(alpha,(.32*alpha+.17*sides-.107-.46*mist)*cut,zoom);
  }

  vec3 breakingWave(vec3 color, vec3 local, vec3 albedo, vec2 uv, float detail) {
    if(detail<=0.) return color;
    vec2 p=vec2(uv.x*1.9,1.-uv.y);
    float t=smokeTime*.092;
    // Stretch the shared billow texture along the curling face. The short
    // ripples ride the longer swell, so the surface moves even between poses.
    vec2 stream=vec2(p.x-.34*p.y*p.y,p.y-.43*p.x);
    float swell=turbulence(vec2(.78,.51)*stream-vec2(.42*t,t));
    float curl=turbulence(vec2(1.56,.56)*stream+vec2(.09*swell,.32*swell-t));
    float ripple=turbulence(vec2(1.73,1.26)*p+vec2(.28*curl-t,.10*swell+.45*t));
    float spray=turbulence(vec2(4.45,2.28)*p+vec2(.21*swell-t,.124*ripple+.26*t));
    float lace=1.-smoothstep(.0,.061,abs(ripple+.21*spray));
    float white=smoothstep(.21,.83,local.y+.38*swell+.56*ripple+.32*spray);
    float hollow=smoothstep(.05,.41,albedo.b-.67*albedo.r);
    float froth=smoothstep(.34,.91,hollow+.81*curl+.91*ripple+.42*spray);
    float clear=smoothstep(-.14,.34,ripple+.48*spray-.27*swell);
    float spilling=clamp(.89*white*(.33+.67*clear)+.26*froth+.14*lace+.31*spray,0.,1.);

    // Cool transmitted light in the thin crest, dark water in the hollow.
    vec3 lit=mix(vec3(.79,.935,.98),vec3(.57,.716,.899),moon);
    vec3 thin=mix(vec3(.11,.63,.64),vec3(.094,.39,.55),moon);
    vec3 green=mix(color,thin,.51*hollow);
    vec3 surface=green*(.76+.38*hollow+.34*swell+.37*curl+.29*ripple+.11*spray);
    float strands=turbulence(vec2(3.82,.41)*stream+vec2(.12*(swell+curl),-.91*t));
    float runnels=1.-smoothstep(.03,.13,abs(strands+.21*curl));
    float line=1.-smoothstep(.04,.11,abs(ripple+.4*curl-.13*spray));
    surface+=thin*(.24+.67*lace)*max(0.,curl+.51*ripple+.21*spray);
    surface+=lit*(.35*line+.33*runnels)*smoothstep(-.31,.6,swell-1.3*curl+.41*spray)*(.33+.6*hollow);
    surface+=lit*(1.-smoothstep(.03,.24,p.y+.17*ripple))*(.17+.36*spray+.21*ripple);
    surface*=.46+.54*smoothstep(.02,.31,p.y+.13*curl+.14*spray);
    surface=mix(surface,lit*(.79+.61*spray+.22*curl),spilling*(.18+.82*max(white,hollow)));
    // Catch the leading edge against the foam spreading on the sea.
    float wash=1.-smoothstep(.0,.13,p.y+.13*ripple+.08*spray);
    surface+=lit*wash*(.18+.11*lace+.25*ripple+.33*spray);
    return mix(color,surface,detail);
  }
`;
