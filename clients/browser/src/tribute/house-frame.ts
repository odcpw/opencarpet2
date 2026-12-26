import { Color, LinearSRGBColorSpace, Matrix4, Vector3 } from 'three';
import type { TerrainPlanes, WorldAssetManifest } from '../original-world-data';
import { masonry, openings, wallDamage } from './building-materials';
import type { BiomeId } from './atmosphere';

export const address=(x:number,z:number)=>(x&255)|((z&255)<<8);
export const grain=(n:number)=>(Math.imul(n^(n>>>12),0x9e3779b1)>>>0)/4294967296;
const roof=(t:number)=>t===21||t===22;
const wall=(t:number)=>t>=23&&t<=27||wallDamage(t)>0;
export type Footprint={x:number,z:number,w:number,d:number,base:number,eave:number,top:number};

// Read the old snapshot exactly once. An earthquake can publish the
// removal of a single house over multiple terrain revisions.
export function footprint(i:number,old:TerrainPlanes,next?:TerrainPlanes):Footprint|undefined {
  const x=i&255,z=i>>8;
  let a=x,b=z;
  if(!roof(old.types[i]!)){
    if(!wall(old.types[i]!))return;
    let found=false;
    for(let v=-1;v<=1&&!found;v++)for(let u=-1;u<=1;u++)
      if(roof(old.types[address(x+u,z+v)]!)){a=x+u;b=z+v;found=true;break;}
    if(!found)return;
  }
  const cover=(u:number,v:number)=>roof(old.types[address(u,v)]!);
  for(let n=0;n<14&&cover(a-1,b);n++)a--;
  for(let n=0;n<14&&cover(a,b-1);n++)b--;
  let w=0,d=0;
  while(w<14&&cover(a+w,b))w++;
  while(d<14&&cover(a,b+d))d++;
  if(w<1||d<1||w>=14||d>=14)return;
  const eave=old.heights[address(a,b)]!*.5,base=old.heights[address(a-1,b-1)]!*.5;
  if(eave-base<3)return;
  let top=eave,removed=0;
  for(let v=-1;v<=d;v++)for(let u=-1;u<=w;u++){
    const k=address(a+u,b+v),inside=u>=0&&u<w&&v>=0&&v<d;
    if(!(inside?roof:wall)(old.types[k]!))return;
    if(next&&inside&&!masonry(next.types[k]!))removed++;
    top=Math.max(top,old.heights[k]!*.5);
  }
  if(next&&removed<Math.min(2,w*d))return;
  return {x:a,z:b,w,d,base,eave,top};
}

export type Part='stone'|'plaster'|'wood'|'clay'|'light';
export type Stage='wall'|'roof'|'truss'|'deck'|'post';
export interface Member {
  form:Matrix4; material:Part; color:number;
  layer:number; row:number; mirror:number;
}
export interface Section {
  stage:Stage; pivot:Vector3; axis:Vector3; seed:number; course:number;
  members:Member[]; released:boolean; time:number; cell:number; rest?:Float32Array; tint?:Float32Array; distance:number;
}
export const interiorLight=(biome:BiomeId)=>biome==='day'?.44:.83;
export function pieceColor(color:Color,m:Member,q:Section,day:number,fade:number){
  if(m.material==='light')return color.setRGB(4.4,2.3,.39).multiplyScalar(1-fade*.97);
  const light=q.stage==='wall'&&m.material==='stone'?.94:day;
  return color.setHex(m.color,LinearSRGBColorSpace).multiplyScalar(light*(.91+.17*q.seed));
}
export function sectionFade(t:number,seed:number){
  const x=Math.min(1,t*2+seed*.23);
  return x**2*(3-2*x);
}
type Groups=WorldAssetManifest['terrain']['uv_groups'];
const v=(x:number,y:number,z:number)=>new Vector3(x,y,z);
const up=v(0,1,0),east=v(1,0,0),south=v(0,0,1);
const oak=0x945531,dark=0x543221,cut=0xce955c,clay=0xb45431;

// Matrices are local to the joint that carries a group of parts. When
// the joint fails, splinters and loose tiles inherit the same transform.
export class HouseFrame {
  readonly sections:Section[]=[];
  private joint!:Section;
  private seed=0;
  private cell=-1;
  readonly site:Footprint;
  readonly cx:number;
  readonly cz:number;
  // Snapshot only the small rectangle used by the builder. The public
  // planes may be rewritten in place between successive render frames.
  private readonly cells:Uint32Array;
  readonly builder:Generator<void>;
  private sample(p:TerrainPlanes,i:number){
    return p.heights[i]!|(p.types[i]!<<8)|(p.angles[i]!<<16);
  }
  matches(p:TerrainPlanes){
    const {x,z,w,d}=this.site;
    let i=0;
    for(let j=-1;j<=d+1;j++)for(let k=-1;k<=w+1;k++)
      if(this.cells[i++]!==this.sample(p,address(x+k,z+j)))return false;
    return true;
  }
  private cellAt(i:number,j:number){
    return this.cells[(j+1)*(this.site.w+3)+i+1]!;
  }
  constructor(site:Footprint,p:TerrainPlanes,groups:Groups,biome:BiomeId) {
    this.site=site;
    this.cx=site.x*4+site.w*2;this.cz=site.z*4+site.d*2;
    this.seed=address(site.x,site.z)*147;
    const {x,z,w,d}=site;
    this.cells=new Uint32Array((w+3)*(d+3));
    let i=0;
    for(let j=-1;j<=d+1;j++)for(let k=-1;k<=w+1;k++)
      this.cells[i++]=this.sample(p,address(x+k,z+j));
    this.builder=this.build(groups,biome);
  }
  private *build(groups:Groups,biome:BiomeId){
    yield* this.masonry(groups,biome);
    yield* this.roof();
    yield* this.floor();
    yield* this.supports();
    // Buffered in draw order. The coloured members use one instance
    // stream, the small number of painted faces use another.
    const pose=new Matrix4(),joint=new Matrix4(),color=new Color();
    for(let i=0;i<this.sections.length;i++){
      if(i%8===0)yield;
      const q=this.sections[i]!;
      joint.makeTranslation(q.pivot.x,q.pivot.y,q.pivot.z);
      let n=0;
      for(const m of q.members)if(m.layer<0)n+=16;
      q.rest=new Float32Array(n);
      // The first view of an unlit joint is identical for every impact.
      // Decks receive position-dependent lamplight even before release.
      if(q.stage!=='deck')q.tint=new Float32Array(n/16*3);
      const fade=sectionFade(0,q.seed);
      n=0;
      for(const m of q.members)if(m.layer<0){
        pose.multiplyMatrices(joint,m.form).toArray(q.rest,n);
        if(q.tint)pieceColor(color,m,q,interiorLight(biome),fade).toArray(q.tint,n/16*3);
        n+=16;
      }
    }
  }
  private section(stage:Stage,pivot:Vector3,axis:Vector3,course=0){
    this.joint={stage,pivot,axis,course,members:[],seed:grain(++this.seed*71),released:false,time:0,distance:0,cell:this.cell};
    this.sections.push(this.joint);
  }
  private block(c:Vector3,u:Vector3,y:Vector3,n:Vector3,w:number,h:number,d:number,
    material:Part,color:number,layer=-1,row=0,mirror=1){
    const form=new Matrix4().makeBasis(u,y,n).scale(v(w,h,d)).setPosition(c.sub(this.joint.pivot));
    this.joint.members.push({form,material,color,layer,row,mirror});
  }
  private box(x:number,y:number,z:number,w:number,h:number,d:number,color:number,material:Part='wood'){
    this.block(v(x,y,z),east,up,south,w,h,d,material,color);
  }
  private beam(a:Vector3,b:Vector3,w:number,d:number,color=oak){
    const u=b.clone().sub(a),length=u.length();
    if(length<.02)return;
    u.normalize();
    const n=u.clone().cross(Math.abs(u.y)>.98?south:up).normalize();
    this.block(a.lerp(b,.5),u,n.clone().cross(u),n,length,w,d,'wood',color);
  }

  private *masonry(groups:Groups,biome:BiomeId){
    const {x,z,w,d,base,eave}=this.site;
    for(let j=-1;j<=d;j++)for(let i=-1;i<=w;i++){
      if(i>=0&&i<w&&j>=0&&j<d)continue;
      yield;
      const cell=this.cellAt(i,j),k=address(x+i,z+j),tile=(cell>>8)&255,g=groups[(cell>>20)&7]!;
      this.cell=k;
      const seed=grain(k*197);
      if((i<0||i===w)&&(j<0||j===d)){
        // Return the bond around the sloping corner.
        const dx=i<0?-1:1,dz=j<0?-1:1;
        const a=v((x+(i<0?0:w))*4, eave,(z+(j<0?0:d))*4);
        const b=a.clone().add(v(dx*3.5,base-eave,dz*3.5));
        this.section('wall',b,v(dz,0,-dx).normalize(),0);
        const axis=a.clone().sub(b).normalize(),right=v(dz,0,-dx).normalize();
        const out=right.clone().cross(axis);
        for(let n=0;n<7;n++)this.block(b.clone().lerp(a,(n+.5)/7),right,axis,out,
          1.87+(6-n)*.65,a.distanceTo(b)/7-.03,1.84+(6-n)*.29,'stone',n%2?0xb3916e:0x92775d);
        continue;
      }
      const pos=(u:number,t:number)=>{
        const q=g.findIndex(pair=>pair[0]===u&&pair[1]===t);
        const px=x+i+(q&1),pz=z+j+(q>>1);
        return v(px*4,(this.cellAt(px-x,pz-z)&255)*.5,pz*4);
      };
      const top=pos(0,1),across=pos(1,1).sub(top).normalize(),down=pos(0,0).sub(top);
      const length=down.length(),y=down.normalize().negate(),out=across.clone().cross(y).normalize();
      const mirror=out.y<0?-1:1;
      out.multiplyScalar(mirror);
      const u=across.clone().multiplyScalar(mirror);
      const point=(s:number,t:number,offset:number)=>top.clone().addScaledVector(across,s*.125)
        .addScaledVector(y,-length*t/32).addScaledVector(out,offset);
      for(let row=0;row<2;row++){
        const start=row*16;
        this.section('wall',point(16,start+16,-.62),u,row);
        // A lime outer leaf, irregular blockwork, and a darker inner face.
        this.block(point(16,start+8,-.095),u,y,out,4.015,length*.501,.21,
          'plaster',0xe4c49d,wallDamage(tile)?tile-4:tile-22,row,mirror);
        // Cut the backing and the plaster back to the jambs. The
        // painted outer skin remains the glass or closed door.
        const cuts=openings(biome,tile).filter(o=>Math.floor(o[1]/16)===row);
        const courses=Math.max(3,Math.round(length*.34));
        for(let r=0;r<courses;r++){
          const from=start+r*16/courses,to=from+16/courses;
          const mid=14+grain(k+17*r)*4;
          for(let col=0;col<2;col++){
            let left=col?mid:0;
            const right=col?32:mid;
            const lay=(l:number,end:number,t:number,b:number)=>{
              if(end-l<.46||b-t<.15)return;
              const s=(l+end)*.5,vertical=(t+b)*.5;
              const span=(end-l)*.125,h=(b-t)*length/32;
              this.block(point(s,vertical,-.78),u,y,out,span-.028,h*.972,1.16+grain(317*k+r*11+col)*.21,
                'stone',[0x977a5d,0xc4a586,0xb49b80,0x85694e][(k+col+3*r)%4]!);
              if(cuts.length)this.block(point(s,vertical,-1.44),u,y,out,span,h,.14,'plaster',0xc9a77f);
            };
            for(const [s,t,width,b] of cuts){
              const l=Math.max(left,s-width/2),end=Math.min(right,s+width/2);
              if(t>=to||b<=from||l>=end)continue;
              lay(left,l,from,to);lay(l,end,from,t);lay(l,end,b,to);
              left=end;
            }
            lay(left,right,from,to);
          }
        }
        if(!cuts.length)this.block(point(16,start+8,-1.44),u,y,out,4.01,length*.501,.14,
          'plaster',seed>.52?0xc6a37e:0xc0a07f);
        this.block(point(16,start+15.58,-1.53),u,y,out,4.01,.37,.24,'wood',dark);
        this.block(point(16,start+.54,.04),u,y,out,4.03,.32,.35,'stone',row?0xc9a278:0xb15a33);
        this.block(point(16,start+1.5,.03),u,y,out,4.03,.17,.24,'stone',0x487b72);
        for(const [s,t,width,b,door] of cuts){
          const h=(b-t)*length/32,span=width*.125,mid=(t+b)/2;
          this.block(point(s,mid,-.26),u,y,out,span+.03,h+.04,.19,
            door?'wood':'light',door?dark:0xffbd67);
          for(const side of [-1,1]){
            this.block(point(s+side*(width/2+.53),mid,-.81),u,y,out,.19,h+.23,2.01,'wood',oak);
            this.block(point(s,side<0?t:b,-.79),u,y,out,span+.52,.25,2.34,'stone',0xc5a481);
          }
          if(!door){
            this.block(point(s,mid,-.47),u,y,out,.088,h,.18,'wood',dark);
            this.block(point(s,mid,-.47),u,y,out,span,.14,.18,'wood',dark);
          }
          if(door||seed>.72)for(const height of [t+.81,b-.81]){
            this.block(point(s,height,-.55),u,y,out,span,.21,.23,'wood',cut);
          }
        }
      }
    }
  }


  private *roof(){
    const {x,z,w,d,eave,top}=this.site;
    const height=(i:number,j:number)=>(this.cellAt(i,j)&255)*.5;
    for(let j=0;j<d;j++)for(let i=0;i<w;i++){
      if(i===0)yield;
      const a=height(i,j),b=height(i+1,j),c=height(i,j+1),f=height(i+1,j+1);
      const sx=(b+f-a-c)/8,sz=(c+f-a-b)/8;
      const n=v(-sx,1,-sz).normalize();
      const u=Math.abs(sx)>Math.abs(sz)?v(0,sz,1).normalize():v(1,sx,0).normalize();
      const y=n.clone().cross(u);
      const length=4*Math.sqrt(1+Math.max(sx*sx,sz*sz)),width=4/u.clone().setY(0).length();
      const mid=v((x+i)*4+2,(a+b+c+f)*.25,(z+j)*4+2);
      this.cell=address(x+i,z+j);
      this.section('roof',mid.clone().addScaledVector(y,-length*.5),u);
      // Tile courses, bed boards and battens peel away from the rafters.
      for(let r=0;r<2;r++){
        const offset=(.25-.5*r)*length;
        this.block(mid.clone().addScaledVector(y,offset).addScaledVector(n,.015),
          u,y,n,width+.08,length*.5+.025,.31,'clay',clay,0,r);
        this.block(mid.clone().addScaledVector(y,offset).addScaledVector(n,-.25),
          u,y,n,width+.01,length*.5,.23,'wood',0x8f542c);
        this.block(mid.clone().addScaledVector(y,offset-.62).addScaledVector(n,-.44),
          u,y,n,width,.28,.23,'wood',dark);
      }
    }
    this.cell=-1;
    // A hipped roof spans the short axis. Each bent has its own tie,
    // king post and two braces, hand-cut to the sampled ridge height.
    const span=Math.min(w,d)*2,run=Math.max(w,d)*2;
    const at=(s:number,h:number,t:number)=>w<=d?v(this.cx+s,h,this.cz+t):v(this.cx+t,h,this.cz+s);
    const step=4;
    for(let t=-run+2;t<run;t+=step){
      yield;
      const peak=eave+(top-eave)*Math.min(1,(run-Math.abs(t))/span)-.58;
      const foot=eave-.96;
      const base=at(0,foot,t);
      this.section('truss',base,w<=d?south:east);
      this.beam(at(-span,foot,t),at(span,foot,t),.66,.52,dark);
      const ridge=at(0,peak,t);
      if(peak-foot>.5)this.beam(base.clone(),ridge,.46,.48,cut);
      for(const side of [-1,1]){
        const toe=at(span*side,foot,t);
        this.beam(toe.clone(),ridge,.53,.45,oak);
        if(peak-foot>1.25)this.beam(at(span*.08*side,foot,t),
          toe.lerp(ridge,.47),.29,.32,cut);
      }
      if(t+step<run){
        const high=eave+(top-eave)*Math.min(1,(run-Math.abs(t+step))/span)-.58;
        this.beam(ridge,at(0,high,t+step),.65,.63,dark);
      }
    }
    for(const i of [-1,1])for(const j of [-1,1]){
      const a=at(i*span,eave-.7,j*run),b=at(0,top-.7,j*(run-span));
      this.section('truss',a.clone(),w<=d?south:east);
      this.beam(a,b,.67,.69,oak);
    }
  }

  private *floor(){
    const {w,d,base,eave}=this.site;
    const level=(base+eave)*.5, half=w*2-.36, end=d*2-.36;
    const boards=[0x9b6037,0xc18655,0xa36d46,0x8b552f,0xb67c4c];
    // Keep a stairwell open through the attic deck and the storey below.
    for(let storey=0;storey<(eave-base>10?2:1);storey++){
      const h=storey?eave-1.78:level;
      const pitch=end/d;
      for(let j=0;j<d*2;j++){
        yield;
        const z=this.cz-end+(j+.5)*pitch;
        const well=j>=d-2&&j<=d;
        for(let side=0;side<2;side++){
          const sign=side?1:-1;
          const stop=well?(side?Math.min(half*.54,3.6):.25):0;
          const length=half-stop, x=this.cx+sign*(half+stop)*.5;
          this.section('deck',v(this.cx+sign*half,h,z),south,storey);
          this.box(x,h-.37,z-pitch*.38,length+.08,.51,.38,dark);
          for(let k=0;k<3;k++){
            const color=boards[(k+j*7+side*3)%boards.length]!;
            this.box(x,h,z+(k-1)*pitch/3,length-.017,.26,pitch/3-.034,color);
          }
          this.box(x,h-.59,z,length,.12,pitch-.04,0xb79672,'plaster');
          // A handrail follows the boards that border the well.
          if(well&&w>=2){
            const edge=this.cx+sign*stop;
            this.box(edge,h+1.12,z,.14,2.25,.14,oak);
            this.box(edge,h+2.21,z,.23,.21,pitch+.04,cut);
            this.box(edge,h+.58,z,.13,.16,pitch,dark);
          }
          if(well)this.box(this.cx+sign*stop,h-.23,z,.32,.69,pitch,cut);
        }
      }
      // Timber stairs are connected to the lower landing.
      if(d>=3&&w>=2){
        const rise=(h-(storey?level:base)) / 10;
        this.section('deck',v(this.cx+1.61,h,this.cz-3.6),east,storey);
        for(let i=0;i<10;i++)this.box(this.cx+1.61,h-i*rise,this.cz-3.6+i*.65,
          2.8,.32,.76,i%2?oak:cut);
      }
    }
  }


  private *supports(){
    const {w,d,base,eave}=this.site;
    const height=eave-base,half=w*2-.71,end=d*2-.71;
    const level=(base+eave)*.5;
    // Posts with stone shoes, pegged knee braces and continuous plates.
    for(const alongX of [true,false]){
      const span=alongX?half:end,offset=alongX?end:half;
      const count=Math.max(1,Math.ceil(span/4));
      for(const side of [-1,1]){
        const at=(t:number,h:number)=>alongX?v(this.cx+t,h,this.cz+side*offset)
          :v(this.cx+side*offset,h,this.cz+t);
        for(let i=0;i<=count;i++){
          yield;
          const t=(i/count*2-1)*span;
          const foot=at(t,base);
          this.section('post',foot,alongX?east:south);
          if(alongX||i>0&&i<count){
            this.box(foot.x,base+height*.5,foot.z,.62,height,.62,oak);
            this.box(foot.x,base+.65,foot.z,1.15,1.32,1.15,0x88735e,'stone');
          }
          for(const h of [level-.39,eave-.94]){
            if(i<count)this.beam(at(t,h),at(t+span*2/count,h),.55,.6,dark);
            const brace=Math.min(span/count*.72,height*.21);
            for(const dir of [-1,1])if(i+dir>=0&&i+dir<=count)
              this.beam(at(t,h-brace),at(t+dir*brace,h),.34,.35,cut);
          }
        }
      }
    }
    // A spine supporting the joists, with gaps to walk through.
    if(w>=3&&d>=3){
      for(const side of [-1,1]){
        const z=this.cz+side*end*.64;
        this.section('post',v(this.cx,base,z),east);
        this.box(this.cx,(base+eave)*.5,z,.65,height-.3,.65,oak);
        // A bracket lamp on each central post. Its pool of light is
        // attached to the matching storey and fades as the post falls.
        for(const h of [level-2.4,eave-3.36]){
          if(h-level<2&&h>level-2)continue;
          const x=this.cx+side*.72;
          this.box(x,h,z,.39,.66,.39,0xffc562,'light');
          this.box(x,h+.38,z,.57,.11,.57,dark);
          this.box(x,h-.38,z,.57,.11,.57,oak);
          this.box(x-side*.32,h+.48,z,.87,.13,.14,oak);
          for(const s of [-1,1])this.box(x+s*.21,h,z,.046,.72,.38,dark);
        }
        for(const h of [level-.78,eave-2.53]){
          this.box(this.cx,h,this.cz+side*end*.5,.67,.52,end,dark);
          for(const dir of [-1,1])
            this.beam(v(this.cx,h-2,z),v(this.cx,h,z+dir*2),.38,.33,cut);
        }
      }
    }
  }
}
