import { DataTexture, LinearFilter, Vector4 } from 'three';
import { wrappedDelta } from '../original-world-data';

// Two 40-unit patches accommodate the two independently aimed storm shots.
// Bake channels once on contact. Sampling on the displaced ocean keeps the
// luminous veins on the actual crests, even at grazing angles.
const N=192, stride=N*N*4;
export class ChargedWater {
  private readonly pixels=new Uint8Array(2*stride);
  private readonly map=new DataTexture(this.pixels,N,2*N);
  private readonly a=new Vector4(0,0,0,0);
  private readonly b=new Vector4(0,0,0,0);
  readonly uniforms={currentMap:{value:this.map}, currentA:{value:this.a},currentB:{value:this.b}};

  constructor(){
    this.map.magFilter=this.map.minFilter=LinearFilter;
    this.map.needsUpdate=true;
  }

  reset(){this.a.w=this.b.w=0;}
  dispose(){this.map.dispose();}
  update(dt:number){
    if(this.a.w && (this.a.z+=dt)>1.38)this.a.w=0;
    if(this.b.w && (this.b.z+=dt)>1.38)this.b.w=0;
  }

  strike(x:number,z:number,seed:number,conducts:(x:number,z:number)=>boolean) {
    for(const q of [this.a,this.b]){
      if(q.w && q.z<.13 && Math.hypot(wrappedDelta(x,q.x),wrappedDelta(z,q.y))<3)return;
    }
    const q=!this.a.w || (this.b.w && this.a.z>=this.b.z)?this.a:this.b;
    const off=q===this.a?0:stride;
    q.set(x,z,0,1);
    const pixels=this.pixels;
    pixels.fill(0,off,off+stride);
    const random=()=>{seed=(Math.imul(1664525,seed)+1013904223)>>>0;return seed/4294967296;};
    const extend=(u:number,v:number,dir:number,depth:number,length:number,order:number)=>{
      let heading=dir;
      const peak=[255,171,104][order]!;
      const loss=.028+random()*.021;
      for(let i=0;i<length;i++){
        const bend=(random()-.5)*(random()<.22?2.46:1.18);
        heading=dir*.24+heading*.76+bend;
        const dx=.16*Math.cos(heading),dz=.16*Math.sin(heading);
        for(let step=0;step<4;step++){
          u+=dx;v+=dz;depth+=.16;
          if(depth>18 || !conducts(x+u,z+v))return;
          const px=N*(.5+u/40),pz=N*(.5+v/40);
          for(let j=Math.floor(pz)-2;j<=pz+2;j++)for(let k=Math.floor(px)-2;k<=px+2;k++){
            const dist=(k+.5-px)**2+(j+.5-pz)**2;
            const at=off+4*(j*N+k);
            const strength=peak*(1-loss*depth)*(1-.41*i/length);
            const t=strength*Math.max(0,1-dist*(order?1.39:.97));
            if(t>pixels[at]!){pixels[at]=t;pixels[at+1]=depth*13;}
            pixels[at+2]=Math.max(pixels[at+2]!,strength*Math.max(0,1-dist*.165));
          }
        }
        if(order<2 && i>1 && random()<(order?.13:.24)+.23*Math.abs(bend))
          extend(u,v,heading+(bend>0?-1:1)*(.46+random()),depth,
            (order?2:4)+random()*(order?4:12),order+1);
      }
    };
    // Several uneven leaders compete for the current. Most die near
    // the contact and a few propagate into the surrounding water.
    const bearing=random()*Math.PI*2;
    for(let j=0;j<9;j++)extend(0,0,bearing+j*2.4+random()*.7,0,
      j<3?21+random()*10:6+random()**2*18,0);
    this.map.needsUpdate=true;
  }
}

export const chargeGlsl=`
  uniform sampler2D currentMap;
  uniform vec4 currentA,currentB;
  vec3 surfaceArc(vec4 patchInfo,float row,vec2 world,vec3 n,float froth){
    if(patchInfo.w<.5)return vec3(0.);
    vec2 d=mod(world-patchInfo.xy+512.,1024.)-512.;
    float r=length(d);
    if(r>19.)return vec3(0.);
    vec2 uv=.5+(d+.22*n.xz)/40.;
    vec3 s=textureLod(currentMap,vec2(uv.x,row+.5*uv.y),0.).rgb;
    float t=patchInfo.z;
    float head=smoothstep(-.013,.025,t-.006*r);
    float pulse=exp(-5.*t)+.84*exp(-21.*abs(t-.24-s.g*.094))+.45*exp(-18.*abs(t-.5+s.g*.07));
    float edge=1.-smoothstep(15.,19.,r);
    float pool=exp(-.043*r*r-3.9*t);
    vec3 current=vec3(1.61,3.18,4.16)*s.r+vec3(.035,.46,1.49)*s.b;
    float crest=1.+min(.9,abs(n.x)+abs(n.z)+froth);
    return edge*head*(current*pulse*crest+vec3(.03,.73,.82)*pool*(.67+froth));
  }
`;
