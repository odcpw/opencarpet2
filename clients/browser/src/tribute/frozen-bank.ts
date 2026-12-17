// The volcanic night palette pairs blue ice with bare dark rock. Read
// the painted ice before the common bedrock pass changes its hue. A coarse
// band of grit lies on top of fine buried fractures. Both depths use the
// existing landscape fields, including on steep faces at the waterline.
export const frozenBankGlsl=`
  float frozenBank(vec3 p,vec3 dx,vec3 dy,vec3 face,vec3 view,vec4 wear,vec4 fleck,
      float sourceIce,inout vec3 shale,inout vec3 bump) {
    vec2 uv=p.xz+p.y*vec2(.37,-.58);
    vec2 du=dx.xz+dx.y*vec2(.37,-.58);
    vec2 dv=dy.xz+dy.y*vec2(.37,-.58);
    vec4 crust=textureGrad(landscape,vec3(uv*.25,3.),du*.25,dv*.25);
    vec2 offset=(view.xz-face.xz*dot(view,face))*(.009+.016*wear.a);
    vec4 broken=textureGrad(erosion,uv*.0625+offset+.028*(wear.ba-.5),du*.0625,dv*.0625);
    float seam=1.-smoothstep(.012,.097,broken.r+.029*(fleck.a-.5));
    float rim=1.-smoothstep(.009,.057,abs(broken.r-.114));
    float frost=smoothstep(.27,.79,wear.b+.46*(fleck.a-.5)+.37*(face.y-.61));
    float loose=smoothstep(.56,.91,face.y)*smoothstep(.29,.75,crust.a);
    float iron=smoothstep(.49,.82,wear.b+.47*(broken.g-.5));
    vec3 cinder=mix(vec3(.148,.162,.208),vec3(.394,.197,.129),iron);
    cinder*=.76+.57*fleck.a+loose*(crust.b-.47);
    // The clearer interior is deeper blue. Air inclusions, fresh edges
    // and loose frost scatter a much paler colour near the surface.
    vec3 ice=mix(vec3(.137,.348,.501),vec3(.501,.637,.704),frost);
    ice*=.72+.48*broken.b+.21*wear.g+.23*(crust.b-.39);
    ice=mix(ice,vec3(.049,.134,.218),seam*(.72-.38*frost));
    ice+=vec3(.187,.215,.218)*(rim+loose*.47);
    float cover=sourceIce*(.81+.19*frost);
    shale=mix(.38*shale+.62*cinder,ice,cover);
    vec2 grain=(crust.rg-.5)*(.28+.71*loose);
    bump=mix(bump,bump*.35,cover)+vec3(grain.x,0.,grain.y);
    return cover*(.18+.51*(1.-frost)+.31*rim);
  }
`;
