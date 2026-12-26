import { isSpellEmitter } from './world-lighting';
import { Vector3,Vector4,type PerspectiveCamera } from 'three';
import { interpolateWorldSprite, terrainHeight,wrappedDelta,type TerrainPlanes,type WorldFrame } from '../original-world-data';
import { masonry } from './building-materials';
import type { WindField } from './wind';
import type { BiomeId } from './atmosphere';
import type { Fracture } from './fracture';
import type { TributeVfx } from './vfx';
import { WhirlwindAudio } from './whirlwind-audio';

type RGB=readonly [number,number,number];
type Mark=(x:number,y:number,z:number,r:number,color:RGB,alpha:number,kind?:number,u?:number,h?:number,w?:number)=>void;
type Light=(x:number,y:number,z:number,color:RGB,power:number,radius:number)=>void;
type Signal={id:number;owner:number;family:number;phase:number;strength:number;x:number;y:number;z:number;since:number};
const tau=Math.PI*2;
const tile=(x:number,z:number)=>(Math.floor(x/4)&255)+256*(Math.floor(z/4)&255);
const sat=(v:number)=>Math.min(1,Math.max(0,v));
const sky:RGB=[.36,.77,1.18],foam:RGB=[.68,1.07,1.24],fire:RGB=[2.7,.62,.085];
const noise=(i:number)=>((Math.imul(i,0x754a18c9)>>>0)/4294967296);

class Column {
  id=0;owner=0;tier=1;
  x=0;z=0;floor=0;roof=0;
  born=0;last=0;emit=-1;
  wet=0;sand=0;leaf=0;rock=0;
  readonly reach=new Float32Array(16);
  readonly point=new Vector3();
  spine?:Vector3[];
  readonly curve=Array.from({length:12},()=>new Vector3());
  // At expiry the native segments can disappear or recycle out of order.
  // Keep the moving foot fixed and fit a slope-limited curve to their trail.
  fit(){
    const raw=this.spine;
    for(let i=1;i<=11;i++){
      const v=this.curve[i]!,prev=this.curve[i-1]!,q=raw?.[i];
      if(q)v.set(wrappedDelta(q.x,this.x),0,wrappedDelta(q.z,this.z));
      else v.set(.022*i*i,0,0);
      v.sub(prev).clampLength(0,.59+i*.055).add(prev);
    }
    for(let i=1;i<11;i++){
      this.curve[i]!.multiplyScalar(.5).addScaledVector(this.curve[i-1]!,.25).addScaledVector(this.curve[i+1]!,.25);
    }
  }
  clearTo(x:number,y:number,z:number){
    const a=wrappedDelta(x,this.x),b=wrappedDelta(z,this.z);
    const stop=this.reach[Math.round(Math.atan2(b,a)*16/tau)&15]!;
    return y>this.floor+6||a*a+b*b<stop*stop;
  }
}

// Only observed field controllers create columns. A short optical tail
// uncoils after their last tick, with no further impulse to world objects.
export class Whirlwind {
  private readonly live=new Map<number,Column>();
  private readonly spines=new Map<number,Vector3[]>();
  private readonly selected=new Set<number>();
  private readonly replaced=new Set<number>();
  private readonly tier=new Map<number,{rank:number;at:number}>();
  private readonly vfx:TributeVfx;
  private readonly biome:BiomeId;
  private readonly mark:Mark;
  private readonly light:Light;
  private readonly debris?:Fracture;
  private readonly wind?:WindField;
  readonly audio=new WhirlwindAudio();
  readonly path=[new Vector4(0,0,0,0),new Vector4()];
  constructor(vfx:TributeVfx,biome:BiomeId,mark:Mark,light:Light,debris?:Fracture,wind?:WindField){
    this.vfx=vfx;this.biome=biome;this.mark=mark;this.light=light;this.debris=debris;this.wind=wind;
  }

  // The spell packet records the impact point. The moving base and
  // trailing segments live in the sprite packet. Preserve their exact
  // interpolation and leave unmatched legacy art and selectors alone.
  replacements(frame:WorldFrame,prev:ReadonlyMap<number,{x:number;y:number;z:number}>,t:number,
    eye:Vector3,other:ReadonlySet<number>){
    const r=frame.spellVisuals??[];
    this.selected.clear();
    for(let i=0;i<r.length;i+=8){
      if(r[i+2]!==21||r[i+3]!==2)continue;
      const x=wrappedDelta(r[i+4]!/64,eye.x),z=wrappedDelta(r[i+5]!/64,eye.z);
      if(x*x+z*z<140*140&&this.selected.size<3)this.selected.add(r[i]!);
    }
    for(const key of this.spines.keys())if(!this.selected.has(key))this.spines.delete(key);
    if(!this.selected.size)return other;
    this.replaced.clear();
    for(const id of other)this.replaced.add(id);
    for(const s of frame.sprites){
      const i=s.renderParameter-293;
      if(i<0||i>11||s.baseTmap!==327||s.pixelMode===8)continue;
      const root=i?s.source:s.entity;
      if(!this.selected.has(root))continue;
      let spine=this.spines.get(root);
      if(!spine){spine=[];this.spines.set(root,spine);}
      const pos=interpolateWorldSprite(s,prev.get(s.entity),t);
      (spine[i]??=new Vector3()).set(pos.x/64,pos.z/64,pos.y/64);
      this.replaced.add(s.entity);
    }
    return this.replaced;
  }

  reset(){
    this.spines.clear();this.selected.clear();this.replaced.clear();
    this.live.clear();this.tier.clear();this.audio.stop();
    this.path[0]!.w=0;
    if(this.wind)for(const w of this.wind.uniforms.whirl.value)w.w=0;
  }

  private survey(c:Column,p:TerrainPlanes,dt:number){
    const {x,z}=c,wet=this.vfx.liquidAt(p,x,z);
    c.floor=wet?.24:terrainHeight(p,x,z);
    c.roof=this.biome==='cave'?terrainHeight({...p,heights:p.secondary},x,z)-.35:Infinity;
    let water=wet?8:0,leaf=0,sand=0,stone=0,n=8;
    for(let j=0;j<16;j++){
      const a=tau*j/16,dx=Math.cos(a),dz=Math.sin(a);
      c.reach[j]=12;
      for(let r=1;r<=11;r+=1.5){
        const u=x+r*dx,v=z+r*dz,type=p.types[tile(u,v)]!;
        const h=terrainHeight(p,u,v);
        if(h>c.floor+2.4||masonry(type)&&h>c.floor+.8){
          c.reach[j]=r;break;
        }
        if(r>5)continue;
        n++;
        if(this.vfx.liquidAt(p,u,v))water++;
        else if(type===3)leaf++;
        else if(type===4||type===5)sand++;
        else stone++;
      }
    }
    // Airmass retains a little of what it picked up over the last bank.
    if(!n)return;
    const mix=c.emit<0?1:1-Math.exp(-4*dt);
    c.wet+=(water/n-c.wet)*mix;c.sand+=(sand/n-c.sand)*mix;
    c.leaf+=(leaf/n-c.leaf)*mix;c.rock+=(stone/n-c.rock)*mix;
  }

  private pickup(c:Column,p:TerrainPlanes,time:number,power:number){
    const cycle=Math.floor((time-c.born)*14);
    if(cycle===c.emit)return;
    c.emit=cycle;
    const cave=this.biome==='cave',seed=cycle+73*c.id;
    if(c.wet>.02 && !cave && cycle%2===0){
      // Skim the wet side of a bank even when the centre is still dry.
      const a=cycle*2.4;
      const u=c.x+Math.cos(a)*1.75,v=c.z+Math.sin(a)*1.75;
      const wet=(x:number,z:number)=>this.vfx.liquidAt(p,x,z);
      if(wet(u,v))this.vfx.sea.strike(u,v,0,wet,-.29*power);
    }
    for(let k=0;k<3;k++){
      const id=seed*3+k,a=id*2.4,d=1.4+noise(id)*4;
      const u=c.x+d*Math.cos(a),v=c.z+d*Math.sin(a);
      const h=terrainHeight(p,u,v),t=p.types[tile(u,v)]!;
      if(!c.clearTo(u,h,v)||h>c.floor+2.5||h<c.floor-4)continue;
      if(this.vfx.liquidAt(p,u,v)){
        if(cave)this.vfx.vent(u,.39,v,.64+.58*power);
        else if(k===0)this.vfx.debrisContact(p,u,.24,v,.53,true);
      }else if(!masonry(t)){
        const kind=cave?'basalt':t===3?'leaf':t===4||t===5?'sand':'earth';
        const size=kind==='leaf'?.41:kind==='sand'?.15:.24;
        const y=cave&&k===1&&Number.isFinite(c.roof)?Math.min(c.roof,h+15):h+.29;
        this.debris?.throw(u,y,v,kind,size,noise(id*97),7*Math.sin(a),y>h+1?-2:7*power,-7*Math.cos(a),4.2+noise(id)*2.6);
        if(!k)this.vfx.debrisContact(p,u,h,v,.43,false);
      }
    }
  }

  // Objects are never moved. Bend traces of the passing wind around
  // the actual visible silhouettes, including airborne balloons.
  private wake(frame:WorldFrame,c:Column,camera:PerspectiveCamera,time:number,k:number){
    const eye=camera.position;
    let budget=6;
    for(const s of frame.sprites){
      if(s.entity===c.owner||s.entity<=0||s.entity>=1000||s.drawOrder===0xffffffff||
        s.height<46||s.pixelMode===8||s.baseTmap===327||s.source===c.id||
        s.renderParameter===7||s.renderParameter===216||s.renderParameter===272||isSpellEmitter(s))continue;
      const x=s.x/64,z=s.y/64,y=s.z/64;
      const dx=wrappedDelta(x,c.x),dz=wrappedDelta(z,c.z);
      const d2=dx*dx+dz*dz;
      if(d2>81||y<c.floor-1||y>c.floor+16||!c.clearTo(x,y,z))continue;
      const h=Math.min(7,s.height/64),r=h*(s.selector>=88&&s.selector<=95?.47:.36);
      const spin=Math.atan2(dz,dx)-time*13+s.entity;
      const u=eye.x+wrappedDelta(x,eye.x),v=eye.z+wrappedDelta(z,eye.z);
      const gain=(1-d2/81)*k;
      for(let j=0;j<5;j++){
        const a=spin-j*1.25,b=a+.62;
        const w=y+h*(.22+.154*j);
        this.mark(u+r*Math.cos(a),w,v+r*Math.sin(a),.047,foam,.48*gain,1,
          u+r*Math.cos(b),w-h*.09,v+r*Math.sin(b));
      }
      if(--budget===0)break;
    }
  }

  private draw(c:Column,p:TerrainPlanes,camera:PerspectiveCamera,time:number,primary:boolean){
    const eye=camera.position,age=time-c.born,release=sat((time-c.last)/1.94);
    const k=sat(age*6+.04)*(1-release),violent=c.tier===3,scale=violent?1.21:c.tier===2?1:.85;
    const cave=this.biome==='cave',day=this.biome==='day',wet=c.wet,lava=cave?wet:0;
    const phase=c.id*.71+age*(violent?5.7:4.2);
    const x=eye.x+wrappedDelta(c.x,eye.x),z=eye.z+wrappedDelta(c.z,eye.z);
    const span=c.spine?.[11]?Math.max(12,Math.min(26,c.spine[11].y-c.floor+1.3)):20;
    const height=Math.min(c.roof-c.floor,span*(.43+.57*sat(age*3.8)));
    const compressed=sat(1-height/span);
    if(height<.55||k<.007)return;
    const floor=c.floor+release*height*.32;
    const top=c.floor+height;
    const vapor=wet*(cave?0:1),sand=c.sand,leaf=c.leaf;
    const sun=day?1:.54;
    const dry:RGB=cave?[.28+lava*.81,.19+.035*lava,.16]:
      [sun*(.49+.62*sand-.15*leaf),sun*(.35+.39*sand+.1*leaf),sun*(.26+.14*sand)];
    const hue:RGB=[dry[0]*(1-vapor)+.32*vapor,dry[1]*(1-vapor)+.61*vapor,dry[2]*(1-vapor)+.81*vapor];
    const mist:RGB=cave?[.36,.24,.22]:day?[.89,.93,.96]:[.39,.6,.78];
    const point=(t:number)=>{
      // Unequal spacing in the native chain. Sample by height so
      // the upper rings trail the real path as the foot turns.
      const v=11*t*(1.55-.55*t),i=Math.min(10,Math.floor(v)),a=c.curve[i]!,b=c.curve[i+1]!;
      const dx=a.x+(b.x-a.x)*(v-i),dz=a.z+(b.z-a.z)*(v-i);
      return [x+dx+.84*t*Math.sin(t*8+phase),floor+t*(top-floor),
        z+dz+.91*t*Math.cos(phase+6*t),
        (1.18+2.14*t+(3.33+compressed*3.8)*t*t+1.2*release)*scale*(.62+.38*k)] as const;
    };
    let prev=point(0);
    // Two layers of actual geometry and drifting condensate. The wall
    // uses 16 sectors with matching top/bottom radii, including on bends.
    for(let j=0;j<16;j++){
      const t=(j+1)/16,next=point(t),f=t*(cave?.32:.83);
      const rgb:RGB=[hue[0]+(mist[0]-hue[0])*f,hue[1]+(mist[1]-hue[1])*f,hue[2]+(mist[2]-hue[2])*f];
      for(let sector=0;sector<16;sector++){
        const width=t<.28?Math.min(prev[3],c.reach[sector]!):prev[3];
        this.mark(prev[0],prev[1],prev[2],width,rgb,k*(.65+.26*vapor-.17*t),
          10+16*j+sector+next[3]/16,next[0],next[1],next[2]);
      }
      const glow=(cave&&lava>.1)?fire:sky;
      this.mark(next[0],next[1],next[2],next[3]*.91,glow,.055*k*(1-t));
      prev=next;
    }
    // A soft, broken mantle around the dense core. Rising parcels
    // shear with height, fan out at release and shade the far surface.
    for(let j=0;j<48;j++){
      const t=(noise(j*47)+age*(.36+.13*noise(j*13)))%1;
      const b=point(t),a=j*2.4-phase*.74+t*5+.44*Math.sin(8*t+phase*.64);
      const r=b[3]*(.55+.76*noise(j*31)+release*1.5);
      const u=b[0]+r*Math.cos(a),w=b[2]+r*Math.sin(a);
      if(!c.clearTo(u,b[1],w)||b[1]<terrainHeight(p,u,w))continue;
      const cloud=rgbMix(hue,mist,Math.min(1,t*.8+.24*noise(j)));
      const alpha=(.19+.23*noise(j*61))*k*Math.sin(t*Math.PI);
      this.mark(u,b[1],w,1.37+b[3]*(.56+noise(j)*.37),cloud,alpha,4,j*.73+age*.26,j*2.9-age*.52,-1);
    }
    // Feather the crown into drifting condensate under an outdoor
    // sky, or fan it along the underside of the cave.
    for(let j=0;j<19;j++){
      const a=j*2.4-phase*.66,t=.67+.31*noise(j*3);
      const b=point(t),r=b[3]*(.72+.61*noise(j));
      const u=b[0]+r*Math.cos(a),v=b[2]+r*Math.sin(a);
      const h=cave?Math.min(b[1],terrainHeight({...p,heights:p.secondary},u,v)-.63):b[1];
      if(h>c.floor+1)this.mark(u,h,v,1.7+noise(j*6)*1.87,mist,k*(1-t)*.75,4,j*.31,age*.81,-1);
    }
    const tip=point(.81);
    if(primary){
      const q=c.point.set(x,floor,z).applyMatrix4(camera.matrixWorldInverse);
      this.path[0]!.set(q.x,q.y,q.z,k);
      q.set(tip[0],tip[1],tip[2]).applyMatrix4(camera.matrixWorldInverse);
      this.path[1]!.set(q.x,q.y,q.z,age);
    }
    // Wind-sheared strands, ragged edges and two small transient vortices.
    for(let j=0;j<5;j++){
      const satellite=j>=3;
      let a0=x,h0=floor,z0=z;
      for(let i=0;i<=28;i++){
        const t=i/28,b=point(satellite?t*.54:t);
        const alpha=-phase*(satellite?1.27:1)+j*2.4;
        const a=alpha+t*(satellite?17:11.3)+.34*Math.sin(t*15+phase+j);
        const r=satellite?.26+t*.48:b[3]*(.84+.22*Math.sin(a*.49+phase)+release*.94);
        const spread=satellite?(1-t)*Math.min(c.reach[Math.round(alpha/tau*16)&15]!*.72,3.65):0;
        const u=b[0]+r*Math.cos(a)+spread*Math.cos(alpha);
        const w=b[2]+r*Math.sin(a)+spread*Math.sin(alpha);
        const h=b[1],snap=satellite?.39*sat(Math.sin(phase*.71+j*2)):.68;
        const trail=k*Math.sin(t*Math.PI)*snap*(.67+.33*Math.sin(17*t+2*phase+j));
        if(i)this.mark(a0,h0,z0,(satellite?.073:.095+.086*t)*scale,lava>.14?fire:j===0?sky:foam,trail*.115,1,u,h,w);
        if(!satellite && i%2===0)this.mark(u,h,w,.78*r+.28,rgbMix(hue,mist,t),trail*.39,4,j*.41+age,t*4-age,-1);
        a0=u;h0=h;z0=w;
      }
    }
    const count=violent?67:46;
    for(let i=0;i<count;i++){
      const t=(noise(i)+age*(.49+noise(i*71)*.22))%1,a=i*2.4-phase*1.77+t*6;
      const d=(.81+noise(i*37)*5.6)*(1-.46*t)+release*4;
      if(d>=c.reach[Math.round(a*16/tau)&15]!)continue;
      const u=x+Math.cos(a)*d,w=z+Math.sin(a)*d;
      const sea=this.vfx.liquidAt(p,u,w),base=sea?.24:terrainHeight(p,u,w);
      const h=base+Math.min(height*.76,4.3+d*.47)*4*t*(1-t);
      if(h>c.roof)continue;
      const energy=k*Math.sin(t*Math.PI);
      if(i%3===0)this.mark(u,h*.39+base*.61,w,1.22+noise(i*13),sea?cave?fire:mist:dry,.58*energy,4,i,t,-1);
      else this.mark(u,h,w,.046+noise(i)*.07,sea?cave?fire:foam:dry,energy*.65,1,
        u+.36*Math.sin(a),h-.53*(1-2*t),w-.36*Math.cos(a));
    }
    this.light(x,floor+2,z,lava>.1?fire:sky,(.57+.21*Math.sin(phase*2))*k,16);
    if(!day&&!cave)this.light(tip[0],tip[1],tip[2],mist,.73*k,16);
  }


  update(frame:WorldFrame,rows:ReadonlyMap<number,Signal>,p:TerrainPlanes,camera:PerspectiveCamera,time:number,dt:number){
    this.path[0]!.w=0;
    if(this.wind){
      for(const w of this.wind.uniforms.whirl.value)w.w=0;
      this.wind.uniforms.spiralTime.value=time;
    }
    for(const [id,s] of this.tier)if(time-s.at>4)this.tier.delete(id);
    for(const r of rows.values()){
      if(r.family!==21||r.phase!==3||r.since!==time)continue;
      const slot=frame.windHands?.find(h=>h?.model===21&&h.holder_entity_index===r.id);
      const rank=r.owner===frame.spellViewer&&slot?.tier!==undefined?slot.tier+1:
        r.strength>11?3:r.strength>6?2:1;
      this.tier.set(r.owner,{rank,at:time});
    }
    for(const r of rows.values()){
      if(r.family!==21||r.phase!==2)continue;
      let c=this.live.get(r.id);
      if(!c||c.owner!==r.owner||c.born!==r.since){
        c=new Column();c.owner=r.owner;c.id=r.id;c.born=r.since;
        c.tier=this.tier.get(r.owner)?.rank??1;
        this.live.set(r.id,c);
      }
      c.spine=this.spines.get(r.id);
      const foot=c.spine?.[0];
      c.last=time;c.x=foot?.x??r.x;c.z=foot?.z??r.z;
      c.fit();
    }
    const eye=camera.position;
    let primary:Column|undefined,nearest=170;
    for(const [id,c] of this.live){
      if(time-c.last>1.94){this.live.delete(id);continue;}
      const dist=Math.hypot(wrappedDelta(c.x,eye.x),wrappedDelta(c.z,eye.z));
      if(dist<nearest){nearest=dist;primary=c;}
    }
    if(!primary){this.audio.stop();return;}
    let drawn=0;
    const show=(c:Column)=>{
      const now=c.last===time,age=time-c.born;
      if(c.emit<0||now&&Math.floor(age*14)!==c.emit)this.survey(c,p,c.emit<0?0:1/14);
      if(now)c.floor=this.vfx.liquidAt(p,c.x,c.z)?.24:terrainHeight(p,c.x,c.z);
      const power=(c.tier===3?1.24:c.tier===2?1:.92)*sat(.2+age*5);
      const gust=this.wind?.uniforms.whirl.value[drawn];
      const decay=sat(1-(time-c.last)/.58);
      gust?.set(c.x,c.floor,c.z,power*decay*(now?1:.72+.28*Math.cos((time-c.last)*11)));
      if(now&&dt){
        this.pickup(c,p,time,power);
        this.debris?.vortex(c.x,c.floor,c.z,true,dt,power,c.clearTo.bind(c));
      }
      this.draw(c,p,camera,time,c===primary);
      if(now)this.wake(frame,c,camera,time,power);
      drawn++;
    };
    show(primary);
    for(const c of this.live.values()){
      if(drawn>=3)break;
      if(c!==primary&&Math.hypot(wrappedDelta(c.x,eye.x),wrappedDelta(c.z,eye.z))<145)show(c);
    }
    const e=camera.matrixWorld.elements;
    const side=(wrappedDelta(primary.x,eye.x)*e[0]!+wrappedDelta(primary.z,eye.z)*e[2]!)/Math.max(3,nearest);
    const amp=sat((time-primary.born)*7+.01)*sat(1-(time-primary.last)/1.94)/(1+nearest*.045);
    this.audio.mix(amp,side,primary.wet,1-primary.wet,time,this.biome==='cave');
  }
}
function rgbMix(a:RGB,b:RGB,t:number):RGB {
  return [a[0]+(b[0]-a[0])*t,a[1]+(b[1]-a[1])*t,a[2]+(b[2]-a[2])*t];
}
