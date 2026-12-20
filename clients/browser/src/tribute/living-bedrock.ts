// Source tiles 7 through 34 can carry architecture or other special paint.
// Test the whole chunk when it is rebuilt. A single raised corner is enough
// to require the mixed shader again, including after a live castle edit.
export function openTerrain(types:Uint8Array,cx:number,cz:number) {
  for (let y=0;y<16;y++) {
    const start=((cz*16+y)<<8)+cx*16;
    for (let i=start;i<start+16;i++) if (types[i]!>=7 && types[i]!<35) return false;
  }
  return true;
}

// Triplanar mineral shading. Use a single physical scale on both sides of
// the terrain seam. The second, shorter wavelength follows the relief of the
// first. Account for the actual pixel footprint before stepping across a bed.
export const bedrockGlsl=`
  vec3 cliffAxes(vec3 p) {
    return vec3(p.x+.25*p.z,p.y+p.x*.03125+p.z*.0625,p.z-.25*p.x)/32.;
  }

  vec4 bedrock(vec3 p,vec3 dx,vec3 dy,vec3 normal,vec3 view,float wear,
               out vec3 bump,out vec4 grit,out float stain) {
    vec3 blend=abs(normal);
    blend*=blend; blend*=blend;
    blend/=max(.001,blend.x+blend.y+blend.z);
    vec3 uv=p/16., rx=dx/16., ry=dy/16.;
    #ifdef CAVE_LIGHTING
      const float faceLayer=3.;
    #else
      const float faceLayer=4.;
    #endif
    vec3 wall=cliffAxes(p), tx=cliffAxes(dx), ty=cliffAxes(dy);
    vec4 a=textureGrad(landscape,vec3(wall.zy,faceLayer),tx.zy,ty.zy);
    vec4 b=textureGrad(landscape,vec3(uv.xz,1.),rx.xz,ry.xz);
    vec4 c=textureGrad(landscape,vec3(wall.xy,faceLayer),tx.xy,ty.xy);
    // Independent weathering at an oblique scale breaks the repeated
    // outlines of the large outcrop on the steepest surfaces.
    float escarpment=1.-smoothstep(.43,.82,abs(normal.y));
    if (escarpment>.015) {
      vec3 oblique=vec3(.1875,.25,.125);
      vec2 base=vec2(dot(wall,vec3(3.,.75,2.)),dot(p,oblique));
      vec2 sx=vec2(dot(tx,vec3(3.,.75,2.)),dot(dx,oblique));
      vec2 sy=vec2(dot(ty,vec3(3.,.75,2.)),dot(dy,oblique));
      vec4 cut=textureGrad(landscape,vec3(base,faceLayer),sx,sy);
      float m=escarpment*(.38+.28*wear);
      a=mix(a,cut,m);
      c=mix(c,cut,m);
    }
    stain=a.a*blend.x+c.a*blend.z;
    // The floor packs ambient occlusion in alpha. On the walls use the
    // weathering mask there and recover cavity shade from exposed value.
    a.a=clamp(.34+.97*a.b,.29,1.);
    c.a=clamp(.34+.97*c.b,.29,1.);
    vec4 rock=blend.x*a+blend.y*b+blend.z*c;
    bump=vec3(blend.y*b.r+blend.z*c.r,blend.x*a.g+blend.z*c.g,blend.x*a.r+blend.y*b.g)
        -.5*(1.-blend);
    // One relief offset along the tangent component of the view. Clamp
    // grazing angles to a few centimetres and fade before undersampling.
    float footprint=max(dot(dx,dx),dot(dy,dy));
    float fade=1.-smoothstep(.0009,.0144,footprint);
    float facing=dot(view,normal);
    vec3 along=view-normal*facing;
    float rise=rock.b-.5+.36*(rock.a-.68)+.12*wear;
    vec3 q=p+along*(.102*rise*fade/max(.52,abs(facing)));
    vec3 u=vec3(1.,0.,1.), v=vec3(.375,1.,-.125);
    vec2 grainUV=vec2(dot(q,u),dot(q,v))*.25;
    grit=textureGrad(landscape,vec3(grainUV,2.),
      vec2(dot(dx,u),dot(dx,v))*.25, vec2(dot(dy,u),dot(dy,v))*.25);
    // Fine broken chips interrupt the long fractures at low altitude.
    float cut=1.-smoothstep(.42,.93,abs(normal.y));
    rock.b*=1.+cut*(.33*(grit.b-.53)+.19*wear);
    bump+=cut*.24*vec3(grit.r-.5,grit.g-.5,grit.r-.5);
    return rock;
  }
`;
