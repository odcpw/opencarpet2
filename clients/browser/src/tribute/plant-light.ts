import { scorchGridGlsl } from './living-scorch';
import { MAX_SPELL_LIGHTS, spellLightUniformsGlsl } from './world-lighting';

// One colour response across the low cover and the canopies. Evaluate it
// on the vertices, before the alpha-tested sprays overlap in screen space.
export const plantLightGlsl=`
  ${spellLightUniformsGlsl}
  vec3 passingLight(vec3 p) {
    vec3 light=vec3(0.);
    for(int i=0;i<${MAX_SPELL_LIGHTS};i++) {
      if(i>=activeLights) break;
      vec3 delta=spellLightPos[i]-p;
      light+=spellLightColor[i]*.69/(1.+dot(delta,delta)*.023);
    }
    return light;
  }
`;

// Low plants share the ground's live impact list and spatial index.
// A mark on a cliff above the plant cannot reach the roots below it.
// Recovery follows the existing visual fade. No persistent damage state.
export const singeGlsl=`
  #ifdef SCORCH_CAPACITY
    ${scorchGridGlsl}
    uniform int scorchCount;
    uniform vec2 scorchCenters[SCORCH_CAPACITY];
    uniform float scorchRadii[SCORCH_CAPACITY], scorchAlpha[SCORCH_CAPACITY], scorchHeights[SCORCH_CAPACITY];
  #endif
  float singe(vec3 root) {
    float heat=0.;
    #ifdef SCORCH_CAPACITY
      if(scorchCount==0) return 0.;
      highp uint marks=scorchNear(root.xz);
      for(int index=0;index<SCORCH_CAPACITY;index++) {
        if(marks==0u) break;
        int i=nextScorch(marks);
        vec2 delta=mod(root.xz-scorchCenters[i]+512.,1024.)-512.;
        float r=scorchRadii[i];
        if(dot(delta,delta)>=r*r) continue;
        float radial=1.-smoothstep(.08,.98,length(delta)/r);
        float contact=1.-smoothstep(.48,1.23,abs(root.y-scorchHeights[i])/r);
        heat=max(heat,radial*contact*scorchAlpha[i]);
      }
    #endif
    return smoothstep(.04,.68,heat);
  }
  vec3 scorched(vec3 colour,float burn) {
    return mix(colour,vec3(.174,.116,.086)*dot(colour,vec3(.25,.62,.13)),burn);
  }
`;
