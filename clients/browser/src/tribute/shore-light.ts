// Both liquid and bank use the same moving field in world coordinates.
// Integer repeats close across the torus. Mipmaps soften the lines in flight.
export const shoreLightGlsl = /* glsl */ `
  // Run-up and drainage share the same long waves on both sides of
  // the waterline. The second sample lags the crest as shingle drains.
  float swash(vec2 p,float seconds) {
    vec2 phase=p*(6.28318530718/1024.);
    float a=dot(phase,vec2(21.,-39.))+seconds*1.49;
    float b=dot(phase,vec2(-44.,17.))+seconds*.87;
    return .51+.32*sin(a+.71*sin(b))+.17*sin(b);
  }
  float causticLace(vec2 p,vec2 dx,vec2 dy,float seconds) {
    // In the small-slope limit the projected ray bundle has Jacobian
    // I + k*H(height). The determinant is its change in area. Overlap
    // two moving wave trains, rotating the second tensor by 90 degrees.
    vec2 uv=p/32.;
    vec4 a=textureGrad(landscape,vec3(uv-vec2(.026,.012)*seconds,5.),dx/32.,dy/32.);
    mat2 turn=mat2(0.,1.,-1.,0.);
    vec4 b=textureGrad(landscape,vec3(turn*uv-vec2(.018,.023)*seconds,5.),turn*dx/32.,turn*dy/32.);
    vec3 h=(a.rgb-128./255.)+vec3(.81,-.81,.81)*(b.bgr-128./255.);
    h*=3.28;
    float area=abs((1.+h.x)*(1.+h.z)-h.y*h.y);
    // Bound the peak and soften its width to represent a finite sun.
    return (.006+.52/(1.+area*area*38.))*(.42+.54*(a.a+b.a));
  }
  float driftingMist(vec2 p, float seconds) {
    vec4 veil = texture2D(erosion,p/128.+vec2(.006,-.003)*seconds);
    return smoothstep(.31,.72,veil.b+.28*(veil.a-.5));
  }
`;
