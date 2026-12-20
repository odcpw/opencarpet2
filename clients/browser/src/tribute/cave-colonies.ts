import * as THREE from 'three';
import type { WorldSprite } from '../original-world-data';
import { cell } from './living-habitat';
import { GILL_HEIGHT, GILL_REACH, isLivingMushroom } from './world-lighting';

const SIDE=256, CELLS=SIDE*SIDE, ROWS=32;

// One lookup per terrain pixel, followed by a short list only on the
// patches that can see a gill. Store the lists below the grid in the
// same sampler. Three moving light pairs remain enough for airborne motes.
export class CaveColonies {
  private readonly data=new Float32Array(4*(CELLS+SIDE*ROWS));
  readonly texture=new THREE.DataTexture(this.data,SIDE,SIDE+ROWS,THREE.RGBAFormat,THREE.FloatType);
  private readonly current: WorldSprite[]=[];
  private readonly prior: number[]=[];
  private readonly affected: number[]=[];
  private readonly occupants: number[]=[];
  private source?: readonly WorldSprite[];

  constructor() {
    this.texture.needsUpdate=true;
  }

  update(rows: readonly WorldSprite[]) {
    if(this.source===rows) return false;
    this.source=rows;
    const {current,prior,data,affected,occupants}=this;
    current.length=0;
    for(const row of rows) if(isLivingMushroom(row)) current.push(row);
    // Draw order changes with the viewpoint. It cannot switch a lamp off.
    current.sort((a,b)=>a.entity-b.entity);
    let dirty=prior.length!==4*current.length;
    prior.length=4*current.length;
    for(let i=0;i<current.length;i++) {
      const {x,y,z,height}=current[i]!, j=4*i;
      if(prior[j]!==x || prior[j+1]!==y || prior[j+2]!==z || prior[j+3]!==height) dirty=true;
      prior[j]=x; prior[j+1]=y; prior[j+2]=z; prior[j+3]=height;
    }
    if(!dirty) return false;

    // Count, prefix sum, then scatter. Keep full position precision, even
    // when several fruiting bodies stand on the same sloping triangle.
    for(const at of affected) data[at]=data[at+1]=0;
    affected.length=occupants.length=0;
    for(let i=0;i<current.length;i++) {
      const row=current[i]!;
      const x=row.x/256,z=row.y/256,r=Math.min(4,GILL_REACH*row.height/256);
      for(let j=Math.floor(z-r);j<=z+r;j++) for(let k=Math.floor(x-r);k<=x+r;k++) {
        const dx=Math.max(0,Math.abs(k+.5-x)-.5),dz=Math.max(0,Math.abs(j+.5-z)-.5);
        if(dx*dx+dz*dz>r*r) continue;
        const at=4*cell(k,j);
        if(data[at+1]!>=8 || affected.length>=SIDE*ROWS) continue;
        data[at+1]!++;
        affected.push(at);
        occupants.push(i);
      }
    }
    let cursor=CELLS;
    for(const at of affected) {
      if(data[at]) continue;
      data[at]=cursor;
      cursor+=data[at+1]!;
      data[at+1]=0;
    }
    for(let i=0;i<affected.length;i++) {
      const at=affected[i]!, row=current[occupants[i]!]!;
      const j=4*(data[at]!+data[at+1]!);
      data[at+1]!++;
      data[j]=row.x/64; data[j+1]=row.z/64; data[j+2]=row.y/64; data[j+3]=row.height/64;
    }
    this.texture.needsUpdate=true;
    return true;
  }

  dispose() {
    this.source=undefined;
    this.texture.dispose();
  }
}

export const colonyLightGlsl=`
  // Work in the local copy of this colony. The shell test also masks
  // a neighbouring gallery directly across a thin dividing wall.
  #ifdef COLONY_FLOOR
    vec3 colonyLight(vec3 p,vec3 n,vec3 surfaceN,vec3 pigment,vec3 dx,vec3 dy,inout vec3 reflected) {
  #else
    vec3 colonyLight(vec3 p,vec3 n,vec3 surfaceN,vec3 pigment) {
  #endif
    ivec2 tile=ivec2(floor(p.xz*.25)) & 255;
    ivec2 list=ivec2(texelFetch(contacts,tile,0).xy);
    vec3 light=vec3(0.);
    for(int i=0;i<8;i++) {
      if(i>=list.y) break;
      int k=list.x+i;
      vec4 root=texelFetch(contacts,ivec2(k&255,k>>8),0);
      vec3 offset=p-root.xyz;
      offset.xz-=1024.*round(offset.xz/1024.);
      vec3 delta=vec3(0.,${GILL_HEIGHT}*root.w,0.)-offset;
      float reach=root.w*${GILL_REACH};
      float d2=dot(delta,delta);
      if(d2>reach*reach) continue;
      float visible=caveVisibility(p+surfaceN*.22,p+delta);
      float facing=max(0.,dot(n,delta*inversesqrt(max(d2,.001))));
      float falloff=1.-smoothstep(0.,reach,sqrt(d2));
      vec3 surface=pigment;
      #ifdef COLONY_FLOOR
        vec3 tissue=offset/root.w;
        float distanceToBase=length(tissue);
        float growth=(1.-smoothstep(.26,.79,distanceToBase))*max(0.,surfaceN.y);
        if(growth>.001) {
          // The thin cords follow the receiving surface. Keep them local to
          // their own stem, away from the wall and roof above it.
          float frequency=.58/root.w;
          float theta=dot(root.xz,vec2(.59,.73));
          vec2 a=vec2(cos(theta),sin(theta));
          mat2 turn=mat2(a,-a.y,a.x);
          vec2 uv=.5+turn*tissue.xz*.58;
          vec4 bed=textureGrad(landscape,vec3(uv,4.),turn*dx.xz*frequency,turn*dy.xz*frequency);
          float cord=bed.a*growth;
          vec3 litter=vec3(.146,.081,.042)*(.36+1.22*bed.b);
          surface=mix(surface,litter,growth*.8);
          reflected=mix(reflected,litter*.82,growth*.67*visible);
          reflected+=vec3(.18,.136,.093)*cord*visible;
        }
      #endif
      light+=gillLight(delta,reach,surface,falloff,facing)*visible;
    }
    return light;
  }
`;
